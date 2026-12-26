use sqlx::PgPool;
use crate::config::Config;

#[derive(Clone)]
pub struct BotState {
    pub config: Config,
    pub db: PgPool,
}

impl BotState {
    pub fn new(config: Config, db: PgPool) -> Self {
        Self { config, db }
    }
}
