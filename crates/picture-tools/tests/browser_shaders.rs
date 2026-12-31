//! The WebGL 1 and GLES 3 shaders (GLES 3 as WebGL 2, the same GLSL ES
//! 3.00) run in headless Chromium against `apply_cpu`, and the WebGL 1
//! shader with a production controller's presets against that controller's
//! own shader. The web modules run there too: the WebGL 1 binder on every
//! case, and the scopes' graticule against the controller's own.
//!
//! Needs a Chromium-based browser: `PICTURE_TOOLS_BROWSER`, or Chrome, Edge or
//! Chromium where they normally install.

use std::path::{Path, PathBuf};
use std::process::Command;

use meros_picture_tools::codegen::{b64, cases, packing_edges};
use meros_picture_tools::scopes;
use meros_picture_tools::shaders::{GLES3_FRAGMENT, GRATICULE_JS, WEBGL1_BINDER_JS, WEBGL1_FRAGMENT};
use meros_picture_tools::tools::*;

const W: u32 = 96;
const H: u32 = 64;

fn browser() -> PathBuf {
    if let Ok(p) = std::env::var("PICTURE_TOOLS_BROWSER") {
        return p.into();
    }
    [
        r"C:\Program Files\Google\Chrome\Application\chrome.exe",
        r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe",
        "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
        "/usr/bin/chromium",
        "/usr/bin/chromium-browser",
        "/usr/bin/google-chrome",
    ]
    .iter()
    .map(PathBuf::from)
    .find(|p| p.exists())
    .expect("this test needs a Chromium-based browser (set PICTURE_TOOLS_BROWSER)")
}

/// A test picture: a luma ramp, 75% bars, a ramp into clipping, a hard
/// edge, and flat mid grays.
fn picture() -> Vec<u8> {
    let mut px = Vec::with_capacity((W * H * 4) as usize);
    let bars: [[u8; 3]; 8] = [[191, 191, 191], [191, 191, 0], [0, 191, 191], [0, 191, 0], [191, 0, 191], [191, 0, 0], [0, 0, 191], [0, 0, 0]];
    for y in 0..H {
        for x in 0..W {
            let c = match y * 6 / H {
                0 => [(x * 255 / (W - 1)) as u8; 3],
                1 => bars[(x * 8 / W) as usize],
                2 => [(230 + x * 25 / (W - 1)) as u8; 3],
                3 => if x < W / 2 { [10, 10, 10] } else { [240, 240, 240] },
                4 => [(x * 2) as u8, 120, (255 - x * 2) as u8],
                _ => if x < W / 2 { [102, 102, 102] } else { [138, 138, 138] },
            };
            px.extend([c[0], c[1], c[2], 255]);
        }
    }
    px
}

/// The production controller's WebGL shader as it was, for comparison.
const CONTROLLER_FRAGMENT: &str = "
precision mediump float;
uniform sampler2D picture;
uniform int mode;
uniform float zebra;
uniform float time;
varying vec2 at;
void main() {
  vec3 c = texture2D(picture, at).rgb;
  float y = dot(c, vec3(0.2126, 0.7152, 0.0722)) * 100.0;
  if (mode == 1) {
    float stripe = mod(gl_FragCoord.x + gl_FragCoord.y + time * 40.0, 16.0);
    if (y >= zebra && stripe < 8.0) c = vec3(0.06);
    gl_FragColor = vec4(c, 1.0);
  } else if (mode == 2) {
    vec3 grey = vec3(y / 100.0);
    vec3 o = grey;
    if (y < 2.5) o = vec3(0.55, 0.0, 0.7);
    else if (y < 10.0) o = vec3(0.1, 0.25, 1.0);
    else if (y >= 38.0 && y < 42.0) o = vec3(0.1, 0.8, 0.2);
    else if (y >= 52.0 && y < 56.0) o = vec3(1.0, 0.55, 0.75);
    else if (y >= 97.0 && y < 99.0) o = vec3(1.0, 0.95, 0.1);
    else if (y >= 99.0) o = vec3(1.0, 0.1, 0.1);
    gl_FragColor = vec4(o, 1.0);
  } else {
    gl_FragColor = vec4(c, 1.0);
  }
}";

