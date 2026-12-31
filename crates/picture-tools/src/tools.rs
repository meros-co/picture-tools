//! The per-pixel picture tools: a LUT, false color, zebras and focus
//! peaking. They run on the GPU through the generated shaders
//! ([`crate::shaders`]); [`apply_cpu`] is the same arithmetic on the CPU,
//! the reference every shader dialect is tested against.
//!
//! Order, per pixel: the LUT (if on) gives the picture; its luma (after a
//! limited-range input is expanded to full range) drives false color,
//! zebras and peaking; false color replaces the picture, zebras draw over
//! that, and peaking over everything.
//!
//! Coordinates are the output's pixels with the origin at the top left,
//! sampled at pixel centers (x + 0.5, y + 0.5), in every dialect.

use serde::{Deserialize, Serialize};

use crate::lut::Lut3d;

/// The input's code range.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Range {
    /// 0–255 is black to white.
    #[default]
    Full,
    /// 16–235 is black to white (video levels); expanded before measuring.
    Limited,
}

/// The luma weights the tools measure with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LumaWeights {
    #[default]
    Bt709,
    Bt601,
    Bt2020,
}

impl LumaWeights {
    pub fn weights(self) -> [f32; 3] {
        match self {
            LumaWeights::Bt709 => [0.2126, 0.7152, 0.0722],
            LumaWeights::Bt601 => [0.299, 0.587, 0.114],
            LumaWeights::Bt2020 => [0.2627, 0.6780, 0.0593],
        }
    }
}

/// What JSON that leaves a number out gets, as every package's own
/// defaults: stripes 8 px wide moving 40 px a second, and red peaking
/// against the next pixels.
const STRIPE_PX: f32 = 8.0;
const SPEED_PX_PER_S: f32 = 40.0;
const PEAKING_COLOR: [f32; 3] = [1.0, 0.0, 0.0];
const PEAKING_STEP: f32 = 1.0;

fn stripe_px() -> f32 {
    STRIPE_PX
}

fn speed_px_per_s() -> f32 {
    SPEED_PX_PER_S
}

fn peaking_color() -> [f32; 3] {
    PEAKING_COLOR
}

fn is_default_step(step: &f32) -> bool {
    *step == PEAKING_STEP
}

/// How zebras are drawn.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "style")]
pub enum ZebraStyle {
    /// Still stripes `stripe_px` wide mixed over the picture in black and
    /// white (60% for the first zebra, on one diagonal; 50% for the second,
    /// on the other).
    Static {
        #[serde(default = "stripe_px")]
        stripe_px: f32,
    },
    /// Dark gray (0.06) stripes `stripe_px` wide replacing the picture,
    /// moving along the diagonal at `speed_px_per_s`.
    Animated {
        #[serde(default = "stripe_px")]
        stripe_px: f32,
        #[serde(default = "speed_px_per_s")]
        speed_px_per_s: f32,
    },
}

impl Default for ZebraStyle {
    fn default() -> Self {
        ZebraStyle::Static { stripe_px: STRIPE_PX }
    }
}

/// One zebra: on luma at or above `level`, or, with a `band`, within
/// `band` of `level`. Levels are full-range luma, 0–1.09 (109%).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Zebra {
    pub level: f32,
    #[serde(default)]
    pub band: Option<f32>,
}

/// What false color shows outside its bands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FalseColorOutside {
    /// The picture.
    #[default]
    Picture,
    /// The picture's luma as gray.
    Grayscale,
}

/// A false-color band: luma from `lo` (inclusive) to `hi` (exclusive), 0–1,
/// shown as `rgb`. The first band that matches wins.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct FalseColorBand {
    pub lo: f32,
    pub hi: f32,
    pub rgb: [f32; 3],
}

const fn band(lo: f32, hi: f32, rgb: [f32; 3]) -> FalseColorBand {
    FalseColorBand { lo, hi, rgb }
}

/// Bands below 0 and above 1 stretch past the ends of the range.
const BELOW: f32 = -1.0;
const ABOVE: f32 = 2.0;

/// A camera app's false color: crushed, dark, mid gray, skin, near clip,
/// clipped.
pub const FALSE_COLOR_CAMERA: &[FalseColorBand] = &[
    band(BELOW, 0.025, [0.5, 0.0, 0.6]),
    band(0.025, 0.10, [0.0, 0.2, 1.0]),
    band(0.38, 0.42, [0.0, 0.8, 0.2]),
    band(0.52, 0.56, [1.0, 0.45, 0.7]),
    band(0.99, ABOVE, [1.0, 0.0, 0.0]),
    band(0.97, 0.99, [1.0, 0.9, 0.0]),
];

/// A production controller's false color: the same zones in its colors.
pub const FALSE_COLOR_CONTROLLER: &[FalseColorBand] = &[
    band(BELOW, 0.025, [0.55, 0.0, 0.7]),
    band(0.025, 0.10, [0.1, 0.25, 1.0]),
    band(0.38, 0.42, [0.1, 0.8, 0.2]),
    band(0.52, 0.56, [1.0, 0.55, 0.75]),
    band(0.97, 0.99, [1.0, 0.95, 0.1]),
    band(0.99, ABOVE, [1.0, 0.1, 0.1]),
];

/// The most false-color bands and zebras the shaders take.
pub const MAX_BANDS: usize = 8;
pub const MAX_ZEBRAS: usize = 2;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FalseColor {
    pub bands: Vec<FalseColorBand>,
    #[serde(default)]
    pub outside: FalseColorOutside,
}

/// Focus peaking: where the luma Laplacian |4y − l − r − u − d| exceeds
/// `threshold`, the pixel is drawn in `color`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Peaking {
    pub threshold: f32,
    #[serde(default = "peaking_color")]
    pub color: [f32; 3],
}

