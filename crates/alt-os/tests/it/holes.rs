use alt_os::{holes, holes::data_from, temp};
use std::fs::File;

/// A file without a name that may have holes.
fn tempfile() -> File {
    let file = temp::tempfile().unwrap();
    holes::allow(&file).unwrap();
    file
}

trait WriteAt {
    fn write_all_at(&self, bytes: &[u8], at: u64) -> std::io::Result<()>;
}

#[cfg(windows)]
impl WriteAt for File {
    fn write_all_at(&self, bytes: &[u8], at: u64) -> std::io::Result<()> {
        use std::os::windows::fs::FileExt;
        let written = self.seek_write(bytes, at)?;
        assert_eq!(written, bytes.len());
        Ok(())
    }
}

#[cfg(unix)]
impl WriteAt for File {
    fn write_all_at(&self, bytes: &[u8], at: u64) -> std::io::Result<()> {
        std::os::unix::fs::FileExt::write_all_at(self, bytes, at)
    }
}

const MIB: u64 = 1 << 20;

/// Whether the file system `file` is on is one that is believed about
/// where a file has holes: on Windows NTFS alone, and the directory for
/// temporary files may be on another, as it is on a Dev Drive.
#[cfg(windows)]
fn holes_are_told(file: &File) -> bool {
    use std::os::windows::io::AsRawHandle;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetVolumeInformationByHandleW(
            file: *mut std::ffi::c_void,
            volume_name: *mut u16,
            volume_name_size: u32,
            serial_number: *mut u32,
            longest_name: *mut u32,
            flags: *mut u32,
            file_system_name: *mut u16,
            file_system_name_size: u32,
        ) -> i32;
    }
    let mut name = [0u16; 32];
    // SAFETY: the handle is open, and the one thing asked for is written
    // to the room given
    let told = unsafe {
        GetVolumeInformationByHandleW(
            file.as_raw_handle(),
            std::ptr::null_mut(),
            0,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            name.as_mut_ptr(),
            name.len() as u32,
        )
    };
    assert_ne!(told, 0);
    let name = String::from_utf16_lossy(&name);
    let name = name.trim_end_matches('\0');
    println!("     on {name}");
    name == "NTFS"
}

#[cfg(unix)]
fn holes_are_told(_file: &File) -> bool {
    true
}

fn a_file_without_holes_is_data_to_its_end() {
    let file = tempfile();
    assert_eq!(data_from(&file, 0).unwrap(), None);
    file.write_all_at(&[7; 10_000], 0).unwrap();
    assert_eq!(data_from(&file, 0).unwrap(), Some((0, 10_000)));
    assert_eq!(data_from(&file, 9_999).unwrap(), Some((9_999, 10_000)));
    for past in [10_000, 10_001, u64::MAX] {
        assert_eq!(data_from(&file, past).unwrap(), None);
    }
}

fn a_hole_after_the_data_is_told_without_reading_it() {
    let file = tempfile();
    file.write_all_at(&[7; 10_000], 0).unwrap();
    let len = 10_000 + 1024 * MIB;
    file.set_len(len).unwrap();
    if !holes_are_told(&file) {
        assert_eq!(data_from(&file, 0).unwrap(), Some((0, len)));
        assert_eq!(data_from(&file, 512 * MIB).unwrap(), Some((512 * MIB, len)));
        return;
    }
    // the file system keeps whole blocks, of a size that is its own
    let (start, end) = data_from(&file, 0).unwrap().unwrap();
    assert!(start == 0 && (10_000..MIB).contains(&end), "{end}");
    assert_eq!(data_from(&file, end).unwrap(), None);
    assert_eq!(data_from(&file, 512 * MIB).unwrap(), None);
}

fn data_after_a_hole_is_found_from_within_the_hole() {
    let file = tempfile();
    file.write_all_at(&[7; 10_000], 0).unwrap();
    file.write_all_at(&[8; 10_000], 256 * MIB).unwrap();
    let len = 256 * MIB + 10_000;
    if !holes_are_told(&file) {
        for from in [0, 100 * MIB, 256 * MIB + 5] {
            assert_eq!(data_from(&file, from).unwrap(), Some((from, len)));
        }
        return;
    }
    let (_, first) = data_from(&file, 0).unwrap().unwrap();
    assert!(first < MIB, "{first}");
    for from in [first, 100 * MIB, 256 * MIB - 1] {
        let (start, end) = data_from(&file, from).unwrap().unwrap();
        assert!((255 * MIB..=256 * MIB).contains(&start), "{start}");
        assert_eq!(end, len);
    }
    assert_eq!(
        data_from(&file, 256 * MIB + 5).unwrap(),
        Some((256 * MIB + 5, len))
    );
}

tests![
    a_file_without_holes_is_data_to_its_end,
    a_hole_after_the_data_is_told_without_reading_it,
    data_after_a_hole_is_found_from_within_the_hole,
];