const CONTROLLER_VERTEX: &str = "
attribute vec2 corner;
varying vec2 at;
void main() {
  at = vec2((corner.x + 1.0) / 2.0, (1.0 - corner.y) / 2.0);
  gl_Position = vec4(corner, 0.0, 1.0);
}";

const HARNESS: &str = r#"<!doctype html><meta charset="utf-8"><body><script>
const D = DATA;
function bytes(s) { const b = atob(s); const a = new Uint8Array(b.length); for (let i = 0; i < b.length; i++) a[i] = b.charCodeAt(i); return a; }
function render(version, vs, fs, setup) {
  const c = document.createElement('canvas'); c.width = D.w; c.height = D.h;
  const gl = c.getContext(version, { premultipliedAlpha: false, preserveDrawingBuffer: true, antialias: false });
  if (!gl) throw new Error('no ' + version);
  const sh = (t, s) => { const x = gl.createShader(t); gl.shaderSource(x, s); gl.compileShader(x); if (!gl.getShaderParameter(x, gl.COMPILE_STATUS)) throw new Error(gl.getShaderInfoLog(x)); return x; };
  const p = gl.createProgram(); gl.attachShader(p, sh(gl.VERTEX_SHADER, vs)); gl.attachShader(p, sh(gl.FRAGMENT_SHADER, fs)); gl.linkProgram(p);
  if (!gl.getProgramParameter(p, gl.LINK_STATUS)) throw new Error(gl.getProgramInfoLog(p));
  gl.useProgram(p);
  const buf = gl.createBuffer(); gl.bindBuffer(gl.ARRAY_BUFFER, buf);
  gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1, -1, 1, -1, -1, 1, 1, 1]), gl.STATIC_DRAW);
  const corner = gl.getAttribLocation(p, 'corner'); gl.enableVertexAttribArray(corner); gl.vertexAttribPointer(corner, 2, gl.FLOAT, false, 0, 0);
  const tex = (unit, w, h, px, linear) => { const t = gl.createTexture(); gl.activeTexture(gl.TEXTURE0 + unit); gl.bindTexture(gl.TEXTURE_2D, t);
    const f = linear ? gl.LINEAR : gl.NEAREST;
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, f); gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, f);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE); gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
    gl.pixelStorei(gl.UNPACK_ALIGNMENT, 1);
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, w, h, 0, gl.RGBA, gl.UNSIGNED_BYTE, px); };
  setup(gl, p, tex);
  gl.viewport(0, 0, D.w, D.h); gl.drawArrays(gl.TRIANGLE_STRIP, 0, 4);
  const out = new Uint8Array(D.w * D.h * 4); gl.readPixels(0, 0, D.w, D.h, gl.RGBA, gl.UNSIGNED_BYTE, out);
  // Bottom row first; turn it the right way up.
  const flipped = new Uint8Array(out.length);
  for (let y = 0; y < D.h; y++) flipped.set(out.subarray((D.h - 1 - y) * D.w * 4, (D.h - y) * D.w * 4), y * D.w * 4);
  return flipped;
}
function ours(dialect, k) {
  const vs1 = 'attribute vec2 corner; void main() { gl_Position = vec4(corner, 0.0, 1.0); }';
  const vs3 = '#version 300 es\nin vec2 corner; out vec2 v_uv; void main() { v_uv = vec2((corner.x + 1.0) / 2.0, (1.0 - corner.y) / 2.0); gl_Position = vec4(corner, 0.0, 1.0); }';
  return render(dialect == 'webgl1' ? 'webgl' : 'webgl2', dialect == 'webgl1' ? vs1 : vs3, dialect == 'webgl1' ? D.webgl1 : D.gles3, (gl, p, tex) => {
    tex(0, D.w, D.h, bytes(D.image), false);
    gl.uniform1i(gl.getUniformLocation(p, 'u_input'), 0);
    if (k.lut) { tex(1, k.lut.w, k.lut.h, bytes(k.lut.px), true); gl.uniform1i(gl.getUniformLocation(p, 'u_lut_tex'), 1); }
    for (const u of D.uniforms) {
      if (u.type == 'sampler2D') continue;
      const v = new Float32Array(k.uniforms.slice(u.offset, u.offset + u.size));
      const loc = gl.getUniformLocation(p, u.name);
      if (loc === null) continue;
      if (u.type == 'float') gl.uniform1fv(loc, v); else if (u.type == 'vec2') gl.uniform2fv(loc, v); else gl.uniform3fv(loc, v);
    }
  });
}
function controller(mode, zebra, time) {
  return render('webgl', D.controller_vs, D.controller_fs, (gl, p, tex) => {
    tex(0, D.w, D.h, bytes(D.image), false);
    gl.uniform1i(gl.getUniformLocation(p, 'picture'), 0);
    gl.uniform1i(gl.getUniformLocation(p, 'mode'), mode);
    gl.uniform1f(gl.getUniformLocation(p, 'zebra'), zebra);
    gl.uniform1f(gl.getUniformLocation(p, 'time'), time);
  });
}
// `also`: other results that are right for a value exactly on a level.
function compare(a, b, also = []) {
  let max = 0, over = 0, at = -1;
  for (let i = 0; i < a.length; i++) { if (i % 4 == 3) continue; const d = Math.min(...[b, ...also].map((e) => Math.abs(a[i] - e[i]))); if (d > 2) { over++; if (at < 0) at = i >> 2; } if (d > max) max = d; }
  return { max, over, at };
}
const results = [];
for (const k of D.cases) {
  for (const dialect of ['webgl1', 'gles3']) {
    try { results.push({ name: k.name + ' (' + dialect + ')', ...compare(ours(dialect, k), bytes(k.expected), (k.also || []).map(bytes)) }); }
    catch (e) { results.push({ name: k.name + ' (' + dialect + ')', error: String(e) }); }
  }
}
// A camera's external texture: WebGL has no samplerExternalOES, so the
// branch compiles and draws here with the sampler named as a plain one.
for (const [name, source] of [['external input', D.gles3_external]]) {
  try {
    const plain = D.gles3; D.gles3 = source;
    const k = D.cases[0];
    results.push({ name, ...compare(ours('gles3', k), bytes(k.expected), (k.also || []).map(bytes)) });
    D.gles3 = plain;
  } catch (e) { results.push({ name, error: String(e) }); }
}
for (const c of D.controller) {
  try { results.push({ name: 'controller: ' + c.name, ...compare(controller(c.mode, c.zebra, c.time), ours('webgl1', D.cases[c.case])) }); }
  catch (e) { results.push({ name: 'controller: ' + c.name, error: String(e) }); }
}
document.body.textContent = 'MPT-RESULT-BEGIN' + JSON.stringify(results) + 'MPT-RESULT-END';
</script>"#;