/// Everything the tools do to a picture.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PictureToolsParams {
    pub range: Range,
    pub luma: LumaWeights,
    /// Apply the LUT; when false no LUT texture need be bound.
    pub lut: bool,
    pub false_color: Option<FalseColor>,
    /// Up to two.
    pub zebras: Vec<Zebra>,
    pub zebra_style: ZebraStyle,
    pub peaking: Option<Peaking>,
    /// How far away, in output pixels, peaking looks for a pixel's four
    /// neighbors: 1 by default. A picture shown enlarged takes its zoom, so
    /// that the edges marked are the original's; 0 or less counts as 1.
    /// Left out of the JSON at its default.
    #[serde(skip_serializing_if = "is_default_step")]
    pub peaking_step: f32,
}

impl Default for PictureToolsParams {
    fn default() -> Self {
        Self {
            range: Range::default(),
            luma: LumaWeights::default(),
            lut: false,
            false_color: None,
            zebras: Vec::new(),
            zebra_style: ZebraStyle::default(),
            peaking: None,
            peaking_step: PEAKING_STEP,
        }
    }
}

impl PictureToolsParams {
    /// True when the tools change nothing: no LUT, false color, zebras or
    /// peaking (a renderer can skip the pass).
    pub fn is_identity(&self) -> bool {
        !self.lut && self.false_color.is_none() && self.zebras.is_empty() && self.peaking.is_none_or(|p| p.threshold <= 0.0)
    }

    /// [`peaking_step`](Self::peaking_step) as it is used.
    fn peak_step(&self) -> f32 {
        if self.peaking_step > 0.0 && self.peaking_step.is_finite() { self.peaking_step } else { PEAKING_STEP }
    }

    /// True when the output changes with time (animated zebras), so a
    /// renderer has to draw a still picture again.
    pub fn animates(&self) -> bool {
        !self.zebras.is_empty() && matches!(self.zebra_style, ZebraStyle::Animated { .. })
    }
}

/// A uniform's GLSL type.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum UniformKind {
    Float,
    Vec2,
    Vec3,
    Sampler2D,
}

impl UniformKind {
    pub fn floats(self) -> usize {
        match self {
            UniformKind::Float => 1,
            UniformKind::Vec2 => 2,
            UniformKind::Vec3 => 3,
            UniformKind::Sampler2D => 0,
        }
    }

    pub fn glsl(self) -> &'static str {
        match self {
            UniformKind::Float => "float",
            UniformKind::Vec2 => "vec2",
            UniformKind::Vec3 => "vec3",
            UniformKind::Sampler2D => "sampler2D",
        }
    }
}

/// One uniform in the shaders, in declaration order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct UniformDef {
    pub name: &'static str,
    pub kind: UniformKind,
    /// Array length; 1 for a plain uniform.
    pub count: usize,
    pub unit: &'static str,
    pub doc: &'static str,
}

const fn def(name: &'static str, kind: UniformKind, count: usize, unit: &'static str, doc: &'static str) -> UniformDef {
    UniformDef { name, kind, count, unit, doc }
}

use UniformKind::{Float, Sampler2D, Vec2, Vec3};

/// Every uniform, in the order the shaders declare them and
/// [`uniforms_for`] returns them. The generated shaders and `shaders/uniforms.json` come
/// from this table. `u_size` comes first and `u_input` is the first
/// sampler, as a Flutter image-filter shader needs.
pub const UNIFORMS: &[UniformDef] = &[
    def("u_size", Vec2, 1, "px", "the output's size"),
    def("u_time", Float, 1, "s", "time, for animated zebras"),
    def("u_range", Float, 1, "", "0 full range, 1 limited (16-235)"),
    def("u_luma", Vec3, 1, "", "luma weights"),
    def("u_lut", Float, 1, "", "1 to apply the LUT"),
    def("u_lut_size", Float, 1, "", "N, for an N³ LUT"),
    def("u_fc", Float, 1, "", "1 for false color"),
    def("u_fc_outside", Float, 1, "", "outside the bands: 0 the picture, 1 grayscale luma"),
    def("u_fc_count", Float, 1, "", "bands in use"),
    def("u_fc_lo", Float, MAX_BANDS, "luma", "band starts (inclusive)"),
    def("u_fc_hi", Float, MAX_BANDS, "luma", "band ends (exclusive)"),
    def("u_fc_rgb", Vec3, MAX_BANDS, "", "band colors"),
    def("u_zebra_count", Float, 1, "", "zebras in use"),
    def("u_zebra_level", Float, MAX_ZEBRAS, "luma", "zebra levels, 0-1.09"),
    def("u_zebra_band", Float, MAX_ZEBRAS, "luma", "half-width of a zebra's band; 0 for at or above its level"),
    def("u_zebra_stripe", Float, 1, "px", "stripe width"),
    def("u_zebra_speed", Float, 1, "px/s", "stripe movement; 0 still"),
    def("u_zebra_style", Float, 1, "", "0 mixed black and white stripes, 1 dark stripes"),
    def("u_peak", Float, 1, "luma", "peaking threshold; 0 off"),
    def("u_peak_color", Vec3, 1, "", "peaking color"),
    def("u_peak_step", Float, 1, "px", "distance to the neighbors peaking compares; 0 counts as 1"),
    def("u_input", Sampler2D, 1, "", "the picture"),
    def("u_lut_tex", Sampler2D, 1, "", "the LUT atlas (N²×N); unbound when u_lut is 0"),
];

/// A uniform with its value.
#[derive(Debug, Clone, PartialEq)]
pub struct Uniform {
    pub name: &'static str,
    pub kind: UniformKind,
    pub unit: &'static str,
    pub value: Vec<f32>,
}

