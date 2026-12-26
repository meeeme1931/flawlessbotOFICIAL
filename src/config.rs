use std::env;

#[derive(Clone, Debug)]
pub struct Config {
    pub discord_token: String,
    pub database_url: String,
    pub port: u16,
    pub dev_guild_id: Option<u64>,
}

impl Config {
    pub fn from_env() -> Result<Self, String> {
        let discord_token = env::var("DISCORD_TOKEN")
            .map_err(|_| "Falta la variable de entorno DISCORD_TOKEN".to_string())?;

        let database_url = env::var("DATABASE_URL")
            .map_err(|_| "Falta la variable de entorno DATABASE_URL".to_string())?;

        let port = env::var("PORT")
            .unwrap_or_else(|_| "10000".to_string())
            .parse::<u16>()
            .map_err(|_| "PORT debe ser un número de puerto válido".to_string())?;

        let dev_guild_id = match env::var("DEV_GUILD_ID") {
            Ok(val) if !val.trim().is_empty() => Some(
                val.trim()
                    .parse::<u64>()
                    .map_err(|_| "DEV_GUILD_ID debe ser un ID numérico válido".to_string())?,
            ),
            _ => None,
        };

        Ok(Self {
            discord_token,
            database_url,
            port,
            dev_guild_id,
        })
    }
}
