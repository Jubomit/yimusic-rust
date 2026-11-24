use std::path::{Path, PathBuf};

pub const RELEASE_DIR_NAME: &str = "YiMusic";
pub const DEV_DIR_NAME: &str = "YiMusic-rust-dev";
pub const DATA_DIR_ENV: &str = "YIMUSIC_DATA_DIR";

pub fn resolve_dir(base: &Path, override_dir: Option<PathBuf>, debug: bool) -> PathBuf {
    if debug {
        if let Some(dir) = override_dir.filter(|d| !d.as_os_str().is_empty()) {
            return dir;
        }
        return base.join(DEV_DIR_NAME);
    }
    base.join(RELEASE_DIR_NAME)
}

/// Escolhe uma base absoluta. `None` significa que a variável não serve
/// (vazia ou relativa); nesse caso usa a pasta conhecida do Windows e, por
/// último, o temporário — nunca o diretório de trabalho atual.
fn choose_base(env: Option<PathBuf>, known: Option<PathBuf>, temp: PathBuf) -> PathBuf {
    let absolute = |p: PathBuf| (!p.as_os_str().is_empty() && p.is_absolute()).then_some(p);
    env.and_then(absolute)
        .or_else(|| known.and_then(absolute))
        .or_else(|| absolute(temp))
        .expect("diretório base do YiMusic não pôde ser resolvido")
}

#[cfg(windows)]
fn known_dir(csidl: u32) -> Option<PathBuf> {
    use windows_sys::Win32::UI::Shell::SHGetFolderPathW;

    let mut buf = [0u16; 260];
    // SAFETY: o buffer tem MAX_PATH (260) u16 e o CSIDL é uma constante válida.
    let hr = unsafe {
        SHGetFolderPathW(
            std::ptr::null_mut(),
            csidl as i32,
            std::ptr::null_mut(),
            0,
            buf.as_mut_ptr(),
        )
    };
    if hr < 0 {
        return None;
    }
    let len = buf.iter().position(|c| *c == 0).unwrap_or(0);
    (len > 0).then(|| PathBuf::from(String::from_utf16_lossy(&buf[..len])))
}

#[cfg(not(windows))]
fn known_dir(_: u32) -> Option<PathBuf> {
    None
}

const CSIDL_APPDATA: u32 = 26;
const CSIDL_LOCAL_APPDATA: u32 = 28;

fn env_dir(name: &str, csidl: u32) -> PathBuf {
    choose_base(
        std::env::var_os(name).map(PathBuf::from),
        known_dir(csidl),
        std::env::temp_dir(),
    )
}

fn debug_override() -> Option<PathBuf> {
    if cfg!(debug_assertions) {
        std::env::var_os(DATA_DIR_ENV).map(PathBuf::from)
    } else {
        None
    }
}

pub fn data_dir() -> PathBuf {
    resolve_dir(
        &env_dir("APPDATA", CSIDL_APPDATA),
        debug_override(),
        cfg!(debug_assertions),
    )
}

pub fn local_dir() -> PathBuf {
    let base = env_dir("LOCALAPPDATA", CSIDL_LOCAL_APPDATA);
    match debug_override() {
        Some(dir) => dir.join("local"),
        None if cfg!(debug_assertions) => base.join(DEV_DIR_NAME),
        None => base.join(format!("{RELEASE_DIR_NAME}-rust")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debug_never_resolves_to_release_dir() {
        let base = Path::new(r"C:\Users\x\AppData\Roaming");
        let dir = resolve_dir(base, None, true);
        assert_eq!(dir, base.join(DEV_DIR_NAME));
        assert_ne!(dir, base.join(RELEASE_DIR_NAME));
    }

    #[test]
    fn debug_honors_override_and_ignores_empty() {
        let base = Path::new(r"C:\a");
        let custom = PathBuf::from(r"C:\tmp\yimusic-test");
        assert_eq!(resolve_dir(base, Some(custom.clone()), true), custom);
        assert_eq!(
            resolve_dir(base, Some(PathBuf::new()), true),
            base.join(DEV_DIR_NAME)
        );
    }

    #[test]
    fn release_uses_electron_dir_and_ignores_override() {
        let base = Path::new(r"C:\a");
        let custom = PathBuf::from(r"C:\evil");
        assert_eq!(
            resolve_dir(base, Some(custom), false),
            base.join(RELEASE_DIR_NAME)
        );
    }

    #[test]
    fn invalid_env_falls_back_to_known_folder() {
        let known = PathBuf::from(r"C:\Users\x\AppData\Roaming");
        let temp = PathBuf::from(r"C:\Temp");
        assert_eq!(
            choose_base(
                Some(PathBuf::from("relativo")),
                Some(known.clone()),
                temp.clone()
            ),
            known
        );
        assert_eq!(
            choose_base(Some(PathBuf::from("")), Some(known.clone()), temp.clone()),
            known
        );
        assert_eq!(choose_base(None, Some(known.clone()), temp.clone()), known);
        assert_eq!(choose_base(None, None, temp.clone()), temp);
    }

    #[test]
    #[should_panic(expected = "diretório base")]
    fn fails_closed_without_absolute_base() {
        let _ = choose_base(
            Some(PathBuf::from("relativo")),
            Some(PathBuf::from("outro/relativo")),
            PathBuf::from("tambem/relativo"),
        );
    }

    #[cfg(debug_assertions)]
    #[test]
    fn this_build_does_not_touch_real_data() {
        let real =
            Path::new(&std::env::var_os("APPDATA").unwrap_or_default()).join(RELEASE_DIR_NAME);
        assert_ne!(data_dir(), real);
    }
}
