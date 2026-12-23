//! The GLES 3 shader on an Android device or emulator, with the driver's
//! own compiler: as it is, and with `MPT_EXTERNAL_INPUT` for a camera's
//! external texture, which no browser has. Run with
//! `cargo ndk-test -t x86_64 -p meros-picture-tools --test gles3_android`.
#![cfg(target_os = "android")]

use std::ffi::{CString, c_char, c_int, c_uint, c_void};

use meros_picture_tools::shaders::GLES3_FRAGMENT;
use meros_picture_tools::tools::UNIFORMS;

#[link(name = "EGL")]
unsafe extern "C" {
    fn eglGetDisplay(native: *mut c_void) -> *mut c_void;
    fn eglInitialize(d: *mut c_void, major: *mut c_int, minor: *mut c_int) -> c_uint;
    fn eglChooseConfig(d: *mut c_void, attribs: *const c_int, out: *mut *mut c_void, size: c_int, count: *mut c_int) -> c_uint;
    fn eglCreateContext(d: *mut c_void, config: *mut c_void, share: *mut c_void, attribs: *const c_int) -> *mut c_void;
    fn eglCreatePbufferSurface(d: *mut c_void, config: *mut c_void, attribs: *const c_int) -> *mut c_void;
    fn eglMakeCurrent(d: *mut c_void, draw: *mut c_void, read: *mut c_void, context: *mut c_void) -> c_uint;
}

#[link(name = "GLESv3")]
unsafe extern "C" {
    fn glCreateShader(kind: c_uint) -> c_uint;
    fn glShaderSource(shader: c_uint, count: c_int, text: *const *const c_char, len: *const c_int);
    fn glCompileShader(shader: c_uint);
    fn glGetShaderiv(shader: c_uint, what: c_uint, out: *mut c_int);
    fn glGetShaderInfoLog(shader: c_uint, cap: c_int, len: *mut c_int, out: *mut c_char);
    fn glCreateProgram() -> c_uint;
    fn glAttachShader(program: c_uint, shader: c_uint);
    fn glLinkProgram(program: c_uint);
    fn glGetProgramiv(program: c_uint, what: c_uint, out: *mut c_int);
    fn glGetUniformLocation(program: c_uint, name: *const c_char) -> c_int;
}

const EGL_NONE: c_int = 0x3038;
const GL_FRAGMENT_SHADER: c_uint = 0x8B30;
const GL_VERTEX_SHADER: c_uint = 0x8B31;
const GL_COMPILE_STATUS: c_uint = 0x8B81;
const GL_LINK_STATUS: c_uint = 0x8B82;

const VERTEX: &str = "#version 300 es\nin vec2 corner;\nout vec2 v_uv;\nvoid main() {\n  v_uv = (corner + 1.0) / 2.0;\n  gl_Position = vec4(corner, 0.0, 1.0);\n}\n";

/// A GLES 3 context on a 1×1 surface, current on this thread.
fn context() {
    unsafe {
        let display = eglGetDisplay(std::ptr::null_mut());
        assert_ne!(eglInitialize(display, std::ptr::null_mut(), std::ptr::null_mut()), 0, "eglInitialize");
        // Pbuffer surfaces, ES 3.
        let want = [0x3033, 0x0001, 0x3040, 0x0040, EGL_NONE];
        let (mut config, mut count) = (std::ptr::null_mut(), 0);
        assert_ne!(eglChooseConfig(display, want.as_ptr(), &mut config, 1, &mut count), 0, "eglChooseConfig");
        assert_eq!(count, 1, "a GLES 3 config");
        let context = eglCreateContext(display, config, std::ptr::null_mut(), [0x3098, 3, EGL_NONE].as_ptr());
        let surface = eglCreatePbufferSurface(display, config, [0x3057, 1, 0x3056, 1, EGL_NONE].as_ptr());
        assert_ne!(eglMakeCurrent(display, surface, surface, context), 0, "eglMakeCurrent");
    }
}

fn compile(kind: c_uint, source: &str) -> c_uint {
    unsafe {
        let shader = glCreateShader(kind);
        let text = CString::new(source).unwrap();
        glShaderSource(shader, 1, &text.as_ptr(), std::ptr::null());
        glCompileShader(shader);
        let mut ok = 0;
        glGetShaderiv(shader, GL_COMPILE_STATUS, &mut ok);
        if ok == 0 {
            let (mut log, mut len) = (vec![0u8; 4096], 0);
            glGetShaderInfoLog(shader, 4096, &mut len, log.as_mut_ptr() as *mut c_char);
            panic!("{}", String::from_utf8_lossy(&log[..len.max(0) as usize]));
        }
        shader
    }
}

#[test]
fn both_inputs_compile_and_link_with_every_uniform() {
    context();
    let (version, rest) = GLES3_FRAGMENT.split_once('\n').unwrap();
    let external = format!("{version}\n#define MPT_EXTERNAL_INPUT\n{rest}");
    for source in [GLES3_FRAGMENT, &external] {
        unsafe {
            let program = glCreateProgram();
            glAttachShader(program, compile(GL_VERTEX_SHADER, VERTEX));
            glAttachShader(program, compile(GL_FRAGMENT_SHADER, source));
            glLinkProgram(program);
            let mut ok = 0;
            glGetProgramiv(program, GL_LINK_STATUS, &mut ok);
            assert_ne!(ok, 0, "links");
            for u in UNIFORMS {
                let name = CString::new(u.name).unwrap();
                assert!(glGetUniformLocation(program, name.as_ptr()) >= 0, "{} is active", u.name);
            }
        }
    }
}
