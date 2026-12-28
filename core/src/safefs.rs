//! File operations that never overwrite and never leave a half-written file behind.

use serde::{Deserialize, Serialize};
use std::ffi::OsStr;
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::SystemTime;

/// Renames within one drive. Fails with `AlreadyExists` instead of replacing anything.
#[cfg(windows)]
pub fn rename_new(from: &Path, to: &Path) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::{MoveFileExW, MOVEFILE_WRITE_THROUGH};
    let wide = |p: &Path| -> io::Result<Vec<u16>> {
        // The \\?\ form that `absolute` + verbatim gives lifts the 260 character limit.
        let p = std::path::absolute(p)?;
        let s = p.as_os_str();
        let text = s.to_string_lossy();
        let prefix = if text.starts_with(r"\\?\") {
            ""
        } else if text.starts_with(r"\\") {
            r"\\?\UNC\"
        } else {
            r"\\?\"
        };
        let skip = if prefix.ends_with(r"UNC\") { 2 } else { 0 };
        Ok(prefix.encode_utf16().chain(s.encode_wide().skip(skip)).chain([0]).collect())
    };
    let (from, to) = (wide(from)?, wide(to)?);
    // Without MOVEFILE_REPLACE_EXISTING, Windows itself refuses to overwrite.
    unsafe { MoveFileExW(PCWSTR(from.as_ptr()), PCWSTR(to.as_ptr()), MOVEFILE_WRITE_THROUGH) }
        .map_err(|_| io::Error::last_os_error())
}

#[cfg(unix)]
pub fn rename_new(from: &Path, to: &Path) -> io::Result<()> {
    use rustix::fs::{renameat_with, RenameFlags, CWD};
    use rustix::io::Errno;
    match renameat_with(CWD, from, CWD, to, RenameFlags::NOREPLACE) {
        // Some network file systems lack the flag. A hard link also refuses to overwrite.
        Err(Errno::INVAL | Errno::NOSYS | Errno::NOTSUP) => {
            fs::hard_link(from, to)?;
            fs::remove_file(from)
        }
        other => other.map_err(io::Error::from),
    }
}

/// Moves a file anywhere, including to another drive. Never overwrites.
///
/// Across drives the copy is finished and checked under a temporary name first, and the original
/// is only removed once the copy is in place.
pub fn move_new(from: &Path, to: &Path) -> io::Result<()> {
    match rename_new(from, to) {
        Err(e) if e.kind() == io::ErrorKind::CrossesDevices => {}
        done => return done,
    }
    let before = fs::metadata(from)?;
    let partial = temp_beside(to);
    let copied = (|| {
        let bytes = fs::copy(from, &partial)?;
        let file = File::options().write(true).open(&partial)?;
        if let Ok(modified) = before.modified() {
            file.set_modified(modified)?;
        }
        keep_created(&file, &before);
        file.sync_all()?;
        let after = fs::metadata(from)?;
        if bytes != after.len() || after.modified().ok() != before.modified().ok() {
            return Err(io::Error::other("the file changed while it was being copied"));
        }
        rename_new(&partial, to)
    })();
    if let Err(e) = copied {
        let _ = fs::remove_file(&partial);
        return Err(e);
    }
    fs::remove_file(from).inspect_err(|_| {
        // The original could not be removed, so it stays the only copy.
        let _ = fs::remove_file(to);
    })
}

