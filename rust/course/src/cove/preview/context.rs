//! One unshared, thread-local context per preview. All GL resources die with
//! the context, even if the shader, texture or frame export fails midway.
//! Two previews on the same thread could be dropped in either order, leaving
//! the second one holding a destroyed context to restore. Reserve the thread
//! before any platform call and release it after platform cleanup.
use crate::Result;
use std::{cell::Cell, ffi::c_void, marker::PhantomData, ptr};
type Handle = *mut c_void;

thread_local! {
    static ACTIVE: Cell<bool> = const { Cell::new(false) };
}
struct Reservation(PhantomData<*mut ()>);
impl Reservation {
    fn acquire() -> Result<Self> {
        if ACTIVE.replace(true) {
            return Err("A Cove preview is already active on this thread".into());
        }
        Ok(Self(PhantomData))
    }
}
impl Drop for Reservation {
    fn drop(&mut self) {
        ACTIVE.set(false);
    }
}
pub(super) struct Surface {
    native: platform::Surface,
    _reservation: Reservation,
}
impl Surface {
    pub fn open() -> Result<(Self, glow::Context)> {
        let reservation = Reservation::acquire()?;
        let (native, gl) = platform::Surface::open()?;
        Ok((
            Self {
                native,
                _reservation: reservation,
            },
            gl,
        ))
    }
    pub fn current(&self) -> bool {
        self.native.current()
    }
}

#[test]
fn preview_reservation_is_thread_local_and_reusable() -> Result<()> {
    let first = Reservation::acquire()?;
    assert!(Reservation::acquire().is_err());
    std::thread::spawn(|| assert!(Reservation::acquire().is_ok()))
        .join()
        .unwrap();
    assert!(Reservation::acquire().is_err());
    drop(first);
    drop(Reservation::acquire()?);
    Ok(())
}

