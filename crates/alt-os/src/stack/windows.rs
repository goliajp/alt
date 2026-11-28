use crate::win;
use core::ffi::c_void;
use std::cell::Cell;
use std::sync::atomic::{AtomicBool, Ordering};

const EXCEPTION_STACK_OVERFLOW: u32 = 0xC000_00FD;
const EXCEPTION_CONTINUE_SEARCH: i32 = 0;
const STD_ERROR_HANDLE: u32 = -12i32 as u32;
/// What a thread sets aside of its stack for the handler of an overflow,
/// as the standard library does for the threads it covers.
const GUARANTEE: u32 = 0x5000;

/// `EXCEPTION_POINTERS`
#[repr(C)]
struct ExceptionPointers {
    /// `EXCEPTION_RECORD`, which begins with the code of the exception
    record: *const u32,
    context: *const c_void,
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn AddVectoredExceptionHandler(
        first: u32,
        handler: unsafe extern "system" fn(*const ExceptionPointers) -> i32,
    ) -> *mut c_void;
    fn SetThreadStackGuarantee(bytes: *mut u32) -> win::BOOL;
    fn GetStdHandle(which: u32) -> win::HANDLE;
    fn WriteFile(
        file: win::HANDLE,
        buffer: *const u8,
        length: u32,
        written: *mut u32,
        overlapped: *mut win::OVERLAPPED,
    ) -> win::BOOL;
}

static INSTALLED: AtomicBool = AtomicBool::new(false);

thread_local! {
    /// the name the handler reports this thread under
    static NAME: Cell<&'static [u8]> = const { Cell::new(b"<unnamed>") };
    static COVER: Cover = Cover::install();
}

/// The name a thread is reported under, for as long as the thread runs.
struct Cover(*mut [u8]);

impl Cover {
    fn install() -> Self {
        let thread = std::thread::current();
        let name = thread.name().unwrap_or("<unnamed>").as_bytes();
        let name = Box::into_raw(name.to_vec().into_boxed_slice());
        // SAFETY: the block stays allocated until `drop`, which takes it
        // out of use first
        NAME.set(unsafe { &*name });
        reserve();
        Self(name)
    }
}

impl Drop for Cover {
    fn drop(&mut self) {
        let _ = NAME.try_with(|name| name.set(b"<unnamed>"));
        // SAFETY: the thread stopped using the block the line before
        unsafe { drop(Box::from_raw(self.0)) };
    }
}

/// Sets room aside on the stack of the calling thread for the handler:
/// an overflow leaves a thread none otherwise.
fn reserve() {
    let mut bytes = GUARANTEE;
    // SAFETY: the call reads and writes the one number it is pointed to
    unsafe { SetThreadStackGuarantee(&mut bytes) };
}

unsafe extern "system" fn on_exception(exception: *const ExceptionPointers) -> i32 {
    // SAFETY: the system passes a valid record to a handler, and what is
    // called below needs no more stack than was set aside
    unsafe {
        if *(*exception).record == EXCEPTION_STACK_OVERFLOW {
            let name = NAME.get();
            let error = GetStdHandle(STD_ERROR_HANDLE);
            for part in [
                &b"\nthread '"[..],
                name,
                b"' has overflowed its stack\nfatal runtime error: stack overflow\n",
            ] {
                let mut written = 0;
                WriteFile(
                    error,
                    part.as_ptr(),
                    part.len() as u32,
                    &mut written,
                    core::ptr::null_mut(),
                );
            }
        }
    }
    // the overflow, and any other exception, ends the process as it would
    // have without this handler
    EXCEPTION_CONTINUE_SEARCH
}

/// Makes a stack overflow end the process with the standard library's
/// message instead of none. Called once at start-up on the main thread,
/// which it also covers.
pub fn report_overflow() {
    // SAFETY: the handler stays valid for the life of the process
    if unsafe { AddVectoredExceptionHandler(0, on_exception) }.is_null() {
        return;
    }
    NAME.set(b"main");
    reserve();
    INSTALLED.store(true, Ordering::Relaxed);
}

/// Gives the calling thread the room on its stack the report needs and
/// the name it is reported under, until the thread ends. Called first
/// thing by every thread a program that called [`report_overflow`]
/// starts; without that call it does nothing, as the standard library's
/// own handler then covers its threads.
pub fn cover_thread() {
    if INSTALLED.load(Ordering::Relaxed) {
        COVER.with(|_| ());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pointers_of_an_exception_are_two() {
        assert_eq!(size_of::<ExceptionPointers>(), 16);
        assert_eq!(std::mem::offset_of!(ExceptionPointers, context), 8);
    }
}
