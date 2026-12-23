//! The C ABI from C: a small program built against
//! `include/meros_picture_tools.h` and linked to the crate's shared
//! library. Needs a C compiler that takes gcc's arguments (`CC`, or cc,
//! gcc or clang on the path); skipped without one.
#![cfg(not(target_os = "android"))]

use std::path::{Path, PathBuf};
use std::process::Command;

const PROGRAM: &str = r#"
#include "meros_picture_tools.h"
#include <math.h>
#include <stdio.h>
#include <string.h>

#define CHECK(x) do { if (!(x)) { printf("line %d: %s\n", __LINE__, #x); return 1; } } while (0)

int main(void) {
  const char *cube = "LUT_3D_SIZE 2\n0 0 0\n0 0 1\n0 1 0\n0 1 1\n1 0 0\n1 0 1\n1 1 0\n1 1 1\n";
  char *err = NULL;
  struct MptLut *lut = mpt_lut_parse("look.cube", cube, strlen(cube), &err);
  CHECK(lut && !err);
  CHECK(mpt_lut_size(lut) == 2);

  float rgb[6] = {1.0f, 0.5f, 0.0f, 0.0f, 0.0f, 1.0f};
  mpt_lut_apply_rgb(lut, rgb, rgb, 2);
  CHECK(fabsf(rgb[0]) < 1e-6f && fabsf(rgb[1] - 0.5f) < 1e-6f && fabsf(rgb[2] - 1.0f) < 1e-6f);
  CHECK(fabsf(rgb[3] - 1.0f) < 1e-6f && fabsf(rgb[5]) < 1e-6f);

  uint32_t w = 0, h = 0;
  uint16_t half[4 * 2 * 4];
  mpt_lut_atlas_rgba16f(lut, &w, &h, NULL);
  CHECK(w == 4 && h == 2);
  mpt_lut_atlas_rgba16f(lut, &w, &h, half);
  /* Red 1 comes out as blue 1; alpha is 1 (0x3C00). */
  CHECK(half[4] == 0 && half[6] == 0x3C00 && half[7] == 0x3C00);
  uint8_t atlas[4 * 2 * 4];
  mpt_lut_atlas_rgba8(lut, &w, &h, atlas);
  CHECK(atlas[6] == 255);
  mpt_lut_free(lut);

  const char *table = mpt_uniform_table();
  CHECK(strncmp(table, "u_size:2:1;", 11) == 0 && strstr(table, ";u_fc_rgb:3:8;"));
  CHECK(mpt_uniforms("{\"peaking\":{\"threshold\":0.1}}", 0.0f, NULL, 0) == 64);
  CHECK(mpt_shader_source(MPT_SHADER_GLES3) != NULL);

  uint8_t px[8 * 8 * 4];
  memset(px, 128, sizeof px);
  uint8_t scope[4 * 256];
  CHECK(mpt_scope(3, MPT_PIXEL_BGRA, px, 8, 8, 32, NULL, &w, &h, NULL) == 0 && w == 256 && h == 4);
  CHECK(mpt_scope(3, MPT_PIXEL_BGRA, px, 8, 8, 32, NULL, &w, &h, scope) == 0 && scope[128] == 255);

  CHECK(!mpt_lut_parse("look.cube", "nope", 4, &err) && err);
  mpt_string_free(err);
  printf("C ABI OK\n");
  return 0;
}
"#;

fn compiler() -> Option<String> {
    let given = std::env::var("CC").ok();
    given.into_iter().chain(["cc", "gcc", "clang"].map(String::from)).find(|cc| Command::new(cc).arg("--version").output().is_ok_and(|o| o.status.success()))
}

/// The crate's shared library, where cargo says it is.
fn shared_library() -> PathBuf {
    let built = Command::new(env!("CARGO"))
        .args(["build", "--locked", "--offline", "--quiet", "--lib", "--features", "capi", "--message-format", "json", "--manifest-path"])
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml"))
        .arg("--target-dir")
        .arg(Path::new(env!("CARGO_TARGET_TMPDIR")).join("c-link"))
        .output()
        .unwrap();
    assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));
    String::from_utf8_lossy(&built.stdout)
        .lines()
        .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
        .filter(|m| m["target"]["name"] == "meros_picture_tools")
        .filter_map(|m| m["filenames"].as_array().cloned())
        .flatten()
        .filter_map(|f| f.as_str().map(PathBuf::from))
        .find(|f| f.extension().is_some_and(|e| e == std::env::consts::DLL_EXTENSION))
        .expect("cargo builds the shared library")
}

#[test]
fn a_c_program_links_and_runs() {
    let Some(cc) = compiler() else {
        eprintln!("no C compiler; skipped (set CC)");
        return;
    };
    let library = shared_library();
    let name = library.file_name().unwrap();
    let dir = std::env::temp_dir().join(format!("picture-tools-c-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("main.c"), PROGRAM).unwrap();
    // Beside the program, where Windows looks for it.
    std::fs::copy(&library, dir.join(name)).unwrap();
    let program = dir.join(format!("c_link{}", std::env::consts::EXE_SUFFIX));
    let mut build = Command::new(cc);
    build
        .args(["-std=c99", "-Wall", "-Werror", "-I"])
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../include"))
        .arg("-o")
        .arg(&program)
        .arg(dir.join("main.c"))
        .arg(dir.join(name));
    if !cfg!(windows) {
        build.arg("-lm");
    }
    let built = build.output().unwrap();
    assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));
    let mut run = Command::new(&program);
    if !cfg!(windows) {
        run.env("LD_LIBRARY_PATH", &dir).env("DYLD_LIBRARY_PATH", &dir);
    }
    let ran = run.output().unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    assert!(ran.status.success(), "{}", String::from_utf8_lossy(&ran.stdout));
}