#[cfg(target_os = "macos")]
mod platform {
    use super::{c_void, ptr, Handle, Result};
    #[link(name = "OpenGL", kind = "framework")]
    unsafe extern "C" {
        fn CGLChoosePixelFormat(attributes: *const i32, fmt: *mut Handle, n: *mut i32) -> i32;
        fn CGLDestroyPixelFormat(fmt: Handle) -> i32;
        fn CGLCreateContext(fmt: Handle, share: Handle, ctx: *mut Handle) -> i32;
        fn CGLDestroyContext(ctx: Handle) -> i32;
        fn CGLGetCurrentContext() -> Handle;
        fn CGLSetCurrentContext(ctx: Handle) -> i32;
    }
    pub struct Surface {
        ctx: Handle,
        previous: Handle,
    }
    impl Surface {
        pub fn open() -> Result<(Self, glow::Context)> {
            // SAFETY: choose the accelerated 4.1 core profile, free the pixel
            // format after creating the context, and retain thread ownership.
            unsafe {
                let (mut fmt, mut n, mut ctx) = (ptr::null_mut(), 0, ptr::null_mut());
                if CGLChoosePixelFormat([99, 0x4100, 73, 96, 0].as_ptr(), &mut fmt, &mut n) != 0
                    || fmt.is_null()
                {
                    return Err("CGL 4.1 unavailable".into());
                }
                let status = CGLCreateContext(fmt, ptr::null_mut(), &mut ctx);
                CGLDestroyPixelFormat(fmt);
                if status != 0 || ctx.is_null() {
                    return Err("Cannot create Cove offscreen context".into());
                }
                let surface = Self {
                    ctx,
                    previous: CGLGetCurrentContext(),
                };
                if CGLSetCurrentContext(ctx) != 0 {
                    return Err("Cannot activate Cove offscreen context".into());
                }
                let lib = libloading::os::unix::Library::this();
                let gl = glow::Context::from_loader_function_cstr(|s| {
                    lib.get::<*const c_void>(s.to_bytes_with_nul())
                        .map(|v| *v)
                        .unwrap_or(ptr::null())
                });
                Ok((surface, gl))
            }
        }
        pub fn current(&self) -> bool {
            // SAFETY: CGL reports only the caller's current context.
            unsafe { CGLGetCurrentContext() == self.ctx }
        }
    }
    impl Drop for Surface {
        fn drop(&mut self) {
            // SAFETY: this instance owns its unshared context.
            unsafe {
                if self.current() {
                    CGLSetCurrentContext(self.previous);
                }
                CGLDestroyContext(self.ctx);
            }
        }
    }
    #[test]
    #[ignore = "requires a CGL 4.1 device"]
    fn cgl_preserves_current_and_rejects_nested_previews() -> Result<()> {
        // Stand in for a separate renderer which owns the original context.
        let (original, _gl) = Surface::open()?;
        {
            let (preview, _gl) = super::Surface::open()?;
            assert!(super::Surface::open().is_err());
            assert!(preview.current());
        }
        assert!(original.current());
        let (preview, _gl) = super::Surface::open()?;
        // SAFETY: detach only the test thread's current context. Restore
        // the original before dropping its owner.
        unsafe {
            assert_eq!(CGLSetCurrentContext(ptr::null_mut()), 0);
            drop(preview);
            assert!(CGLGetCurrentContext().is_null());
            assert_eq!(CGLSetCurrentContext(original.ctx), 0);
        }
        Ok(())
    }
}
#[cfg(not(target_os = "macos"))]
mod platform {
    use super::{c_void, ptr, Handle, Result};
    use libloading::Library;
    use std::ffi::c_char;
    type Set = unsafe extern "C" fn(Handle);
    type Current = unsafe extern "C" fn() -> Handle;
    pub struct Surface {
        ctx: Handle,
        previous: Handle,
        activate: Set,
        destroy: Set,
        get: Current,
        _lib: Library,
    }
    impl Surface {
        pub fn open() -> Result<(Self, glow::Context)> {
            // SAFETY: GLFW 3.3 ABI, hidden 3.3 core-profile window. The loaded
            // module outlives all calls and no other caller's window is closed.
            unsafe {
                let name = if cfg!(windows) {
                    "glfw3.dll"
                } else {
                    "libglfw.so.3"
                };
                let lib = Library::new(name)?;
                let init = *lib.get::<unsafe extern "C" fn() -> i32>(b"glfwInit")?;
                let hint = *lib.get::<unsafe extern "C" fn(i32, i32)>(b"glfwWindowHint")?;
                let create = *lib.get::<unsafe extern "C" fn(
                    i32,
                    i32,
                    *const c_char,
                    Handle,
                    Handle,
                ) -> Handle>(b"glfwCreateWindow")?;
                let activate = *lib.get::<Set>(b"glfwMakeContextCurrent")?;
                let destroy = *lib.get::<Set>(b"glfwDestroyWindow")?;
                let get = *lib.get::<Current>(b"glfwGetCurrentContext")?;
                let lookup = *lib.get::<unsafe extern "C" fn(*const c_char) -> *const c_void>(
                    b"glfwGetProcAddress",
                )?;
                if init() == 0 {
                    return Err("GLFW requires an OpenGL display".into());
                }
                for (k, v) in [(0x20004, 0), (0x22002, 3), (0x22003, 3), (0x22008, 0x32001)] {
                    hint(k, v);
                }
                let ctx = create(1, 1, c"Cove".as_ptr(), ptr::null_mut(), ptr::null_mut());
                if ctx.is_null() {
                    return Err("Cannot create GLFW context".into());
                }
                let s = Self {
                    ctx,
                    previous: get(),
                    activate,
                    destroy,
                    get,
                    _lib: lib,
                };
                activate(ctx);
                if !s.current() {
                    return Err("Cannot activate GLFW context".into());
                }
                let gl = glow::Context::from_loader_function_cstr(|s| lookup(s.as_ptr()));
                Ok((s, gl))
            }
        }
        pub fn current(&self) -> bool {
            // SAFETY: our GLFW module is retained for the context's lifetime.
            unsafe { (self.get)() == self.ctx }
        }
    }
    impl Drop for Surface {
        fn drop(&mut self) {
            // SAFETY: restore the previous window and free only our own.
            unsafe {
                if self.current() {
                    (self.activate)(self.previous);
                }
                (self.destroy)(self.ctx);
            }
        }
    }
}
