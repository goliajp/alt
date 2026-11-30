//! Time as the operating system counts it for one thread.

use std::time::Duration;

/// The processor time the calling thread has used so far, in the kernel
/// and outside it. The time on the clock is also that of whatever else
/// the machine is doing; this is the thread's alone.
///
/// Linux and macOS count it to the nanosecond. Windows adds to it when
/// the scheduler's clock ticks, every 15.6 milliseconds or less.
pub fn thread_cpu() -> Duration {
    #[cfg(unix)]
    {
        // as the C library lays it out where a pointer has 64 bits
        #[repr(C)]
        struct Timespec {
            seconds: i64,
            nanoseconds: core::ffi::c_long,
        }
        unsafe extern "C" {
            fn clock_gettime(clock: i32, time: *mut Timespec) -> i32;
        }
        const THREAD_CPUTIME: i32 = if cfg!(target_os = "macos") { 16 } else { 3 };
        let mut time = Timespec {
            seconds: 0,
            nanoseconds: 0,
        };
        // SAFETY: the call writes one timespec, and `time` is one
        let failed = unsafe { clock_gettime(THREAD_CPUTIME, &mut time) };
        assert_eq!(failed, 0, "the clock of this thread cannot be read");
        Duration::new(time.seconds as u64, time.nanoseconds as u32)
    }
    #[cfg(windows)]
    {
        use crate::win;
        let mut times = [win::FILETIME::default(); 4];
        let [created, exited, kernel, user] = &mut times;
        // SAFETY: the call writes four FILETIME values, each to its own
        let read =
            unsafe { win::GetThreadTimes(win::GetCurrentThread(), created, exited, kernel, user) };
        assert_ne!(read, 0, "the clock of this thread cannot be read");
        let ticks = |time: win::FILETIME| {
            u64::from(time.dwHighDateTime) << 32 | u64::from(time.dwLowDateTime)
        };
        // a tick is a hundred nanoseconds
        Duration::from_nanos((ticks(times[2]) + ticks(times[3])) * 100)
    }
}
