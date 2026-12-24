use std::fs;
use std::io::{self, Write};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

static TMP_SEQ: AtomicU64 = AtomicU64::new(0);

#[cfg(windows)]
const RENAME_RETRIES: u32 = 15;
#[cfg(windows)]
const RENAME_PAUSE: std::time::Duration = std::time::Duration::from_millis(20);

pub fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let dir = path
        .parent()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "caminho sem pasta"))?;
    fs::create_dir_all(dir)?;
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or_default();
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("file");
    let tmp = dir.join(format!(
        "{name}.{}.{nanos:x}.{}.tmp",
        std::process::id(),
        TMP_SEQ.fetch_add(1, Ordering::Relaxed)
    ));
    let result = (|| {
        let mut f = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        drop(f);
        rename_durable(&tmp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

pub fn temp_siblings(path: &Path) -> io::Result<Vec<std::path::PathBuf>> {
    let (Some(dir), Some(name)) = (path.parent(), path.file_name().and_then(|n| n.to_str())) else {
        return Ok(Vec::new());
    };
    let prefix = format!("{name}.");
    let rd = match fs::read_dir(dir) {
        Ok(rd) => rd,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e),
    };
    let mut out = Vec::new();
    for entry in rd {
        let p = entry?.path();
        if p.file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.starts_with(&prefix) && n.ends_with(".tmp"))
        {
            out.push(p);
        }
    }
    Ok(out)
}

pub fn sweep_stale_temps(dir: &Path, max_age: std::time::Duration) -> usize {
    let Ok(rd) = fs::read_dir(dir) else {
        return 0;
    };
    let mut removed = 0;
    for entry in rd.filter_map(Result::ok) {
        let path = entry.path();
        let is_tmp = path
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.ends_with(".tmp"));
        let old = entry
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.elapsed().ok())
            .is_some_and(|age| age >= max_age);
        if is_tmp && old && crate::vault::shred_file(&path).is_ok() {
            removed += 1;
        }
    }
    removed
}

pub fn rename_durable(from: &Path, to: &Path) -> io::Result<()> {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::Foundation::{ERROR_ACCESS_DENIED, ERROR_SHARING_VIOLATION};
        use windows_sys::Win32::Storage::FileSystem::{
            MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH,
        };
        let wide = |p: &Path| -> Vec<u16> { p.as_os_str().encode_wide().chain(Some(0)).collect() };
        let (src, dst) = (wide(from), wide(to));
        let mut retries = RENAME_RETRIES;
        loop {
            // SAFETY: UTF-16 terminado em zero, vivo durante toda a chamada.
            let ok = unsafe {
                MoveFileExW(
                    src.as_ptr(),
                    dst.as_ptr(),
                    MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
                )
            };
            if ok != 0 {
                return Ok(());
            }
            let error = io::Error::last_os_error();
            let busy = error.raw_os_error().is_some_and(|c| {
                c as u32 == ERROR_ACCESS_DENIED || c as u32 == ERROR_SHARING_VIOLATION
            });
            if !busy || retries == 0 {
                return Err(error);
            }
            retries -= 1;
            std::thread::sleep(RENAME_PAUSE);
        }
    }
    #[cfg(not(windows))]
    {
        fs::rename(from, to)?;
        if let Some(dir) = to.parent() {
            let dir = if dir.as_os_str().is_empty() {
                Path::new(".")
            } else {
                dir
            };
            fs::File::open(dir)?.sync_all()?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn temp_siblings_finds_only_write_atomic_leftovers() {
        let dir = tempfile::tempdir().unwrap();
        let vault = dir.path().join("vault.rs.enc");
        fs::write(&vault, b"v").unwrap();
        fs::write(dir.path().join("vault.rs.enc.123.abc.0.tmp"), b"copia").unwrap();
        fs::write(dir.path().join("state.json.1.2.3.tmp"), b"outro").unwrap();
        fs::write(dir.path().join("vault.rs.enc.bak"), b"nao").unwrap();
        let found = temp_siblings(&vault).unwrap();
        assert_eq!(found.len(), 1);
        assert!(found[0].ends_with("vault.rs.enc.123.abc.0.tmp"));
        assert_eq!(
            sweep_stale_temps(dir.path(), std::time::Duration::from_secs(3600)),
            0
        );
        assert_eq!(sweep_stale_temps(dir.path(), std::time::Duration::ZERO), 2);
        assert!(vault.exists());
    }

    #[test]
    fn rename_durable_replaces_existing() {
        let dir = tempfile::tempdir().unwrap();
        let (a, b) = (dir.path().join("a.part"), dir.path().join("b.webm"));
        fs::write(&a, b"novo").unwrap();
        fs::write(&b, b"velho").unwrap();
        rename_durable(&a, &b).unwrap();
        assert!(!a.exists());
        assert_eq!(fs::read(&b).unwrap(), b"novo");
        assert!(rename_durable(&a, &b).is_err());
    }

    #[cfg(windows)]
    #[test]
    fn rename_durable_waits_for_a_busy_destination() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = tempfile::tempdir().unwrap();
        let (a, b) = (dir.path().join("a.tmp"), dir.path().join("b.enc"));
        fs::write(&a, b"novo").unwrap();
        fs::write(&b, b"velho").unwrap();
        let held = fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&b)
            .unwrap();
        let release = std::thread::spawn(move || {
            std::thread::sleep(RENAME_PAUSE * 2);
            drop(held);
        });
        rename_durable(&a, &b).unwrap();
        release.join().unwrap();
        assert_eq!(fs::read(&b).unwrap(), b"novo");
    }

    #[test]
    fn writes_and_replaces_without_leftovers() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("sub").join("state.json");
        write_atomic(&file, b"one").unwrap();
        write_atomic(&file, b"two").unwrap();
        assert_eq!(fs::read(&file).unwrap(), b"two");
        let leftovers: Vec<_> = fs::read_dir(file.parent().unwrap())
            .unwrap()
            .filter_map(Result::ok)
            .filter(|e| e.file_name().to_string_lossy().ends_with(".tmp"))
            .collect();
        assert!(leftovers.is_empty());
    }
}
