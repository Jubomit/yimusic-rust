pub mod account;
pub mod client;
pub mod edit;
pub mod next;
pub mod pages;
pub mod parse;
pub mod playlist_utils;
pub mod search;

pub use client::Client;
pub use search::search;
use thiserror::Error;
use yimusic_types::AppError;

#[derive(Debug, Error)]
pub enum InnertubeError {
    #[error("sem conexão")]
    Network(String),
    #[error("HTTP {0}")]
    Status(u16),
    #[error("precisa de sessão por cookie")]
    NeedsCookie,
    #[error("biblioteca de visitante")]
    GuestLibrary,
    #[error("parâmetro inválido")]
    Invalid,
    #[error("resposta inesperada do YouTube Music")]
    Parse,
    #[error("{0}")]
    Other(String),
}

impl InnertubeError {
    pub fn from_reqwest(e: reqwest::Error) -> Self {
        if e.is_connect() || e.is_timeout() || e.is_request() {
            InnertubeError::Network(e.to_string())
        } else if let Some(status) = e.status() {
            InnertubeError::Status(status.as_u16())
        } else {
            InnertubeError::Other(e.to_string())
        }
    }

    pub fn kind(&self) -> &'static str {
        match self {
            InnertubeError::Network(_) => "offline",
            InnertubeError::Status(401) => "revoked",
            InnertubeError::NeedsCookie => "needs_cookie",
            InnertubeError::Invalid => "invalid",
            InnertubeError::GuestLibrary => "signed_out",
            _ => "error",
        }
    }
}

impl From<InnertubeError> for AppError {
    fn from(e: InnertubeError) -> Self {
        let kind = e.kind();
        let message = match kind {
            "offline" => "Sem conexão com o YouTube Music.",
            "revoked" => "Sua sessão do Google expirou ou foi revogada. Entre de novo.",
            "needs_cookie" => "Conecte sua conta pelo navegador para ver a biblioteca.",
            "invalid" => "Parâmetro inválido.",
            "signed_out" => "Sua conta Google está desconectada (a sessão expirou). Entre de novo para ver biblioteca, curtidas e playlists.",
            _ => "Não foi possível carregar os dados do YouTube Music.",
        };
        AppError {
            code: kind.to_owned(),
            message: message.to_owned(),
            offline: kind == "offline",
            revoked: kind == "revoked",
            needs_cookie: kind == "needs_cookie",
            signed_out: kind == "signed_out",
            ..AppError::default()
        }
    }
}
