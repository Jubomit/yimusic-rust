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

fn env_dir(name: &str) -> PathBuf {
    std::env::var_os(name)
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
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
        &env_dir("APPDATA"),
        debug_override(),
        cfg!(debug_assertions),
    )
}

pub fn local_dir() -> PathBuf {
    let base = env_dir("LOCALAPPDATA");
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

    #[cfg(debug_assertions)]
    #[test]
    fn this_build_does_not_touch_real_data() {
        let real = env_dir("APPDATA").join(RELEASE_DIR_NAME);
        assert_ne!(data_dir(), real);
    }
}