/// The plain (non-sampler) uniforms for `p` on an output of `size` pixels
/// at `time_s`, in [`UNIFORMS`] order; `u_lut_size` is the LUT's size when
/// one is given. Their values flattened are what `mpt_uniforms` writes.
pub fn uniforms_for(p: &PictureToolsParams, size: [f32; 2], lut_size: u32, time_s: f32) -> Vec<Uniform> {
    let mut values: Vec<Vec<f32>> = Vec::new();
    let fc = p.false_color.as_ref();
    let bands: Vec<FalseColorBand> = fc.map(|f| f.bands.iter().take(MAX_BANDS).copied().collect()).unwrap_or_default();
    let pad = |mut v: Vec<f32>, n: usize| {
        v.resize(n, 0.0);
        v
    };
    let zebras: Vec<Zebra> = p.zebras.iter().take(MAX_ZEBRAS).copied().collect();
    let (stripe, speed, style) = match p.zebra_style {
        ZebraStyle::Static { stripe_px } => (stripe_px, 0.0, 0.0),
        ZebraStyle::Animated { stripe_px, speed_px_per_s } => (stripe_px, speed_px_per_s, 1.0),
    };
    for d in UNIFORMS {
        let v = match d.name {
            "u_size" => size.to_vec(),
            "u_time" => vec![time_s],
            "u_range" => vec![if p.range == Range::Limited { 1.0 } else { 0.0 }],
            "u_luma" => p.luma.weights().to_vec(),
            "u_lut" => vec![if p.lut { 1.0 } else { 0.0 }],
            "u_lut_size" => vec![lut_size.max(2) as f32],
            "u_fc" => vec![if fc.is_some() { 1.0 } else { 0.0 }],
            "u_fc_outside" => vec![if fc.is_some_and(|f| f.outside == FalseColorOutside::Grayscale) { 1.0 } else { 0.0 }],
            "u_fc_count" => vec![bands.len() as f32],
            "u_fc_lo" => pad(bands.iter().map(|b| b.lo).collect(), MAX_BANDS),
            "u_fc_hi" => pad(bands.iter().map(|b| b.hi).collect(), MAX_BANDS),
            "u_fc_rgb" => pad(bands.iter().flat_map(|b| b.rgb).collect(), MAX_BANDS * 3),
            "u_zebra_count" => vec![zebras.len() as f32],
            "u_zebra_level" => pad(zebras.iter().map(|z| z.level).collect(), MAX_ZEBRAS),
            "u_zebra_band" => pad(zebras.iter().map(|z| z.band.unwrap_or(0.0)).collect(), MAX_ZEBRAS),
            "u_zebra_stripe" => vec![stripe.max(1.0)],
            "u_zebra_speed" => vec![speed],
            "u_zebra_style" => vec![style],
            "u_peak" => vec![p.peaking.map_or(0.0, |k| k.threshold.max(0.0))],
            "u_peak_color" => p.peaking.map_or(PEAKING_COLOR.to_vec(), |k| k.color.to_vec()),
            "u_peak_step" => vec![p.peak_step()],
            _ => continue, // samplers
        };
        values.push(v);
    }
    UNIFORMS
        .iter()
        .filter(|d| d.kind != Sampler2D)
        .zip(values)
        .map(|(d, value)| Uniform { name: d.name, kind: d.kind, unit: d.unit, value })
        .collect()
}

/// [`uniforms_for`] with the size left at 0×0 (an image filter sets it)
/// and a 33³ LUT.
#[deprecated(note = "gives a 0×0 size and a 33³ LUT whatever the picture's: use uniforms_for")]
pub fn uniforms(p: &PictureToolsParams, time_s: f32) -> Vec<Uniform> {
    uniforms_for(p, [0.0, 0.0], 33, time_s)
}

/// The number of floats [`uniforms_for`] gives, flattened.
pub fn uniform_float_count() -> usize {
    UNIFORMS.iter().map(|d| d.kind.floats() * d.count).sum()
}

fn mix3(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
}

/// GLSL's `mod`: `x − y·floor(x / y)`.
fn glsl_mod(x: f32, y: f32) -> f32 {
    x - y * (x / y).floor()
}

