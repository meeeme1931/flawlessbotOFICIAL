use std::fmt;

#[derive(Debug)]
pub enum BotError {
    Config(String),
    Database(String),
    Internal(String),
}

impl fmt::Display for BotError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            BotError::Config(msg) => write!(f, "Error de configuración: {}", msg),
            BotError::Database(msg) => write!(f, "Error de base de datos: {}", msg),
            BotError::Internal(msg) => write!(f, "Error interno: {}", msg),
        }
    }
}

impl std::error::Error for BotError {}
