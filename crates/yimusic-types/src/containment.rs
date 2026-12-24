use crate::AppError;

pub const YOUTUBE_PRIVATE_ENABLED: bool = true;
pub const YOUTUBE_DOWNLOADS_ENABLED: bool = cfg!(target_os = "android");
pub const SYNC_ENABLED: bool = cfg!(target_os = "android");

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

pub fn downloads() -> Result<(), AppError> {
    gate(
        YOUTUBE_DOWNLOADS_ENABLED,
        "Downloads indisponíveis: o YouTube Music mudou o formato do áudio.",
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
        assert!(youtube().is_ok());
        assert_eq!(downloads().unwrap_err().code, CODE);
        assert_eq!(sync().unwrap_err().code, CODE);
        assert!(gate(true, "").is_ok());
    }
}