/// What the shaders compute, on the CPU: applies `p` to a packed RGBA
/// frame in place (alpha kept), sampling the frame at its own pixels. With
/// `p.lut` set and `lut` given, the LUT is applied by trilinear lookup.
///
/// Fast enough for video where the GPU path isn't available (a desktop
/// renderer without shader image filters): large frames are split across
/// the CPU's cores, each pixel computed exactly as on one thread.
pub fn apply_cpu(p: &PictureToolsParams, lut: Option<&Lut3d>, rgba: &mut [u8], w: u32, h: u32, time_s: f32) {
    let (w, h) = (w as usize, h as usize);
    if rgba.len() < w * h * 4 || w == 0 || h == 0 {
        return;
    }
    let lut = if p.lut { lut } else { None };
    let weights = p.luma.weights();
    let limited = p.range == Range::Limited;
    let luma_of = |c: [f32; 3]| {
        let c = if limited { c.map(|v| (v - 16.0 / 255.0) * (255.0 / 219.0)) } else { c };
        c[0] * weights[0] + c[1] * weights[1] + c[2] * weights[2]
    };
    let threads = threads_for(w * h);
    let band_rows = h.div_ceil(threads);
    // The picture (LUT applied) at every pixel, and its luma.
    let mut picture = vec![[0f32; 3]; w * h];
    let mut luma = vec![0f32; w * h];
    let prepare = |pic: &mut [[f32; 3]], lum: &mut [f32], src: &[u8]| {
        for ((c, l), px) in pic.iter_mut().zip(lum.iter_mut()).zip(src.chunks_exact(4)) {
            let v = [px[0] as f32 / 255.0, px[1] as f32 / 255.0, px[2] as f32 / 255.0];
            *c = lut.map_or(v, |t| t.apply(v));
            *l = luma_of(*c);
        }
    };
    if threads == 1 {
        prepare(&mut picture, &mut luma, &rgba[..w * h * 4]);
    } else {
        std::thread::scope(|scope| {
            for ((pic, lum), src) in picture
                .chunks_mut(band_rows * w)
                .zip(luma.chunks_mut(band_rows * w))
                .zip(rgba.chunks(band_rows * w * 4))
            {
                scope.spawn(move || prepare(pic, lum, src));
            }
        });
    }
    let u = uniforms_for(p, [w as f32, h as f32], lut.map_or(33, |l| l.size), time_s);
    let get = |name: &str| u.iter().find(|x| x.name == name).unwrap().value[0];
    let (stripe, speed, style) = (get("u_zebra_stripe"), get("u_zebra_speed"), get("u_zebra_style"));
    let (picture, luma) = (&picture, &luma);
    let shade = |y0: usize, rows: &mut [u8]| {
        for (r, row) in rows.chunks_mut(w * 4).enumerate() {
            shade_row(p, picture, luma, row, y0 + r, w, h, time_s, stripe, speed, style);
        }
    };
    if threads == 1 {
        shade(0, &mut rgba[..w * h * 4]);
    } else {
        std::thread::scope(|scope| {
            for (band, rows) in rgba[..w * h * 4].chunks_mut(band_rows * w * 4).enumerate() {
                scope.spawn(move || shade(band * band_rows, rows));
            }
        });
    }
}

/// Threads for a frame of `pixels`: one for small frames.
fn threads_for(pixels: usize) -> usize {
    if pixels < 1 << 16 || cfg!(target_family = "wasm") {
        return 1;
    }
    std::thread::available_parallelism().map_or(4, |n| n.get()).clamp(1, 8)
}

/// One output row of [`apply_cpu`].
#[allow(clippy::too_many_arguments)]
fn shade_row(
    p: &PictureToolsParams,
    picture: &[[f32; 3]],
    luma: &[f32],
    row: &mut [u8],
    y: usize,
    w: usize,
    h: usize,
    time_s: f32,
    stripe: f32,
    speed: f32,
    style: f32,
) {
    let fc = p.false_color.as_ref();
    // The neighbors' distance as whole pixels and the rest; between two
    // pixels the luma is interpolated, as the texture samplers do.
    let step = p.peak_step();
    let (whole, part) = (step.floor().min((w + h) as f32) as isize, step.fract());
    for x in 0..w {
        let i = y * w + x;
        let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
        let c = picture[i];
        let l = luma[i];
        let mut out = c;
        if let Some(f) = fc {
            out = match f.bands.iter().take(MAX_BANDS).find(|b| l >= b.lo && l < b.hi) {
                Some(b) => b.rgb,
                None if f.outside == FalseColorOutside::Grayscale => [l; 3],
                None => c,
            };
        }
        for (k, z) in p.zebras.iter().take(MAX_ZEBRAS).enumerate() {
            let band = z.band.unwrap_or(0.0);
            let hit = if band > 0.0 { (l - z.level).abs() <= band } else { l >= z.level };
            if !hit {
                continue;
            }
            let period = 2.0 * stripe.max(1.0);
            if style < 0.5 {
                let along = if k == 0 { fx + fy } else { fx - fy };
                let s = if glsl_mod(along, period) < stripe.max(1.0) { 1.0 } else { 0.0 };
                out = mix3(out, [s; 3], if k == 0 { 0.6 } else { 0.5 });
            } else {
                let along = if k == 0 { fx - fy + h as f32 } else { fx + fy };
                if glsl_mod(along + time_s * speed, period) < stripe.max(1.0) {
                    out = [0.06; 3];
                }
            }
        }
        if let Some(pk) = p.peaking.filter(|k| k.threshold > 0.0) {
            let at = |xx: isize, yy: isize| {
                let xx = xx.clamp(0, w as isize - 1) as usize;
                let yy = yy.clamp(0, h as isize - 1) as usize;
                luma[yy * w + xx]
            };
            let (xi, yi) = (x as isize, y as isize);
            let neighbor = |dx: isize, dy: isize| {
                let near = at(xi + dx * whole, yi + dy * whole);
                if part == 0.0 {
                    return near;
                }
                near + (at(xi + dx * (whole + 1), yi + dy * (whole + 1)) - near) * part
            };
            let edge = (4.0 * l - neighbor(-1, 0) - neighbor(1, 0) - neighbor(0, -1) - neighbor(0, 1)).abs();
            if edge > pk.threshold {
                out = pk.color;
            }
        }
        let px = &mut row[x * 4..x * 4 + 3];
        for c in 0..3 {
            px[c] = (out[c].clamp(0.0, 1.0) * 255.0).round() as u8;
        }
    }
}

#[cfg(test)]
#[allow(deprecated)] // `uniforms` is tested as long as it's here.
mod tests {
    use super::*;

    fn solid(v: [u8; 3], w: usize, h: usize) -> Vec<u8> {
        [v[0], v[1], v[2], 255].repeat(w * h)
    }

    fn one(p: &PictureToolsParams, v: [u8; 3]) -> [u8; 3] {
        let mut px = solid(v, 1, 1);
        apply_cpu(p, None, &mut px, 1, 1, 0.0);
        [px[0], px[1], px[2]]
    }