/// The GLES 3 shader with `MPT_EXTERNAL_INPUT` defined where an app puts
/// it, on the line after `#version`, and the external sampler standing in
/// as a plain one (the browser has no external textures).
fn external_input() -> String {
    let (version, rest) = GLES3_FRAGMENT.split_once('\n').unwrap();
    assert!(version.starts_with("#version 300 es"));
    assert!(rest.contains("#extension GL_OES_EGL_image_external_essl3 : require"));
    assert!(rest.contains("uniform samplerExternalOES u_input;"));
    let rest = rest.replace("#extension GL_OES_EGL_image_external_essl3 : require", "#define samplerExternalOES sampler2D");
    format!("{version}\n#define MPT_EXTERNAL_INPUT\n{rest}")
}

#[test]
fn shaders_match_the_cpu_reference_and_the_controller() {
    let browser = browser();
    let image = picture();
    let uniform_table: serde_json::Value = serde_json::from_str(meros_picture_tools::shaders::UNIFORMS_JSON).unwrap();
    let uniforms: Vec<serde_json::Value> = uniform_table["uniforms"]
        .as_array()
        .unwrap()
        .iter()
        .map(|u| {
            let floats = match u["type"].as_str().unwrap() {
                "vec2" => 2,
                "vec3" => 3,
                "float" => 1,
                _ => 0,
            } * u["count"].as_u64().unwrap();
            serde_json::json!({ "name": u["name"], "type": u["type"], "offset": u["offset"], "size": floats })
        })
        .collect();
    let all = cases();
    let index = |name: &str| all.iter().position(|k| k.name == name).unwrap();
    let case_json: Vec<serde_json::Value> = all
        .iter()
        .map(|k| {
            let mut expected = image.clone();
            apply_cpu(&k.params, k.lut.as_ref(), &mut expected, W, H, k.time_s);
            let floats: Vec<f32> = uniforms_for(&k.params, [W as f32, H as f32], k.lut.as_ref().map_or(33, |l| l.size), k.time_s)
                .into_iter()
                .flat_map(|u| u.value)
                .collect();
            let lut = k.lut.as_ref().filter(|_| k.params.lut).map(|l| {
                let (w, h, px) = l.atlas_rgba8();
                serde_json::json!({ "w": w, "h": h, "px": b64(&px) })
            });
            serde_json::json!({ "name": k.name, "uniforms": floats, "lut": lut, "expected": b64(&expected) })
        })
        .collect();
    let data = serde_json::json!({
        "w": W,
        "h": H,
        "image": b64(&image),
        "webgl1": WEBGL1_FRAGMENT,
        "gles3": GLES3_FRAGMENT,
        "gles3_external": external_input(),
        "uniforms": uniforms,
        "cases": case_json,
        "controller_vs": CONTROLLER_VERTEX,
        "controller_fs": CONTROLLER_FRAGMENT,
        // Its zebra (mode 1, at 95%) and false color (mode 2) against ours
        // with its presets.
        "controller": [
            { "name": "zebra", "mode": 1, "zebra": 95.0, "time": 1.25, "case": index("animated zebra") },
            { "name": "false color", "mode": 2, "zebra": 95.0, "time": 0.0, "case": index("false color, controller") },
        ],
    });
    let results = run(&browser, "shaders", HARNESS, &data);
    let mut failed = Vec::new();
    for r in &results {
        eprintln!("{r}");
        if r.get("error").is_some() || r["over"].as_u64().unwrap_or(1) > 0 {
            failed.push(r["name"].to_string());
        }
    }
    assert!(failed.is_empty(), "beyond ±2 code values or failing: {failed:?}");
    assert_eq!(results.len(), all.len() * 2 + 1 + 2);
}

