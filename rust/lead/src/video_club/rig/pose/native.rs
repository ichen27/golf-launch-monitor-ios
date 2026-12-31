//! MediaPipe Tasks 1.4.0 C interface. The CPU library is optional and
//! loaded only when a new observation is requested. No interpreter is used.
use super::*;
use std::{
    ffi::{c_char, c_void, CStr, CString},
    ptr::{null, null_mut},
    sync::OnceLock,
};
type Handle = *mut c_void;
type Str = *const c_char;
type ErrMsg = *mut *mut c_char;
#[repr(C)]
struct Base {
    buffer: Str,
    len: u32,
    path: Str,
    descriptor: i32,
    delegate: i32,
    host: i32,
    system: i32,
    version: Str,
    ca: Str,
    id: Str,
    app_version: Str,
    npu_dir: Str,
    threads: i32,
    use_xnnpack: bool,
    kernel: Str,
    serialized: Str,
    token: Str,
    backend: i32,
    runtime: usize,
    gpu: usize,
    context: Handle,
}
#[repr(C)]
struct Options {
    base: Base,
    mode: i32,
    poses: i32,
    detection: f32,
    presence: f32,
    tracking: f32,
    segment: bool,
    callback: Handle,
    context: Handle,
}
#[repr(C)]
struct Point {
    x: f32,
    y: f32,
    z: f32,
    has_visibility: bool,
    visibility: f32,
    has_presence: bool,
    presence: f32,
    name: Str,
}
#[repr(C)]
struct List {
    data: *const Point,
    count: u32,
}
#[repr(C)]
struct Output {
    masks: *mut Handle,
    count: u32,
    image: *const List,
    n_image: u32,
    world: *const List,
    n_world: u32,
}
struct Api {
    create: unsafe extern "C" fn(*const Options, *mut Handle, ErrMsg) -> i32,
    image: unsafe extern "C" fn(i32, i32, i32, *const u8, i32, *mut Handle, ErrMsg) -> i32,
    single: unsafe extern "C" fn(Handle, Handle, Handle, *mut Output, ErrMsg) -> i32,
    video: unsafe extern "C" fn(Handle, Handle, Handle, i64, *mut Output, ErrMsg) -> i32,
    close: unsafe extern "C" fn(Handle, ErrMsg) -> i32,
    free_output: unsafe extern "C" fn(*mut Output),
    free_image: unsafe extern "C" fn(Handle),
    free_error: unsafe extern "C" fn(*mut c_char),
}