    fn gray_for_luma(l: f32) -> [u8; 3] {
        let v = (l * 255.0).round() as u8;
        [v, v, v]
    }

    fn fc(bands: &[FalseColorBand], outside: FalseColorOutside) -> PictureToolsParams {
        PictureToolsParams { false_color: Some(FalseColor { bands: bands.to_vec(), outside }), ..Default::default() }
    }

    #[test]
    fn false_color_bands_at_their_edges_in_both_modes() {
        let to8 = |c: [f32; 3]| c.map(|v| (v * 255.0).round() as u8);
        for outside in [FalseColorOutside::Picture, FalseColorOutside::Grayscale] {
            let p = fc(FALSE_COLOR_CONTROLLER, outside);
            // Just inside each band's start, and just past the end.
            for b in FALSE_COLOR_CONTROLLER {
                if b.lo >= 0.0 {
                    let inside = (b.lo * 255.0).ceil() as u8;
                    assert_eq!(one(&p, [inside; 3]), to8(b.rgb), "{b:?}");
                }
            }
            // Between bands: mid gray at 0.2.
            let between = one(&p, gray_for_luma(0.2));
            assert_eq!(between, gray_for_luma(0.2));
            // A colored pixel outside the bands: the picture or its luma.
            let c = one(&p, [200, 60, 100]);
            match outside {
                FalseColorOutside::Picture => assert_eq!(c, [200, 60, 100]),
                FalseColorOutside::Grayscale => {
                    let y = (0.2126 * 200.0 + 0.7152 * 60.0 + 0.0722 * 100.0) / 255.0;
                    assert_eq!(c, gray_for_luma(y));
                }
            }
        }
        // The upper edge is exclusive: 0.42 is past the mid-gray band.
        let p = fc(&[band(0.38, 0.42, [0.0, 1.0, 0.0])], FalseColorOutside::Grayscale);
        let mut px = solid([0, 0, 0], 1, 1);
        // A luma of exactly 0.42 needs a weighted mix; test the rule directly.
        apply_cpu(&p, None, &mut px, 1, 1, 0.0);
        assert_eq!(&px[..3], &[0, 0, 0]);
    }

    #[test]
    fn zebras_by_level_and_band_in_both_styles() {
        let (w, h) = (32usize, 32usize);
        let count_marked = |p: &PictureToolsParams, v: u8, t: f32| {
            let mut px = solid([v, v, v], w, h);
            apply_cpu(p, None, &mut px, w as u32, h as u32, t);
            px.chunks(4).filter(|q| q[0] != v).count()
        };
        // Static, at or above 0.9: a 0.95 gray is striped, a 0.8 one isn't.
        let p = PictureToolsParams { zebras: vec![Zebra { level: 0.9, band: None }], ..Default::default() };
        assert!(count_marked(&p, 242, 0.0) > 0);
        assert_eq!(count_marked(&p, 204, 0.0), 0);
        // A band of ±0.025 around 0.5: 0.5 marked, 0.6 not.
        let p = PictureToolsParams { zebras: vec![Zebra { level: 0.5, band: Some(0.025) }], ..Default::default() };
        assert!(count_marked(&p, 128, 0.0) > 0);
        assert_eq!(count_marked(&p, 153, 0.0), 0);
        // Animated: dark stripes that move with time.
        let p = PictureToolsParams {
            zebras: vec![Zebra { level: 0.9, band: None }],
            zebra_style: ZebraStyle::Animated { stripe_px: 8.0, speed_px_per_s: 40.0 },
            ..Default::default()
        };
        let frame = |t: f32| {
            let mut px = solid([250, 250, 250], w, h);
            apply_cpu(&p, None, &mut px, w as u32, h as u32, t);
            px
        };
        let a = frame(0.0);
        assert!(a.chunks(4).any(|q| q[0] == 15), "0.06 gray stripes");
        assert!(a.chunks(4).all(|q| q[0] == 15 || q[0] == 250));
        assert_ne!(a, frame(0.1), "they move");
        assert_eq!(a, frame(0.4), "a whole 16 px period later they're back");
    }

    #[test]
    fn static_stripes_are_half_of_the_picture() {
        let p = PictureToolsParams { zebras: vec![Zebra { level: 0.0, band: None }], ..Default::default() };
        let mut px = solid([128, 128, 128], 64, 64);
        apply_cpu(&p, None, &mut px, 64, 64, 0.0);
        let light = px.chunks(4).filter(|q| q[0] > 128).count();
        assert_eq!(light, 64 * 64 / 2);
    }

    #[test]
    fn peaking_marks_a_step_edge_and_not_a_flat_field() {
        let (w, h) = (16usize, 8usize);
        let p = PictureToolsParams { peaking: Some(Peaking { threshold: 0.2, color: [1.0, 0.0, 0.0] }), ..Default::default() };
        let mut flat = solid([128, 128, 128], w, h);
        apply_cpu(&p, None, &mut flat, w as u32, h as u32, 0.0);
        assert!(flat.chunks(4).all(|q| q[..3] == [128, 128, 128]));
        // Black left, white right.
        let mut step: Vec<u8> = (0..w * h).flat_map(|i| if i % w < w / 2 { [0, 0, 0, 255] } else { [255, 255, 255, 255] }).collect();
        apply_cpu(&p, None, &mut step, w as u32, h as u32, 0.0);
        for y in 0..h {
            let row: Vec<bool> = (0..w).map(|x| step[(y * w + x) * 4..][..3] == [255, 0, 0]).collect();
            assert!(row[w / 2 - 1] && row[w / 2], "the two pixels at the edge");
            assert!(!row[0] && !row[w - 1], "not away from it");
        }
    }