/// Peaking against pixels further away, as for an enlarged picture, and
/// with the step not set at all, which is the next pixels.
#[test]
fn peaking_by_a_step_matches_the_cpu_reference() {
    let browser = browser();
    let image = picture();
    let peaking = Some(Peaking { threshold: 0.15, color: [1.0, 0.0, 0.0] });
    let mut offset = 0;
    let mut uniforms = Vec::new();
    for u in uniforms_for(&PictureToolsParams::default(), [0.0; 2], 33, 0.0) {
        uniforms.push(serde_json::json!({ "name": u.name, "type": u.kind.glsl(), "offset": offset, "size": u.value.len() }));
        offset += u.value.len();
    }
    let cases: Vec<serde_json::Value> = [("not set", 1.0, true), ("1", 1.0, false), ("2", 2.0, false), ("4", 4.0, false), ("200", 200.0, false)]
        .iter()
        .map(|&(name, peaking_step, unset)| {
            let p = PictureToolsParams { peaking, peaking_step, ..Default::default() };
            let mut expected = image.clone();
            apply_cpu(&p, None, &mut expected, W, H, 0.0);
            let mut floats: Vec<f32> = uniforms_for(&p, [W as f32, H as f32], 33, 0.0).into_iter().flat_map(|u| u.value).collect();
            if unset {
                *floats.last_mut().unwrap() = 0.0;
            }
            serde_json::json!({ "name": format!("step {name}"), "uniforms": floats, "lut": null, "expected": b64(&expected) })
        })
        .collect();
    let want = cases.len() * 2 + 1;
    let data = serde_json::json!({
        "w": W, "h": H, "image": b64(&image),
        "webgl1": WEBGL1_FRAGMENT, "gles3": GLES3_FRAGMENT, "gles3_external": external_input(),
        "uniforms": uniforms, "cases": cases, "controller": [],
    });
    let results = run(&browser, "step", HARNESS, &data);
    let failed: Vec<&serde_json::Value> = results.iter().filter(|r| r.get("error").is_some() || r["over"] != 0).collect();
    assert!(failed.is_empty(), "{failed:#?}");
    assert_eq!(results.len(), want);
}

