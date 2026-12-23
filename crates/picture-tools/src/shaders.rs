//! The generated shaders (shaders/gen/) and their uniform table, as text.
//! Every dialect binds the same uniforms (shaders/uniforms.json): plain
//! floats and vectors and two samplers, with no uniform blocks, so WebGL 1
//! works.

/// Flutter runtime effect (an `ImageFilter.shader` or `FragmentProgram`).
pub const FLUTTER_FRAGMENT: &str = include_str!("../../../shaders/gen/flutter/picture_tools.frag");
/// OpenGL ES 3.0 fragment shader.
pub const GLES3_FRAGMENT: &str = include_str!("../../../shaders/gen/gles3/picture_tools.frag");
/// Metal: [`METAL_VERTEX`] and [`METAL_FRAGMENT`].
pub const METAL_SOURCE: &str = include_str!("../../../shaders/gen/metal/picture_tools.metal");
/// The Metal functions: a full-screen triangle, and the tools with the
/// floats of `uniforms_for` packed at buffer 0, the picture at texture 0
/// and the LUT atlas (any texture without a LUT) at texture 1.
pub const METAL_VERTEX: &str = "picture_tools_vertex";
pub const METAL_FRAGMENT: &str = "picture_tools_fragment";
/// WebGL 1 fragment shader.
pub const WEBGL1_FRAGMENT: &str = include_str!("../../../shaders/gen/webgl1/picture_tools.frag");
/// The WebGL 1 shader's uniform binder: an ES module (its types beside it).
pub const WEBGL1_BINDER_JS: &str = include_str!("../../../shaders/gen/webgl1/picture_tools.js");
/// The scopes' graticule on a 2D canvas: an ES module (its types beside it).
pub const GRATICULE_JS: &str = include_str!("../../../web/graticule.js");
/// The uniforms' names, types, units and order.
pub const UNIFORMS_JSON: &str = include_str!("../../../shaders/uniforms.json");

/// The plain uniforms as an app without a JSON parser binds them, in order:
/// `name:floats per element:array length`, separated by `;`, with samplers
/// at 0 floats.
pub fn uniform_table() -> String {
    let entry = |u: &crate::tools::UniformDef| format!("{}:{}:{}", u.name, u.kind.floats(), u.count);
    crate::tools::UNIFORMS.iter().map(entry).collect::<Vec<_>>().join(";")
}

#[cfg(test)]
mod tests {
    use crate::codegen::files;

    #[test]
    fn the_metal_functions_are_in_the_source() {
        assert!(super::METAL_SOURCE.contains(&format!("vertex MptVertexOut {}(", super::METAL_VERTEX)));
        assert!(super::METAL_SOURCE.contains(&format!("fragment float4 {}(", super::METAL_FRAGMENT)));
    }

    #[test]
    fn the_uniform_table_counts_every_float() {
        let table = super::uniform_table();
        assert!(table.starts_with("u_size:2:1;u_time:1:1;") && table.ends_with(";u_input:0:1;u_lut_tex:0:1"), "{table}");
        let floats: usize = table.split(';').map(|e| e.split(':').skip(1).map(|n| n.parse::<usize>().unwrap()).product::<usize>()).sum();
        assert_eq!(floats, crate::tools::uniform_float_count());
    }

    /// The committed generated files are what the generator makes now:
    /// run `cargo run -p picture-tools-gen` after changing the template or
    /// the uniform table.
    #[test]
    fn generated_files_are_up_to_date() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        for (path, want) in files() {
            let have = std::fs::read_to_string(root.join(path)).unwrap_or_default().replace("\r\n", "\n");
            assert!(have == want, "{path} is stale: run `cargo run -p picture-tools-gen`");
        }
    }

    #[test]
    fn every_dialect_declares_every_uniform() {
        for src in [super::FLUTTER_FRAGMENT, super::GLES3_FRAGMENT, super::METAL_SOURCE, super::WEBGL1_FRAGMENT] {
            for u in crate::tools::UNIFORMS {
                assert!(src.contains(u.name), "{} missing", u.name);
            }
            assert!(!src.contains("MPT_ARGS") && !src.contains("MPT_PASS") && !src.contains("SAMPLE_"));
        }
        assert!(!super::WEBGL1_FRAGMENT.contains("texture("));
        assert!(!super::METAL_SOURCE.contains("vec3") && !super::METAL_SOURCE.contains("U."));
    }
}