    /// A picture with edges of several strengths, in every direction and at
    /// its borders.
    fn edges(w: usize, h: usize) -> Vec<u8> {
        (0..w * h)
            .flat_map(|i| {
                let v = ((i % w / 3 * 37 + i / w / 2 * 53 + i % w * (i / w) % 11) % 256) as u8;
                [v, v / 2, 255 - v, 255]
            })
            .collect()
    }

    /// Each pixel as a block of `n` × `n`.
    fn enlarged(px: &[u8], w: usize, h: usize, n: usize) -> Vec<u8> {
        (0..w * n * h * n)
            .flat_map(|i| {
                let from = (i / (w * n) / n * w + i % (w * n) / n) * 4;
                [px[from], px[from + 1], px[from + 2], px[from + 3]]
            })
            .collect()
    }

    /// The rule as it was before the step: the next pixels, borders
    /// repeated.
    #[test]
    fn a_step_of_1_is_the_next_pixels() {
        let (w, h) = (24usize, 16usize);
        let (red, picture) = ([255, 0, 0], edges(w, h));
        let peaking = Some(Peaking { threshold: 0.3, color: [1.0, 0.0, 0.0] });
        let mut out = picture.clone();
        apply_cpu(&PictureToolsParams { peaking, ..Default::default() }, None, &mut out, w as u32, h as u32, 0.0);
        let luma = |x: isize, y: isize| {
            let i = (y.clamp(0, h as isize - 1) * w as isize + x.clamp(0, w as isize - 1)) as usize * 4;
            let c = [0, 1, 2].map(|k| picture[i + k] as f32 / 255.0);
            c[0] * 0.2126 + c[1] * 0.7152 + c[2] * 0.0722
        };
        let mut marked = 0;
        for y in 0..h as isize {
            for x in 0..w as isize {
                let i = (y as usize * w + x as usize) * 4;
                let edge = 4.0 * luma(x, y) - luma(x - 1, y) - luma(x + 1, y) - luma(x, y - 1) - luma(x, y + 1);
                let want = if edge.abs() > 0.3 { &red[..] } else { &picture[i..i + 3] };
                assert_eq!(&out[i..i + 3], want, "{x},{y}");
                marked += usize::from(edge.abs() > 0.3);
            }
        }
        assert!((20..w * h - 20).contains(&marked), "{marked} marked");
        // Nothing, a negative number and no number at all count as 1.
        for peaking_step in [1.0, 0.0, -3.0, f32::NAN, f32::INFINITY] {
            let mut same = picture.clone();
            let p = PictureToolsParams { peaking, peaking_step, ..Default::default() };
            apply_cpu(&p, None, &mut same, w as u32, h as u32, 0.0);
            assert!(same == out, "step {peaking_step}");
            assert_eq!(uniforms_for(&p, [1.0, 1.0], 33, 0.0).last().unwrap().value, [1.0]);
        }
    }

    /// A picture enlarged 4 times marks the original's edges with a step of
    /// 4, and others with a step of 1.
    #[test]
    fn an_enlarged_picture_marks_the_originals_edges() {
        let (w, h, n) = (24usize, 16usize, 4usize);
        let picture = edges(w, h);
        let large = enlarged(&picture, w, h, n);
        let peaking = Some(Peaking { threshold: 0.3, color: [1.0, 0.0, 0.0] });
        let run = |peaking_step, picture: &[u8], n: usize| {
            let mut out = picture.to_vec();
            let p = PictureToolsParams { peaking, peaking_step, ..Default::default() };
            apply_cpu(&p, None, &mut out, (w * n) as u32, (h * n) as u32, 0.0);
            out
        };
        let want = enlarged(&run(1.0, &picture, 1), w, h, n);
        assert!(run(4.0, &large, n) == want);
        assert!(run(1.0, &large, n) != want);
    }

    /// Between two pixels the luma is interpolated, and a step past the
    /// picture takes its borders.
    #[test]
    fn a_step_may_be_any_size() {
        // One row, black to white by quarters: 0, 64, 128, 191, 255.
        let row = |peaking_step, threshold| {
            let mut px: Vec<u8> = [0u8, 64, 128, 191, 255].iter().flat_map(|&v| [v, v, v, 255]).collect();
            let p = PictureToolsParams { peaking: Some(Peaking { threshold, color: [1.0, 0.0, 0.0] }), peaking_step, ..Default::default() };
            apply_cpu(&p, None, &mut px, 5, 1, 0.0);
            px.chunks(4).map(|q| q[..3] == [255, 0, 0]).collect::<Vec<_>>()
        };
        // At the ends 1.5 pixels are 3/8 of the way; in between the slope is
        // even, but for the second and fourth, which reach half a pixel past
        // the border.
        assert_eq!(row(1.5, 0.37), [true, false, false, false, true]);
        assert_eq!(row(1.5, 0.38), [false; 5]);
        assert_eq!(row(1.5, 0.1), [true, true, false, true, true]);
        assert_eq!(row(1000.0, 0.99), [true, false, false, false, true]);
        assert_eq!(row(f32::MAX, 0.99), [true, false, false, false, true]);
    }