/// Gives a copy the date its original was created on, where the system allows that. It is only good for sorting, so a
/// drive that refuses it does not keep the file from being moved.
#[cfg(any(windows, target_os = "macos"))]
fn keep_created(copy: &File, original: &fs::Metadata) {
    #[cfg(target_os = "macos")]
    use std::os::darwin::fs::FileTimesExt;
    #[cfg(windows)]
    use std::os::windows::fs::FileTimesExt;
    if let Some(created) = original.created().ok().filter(|time| crate::order::micros(*time).is_some()) {
        let _ = copy.set_times(fs::FileTimes::new().set_created(created));
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
fn keep_created(_: &File, _: &fs::Metadata) {}

/// Replaces a small file in one step: readers see the old content or the new, never a mix.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let partial = temp_beside(path);
    let written = fs::write(&partial, bytes).and_then(|()| fs::rename(&partial, path));
    if written.is_err() {
        let _ = fs::remove_file(&partial);
    }
    written
}

/// Creates a file with this content, failing if it already exists.
pub fn write_new(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let partial = temp_beside(path);
    let written = fs::write(&partial, bytes).and_then(|()| rename_new(&partial, path));
    if written.is_err() {
        let _ = fs::remove_file(&partial);
    }
    written
}

/// A new file that is still being written. Until it is finished, it has another name, and nothing of it stays when
/// something goes wrong.
pub struct Draft {
    path: PathBuf,
}

impl Draft {
    pub fn beside(target: &Path) -> io::Result<Self> {
        let path = temp_beside(target);
        File::create_new(&path)?;
        Ok(Draft { path })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Gives it its name, unless another file has that by now.
    pub fn finish(self, target: &Path) -> io::Result<()> {
        rename_new(&self.path, target)
    }
}

impl Drop for Draft {
    fn drop(&mut self) {
        // After it got its name, there is nothing left to remove.
        let _ = fs::remove_file(&self.path);
    }
}

/// Tells whether a file is still the one that was written.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Stamp {
    size: u64,
    modified: SystemTime,
}

impl Stamp {
    pub fn of(path: &Path) -> io::Result<Self> {
        let about = fs::metadata(path)?;
        Ok(Stamp { size: about.len(), modified: about.modified()? })
    }

    pub fn fits(&self, path: &Path) -> bool {
        // Some drives only keep the time to two seconds.
        let near = |a: SystemTime, b: SystemTime| a.duration_since(b).unwrap_or_else(|e| e.duration()).as_secs() <= 2;
        Stamp::of(path).is_ok_and(|now| now.size == self.size && near(now.modified, self.modified))
    }
}

/// Whether two paths lead to the same folder. The same one can be written in many ways, for example through a
/// link, a mapped drive, a short name such as `RUNNER~1`, or in other upper and lower case on Windows.
pub fn same_folder(a: &Path, b: &Path) -> bool {
    a == b || matches!((fs::canonicalize(a), fs::canonicalize(b)), (Ok(a), Ok(b)) if a == b)
}

/// Whether the file system takes two names for the same.
pub fn same_name(a: &OsStr, b: &OsStr) -> bool {
    a == b || cfg!(windows) && a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase()
}

fn temp_beside(path: &Path) -> PathBuf {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    path.with_file_name(format!("{}{n}{TEMP_END}", temp_start(std::process::id())))
}

const TEMP_END: &str = ".tmp";

fn temp_start(process: u32) -> String {
    format!(".tag-appender-{process}-")
}

/// Removes the unfinished files that a process left in a folder when it was cut short.
pub fn remove_unfinished(folder: &Path, process: u32) -> io::Result<()> {
    let start = temp_start(process);
    for entry in fs::read_dir(folder)?.flatten() {
        let name = entry.file_name();
        let number = name.to_str().and_then(|n| n.strip_prefix(&start)?.strip_suffix(TEMP_END));
        if number.is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())) {
            fs::remove_file(entry.path())?;
        }
    }
    Ok(())
}

#[cfg(windows)]
pub fn is_hidden(entry: &fs::DirEntry, name: &[u8]) -> bool {
    use std::os::windows::fs::MetadataExt;
    const HIDDEN_OR_SYSTEM: u32 = 0x2 | 0x4;
    // Free on Windows: the attributes arrive together with the name.
    name.starts_with(b".") || entry.metadata().is_ok_and(|m| m.file_attributes() & HIDDEN_OR_SYSTEM != 0)
}

#[cfg(unix)]
pub fn is_hidden(_: &fs::DirEntry, name: &[u8]) -> bool {
    name.starts_with(b".")
}