/// A detailed 1080p picture, as people look at: the shaders and the CPU
/// reference agree on it with every tool on, with a LUT, and with peaking.
#[test]
fn a_detailed_1080p_picture_matches_the_cpu_reference() {
    let browser = browser();
    let (w, h) = (1920u32, 1080u32);
    let mut image = Vec::new();
    test_picture::Clip::new(w as usize, h as usize, test_picture::Format::Rgba).draw(7, false, &mut image);
    let mut offset = 0;
    let mut uniforms = Vec::new();
    for u in uniforms_for(&PictureToolsParams::default(), [0.0; 2], 33, 0.0) {
        uniforms.push(serde_json::json!({ "name": u.name, "type": u.kind.glsl(), "offset": offset, "size": u.value.len() }));
        offset += u.value.len();
    }
    let all = PictureToolsParams {
        false_color: Some(FalseColor { bands: FALSE_COLOR_CAMERA.to_vec(), outside: FalseColorOutside::Grayscale }),
        zebras: vec![Zebra { level: 0.9, band: None }, Zebra { level: 0.5, band: Some(0.025) }],
        peaking: Some(Peaking { threshold: 0.1, color: [1.0, 0.0, 0.0] }),
        ..Default::default()
    };
    let peaking = PictureToolsParams { peaking: all.peaking, ..Default::default() };
    let known = cases();
    let lut = known.iter().find(|k| k.name == "LUT").expect("a case with a LUT");
    let cases: Vec<serde_json::Value> = [("every tool", &all, None), ("peaking", &peaking, None), ("a LUT", &lut.params, lut.lut.as_ref())]
        .into_iter()
        .map(|(name, p, lut)| {
            let mut expected = image.clone();
            apply_cpu(p, lut, &mut expected, w, h, 0.0);
            // Of two million pixels, a few lie exactly on a level or a
            // band's edge, where the GPU's rounding may take the other side:
            // what the CPU makes of levels a millionth lower or higher.
            let also: Vec<String> = [-1e-6, 1e-6]
                .map(|by| {
                    let (mut p, mut other) = (p.clone(), image.clone());
                    p.zebras.iter_mut().for_each(|z| z.level += by);
                    p.peaking.iter_mut().for_each(|k| k.threshold += by);
                    for b in p.false_color.iter_mut().flat_map(|f| &mut f.bands) {
                        b.lo += by;
                        b.hi += by;
                    }
                    apply_cpu(&p, lut, &mut other, w, h, 0.0);
                    b64(&other)
                })
                .to_vec();
            let floats: Vec<f32> =
                uniforms_for(p, [w as f32, h as f32], lut.map_or(33, |l| l.size), 0.0).into_iter().flat_map(|u| u.value).collect();
            let lut = lut.map(|l| {
                let (w, h, px) = l.atlas_rgba8();
                serde_json::json!({ "w": w, "h": h, "px": b64(&px) })
            });
            serde_json::json!({ "name": name, "uniforms": floats, "lut": lut, "expected": b64(&expected), "also": also })
        })
        .collect();
    let want = cases.len() * 2 + 1;
    let data = serde_json::json!({
        "w": w, "h": h, "image": b64(&image),
        "webgl1": WEBGL1_FRAGMENT, "gles3": GLES3_FRAGMENT, "gles3_external": external_input(),
        "uniforms": uniforms, "cases": cases, "controller": [],
    });
    let results = run(&browser, "1080p", HARNESS, &data);
    let failed: Vec<&serde_json::Value> = results.iter().filter(|r| r.get("error").is_some() || r["over"] != 0).collect();
    assert!(failed.is_empty(), "{failed:#?}");
    assert_eq!(results.len(), want);
}

