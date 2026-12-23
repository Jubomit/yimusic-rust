use crate::AppError;

pub const YOUTUBE_PRIVATE_ENABLED: bool = cfg!(target_os = "android");
pub const SYNC_ENABLED: bool = cfg!(target_os = "android");
pub const LOCAL_ONLY: bool = !YOUTUBE_PRIVATE_ENABLED;

pub const CODE: &str = "contained";

fn gate(enabled: bool, message: &str) -> Result<(), AppError> {
    if enabled {
        Ok(())
    } else {
        Err(AppError::new(CODE, message))
    }
}

pub fn youtube() -> Result<(), AppError> {
    gate(
        YOUTUBE_PRIVATE_ENABLED,
        "Recurso desativado nesta versão. Use o YouTube Music no navegador.",
    )
}

pub fn sync() -> Result<(), AppError> {
    gate(SYNC_ENABLED, "Sincronização desativada nesta versão.")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn contained_flows_return_the_contained_code() {
        assert_eq!(youtube().unwrap_err().code, CODE);
        assert_eq!(sync().unwrap_err().code, CODE);
        assert!(gate(true, "").is_ok());
    }
}
