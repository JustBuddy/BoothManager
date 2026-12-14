//! File moves that never replace an existing file (README: "existing files are never overwritten").

use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Moves `from` to `to` on the same volume. Fails with `AlreadyExists` instead of replacing a file at `to`
/// (`std::fs::rename` replaces on Windows).
pub fn rename_no_replace(from: &Path, to: &Path) -> io::Result<()> {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::Storage::FileSystem::MoveFileExW;
        let wide = |p: &Path| -> io::Result<Vec<u16>> {
            Ok(verbatim(p)?.as_os_str().encode_wide().chain(Some(0)).collect())
        };
        let (f, t) = (wide(from)?, wide(to)?);
        // No MOVEFILE_REPLACE_EXISTING: Windows refuses when `to` exists.
        if unsafe { MoveFileExW(f.as_ptr(), t.as_ptr(), 0) } == 0 {
            let e = io::Error::last_os_error();
            // ERROR_ALREADY_EXISTS (183) and ERROR_FILE_EXISTS (80).
            if matches!(e.raw_os_error(), Some(183 | 80)) {
                return Err(io::Error::new(io::ErrorKind::AlreadyExists, e));
            }
            return Err(e);
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        if to.symlink_metadata().is_ok() {
            return Err(io::ErrorKind::AlreadyExists.into());
        }
        fs::rename(from, to)
    }
}

/// `\\?\` form of an absolute path, so the raw Win32 call handles paths past MAX_PATH like `std::fs` does.
#[cfg(windows)]
fn verbatim(p: &Path) -> io::Result<PathBuf> {
    let s = p.as_os_str().to_string_lossy();
    if s.starts_with(r"\\?\") {
        return Ok(p.to_path_buf());
    }
    let abs = std::path::absolute(p)?;
    let s = abs.as_os_str().to_string_lossy();
    Ok(PathBuf::from(match s.strip_prefix(r"\\") {
        Some(unc) => format!(r"\\?\UNC\{unc}"),
        None => format!(r"\\?\{s}"),
    }))
}

/// True if both files have the same bytes.
pub fn same_content(a: &Path, b: &Path) -> io::Result<bool> {
    if fs::metadata(a)?.len() != fs::metadata(b)?.len() {
        return Ok(false);
    }
    let (mut fa, mut fb) = (io::BufReader::new(fs::File::open(a)?), io::BufReader::new(fs::File::open(b)?));
    let (mut ba, mut bb) = (vec![0u8; 256 * 1024], vec![0u8; 256 * 1024]);
    loop {
        let n = read_full(&mut fa, &mut ba)?;
        let m = read_full(&mut fb, &mut bb)?;
        if n != m || ba[..n] != bb[..m] {
            return Ok(false);
        }
        if n == 0 {
            return Ok(true);
        }
    }
}

fn read_full(r: &mut impl Read, buf: &mut [u8]) -> io::Result<usize> {
    let mut n = 0;
    while n < buf.len() {
        match r.read(&mut buf[n..]) {
            Ok(0) => break,
            Ok(k) => n += k,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(n)
}

/// `name (n).ext` next to `target`.
pub fn numbered(target: &Path, n: u32) -> PathBuf {
    let stem = target.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let ext = target.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    target.with_file_name(format!("{stem} ({n}){ext}"))
}

/// Moves the finished temporary file `tmp` to `target` without ever replacing a file:
/// - `target` free: `tmp` becomes `target`.
/// - `target` holds the same bytes: `tmp` is dropped (nothing to add).
/// - `target` holds something else: `tmp` is kept as `name (n).ext`.
///
/// Returns the path that now holds the data. Retries briefly on transient locks (antivirus, indexer).
pub fn place(tmp: &Path, target: &Path) -> io::Result<PathBuf> {
    let mut n = 0u32;
    let mut cand = target.to_path_buf();
    let mut locked = 0;
    loop {
        match rename_no_replace(tmp, &cand) {
            Ok(()) => return Ok(cand),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists || cand.exists() => {
                if same_content(tmp, &cand).unwrap_or(false) {
                    fs::remove_file(tmp)?;
                    return Ok(cand);
                }
                n += 1;
                if n > 10_000 {
                    return Err(e);
                }
                cand = numbered(target, n);
                // Also skip names an unfinished download is writing to.
                while cand.with_file_name(format!("{}.part", cand.file_name().unwrap_or_default().to_string_lossy())).exists() {
                    n += 1;
                    cand = numbered(target, n);
                }
            }
            Err(_) if locked < 5 => {
                locked += 1;
                std::thread::sleep(Duration::from_millis(200));
            }
            Err(e) => return Err(e),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn never_replaces() {
        let dir = std::env::temp_dir().join(format!("bm-fsx-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let (tmp, target) = (dir.join("x.tmp"), dir.join("a.zip"));

        fs::write(&tmp, b"one").unwrap();
        assert_eq!(place(&tmp, &target).unwrap(), target);

        // Different bytes: kept next to it, the original is untouched.
        fs::write(&tmp, b"two").unwrap();
        assert_eq!(place(&tmp, &target).unwrap(), dir.join("a (1).zip"));
        assert_eq!(fs::read(&target).unwrap(), b"one");
        assert_eq!(fs::read(dir.join("a (1).zip")).unwrap(), b"two");

        // Same bytes as the existing file: nothing new is written.
        fs::write(&tmp, b"one").unwrap();
        assert_eq!(place(&tmp, &target).unwrap(), target);
        assert!(!tmp.exists());

        // Same size, different bytes: not treated as identical.
        fs::write(&tmp, b"onf").unwrap();
        assert_eq!(place(&tmp, &target).unwrap(), dir.join("a (2).zip"));

        assert_eq!(rename_no_replace(&dir.join("a (2).zip"), &target).unwrap_err().kind(), io::ErrorKind::AlreadyExists);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    #[cfg(windows)]
    fn long_paths() {
        let dir = std::env::temp_dir().join(format!("bm-fsx-long-{}", std::process::id())).join("d".repeat(120)).join("e".repeat(120));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let tmp = dir.join("x.tmp");
        fs::write(&tmp, b"1").unwrap();
        let target = dir.join(format!("{}.zip", "f".repeat(60)));
        assert_eq!(place(&tmp, &target).unwrap(), target);
        assert!(target.exists());
        let _ = fs::remove_dir_all(dir.parent().unwrap().parent().unwrap());
    }
}