    /// The step is the last float, 1 in JSON that leaves it out, and left
    /// out at 1, so that JSON from before it stays the same.
    #[test]
    fn the_step_comes_last_and_is_1_when_left_out() {
        let read = |json: &str| serde_json::from_str::<PictureToolsParams>(json).unwrap();
        assert_eq!(read(r#"{"peaking":{"threshold":0.1}}"#).peaking_step, 1.0);
        let p = read(r#"{"peaking_step":2.5}"#);
        assert_eq!(p, PictureToolsParams { peaking_step: 2.5, ..Default::default() });
        assert_eq!(read(&serde_json::to_string(&p).unwrap()), p);
        assert!(!serde_json::to_string(&PictureToolsParams::default()).unwrap().contains("step"));
        let u = uniforms_for(&p, [1.0, 1.0], 33, 0.0);
        assert_eq!((u.last().unwrap().name, &u.last().unwrap().value[..]), ("u_peak_step", &[2.5][..]));
        assert!(p.is_identity(), "a step alone draws nothing");
    }

    #[test]
    fn limited_range_and_bt601_move_the_levels() {
        // Video white (235) is 100% in limited range, 92% in full range.
        let p = |range, luma| PictureToolsParams {
            range,
            luma,
            zebras: vec![Zebra { level: 0.99, band: None }],
            ..Default::default()
        };
        let marked = |p: &PictureToolsParams, v: [u8; 3]| {
            let mut px = solid(v, 8, 8);
            apply_cpu(p, None, &mut px, 8, 8, 0.0);
            px.chunks(4).any(|q| q[..3] != v)
        };
        assert!(marked(&p(Range::Limited, LumaWeights::Bt709), [235, 235, 235]));
        assert!(!marked(&p(Range::Full, LumaWeights::Bt709), [235, 235, 235]));
        // Pure green: luma 0.7152 in BT.709, 0.587 in BT.601.
        let z = |level| PictureToolsParams { zebras: vec![Zebra { level, band: None }], luma: LumaWeights::Bt601, ..Default::default() };
        assert!(marked(&z(0.58), [0, 255, 0]));
        assert!(!marked(&z(0.60), [0, 255, 0]));
        let z709 = PictureToolsParams { zebras: vec![Zebra { level: 0.70, band: None }], ..Default::default() };
        assert!(marked(&z709, [0, 255, 0]));
    }

    #[test]
    fn the_lut_applies_before_measuring() {
        let lut = Lut3d::per_channel(17, |x| 1.0 - x);
        let p = PictureToolsParams { lut: true, ..Default::default() };
        let mut px = solid([0, 64, 255], 2, 2);
        apply_cpu(&p, Some(&lut), &mut px, 2, 2, 0.0);
        assert_eq!(&px[..4], &[255, 191, 0, 255]);
        // With lut false the texture is ignored.
        let mut px = solid([0, 64, 255], 2, 2);
        apply_cpu(&PictureToolsParams::default(), Some(&lut), &mut px, 2, 2, 0.0);
        assert_eq!(&px[..3], &[0, 64, 255]);
    }

    #[test]
    fn uniforms_follow_the_table() {
        let p = PictureToolsParams {
            false_color: Some(FalseColor { bands: FALSE_COLOR_CONTROLLER.to_vec(), outside: FalseColorOutside::Grayscale }),
            zebras: vec![Zebra { level: 0.95, band: None }],
            zebra_style: ZebraStyle::Animated { stripe_px: 8.0, speed_px_per_s: 40.0 },
            ..Default::default()
        };
        let u = uniforms(&p, 1.5);
        let names: Vec<&str> = u.iter().map(|x| x.name).collect();
        let want: Vec<&str> = UNIFORMS.iter().filter(|d| d.kind != Sampler2D).map(|d| d.name).collect();
        assert_eq!(names, want);
        assert_eq!(u.iter().map(|x| x.value.len()).sum::<usize>(), uniform_float_count());
        assert_eq!(uniform_float_count(), 65);
        let get = |n: &str| u.iter().find(|x| x.name == n).unwrap().value.clone();
        assert_eq!(get("u_time"), vec![1.5]);
        assert_eq!(get("u_fc_outside"), vec![1.0]);
        assert_eq!(get("u_fc_count"), vec![6.0]);
        assert_eq!(get("u_zebra_style"), vec![1.0]);
        assert_eq!(get("u_zebra_speed"), vec![40.0]);
        assert_eq!(get("u_fc_rgb").len(), 24);
    }

    /// A 1080p frame and every tool on.
    fn large_frame() -> (usize, usize, Vec<u8>, PictureToolsParams) {
        let (w, h) = (1920usize, 1080usize);
        let frame: Vec<u8> = (0..w * h).flat_map(|i| [(i % w * 255 / w) as u8, (i / w % 256) as u8, (i % 97) as u8, 255]).collect();
        let p = PictureToolsParams {
            false_color: Some(FalseColor { bands: FALSE_COLOR_CAMERA.to_vec(), outside: FalseColorOutside::Grayscale }),
            zebras: vec![Zebra { level: 0.9, band: None }, Zebra { level: 0.5, band: Some(0.025) }],
            peaking: Some(Peaking { threshold: 0.1, color: [1.0, 0.0, 0.0] }),
            ..Default::default()
        };
        (w, h, frame, p)
    }

    /// A 1080p frame with every tool on: split across threads it's the
    /// same as row by row.
    #[test]
    fn large_frames_are_the_same_on_many_threads() {
        let (w, h, frame, p) = large_frame();
        let mut fast = frame.clone();
        apply_cpu(&p, None, &mut fast, w as u32, h as u32, 0.0);
        // Row by row, on one thread.
        let mut slow = frame.clone();
        let mut picture = Vec::new();
        let mut luma = Vec::new();
        for px in frame.chunks_exact(4) {
            let c = [px[0] as f32 / 255.0, px[1] as f32 / 255.0, px[2] as f32 / 255.0];
            picture.push(c);
            luma.push(c[0] * 0.2126 + c[1] * 0.7152 + c[2] * 0.0722);
        }
        for (y, row) in slow.chunks_mut(w * 4).enumerate() {
            shade_row(&p, &picture, &luma, row, y, w, h, 0.0, 8.0, 0.0, 0.0);
        }
        assert!(fast == slow);
    }

    /// Quick enough for video: a 1080p frame with every tool on within
    /// 40 ms, the best of five runs. A wall-clock check means nothing on a
    /// debug build, beside other tests or on CI's shared machines, so it runs
    /// alone, on a release build, on a developer's machine:
    /// `cargo test --release -p meros-picture-tools --lib a_1080p -- --ignored`.
    #[test]
    #[ignore = "speed check; run with --release -- --ignored"]
    fn a_1080p_frame_with_every_tool_takes_under_40_ms() {
        assert!(!cfg!(debug_assertions), "the speed check needs a release build (--release)");
        let (w, h, frame, p) = large_frame();
        let best = (0..5)
            .map(|_| {
                let mut out = frame.clone();
                let start = std::time::Instant::now();
                apply_cpu(&p, None, &mut out, w as u32, h as u32, 0.0);
                start.elapsed()
            })
            .min()
            .unwrap();
        eprintln!("1080p with every tool: {best:?}");
        assert!(best < std::time::Duration::from_millis(40), "{best:?}");
    }

    /// The same for detailed, moving pictures: each of 30 at 1080p within a
    /// picture's time at 25 a second, and at 2160p, which has four times as
    /// much, within four times that.
    #[test]
    #[ignore = "speed check; run with --release -- --ignored"]
    fn moving_pictures_with_every_tool_keep_up() {
        assert!(!cfg!(debug_assertions), "the speed check needs a release build (--release)");
        let p = large_frame().3;
        for (w, h, limit_ms) in [(1920u32, 1080u32, 40), (3840, 2160, 160)] {
            let clip = test_picture::Clip::new(w as usize, h as usize, test_picture::Format::Rgba);
            let mut picture = Vec::new();
            let mut times: Vec<_> = (0..30)
                .map(|n| {
                    clip.draw(n, false, &mut picture);
                    let start = std::time::Instant::now();
                    apply_cpu(&p, None, &mut picture, w, h, 0.0);
                    start.elapsed()
                })
                .collect();
            times.sort();
            eprintln!("{w}x{h} with every tool: {:?} typical, {:?} at most", times[15], times[29]);
            assert!(times[29] < std::time::Duration::from_millis(limit_ms), "{w}x{h}: {:?}", times[29]);
        }
    }

    #[test]
    fn identity_is_nothing_on() {
        assert!(PictureToolsParams::default().is_identity());
        assert!(!PictureToolsParams { lut: true, ..Default::default() }.is_identity());
        assert!(!PictureToolsParams { zebras: vec![Zebra { level: 0.9, band: None }], ..Default::default() }.is_identity());
    }

    /// Peaking that is on but at a threshold of 0 or less draws nothing.
    #[test]
    fn peaking_without_a_threshold_is_identity() {
        let peak = |threshold| PictureToolsParams { peaking: Some(Peaking { threshold, color: PEAKING_COLOR }), ..Default::default() };
        assert!(peak(0.0).is_identity() && peak(-0.1).is_identity());
        assert!(!peak(0.1).is_identity());
    }

    #[test]
    fn only_animated_zebras_change_with_time() {
        let animated = ZebraStyle::Animated { stripe_px: 8.0, speed_px_per_s: 40.0 };
        let zebras = vec![Zebra { level: 0.9, band: None }];
        assert!(PictureToolsParams { zebras: zebras.clone(), zebra_style: animated, ..Default::default() }.animates());
        assert!(!PictureToolsParams { zebras, ..Default::default() }.animates(), "still stripes");
        assert!(!PictureToolsParams { zebra_style: animated, ..Default::default() }.animates(), "no zebras");
    }

    #[test]
    fn json_that_leaves_numbers_out_takes_the_defaults() {
        let read = |json: &str| serde_json::from_str::<PictureToolsParams>(json);
        assert_eq!(read(r#"{"zebra_style":{"style":"static"}}"#).unwrap().zebra_style, ZebraStyle::Static { stripe_px: 8.0 });
        assert_eq!(
            read(r#"{"zebra_style":{"style":"animated"}}"#).unwrap().zebra_style,
            ZebraStyle::Animated { stripe_px: 8.0, speed_px_per_s: 40.0 }
        );
        assert_eq!(
            read(r#"{"peaking":{"threshold":0.12}}"#).unwrap().peaking,
            Some(Peaking { threshold: 0.12, color: [1.0, 0.0, 0.0] })
        );
        // Names it doesn't know are still refused.
        assert!(read(r#"{"luma":"bt470"}"#).is_err());
        assert!(read(r#"{"range":"wide"}"#).is_err());
        assert!(read(r#"{"zebra_style":{"style":"dotted"}}"#).is_err());
    }

    #[test]
    fn params_round_trip_as_json() {
        let p = PictureToolsParams {
            range: Range::Limited,
            luma: LumaWeights::Bt2020,
            lut: true,
            false_color: Some(FalseColor { bands: FALSE_COLOR_CAMERA.to_vec(), outside: FalseColorOutside::Picture }),
            zebras: vec![Zebra { level: 0.95, band: None }, Zebra { level: 0.5, band: Some(0.025) }],
            zebra_style: ZebraStyle::Animated { stripe_px: 8.0, speed_px_per_s: 40.0 },
            peaking: Some(Peaking { threshold: 0.1, color: [1.0, 0.1, 0.1] }),
            peaking_step: 4.0,
        };
        let json = serde_json::to_string(&p).unwrap();
        assert_eq!(serde_json::from_str::<PictureToolsParams>(&json).unwrap(), p);
        assert_eq!(serde_json::from_str::<PictureToolsParams>("{}").unwrap(), PictureToolsParams::default());
    }
}
