use std::fs;
use std::io::{self, Write};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

static TMP_SEQ: AtomicU64 = AtomicU64::new(0);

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
        // SYN-12: `create_new` nunca reaproveita um arquivo que já exista com
        // esse nome (ataque de pré-criação/link no diretório).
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

/// SEC-22: temporários que o `write_atomic` deixa ao lado de `path` quando o
/// processo cai entre o `create` e o `rename` (`<nome>.<pid>.<nanos>.<seq>.tmp`).
/// Guardam uma cópia completa do arquivo (cofre, segurança, estado).
///
/// Erro ao listar a pasta ou uma entrada volta como `Err` (review #30): quem
/// limpa credenciais não pode declarar sucesso sem ter visto tudo. Pasta
/// inexistente é lista vazia.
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

/// Boot: apaga `*.tmp` de `write_atomic` com mais de `max_age` na pasta de
/// dados (sobras de crash). Devolve quantos saíram.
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

/// DAT-25-07: `rename` que já está no disco quando retorna. No Windows usa
/// `MoveFileExW` com `MOVEFILE_WRITE_THROUGH` (`File::open` em pasta falha sem
/// `FILE_FLAG_BACKUP_SEMANTICS`, então não há fsync de diretório no estilo
/// POSIX); nos outros sistemas, `rename` + fsync da pasta de destino.
pub fn rename_durable(from: &Path, to: &Path) -> io::Result<()> {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::Storage::FileSystem::{
            MoveFileExW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH,
        };
        let wide = |p: &Path| -> Vec<u16> { p.as_os_str().encode_wide().chain(Some(0)).collect() };
        let (src, dst) = (wide(from), wide(to));
        // SAFETY: UTF-16 terminado em zero, vivo durante toda a chamada.
        let ok = unsafe {
            MoveFileExW(
                src.as_ptr(),
                dst.as_ptr(),
                MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
            )
        };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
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
        // Só arquivos velhos saem na varredura do boot.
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