#[cfg_attr(target_os = "linux", link(name = "dl"))]
unsafe extern "C" {
    fn dlopen(name: Str, flags: i32) -> Handle;
    fn dlsym(handle: Handle, symbol: Str) -> Handle;
    fn dlerror() -> Str;
}
impl Api {
    fn get() -> Result<&'static Self> {
        static API: OnceLock<Result<Api>> = OnceLock::new();
        API.get_or_init(Self::open).as_ref().map_err(Clone::clone)
    }
    fn open() -> Result<Self> {
        let file = std::env::var_os("LEAD_MEDIAPIPE_LIB");
        #[cfg(test)]
        let file = file.or_else(|| {
            Some(
                archive()
                    .ok()?
                    .1
                    .join("env/lib/python3.12/site-packages/mediapipe/tasks/c/libmediapipe.dylib")
                    .into_os_string(),
            )
        });
        let file =
            file.ok_or("set LEAD_MEDIAPIPE_LIB to the MediaPipe Tasks 1.4.0 native library")?;
        let file = Path::new(&file).canonicalize().map_err(error)?;
        let path = CString::new(file.as_os_str().as_encoded_bytes()).map_err(error)?;
        // SAFETY: the explicitly selected user library implements the pinned C ABI.
        // The process holds a single handle for the lifetime of the function pointers.
        unsafe {
            let handle = dlopen(path.as_ptr(), 2);
            if handle.is_null() {
                let reason = dlerror();
                return Err(if reason.is_null() {
                    "cannot load MediaPipe Tasks".into()
                } else {
                    CStr::from_ptr(reason).to_string_lossy().into_owned()
                });
            }
            macro_rules! load {
                ($symbol:literal,$sig:ty) => {{
                    let ptr = dlsym(handle, concat!($symbol, "\0").as_ptr().cast());
                    if ptr.is_null() {
                        return Err(format!("missing MediaPipe symbol {}", $symbol));
                    }
                    std::mem::transmute::<Handle, $sig>(ptr)
                }};
            }
            Ok(Self {
                create: load!(
                    "MpPoseLandmarkerCreate",
                    unsafe extern "C" fn(*const Options, *mut Handle, ErrMsg) -> i32
                ),
                image: load!(
                    "MpImageCreateFromUint8Data",
                    unsafe extern "C" fn(i32, i32, i32, *const u8, i32, *mut Handle, ErrMsg) -> i32
                ),
                single: load!(
                    "MpPoseLandmarkerDetectImage",
                    unsafe extern "C" fn(Handle, Handle, Handle, *mut Output, ErrMsg) -> i32
                ),
                video: load!(
                    "MpPoseLandmarkerDetectForVideo",
                    unsafe extern "C" fn(Handle, Handle, Handle, i64, *mut Output, ErrMsg) -> i32
                ),
                close: load!(
                    "MpPoseLandmarkerClose",
                    unsafe extern "C" fn(Handle, ErrMsg) -> i32
                ),
                free_output: load!(
                    "MpPoseLandmarkerCloseResult",
                    unsafe extern "C" fn(*mut Output)
                ),
                free_image: load!("MpImageFree", unsafe extern "C" fn(Handle)),
                free_error: load!("MpErrorFree", unsafe extern "C" fn(*mut c_char)),
            })
        }
    }
    fn check(&self, code: i32, message: *mut c_char) -> Result<()> {
        if !message.is_null() {
            // SAFETY: the C task passes an owned nul-terminated error on failure.
            let reason = unsafe {
                let msg = CStr::from_ptr(message).to_string_lossy().into_owned();
                (self.free_error)(message);
                msg
            };
            return Err(reason);
        }
        if code == 0 {
            Ok(())
        } else {
            Err(format!("MediaPipe failure {code}"))
        }
    }
}
pub(super) struct Detector {
    api: &'static Api,
    handle: Handle,
    track: bool,
    _path: CString,
}
impl Detector {
    pub(super) fn open(model: &Path, track: bool) -> Result<Self> {
        let api = Api::get()?;
        let path = CString::new(model.as_os_str().as_encoded_bytes()).map_err(error)?;
        let opts = Options {
            base: Base {
                buffer: null(),
                len: 0,
                path: path.as_ptr(),
                descriptor: -1,
                delegate: 1,
                host: 0,
                system: if cfg!(target_os = "macos") { 2 } else { 1 },
                version: null(),
                ca: null(),
                id: null(),
                app_version: null(),
                npu_dir: null(),
                threads: 1,
                use_xnnpack: false,
                kernel: null(),
                serialized: null(),
                token: null(),
                backend: 0,
                runtime: 0,
                gpu: 0,
                context: null_mut(),
            },
            mode: if track { 2 } else { 1 },
            poses: 1,
            detection: 0.30,
            presence: 0.30,
            tracking: 0.40,
            segment: false,
            callback: null_mut(),
            context: null_mut(),
        };
        let mut handle = null_mut();
        let mut msg = null_mut();
        // SAFETY: the options, path, output handle and status are valid for creation.
        let code = unsafe { (api.create)(&opts, &mut handle, &mut msg) };
        api.check(code, msg)?;
        if handle.is_null() {
            return Err("MediaPipe returned a null task".into());
        }
        Ok(Self {
            api,
            handle,
            track,
            _path: path,
        })
    }
    pub(super) fn detect(
        &mut self,
        pixels: &[u8],
        width: usize,
        height: usize,
        time: i64,
        crop: [usize; 4],
    ) -> Result<Observation> {
        if width == 0
            || height == 0
            || width.checked_mul(height).and_then(|s| s.checked_mul(3)) != Some(pixels.len())
            || pixels.len() > i32::MAX as usize
        {
            return Err("expected RGB frame".into());
        }
        let mut msg = null_mut();
        let mut image = null_mut();
        let api = self.api;
        // SAFETY: a contiguous RGB byte slice with exactly the advertised dimensions
        // remains alive throughout detection. Each successfully created object is
        // released by the same library. Only copied coordinates outlive the result.
        unsafe {
            let code = (api.image)(
                1,
                width as i32,
                height as i32,
                pixels.as_ptr(),
                pixels.len() as i32,
                &mut image,
                &mut msg,
            );
            api.check(code, msg)?;
            if image.is_null() {
                return Err("empty MediaPipe image".into());
            }
            let mut out: Output = std::mem::zeroed();
            let code = if self.track {
                (api.video)(self.handle, image, null_mut(), time, &mut out, &mut msg)
            } else {
                (api.single)(self.handle, image, null_mut(), &mut out, &mut msg)
            };
            (api.free_image)(image);
            api.check(code, msg)?;
            let result = out.copy(crop);
            (api.free_output)(&mut out);
            result
        }
    }
}
impl Drop for Detector {
    fn drop(&mut self) {
        let mut msg = null_mut();
        // SAFETY: each detector owns one handle returned by MpPoseLandmarkerCreate.
        let code = unsafe { (self.api.close)(self.handle, &mut msg) };
        let _ = self.api.check(code, msg);
    }
}
impl Output {
    // SAFETY: only called before closing a successful task result.
    unsafe fn copy(&self, [x, y, right, bottom]: [usize; 4]) -> Result<Observation> {
        if self.n_world == 0 {
            return Ok([[f64::NAN; 7]; 33]);
        }
        if self.n_world != 1 || self.n_image != 1 || self.image.is_null() || self.world.is_null() {
            return Err("expected one pose".into());
        }
        let (a, b) = unsafe { (&*self.image, &*self.world) };
        if a.count != 33 || b.count != 33 || a.data.is_null() || b.data.is_null() {
            return Err("incomplete landmarks".into());
        }
        Ok(from_fn(|i| {
            let (p, w) = unsafe { (&*a.data.add(i), &*b.data.add(i)) };
            [
                w.x as f64,
                -w.y as f64,
                -w.z as f64,
                x as f64 + f64::from(p.x) * (right - x) as f64,
                y as f64 + f64::from(p.y) * (bottom - y) as f64,
                p.visibility as f64,
                p.presence as f64,
            ]
        }))
    }
}
