//! The original rear frames used libjpeg-turbo's integer DCT and 4:2:0
//! subsampling. At the 10 cm camera, changing the DCT can turn a no-read
//! into a false launch. Other camera families keep their usual Rust codec.
use super::{pixels, Result};
use std::{
    ffi::{c_char, c_int, c_ulong, c_void, CString},
    path::Path,
    ptr,
};
type Handle = *mut c_void;

#[cfg_attr(target_os = "linux", link(name = "dl"))]
unsafe extern "C" {
    fn dlopen(name: *const c_char, flags: c_int) -> Handle;
    fn dlsym(lib: Handle, name: *const c_char) -> Handle;
    fn dlclose(lib: Handle) -> c_int;
}
struct Library(Handle);
impl Drop for Library {
    fn drop(&mut self) {
        // SAFETY: this is the sole owner of a successful dlopen.
        unsafe { dlclose(self.0) };
    }
}
type Compress = unsafe extern "C" fn(
    Handle,
    *const u8,
    c_int,
    c_int,
    c_int,
    c_int,
    *mut *mut u8,
    *mut c_ulong,
    c_int,
    c_int,
    c_int,
) -> c_int;
pub(super) struct Encoder {
    _library: Library,
    context: Handle,
    compress: Compress,
    release: unsafe extern "C" fn(*mut u8),
    destroy: unsafe extern "C" fn(Handle) -> c_int,
}
impl Drop for Encoder {
    fn drop(&mut self) {
        // SAFETY: destroy this compressor before the library is closed.
        unsafe { (self.destroy)(self.context) };
    }
}
const HELP:&str = "install libjpeg-turbo and set LEAD_TURBOJPEG_LIB to its shared library for archived rear-camera replay, or set it to portable for non-comparable renders";
impl Encoder {
    pub(super) fn open() -> Result<Option<Self>> {
        let file = std::env::var_os("LEAD_TURBOJPEG_LIB");
        let path = if let Some(file) = file {
            if file == "portable" {
                return Ok(None);
            }
            Path::new(&file)
                .canonicalize()
                .map_err(|e| format!("{e}, {HELP}"))?
        } else {
            [
                "/opt/homebrew/opt/jpeg-turbo/lib/libturbojpeg.dylib",
                "/usr/local/opt/jpeg-turbo/lib/libturbojpeg.dylib",
                "/usr/lib/x86_64-linux-gnu/libturbojpeg.so.0",
                "/usr/lib/aarch64-linux-gnu/libturbojpeg.so.0",
            ]
            .iter()
            .map(Path::new)
            .find(|p| p.is_file())
            .ok_or(HELP)?
            .to_owned()
        };
        let name = CString::new(path.as_os_str().as_encoded_bytes()).map_err(|e| e.to_string())?;
        // SAFETY: load the stable libturbojpeg API. The owned library
        // outlives every function pointer and the per-clip compressor.
        unsafe {
            let ptr = dlopen(name.as_ptr(), 2);
            if ptr.is_null() {
                return Err(format!("cannot open {}, {HELP}", path.display()));
            }
            let lib = Library(ptr);
            macro_rules! symbol {
                ($name:literal,$sig:ty) => {{
                    let address = dlsym(lib.0, concat!($name, "\0").as_ptr().cast());
                    if address.is_null() {
                        return Err(format!("missing libturbojpeg symbol {}", $name));
                    }
                    std::mem::transmute::<Handle, $sig>(address)
                }};
            }
            let init = symbol!("tjInitCompress", unsafe extern "C" fn() -> Handle);
            let compress = symbol!("tjCompress2", Compress);
            let release = symbol!("tjFree", unsafe extern "C" fn(*mut u8));
            let destroy = symbol!("tjDestroy", unsafe extern "C" fn(Handle) -> c_int);
            let context = init();
            if context.is_null() {
                return Err("cannot initialize JPEG compressor".into());
            }
            Ok(Some(Self {
                _library: lib,
                context,
                compress,
                release,
                destroy,
            }))
        }
    }
}

pub(super) fn encode(codec: Option<&mut Encoder>, rgb: &[u8], quality: u8) -> Result<Vec<u8>> {
    if rgb.len() != 960 * 540 * 3 || !(1..=100).contains(&quality) {
        return Err("invalid rear RGB frame or quality".into());
    }
    let Some(codec) = codec else {
        return pixels::encode(rgb, 960, 540, quality);
    };
    const RGB: c_int = 0;
    const YUV420: c_int = 2;
    const ACCURATE_DCT: c_int = 4096;
    let mut bytes = ptr::null_mut();
    let mut len = 0;
    // SAFETY: packed 960 x 540 RGB validated above. TurboJPEG owns the
    // allocated output. Copy it before releasing via the same library.
    unsafe {
        let result = (codec.compress)(
            codec.context,
            rgb.as_ptr(),
            960,
            0,
            540,
            RGB,
            &mut bytes,
            &mut len,
            YUV420,
            quality.into(),
            ACCURATE_DCT,
        );
        let output = if result == 0 && !bytes.is_null() && len > 0 && len <= isize::MAX as c_ulong {
            Ok(std::slice::from_raw_parts(bytes, len as usize).to_vec())
        } else {
            Err("cannot compress rear-camera frame".into())
        };
        if !bytes.is_null() {
            (codec.release)(bytes);
        }
        output
    }
}
#[test]
fn reject_incomplete_frames() {
    assert!(encode(None, &[255; 3], 85).is_err());
}