/// Runs `harness` with `data` in the browser: the results it leaves in the
/// page.
fn run(browser: &Path, name: &str, harness: &str, data: &serde_json::Value) -> Vec<serde_json::Value> {
    let dir = std::env::temp_dir().join(format!("picture-tools-browser-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let page = dir.join("harness.html");
    std::fs::write(&page, harness.replace("DATA", &data.to_string())).unwrap();
    let url = format!("file:///{}", page.to_string_lossy().replace('\\', "/").trim_start_matches('/'));
    let mut command = Command::new(browser);
    // Ubuntu 23.10 and later (GitHub's runners among them) block the
    // unprivileged user namespaces Chrome's sandbox needs; the page is our
    // own, so it runs without one there.
    if cfg!(target_os = "linux") {
        command.arg("--no-sandbox");
    }
    let out = command
        .args([
            "--headless=new",
            "--disable-gpu",
            "--use-angle=swiftshader",
            "--enable-unsafe-swiftshader",
            "--no-first-run",
            "--allow-file-access-from-files",
            "--virtual-time-budget=20000",
            &format!("--user-data-dir={}", dir.join("profile").to_string_lossy()),
            "--dump-dom",
            &url,
        ])
        .output()
        .expect("run the browser");
    let _ = std::fs::remove_dir_all(&dir);
    let dom = String::from_utf8_lossy(&out.stdout);
    let json = dom
        .split("MPT-RESULT-BEGIN")
        .nth(1)
        .and_then(|s| s.split("MPT-RESULT-END").next())
        .unwrap_or_else(|| panic!("no results from the browser: {dom} {}", String::from_utf8_lossy(&out.stderr)));
    serde_json::from_str(json).unwrap()
}

/// `render` and `compare` from [`HARNESS`], for the modules' page.
fn harness_helpers() -> String {
    let part = |from: &str, to: &str| &HARNESS[HARNESS.find(from).unwrap()..HARNESS.find(to).unwrap()];
    format!("{}{}", part("function bytes(", "function ours("), part("function compare(", "const results"))
}

/// The controller's own graticule as it was, verbatim: `drawGraticule` must
/// draw the same pixels.
const CONTROLLER_GRATICULE: &str = r#"
function cbcr(r, g, b) {
  const y = 0.2126 * r + 0.7152 * g + 0.0722 * b;
  return [128 + ((b - y) * 255) / 1.8556, 128 - ((r - y) * 255) / 1.5748];
}
const TARGETS = [['R', [0.75, 0, 0]], ['Mg', [0.75, 0, 0.75]], ['B', [0, 0, 0.75]], ['Cy', [0, 0.75, 0.75]], ['G', [0, 0.75, 0]], ['Yl', [0.75, 0.75, 0]]];
function controllerGraticule(ctx, kind, box) {
  ctx.strokeStyle = 'rgba(255,255,255,0.18)';
  ctx.fillStyle = 'rgba(255,255,255,0.55)';
  ctx.lineWidth = 1;
  ctx.font = '10px system-ui, sans-serif';
  if (kind === 'waveform' || kind === 'parade') {
    for (let level = 0; level <= 100; level += 10) {
      const y = Math.round(box.y + (1 - level / 100) * box.h) + 0.5;
      ctx.globalAlpha = level % 50 === 0 ? 1 : 0.5;
      ctx.beginPath(); ctx.moveTo(box.x, y); ctx.lineTo(box.x + box.w, y); ctx.stroke();
      if (level % 50 === 0) ctx.fillText(String(level), box.x + 3, Math.min(box.y + box.h - 2, Math.max(box.y + 10, y - 2)));
    }
    ctx.globalAlpha = 1;
    if (kind === 'parade') {
      for (const f of [1 / 3, 2 / 3]) {
        const x = Math.round(box.x + f * box.w) + 0.5;
        ctx.beginPath(); ctx.moveTo(x, box.y); ctx.lineTo(x, box.y + box.h); ctx.stroke();
      }
    }
  } else if (kind === 'vectorscope') {
    const cx = box.x + box.w / 2;
    const cy = box.y + box.h / 2;
    const scale = box.w / 256;
    ctx.beginPath();
    ctx.arc(cx, cy, 128 * scale * 0.95, 0, Math.PI * 2);
    ctx.moveTo(box.x, cy); ctx.lineTo(box.x + box.w, cy);
    ctx.moveTo(cx, box.y); ctx.lineTo(cx, box.y + box.h);
    ctx.stroke();
    ctx.strokeStyle = 'rgba(255,200,150,0.35)';
    ctx.beginPath();
    ctx.moveTo(cx, cy);
    const a = (123 * Math.PI) / 180;
    ctx.lineTo(cx + Math.cos(a) * 128 * scale, cy - Math.sin(a) * 128 * scale);
    ctx.stroke();
    ctx.strokeStyle = 'rgba(255,255,255,0.5)';
    for (const [label, [r, g, b]] of TARGETS) {
      const [x, y] = cbcr(r, g, b);
      const px = box.x + x * scale;
      const py = box.y + y * scale;
      ctx.strokeRect(px - 4, py - 4, 8, 8);
      ctx.fillText(label, px + 6, py + 3);
    }
  } else {
    for (const f of [0.25, 0.5, 0.75]) {
      const x = Math.round(box.x + f * box.w) + 0.5;
      ctx.beginPath(); ctx.moveTo(x, box.y); ctx.lineTo(x, box.y + box.h); ctx.stroke();
    }
  }
}
"#;

const MODULES_HARNESS: &str = r#"<!doctype html><meta charset="utf-8"><body><script>
const D = DATA;
HELPERS
GRATICULE
const load = (source) => import('data:text/javascript;charset=utf-8,' + encodeURIComponent(source));
const results = [];
const attempt = (name, f) => { try { results.push({ name, ...f() }); } catch (e) { results.push({ name, error: String(e) }); } };
const exact = (a, b) => { let over = 0; for (let i = 0; i < b.length; i++) if (a[i] !== b[i]) over++; return over; };
(async () => {
  const { createBinder, UNIFORMS } = await load(D.binder);
  const { drawGraticule, vectorscopeCell } = await load(D.graticule);
  // Any vertex shader that covers the viewport: this is the controller's.
  const vs = 'attribute vec2 corner; void main() { gl_Position = vec4(corner, 0.0, 1.0); }';
  for (const k of D.cases) attempt('binder: ' + k.name, () => {
    let wrong = 0;
    const out = render('webgl', vs, D.webgl1, (gl, p, tex) => {
      tex(0, D.w, D.h, bytes(D.image), false);
      if (k.lut) tex(1, k.lut.w, k.lut.h, bytes(k.lut.px), true);
      const binder = createBinder(gl, p, { lut: k.lut ? 1 : undefined });
      // As a page draws: the look's values, then what changes per frame.
      binder.set({ ...k.values, u_size: [0, 0], u_time: [0], u_zebra_level: [9, 9], not_a_uniform: [1] });
      binder.set({ u_size: k.values.u_size, u_time: k.values.u_time, u_zebra_level: k.values.u_zebra_level });
      for (const [name, want] of Object.entries(k.values)) {
        const type = UNIFORMS[name];
        const per = type === 'vec3' ? 3 : type === 'vec2' ? 2 : 1;
        const count = want.length / per;
        for (let i = 0; i < count; i++) {
          const have = gl.getUniform(p, gl.getUniformLocation(p, count > 1 ? name + '[' + i + ']' : name));
          const values = per === 1 ? [have] : [...have];
          values.forEach((v, c) => { if (v !== Math.fround(want[i * per + c])) wrong++; });
        }
      }
    });
    return { over: wrong + (k.expected ? compare(out, bytes(k.expected)).over : 0) };
  });
  for (const kind of ['waveform', 'parade', 'vectorscope', 'histogram'])
    for (const [dpr, w, h] of [[1, 320, 180], [2, 401.5, 233]]) attempt('graticule: ' + kind + ' at ' + dpr, () => {
      const side = Math.min(w, h);
      const box = kind === 'vectorscope' ? { x: (w - side) / 2, y: (h - side) / 2, w: side, h: side } : { x: 0, y: 0, w, h };
      const draw = (f) => {
        const c = document.createElement('canvas'); c.width = Math.round(w * dpr); c.height = Math.round(h * dpr);
        const ctx = c.getContext('2d'); ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
        f(ctx, kind, box);
        return ctx;
      };
      const ours = draw(drawGraticule), theirs = draw(controllerGraticule);
      const px = (ctx) => ctx.getImageData(0, 0, ctx.canvas.width, ctx.canvas.height).data;
      const drawn = px(theirs).some((v) => v > 0);
      return { over: exact(px(ours), px(theirs)) + (drawn && ours.globalAlpha === 1 && ours.lineWidth === 1 && ours.strokeStyle === '#000000' ? 0 : 1) };
    });
  for (const g of D.graticules) attempt('targets: ' + g.luma + ' ' + g.gain, () => {
    // The module marks 0.75, the crate the 8-bit 191: 0.13% apart.
    let over = 0;
    for (const t of g.targets) {
      const [x, y] = vectorscopeCell(t.rgb, g.luma, g.gain);
      if (Math.abs(x - (128 + t.cb * 256)) > 0.2 || Math.abs(y - (128 - t.cr * 256)) > 0.2) over++;
    }
    return { over };
  });
  document.body.textContent = 'MPT-RESULT-BEGIN' + JSON.stringify(results) + 'MPT-RESULT-END';
})().catch((e) => { document.body.textContent = 'MPT-RESULT-BEGIN' + JSON.stringify([{ name: 'page', error: String(e) }]) + 'MPT-RESULT-END'; });
</script>"#;

/// The binder sets exactly the floats `uniforms_for` packs, given by name
/// as a page gets them; the graticule draws the controller's pixels, and
/// each luma's targets are the crate's.
#[test]
fn the_web_modules_bind_and_draw_as_the_controller_does() {
    let browser = browser();
    let image = picture();
    let values = |p: &PictureToolsParams, lut_size, time_s| -> serde_json::Map<String, serde_json::Value> {
        uniforms_for(p, [W as f32, H as f32], lut_size, time_s).into_iter().map(|u| (u.name.to_string(), serde_json::json!(u.value))).collect()
    };
    let mut all: Vec<serde_json::Value> = cases()
        .iter()
        .map(|k| {
            let mut expected = image.clone();
            apply_cpu(&k.params, k.lut.as_ref(), &mut expected, W, H, k.time_s);
            let lut = k.lut.as_ref().map(|l| {
                let (w, h, px) = l.atlas_rgba8();
                serde_json::json!({ "w": w, "h": h, "px": b64(&px) })
            });
            let values = values(&k.params, k.lut.as_ref().map_or(33, |l| l.size), k.time_s);
            serde_json::json!({ "name": k.name, "values": values, "lut": lut, "expected": b64(&expected) })
        })
        .collect();
    all.extend(packing_edges().iter().map(|(name, p, lut_size, time_s)| serde_json::json!({ "name": name, "values": values(p, *lut_size, *time_s) })));
    let mut graticules = Vec::new();
    for (name, luma) in [("bt709", LumaWeights::Bt709), ("bt601", LumaWeights::Bt601), ("bt2020", LumaWeights::Bt2020)] {
        for gain in [1.0, 1.25] {
            let targets: Vec<serde_json::Value> = scopes::graticule(luma, gain)
                .targets
                .iter()
                .zip(scopes::BARS_75)
                .map(|(t, (_, rgb))| serde_json::json!({ "rgb": rgb.map(|v| if v > 0.0 { 0.75 } else { 0.0 }), "cb": t.cb, "cr": t.cr }))
                .collect();
            graticules.push(serde_json::json!({ "luma": name, "gain": gain, "targets": targets }));
        }
    }
    let want = all.len() + 8 + graticules.len();
    let data = serde_json::json!({
        "w": W,
        "h": H,
        "image": b64(&image),
        "webgl1": WEBGL1_FRAGMENT,
        "binder": WEBGL1_BINDER_JS,
        "graticule": GRATICULE_JS,
        "cases": all,
        "graticules": graticules,
    });
    let harness = MODULES_HARNESS.replace("HELPERS", &harness_helpers()).replace("GRATICULE", CONTROLLER_GRATICULE);
    let results = run(&browser, "modules", &harness, &data);
    let failed: Vec<&serde_json::Value> = results.iter().filter(|r| r.get("error").is_some() || r["over"] != 0).collect();
    assert!(failed.is_empty(), "{failed:#?}");
    assert_eq!(results.len(), want);
}
