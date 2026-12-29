//! What the app asks the Mac itself: memory, room on the disk, the Trash and which files are open.

use std::{
    ffi::{CStr, CString},
    os::unix::ffi::OsStrExt,
    path::Path,
};

use anyhow::{Result, anyhow};
use objc2_foundation::{NSFileManager, NSString, NSURL};

/// In bytes. Nothing if the Mac doesn't say.
pub fn get_memory() -> Option<u64> {
    // SAFETY: plain calls that return a number.
    let (pages, size) = unsafe { (libc::sysconf(libc::_SC_PHYS_PAGES), libc::sysconf(libc::_SC_PAGESIZE)) };
    (pages > 0 && size > 0).then(|| pages as u64 * size as u64)
}

/// How many bytes still fit on the disk that this folder is on.
pub fn get_free_space(folder: &Path) -> Option<u64> {
    let name = CString::new(folder.as_os_str().as_bytes()).ok()?;
    // SAFETY: made of plain numbers, and the name ends with a zero.
    let mut disk: libc::statvfs = unsafe { std::mem::zeroed() };
    let result = unsafe { libc::statvfs(name.as_ptr(), &mut disk) };
    (result == 0).then(|| u64::from(disk.f_bavail) * disk.f_frsize as u64)
}

/// Moves a file to the Trash.
pub fn recycle(path: &Path) -> Result<()> {
    let path = std::path::absolute(path)?;
    let url = NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()));
    NSFileManager::defaultManager()
        .trashItemAtURL_resultingItemURL_error(&url, None)
        .map_err(|e| anyhow!("The file can't be deleted: {}", e.localizedDescription()))
}

/// Whether this app itself still has the file open, such as mpv while it finishes a recording.
pub fn is_open(file: &Path) -> bool {
    let Ok(file) = file.canonicalize() else {
        return false;
    };
    // The Mac's own list of what this program has open.
    let Ok(open) = std::fs::read_dir("/dev/fd") else {
        return false;
    };
    open.flatten().filter_map(|x| x.file_name().to_str()?.parse::<i32>().ok()).any(|number| {
        let mut name = [0; libc::PATH_MAX as usize];
        // SAFETY: the Mac writes at most this many letters, and a zero at the end. A closed file only gives an error.
        let found = unsafe { libc::fcntl(number, libc::F_GETPATH, name.as_mut_ptr()) } != -1;
        found && unsafe { CStr::from_ptr(name.as_ptr()) }.to_bytes() == file.as_os_str().as_bytes()
    })
}

#[cfg(test)]
mod test_system {
    use super::*;

    #[test]
    fn knows_the_memory_and_the_disk() {
        assert!(get_memory().unwrap() >= 4 << 30);
        assert!(get_free_space(Path::new("/")).unwrap() > 1 << 20);
        assert_eq!(get_free_space(Path::new("/not/there")), None);
    }

    #[test]
    fn knows_which_files_are_open() {
        let path = std::env::temp_dir().join(format!("mangoiptv-open-{}", std::process::id()));
        let file = std::fs::File::create(&path).unwrap();
        assert!(is_open(&path));
        drop(file);
        assert!(!is_open(&path));
        std::fs::remove_file(&path).unwrap();
        assert!(!is_open(&path));
    }
}
