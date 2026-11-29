//! Other processes of the machine, by their numbers.
//!
//! A number is the one `std::process::id` and `Child::id` give. It names
//! a process only for as long as that process is there; once it is gone
//! the system gives its number to another.

/// Whether the process `id` runs no more: none has the number, or the
/// one that has it has ended and is only still there for its parent to
/// ask what became of it. Such a one can be sent a signal like any
/// other, and nothing of it runs. A process that cannot be asked about
/// is taken to run.
pub fn ended(id: u32) -> bool {
    over::ended(id)
}

#[cfg(target_os = "linux")]
mod over {
    pub fn ended(id: u32) -> bool {
        let stat = match std::fs::read(format!("/proc/{id}/stat")) {
            Ok(stat) => stat,
            Err(error) => return error.kind() == std::io::ErrorKind::NotFound,
        };
        // the state is the first field behind the name, which is in
        // brackets and may hold any byte
        let behind = stat.iter().rposition(|byte| *byte == b')');
        let state = behind.and_then(|at| stat.get(at + 2));
        matches!(state, Some(b'Z' | b'X'))
    }
}

#[cfg(target_os = "macos")]
mod over {
    use crate::sys;

    /// the size of `struct proc_bsdinfo`, whose second field is the state
    const BSDINFO: usize = 136;
    const ESRCH: i32 = 3;

    pub fn ended(id: u32) -> bool {
        let Ok(id) = sys::c_int::try_from(id) else {
            return true;
        };
        let mut info = [0u32; BSDINFO / 4];
        // SAFETY: the buffer is as long as it is said to be
        let filled = unsafe {
            sys::proc_pidinfo(
                id,
                sys::PROC_PIDTBSDINFO,
                0,
                (&raw mut info).cast(),
                BSDINFO as sys::c_int,
            )
        };
        match filled {
            filled if filled > 0 => info[1] == sys::SZOMB,
            _ => std::io::Error::last_os_error().raw_os_error() == Some(ESRCH),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::ended;
    use std::time::{Duration, Instant};

    #[test]
    fn a_process_that_ended_and_was_not_asked_about_runs_no_more() {
        assert!(!ended(std::process::id()));
        let mut sleeps = std::process::Command::new("sleep")
            .arg("60")
            .spawn()
            .unwrap();
        assert!(!ended(sleeps.id()));
        sleeps.kill().unwrap();
        let until = Instant::now() + Duration::from_secs(30);
        while !ended(sleeps.id()) {
            assert!(Instant::now() < until, "it is taken to run");
            std::thread::sleep(Duration::from_millis(5));
        }
        // it is still there to be sent a signal
        assert!(crate::sys::kill(sleeps.id() as i32, 0).is_ok());
        let id = sleeps.id();
        sleeps.wait().unwrap();
        assert!(ended(id));
    }
}
