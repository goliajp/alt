//! The variables of the process, read in one pass.
//!
//! The standard library answers for one name at a time, and each answer
//! walks the whole list; a program that wants twenty of them walks it
//! once here.

#[cfg(unix)]
use core::ffi::{CStr, c_char};

#[cfg(target_os = "linux")]
unsafe extern "C" {
    static environ: *const *const c_char;
}

#[cfg(target_os = "macos")]
unsafe extern "C" {
    fn _NSGetEnviron() -> *const *const *const c_char;
}

#[cfg(unix)]
fn list() -> *const *const c_char {
    // SAFETY: the C library sets the variable up before `main` and the
    // function answers with its address
    #[cfg(target_os = "linux")]
    return unsafe { environ };
    #[cfg(target_os = "macos")]
    return unsafe { *_NSGetEnviron() };
}

/// Calls `each` with the name and the value of every variable, in the
/// order the process holds them. An entry without `=` is passed over.
///
/// On Windows the names and values are given in UTF-8, and a variable
/// whose name or value has a surrogate without its partner is passed
/// over: it has no bytes. A name may begin with `=` there, as those the
/// command interpreter keeps the directory of each drive in do.
///
/// The list is read without the lock the standard library reads it
/// under. Changing a variable while another thread may read one is
/// already what `std::env::set_var` requires its callers to rule out.
#[cfg(unix)]
pub fn each(mut each: impl FnMut(&[u8], &[u8])) {
    let mut entry = list();
    if entry.is_null() {
        return;
    }
    // SAFETY: the list ends with a null pointer and every entry before it
    // is a NUL-terminated string that stays where it is while no variable
    // is changed
    unsafe {
        while !(*entry).is_null() {
            let bytes = CStr::from_ptr(*entry).to_bytes();
            if let Some(at) = bytes.iter().position(|byte| *byte == b'=') {
                each(&bytes[..at], &bytes[at + 1..]);
            }
            entry = entry.add(1);
        }
    }
}

/// As on the other systems; see there.
#[cfg(windows)]
pub fn each(mut each: impl FnMut(&[u8], &[u8])) {
    use crate::win;
    // SAFETY: the call takes nothing and answers with a block of its own
    let block = unsafe { win::GetEnvironmentStringsW() };
    if block.is_null() {
        return;
    }
    let mut entry = block.cast_const();
    loop {
        // SAFETY: the block is strings that each end in a NUL, and an
        // empty one ends it
        let units = unsafe {
            let length = (0..).take_while(|at| *entry.add(*at) != 0).count();
            std::slice::from_raw_parts(entry, length)
        };
        if units.is_empty() {
            break;
        }
        // SAFETY: past the string and its NUL the block goes on
        entry = unsafe { entry.add(units.len() + 1) };
        let equals = units
            .iter()
            .skip(1)
            .position(|unit| *unit == u16::from(b'='));
        let Some(at) = equals.map(|at| at + 1) else {
            continue;
        };
        let name = String::from_utf16(&units[..at]);
        let value = String::from_utf16(&units[at + 1..]);
        if let (Ok(name), Ok(value)) = (name, value) {
            each(name.as_bytes(), value.as_bytes());
        }
    }
    // SAFETY: the block the call above answered with, freed once
    unsafe { win::FreeEnvironmentStringsW(block) };
}

#[cfg(test)]
mod tests {
    /// The bytes of a name or a value; `None` for one that has none.
    fn bytes(text: &std::ffi::OsStr) -> Option<Vec<u8>> {
        crate::path::bytes(text.as_ref()).map(<[u8]>::to_vec)
    }

    #[test]
    fn every_variable_is_seen_once_with_the_value_the_standard_library_has() {
        let mut seen = Vec::new();
        super::each(|name, value| seen.push((name.to_vec(), value.to_vec())));
        let mut known: Vec<_> = std::env::vars_os()
            .filter_map(|(name, value)| Some((bytes(&name)?, bytes(&value)?)))
            .collect();
        assert!(!known.is_empty());
        seen.sort();
        known.sort();
        assert_eq!(seen, known);
    }
}
