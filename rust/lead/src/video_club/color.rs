//! Optional reproduction of the archived MOV/MP4 conversion. The legacy
//! decoder used libswscale 10.1.102 on the decoded YUV420 frames. A single
//! RGB rounding step upstream can change a stateful landmark track.
use super::*;
use crate::spin_evidence::dual::capture;
use std::{
    ffi::{c_char, c_void, CString},
    process::Command,
    ptr::{null, null_mut},
    sync::OnceLock,
};
type Handle = *mut c_void;
#[cfg_attr(target_os = "linux", link(name = "dl"))]
unsafe extern "C" {
    fn dlopen(name: *const c_char, flags: i32) -> Handle;
    fn dlsym(handle: Handle, name: *const c_char) -> Handle;
}
struct Api {
    get: unsafe extern "C" fn(
        i32,
        i32,
        i32,
        i32,
        i32,
        i32,
        i32,
        Handle,
        Handle,
        *const f64,
    ) -> Handle,
    free: unsafe extern "C" fn(Handle),
    coefficients: unsafe extern "C" fn(i32) -> *const i32,
    set: unsafe extern "C" fn(Handle, *const i32, i32, *const i32, i32, i32, i32, i32) -> i32,
    scale: unsafe extern "C" fn(
        Handle,
        *const *const u8,
        *const i32,
        i32,
        i32,
        *const *mut u8,
        *const i32,
    ) -> i32,
}
struct Context<'a>(&'a Api, Handle);
impl Drop for Context<'_> {
    fn drop(&mut self) {
        // SAFETY: exactly one context belongs to each decoder.
        unsafe { (self.0.free)(self.1) }
    }
}
impl Api {
    fn get() -> Result<Option<&'static Self>> {
        static API: OnceLock<Result<Option<Api>>> = OnceLock::new();
        API.get_or_init(Self::load)
            .as_ref()
            .map(Option::as_ref)
            .map_err(Clone::clone)
    }
    fn load() -> Result<Option<Self>> {
        let file = std::env::var_os("LEAD_SWSCALE_LIB");
        #[cfg(test)]
        let file = file.or_else(|| {
            let path = rig::pose::archive()
                .ok()?
                .1
                .join("env/lib/python3.12/site-packages/cv2/.dylibs/libswscale.10.1.102.dylib");
            path.is_file().then(|| path.into_os_string())
        });
        let Some(path) = file else { return Ok(None) };
        let path = Path::new(&path).canonicalize().map_err(error)?;
        let path = CString::new(path.as_os_str().as_encoded_bytes()).map_err(error)?;
        // SAFETY: user-selected native libswscale with the stable SwsContext
        // entry points. The shared library stays open for the process lifetime.
        unsafe {
            let lib = dlopen(path.as_ptr(), 2);
            if lib.is_null() {
                return Err("cannot open LEAD_SWSCALE_LIB".into());
            }
            macro_rules! load {
                ($symbol:literal,$sig:ty) => {{
                    let ptr = dlsym(lib, concat!($symbol, "\0").as_ptr().cast());
                    if ptr.is_null() {
                        return Err(format!("missing libswscale symbol {}", $symbol));
                    }
                    std::mem::transmute::<Handle, $sig>(ptr)
                }};
            }
            let version = load!("swscale_version", unsafe extern "C" fn() -> u32)();
            if version != 0x0a0166 {
                return Err("archived decoder needs libswscale 10.1.102".into());
            }
            Ok(Some(Self {
                get: load!(
                    "sws_getContext",
                    unsafe extern "C" fn(
                        i32,
                        i32,
                        i32,
                        i32,
                        i32,
                        i32,
                        i32,
                        Handle,
                        Handle,
                        *const f64,
                    ) -> Handle
                ),
                free: load!("sws_freeContext", unsafe extern "C" fn(Handle)),
                coefficients: load!(
                    "sws_getCoefficients",
                    unsafe extern "C" fn(i32) -> *const i32
                ),
                set: load!(
                    "sws_setColorspaceDetails",
                    unsafe extern "C" fn(
                        Handle,
                        *const i32,
                        i32,
                        *const i32,
                        i32,
                        i32,
                        i32,
                        i32,
                    ) -> i32
                ),
                scale: load!(
                    "sws_scale",
                    unsafe extern "C" fn(
                        Handle,
                        *const *const u8,
                        *const i32,
                        i32,
                        i32,
                        *const *mut u8,
                        *const i32,
                    ) -> i32
                ),
            }))
        }
    }
}
/// Stream sensor-order BGR24 through the selected native color converter.
pub fn frames(
    path: &Path,
    start: usize,
    count: usize,
    [width, height]: [usize; 2],
    mut visit: impl FnMut(&[u8]) -> Result<()>,
) -> Result<()> {
    if width == 0 || height == 0 || width > 8192 || height > 8192 {
        return Err("invalid frame size".into());
    }
    let n = width * height;
    let Some(api) = Api::get()? else {
        return capture::frames(path, start, count, 3 * n, visit);
    };
    let out = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-select_streams",
            "v:0",
            "-show_entries",
            "stream=width,height,pix_fmt,color_space,color_range",
            "-of",
            "json",
        ])
        .arg(path)
        .output()
        .map_err(error)?;
    let meta: Value = serde_json::from_slice(&out.stdout).map_err(error)?;
    let s = &meta["streams"][0];
    if !out.status.success()
        || s["width"] != width
        || s["height"] != height
        || s["pix_fmt"] != "yuv420p"
        || !width.is_multiple_of(2)
        || !height.is_multiple_of(2)
    {
        return Err("archived color conversion expects native even YUV420 dimensions".into());
    }
    let w = width as i32;
    let h = height as i32;
    // SAFETY: AV_PIX_FMT_YUV420P (0) to BGR24 (3), SWS_BICUBIC (4).
    // All strides are bounded, and the native scaler owns its context only.
    let ctx = unsafe {
        let ptr = (api.get)(w, h, 0, w, h, 3, 4, null_mut(), null_mut(), null());
        if ptr.is_null() {
            return Err("cannot create color scaler".into());
        }
        let ctx = Context(api, ptr);
        let matrix = (api.coefficients)(if s["color_space"] == "bt709" { 1 } else { 5 });
        if matrix.is_null()
            || (api.set)(
                ptr,
                matrix,
                (s["color_range"] == "pc") as i32,
                matrix,
                1,
                0,
                65536,
                65536,
            ) < 0
        {
            return Err("invalid source color matrix".into());
        }
        ctx
    };
    let mut rgb = vec![0u8; 3 * n + 64];
    let mut yuv = vec![0u8; n * 3 / 2 + 64];
    capture::formatted_frames(path, start, count, 3 * n / 2, "yuv420p", |input| {
        yuv[..input.len()].copy_from_slice(input);
        let src = [
            yuv.as_ptr(),
            yuv[n..].as_ptr(),
            yuv[n + n / 4..].as_ptr(),
            null(),
        ];
        let dst = [rgb.as_mut_ptr(), null_mut(), null_mut(), null_mut()];
        // SAFETY: contiguous planes of sizes n, n/4, n/4 and a 3n-byte
        // destination, with padding for the scaler's final SIMD reads.
        let lines = unsafe {
            (api.scale)(
                ctx.1,
                src.as_ptr(),
                [w, w / 2, w / 2, 0].as_ptr(),
                0,
                h,
                dst.as_ptr(),
                [w * 3, 0, 0, 0].as_ptr(),
            )
        };
        if lines != h {
            return Err("incomplete converted image".into());
        }
        visit(&rgb[..3 * n])
    })
}
