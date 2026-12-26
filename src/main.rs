mod config;
mod error;
mod state;

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Instant;

use axum::{routing::get, Router};
use poise::serenity_prelude::{
    self as serenity, CreateAllowedMentions, CreateEmbed, CreateEmbedFooter, CreateMessage,
    EditChannel, PermissionOverwrite, PermissionOverwriteType,
};
use sqlx::postgres::PgPoolOptions;
use sqlx::{PgPool, Row};
use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt};

use crate::config::Config;
use crate::error::BotError;
use crate::state::BotState;

type PoiseError = Box<dyn std::error::Error + Send + Sync>;
type PoiseContext<'a> = poise::Context<'a, BotState, PoiseError>;

const COLOR_PRIMARY: u32 = 0x5865F2;
const COLOR_SUCCESS: u32 = 0x57F287;
const COLOR_WARN: u32 = 0xFEE75C;
const COLOR_DANGER: u32 = 0xED4245;

fn base_embed(title: &str, color: u32) -> CreateEmbed {
    CreateEmbed::new()
        .title(title)
        .color(color)
        .footer(CreateEmbedFooter::new("FLAWLESSBOT"))
}

async fn health_check() -> &'static str {
    "ok"
}

async fn user_has_perm(ctx: &PoiseContext<'_>, perm: serenity::Permissions) -> bool {
    if let Some(member) = ctx.author_member().await {
        if let Some(perms) = member.permissions {
            return perms.contains(perm);
        }
    }
    false
}

async fn ensure_guild_row(pool: &PgPool, guild_id: u64) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO guilds (guild_id) VALUES ($1) ON CONFLICT (guild_id) DO NOTHING",
    )
    .bind(guild_id as i64)
    .execute(pool)
    .await?;
    Ok(())
}

fn format_template(
    template: &str,
    user: &serenity::User,
    guild_name: &str,
    member_count: u64,
) -> String {
    template
        .replace("{usuario}", &format!("<@{}>", user.id))
        .replace("{nombre}", &user.name)
        .replace("{servidor}", guild_name)
        .replace("{miembro}", &member_count.to_string())
        .replace("{miembros}", &member_count.to_string())
}

async fn update_member_counter(
    http: &Arc<serenity::Http>,
    pool: &PgPool,
    guild_id: serenity::GuildId,
    guild_name: &str,
    member_count: u64,
) {
    let row = match sqlx::query(
        "SELECT counter_channel_id, counter_goal FROM guilds WHERE guild_id = $1",
    )
    .bind(guild_id.get() as i64)
    .fetch_optional(pool)
    .await
    {
        Ok(Some(r)) => r,
        _ => return,
    };

    let counter_ch: Option<i64> = row.get("counter_channel_id");
    let goal: Option<i32> = row.get("counter_goal");

    if let Some(ch_id) = counter_ch {
        if ch_id > 0 {
            let label = match goal {
                Some(g) if g > 0 => format!("📊 {guild_name}: {member_count}/{g}"),
                _ => format!("📊 Miembros: {member_count}"),
            };
            let _ = serenity::ChannelId::new(ch_id as u64)
                .edit(http, EditChannel::new().name(label))
                .await;
        }
    }
}

async fn send_welcome_message(
    http: &Arc<serenity::Http>,
    pool: &PgPool,
    guild_id: serenity::GuildId,
    guild_name: &str,
    member_count: u64,
    user: &serenity::User,
) -> Result<bool, String> {
    let row = sqlx::query(
        "SELECT welcome_channel_id, welcome_message, welcome_embed FROM guilds WHERE guild_id = $1",
    )
    .bind(guild_id.get() as i64)
    .fetch_optional(pool)
    .await
    .map_err(|e| e.to_string())?;

    let Some(r) = row else {
        return Ok(false);
    };

    let ch_id: Option<i64> = r.get("welcome_channel_id");
    let Some(channel_val) = ch_id.filter(|&id| id > 0) else {
        return Ok(false);
    };

    let template: String = r.get("welcome_message");
    let use_embed: bool = r.get("welcome_embed");
    let text = format_template(&template, user, guild_name, member_count);
    let channel = serenity::ChannelId::new(channel_val as u64);

    let msg = if use_embed {
        let embed = base_embed("👋 ¡Nuevo miembro!", COLOR_SUCCESS)
            .thumbnail(user.face())
            .description(text);
        CreateMessage::new()
            .embed(embed)
            .allowed_mentions(CreateAllowedMentions::new().users(vec![user.id]))
    } else {
        CreateMessage::new()
            .content(text)
            .allowed_mentions(CreateAllowedMentions::new().users(vec![user.id]))
    };

    channel.send_message(http, msg).await.map_err(|e| e.to_string())?;
    Ok(true)
}

async fn send_goodbye_message(
    http: &Arc<serenity::Http>,
    pool: &PgPool,
    guild_id: serenity::GuildId,
    guild_name: &str,
    member_count: u64,
    user: &serenity::User,
) {
    let row = match sqlx::query(
        "SELECT goodbye_channel_id, goodbye_message FROM guilds WHERE guild_id = $1",
    )
    .bind(guild_id.get() as i64)
    .fetch_optional(pool)
    .await
    {
        Ok(Some(r)) => r,
        _ => return,
    };

    let ch_id: Option<i64> = row.get("goodbye_channel_id");
    let Some(channel_val) = ch_id.filter(|&id| id > 0) else {
        return;
    };

    let template: String = row.get("goodbye_message");
    let text = format_template(&template, user, guild_name, member_count);
    let channel = serenity::ChannelId::new(channel_val as u64);

    let embed = base_embed("👋 Miembro salió", COLOR_WARN)
        .thumbnail(user.face())
        .description(text);

    let _ = channel
        .send_message(
            http,
            CreateMessage::new()
                .embed(embed)
                .allowed_mentions(CreateAllowedMentions::new()),
        )
        .await;
}

/// Comprueba latencia y estado del bot
#[poise::command(slash_command)]
async fn ping(ctx: PoiseContext<'_>) -> Result<(), PoiseError> {
    let start = Instant::now();
    ctx.send(
        poise::CreateReply::default().embed(
            base_embed("🏓 Pong!", COLOR_SUCCESS)
                .description("FLAWLESSBOT está en línea y funcionando."),
        ),
    )
    .await?;

    let elapsed_ms = start.elapsed().as_millis();
    ctx.say(format!("⚡ Latencia de respuesta: **{} ms**", elapsed_ms))
        .await?;
    Ok(())
}

/// Muestra el menú de comandos disponibles
#[poise::command(slash_command)]
async fn help(ctx: PoiseContext<'_>) -> Result<(), PoiseError> {
    let embed = base_embed("✨ Comandos — FLAWLESSBOT", COLOR_PRIMARY)
        .field(
            "📌 Información y Utilidad",
            "`/ping` • Estado y latencia\n\
             `/help` • Menú de comandos\n\
             `/serverinfo` • Datos del servidor\n\
             `/userinfo [usuario]` • Datos de un usuario\n\
             `/avatar [usuario]` • Avatar en grande\n\
             `/say <mensaje>` • Mensaje limpio\n\
             `/poll <pregunta> <op1> <op2>` • Encuesta",
            false,
        )
        .field(
            "🛡️ Moderación y Sanciones",
            "`/kick <usuario> [razon]` • Expulsar miembro\n\
             `/ban <usuario> [razon]` • Banear miembro\n\
             `/unban <user_id>` • Quitar baneo por ID\n\
             `/warn <usuario> [razon]` • Dar aviso\n\
             `/warnings <usuario>` • Ver avisos de un usuario\n\
             `/clearwarns <usuario>` • Limpiar avisos\n\
             `/sanctions <usuario>` • Historial de sanciones\n\
             `/slowmode <segundos>` • Modo lento del canal\n\
             `/lock` • Bloquear canal actual\n\
             `/unlock` • Desbloquear canal actual\n\
             `/purge <cantidad>` • Borrar mensajes recientes",
            false,
        )
        .field(
            "👋 Bienvenida, Despedida y Contador",
            "`/setwelcome <canal> [embed] [mensaje]` • Configura bienvenida\n\
             `/setgoodbye <canal> [mensaje]` • Configura despedida\n\
             `/setcounter <canal> [meta]` • Contador de miembros\n\
             `/welcometest` • Prueba la bienvenida actual",
            false,
        );

    ctx.send(poise::CreateReply::default().embed(embed)).await?;
    Ok(())
}

/// Configura el canal, embed y mensaje de bienvenida
#[poise::command(slash_command, guild_only)]
async fn setwelcome(
    ctx: PoiseContext<'_>,
    #[description = "Canal de bienvenida"] channel: serenity::GuildChannel,
    #[description = "Usar embed (true/false)"] use_embed: Option<bool>,
    #[description = "Mensaje ({usuario}, {nombre}, {servidor}, {miembro})"] mensaje: Option<String>,
) -> Result<(), PoiseError> {
    if !user_has_perm(&ctx, serenity::Permissions::MANAGE_GUILD).await {
        ctx.say("Necesitas el permiso **Gestionar servidor**.").await?;
        return Ok(());
    }

    let guild_id = match ctx.guild_id() {
        Some(id) => id,
        None => return Ok(()),
    };

    ensure_guild_row(&ctx.data().db, guild_id.get()).await?;

    let embed_flag = use_embed.unwrap_or(true);
    let current_row = sqlx::query("SELECT welcome_message FROM guilds WHERE guild_id = $1")
        .bind(guild_id.get() as i64)
        .fetch_one(&ctx.data().db)
        .await?;
    let current_msg: String = current_row.get("welcome_message");
    let final_msg = mensaje
        .map(|m| m.trim().to_string())
        .filter(|m| !m.is_empty())
        .unwrap_or(current_msg);

    sqlx::query(
        "UPDATE guilds SET welcome_channel_id = $1, welcome_embed = $2, welcome_message = $3 WHERE guild_id = $4",
    )
    .bind(channel.id.get() as i64)
    .bind(embed_flag)
    .bind(&final_msg)
    .bind(guild_id.get() as i64)
    .execute(&ctx.data().db)
    .await?;

    let embed = base_embed("✅ Bienvenida configurada", COLOR_SUCCESS)
        .field("Canal", format!("<#{}>", channel.id), true)
        .field("Embed", if embed_flag { "Activado" } else { "Texto plano" }, true)
        .field("Mensaje", final_msg, false);
    ctx.send(poise::CreateReply::default().embed(embed)).await?;
    Ok(())
}

/// Configura el canal y mensaje de despedida
#[poise::command(slash_command, guild_only)]
async fn setgoodbye(
    ctx: PoiseContext<'_>,
    #[description = "Canal de despedida"] channel: serenity::GuildChannel,
    #[description = "Mensaje ({usuario}, {nombre}, {servidor}, {miembro})"] mensaje: Option<String>,
) -> Result<(), PoiseError> {
    if !user_has_perm(&ctx, serenity::Permissions::MANAGE_GUILD).await {
        ctx.say("Necesitas el permiso **Gestionar servidor**.").await?;
        return Ok(());
    }

    let guild_id = match ctx.guild_id() {
        Some(id) => id,
        None => return Ok(()),
    };

    ensure_guild_row(&ctx.data().db, guild_id.get()).await?;

    let current_row = sqlx::query("SELECT goodbye_message FROM guilds WHERE guild_id = $1")
        .bind(guild_id.get() as i64)
        .fetch_one(&ctx.data().db)
        .await?;
    let current_msg: String = current_row.get("goodbye_message");
    let final_msg = mensaje
        .map(|m| m.trim().to_string())
        .filter(|m| !m.is_empty())
        .unwrap_or(current_msg);

    sqlx::query(
        "UPDATE guilds SET goodbye_channel_id = $1, goodbye_message = $2 WHERE guild_id = $3",
    )
    .bind(channel.id.get() as i64)
    .bind(&final_msg)
    .bind(guild_id.get() as i64)
    .execute(&ctx.data().db)
    .await?;

    let embed = base_embed("✅ Despedida configurada", COLOR_SUCCESS)
        .field("Canal", format!("<#{}>", channel.id), true)
        .field("Mensaje", final_msg, false);
    ctx.send(poise::CreateReply::default().embed(embed)).await?;
    Ok(())
}

/// Configura el canal contador de miembros y una meta opcional
#[poise::command(slash_command, guild_only)]
async fn setcounter(
    ctx: PoiseContext<'_>,
    #[description = "Canal para el contador"] channel: serenity::GuildChannel,
    #[description = "Meta de miembros (0 para sin meta)"] meta: Option<i32>,
) -> Result<(), PoiseError> {
    if !user_has_perm(&ctx, serenity::Permissions::MANAGE_GUILD).await {
        ctx.say("Necesitas el permiso **Gestionar servidor**.").await?;
        return Ok(());
    }

    let guild_id = match ctx.guild_id() {
        Some(id) => id,
        None => return Ok(()),
    };

    ensure_guild_row(&ctx.data().db, guild_id.get()).await?;

    let goal_val: Option<i32> = match meta {
        Some(m) if m > 0 => Some(m),
        _ => None,
    };

    sqlx::query(
        "UPDATE guilds SET counter_channel_id = $1, counter_goal = $2 WHERE guild_id = $3",
    )
    .bind(channel.id.get() as i64)
    .bind(goal_val)
    .bind(guild_id.get() as i64)
    .execute(&ctx.data().db)
    .await?;

    let (guild_name, member_count) = match ctx.guild() {
        Some(g) => (g.name.clone(), g.member_count),
        None => ("Servidor".to_string(), 0),
    };

    update_member_counter(ctx.http(), &ctx.data().db, guild_id, &guild_name, member_count).await;

    let goal_text = goal_val
        .map(|g| format!("**{}**", g))
        .unwrap_or_else(|| "Sin meta".to_string());
    let embed = base_embed("📊 Contador configurado", COLOR_SUCCESS)
        .field("Canal", format!("<#{}>", channel.id), true)
        .field("Meta", goal_text, true);
    ctx.send(poise::CreateReply::default().embed(embed)).await?;
    Ok(())
}

/// Envía una prueba del mensaje de bienvenida configurado
#[poise::command(slash_command, guild_only)]
async fn welcometest(ctx: PoiseContext<'_>) -> Result<(), PoiseError> {
    if !user_has_perm(&ctx, serenity::Permissions::MANAGE_GUILD).await {
        ctx.say("Necesitas el permiso **Gestionar servidor**.").await?;
        return Ok(());
    }

    let guild_id = match ctx.guild_id() {
        Some(id) => id,
        None => return Ok(()),
    };

    let (guild_name, member_count) = match ctx.guild() {
        Some(g) => (g.name.clone(), g.member_count),
        None => ("Servidor".to_string(), 0),
    };

    match send_welcome_message(
        ctx.http(),
        &ctx.data().db,
        guild_id,
        &guild_name,
        member_count,
        ctx.author(),
    )
    .await
    {
        Ok(true) => {
            ctx.send(
                poise::CreateReply::default()
                    .content("✅ Prueba de bienvenida enviada.")
                    .ephemeral(true),
            )
            .await?;
        }
        Ok(false) => {
            ctx.say("Aún no has configurado un canal de bienvenida con `/setwelcome`.")
                .await?;
        }
        Err(e) => {
            ctx.say(format!("No pude enviar la prueba: {}", e)).await?;
        }
    }
    Ok(())
}

/// Muestra información del servidor actual
#[poise::command(slash_command, guild_only)]
async fn serverinfo(ctx: PoiseContext<'_>) -> Result<(), PoiseError> {
    let guild_id = match ctx.guild_id() {
        Some(id) => id,
        None => {
            ctx.say("Este comando solo funciona dentro de un servidor.").await?;
            return Ok(());
        }
    };

    let (guild_name, member_count, icon_url) = match ctx.guild() {
        Some(g) => (g.name.clone(), g.member_count, g.icon_url()),
        None => ("Servidor".to_string(), 0, None),
    };

    let mut embed = base_embed(&format!("🏰 {}", guild_name), COLOR_PRIMARY)
        .field("🆔 ID", format!("`{}`", guild_id), true)
        .field("👥 Miembros", format!("**{}**", member_count), true);

    if let Some(url) = icon_url {
        embed = embed.thumbnail(url);
    }

    ctx.send(poise::CreateReply::default().embed(embed)).await?;
    Ok(())
}

/// Muestra información de un usuario
#[poise::command(slash_command)]
async fn userinfo(
    ctx: PoiseContext<'_>,
    #[description = "Usuario a consultar"] user: Option<serenity::User>,
) -> Result<(), PoiseError> {
    let (user_name, user_id, is_bot, avatar_url) = {
        let target = user.as_ref().unwrap_or_else(|| ctx.author());
        (target.name.clone(), target.id, target.bot, target.face())
    };

    let embed = base_embed(&format!("👤 {}", user_name), COLOR_PRIMARY)
        .thumbnail(avatar_url)
        .field("🆔 ID", format!("`{}`", user_id), true)
        .field("🤖 Bot", if is_bot { "Sí" } else { "No" }, true);

    ctx.send(poise::CreateReply::default().embed(embed)).await?;
    Ok(())
}

/// Muestra el avatar de un usuario
#[poise::command(slash_command)]
async fn avatar(
    ctx: PoiseContext<'_>,
    #[description = "Usuario"] user: Option<serenity::User>,
) -> Result<(), PoiseError> {
    let (user_name, avatar_url) = {
        let target = user.as_ref().unwrap_or_else(|| ctx.author());
        (target.name.clone(), target.face())
    };

    let embed = base_embed(&format!("🖼️ Avatar de {}", user_name), COLOR_PRIMARY)
        .image(avatar_url);

    ctx.send(poise::CreateReply::default().embed(embed)).await?;
    Ok(())
}

/// Crea una encuesta rápida con dos opciones
#[poise::command(slash_command, guild_only)]
async fn poll(
    ctx: PoiseContext<'_>,
    #[description = "Pregunta"] pregunta: String,
    #[description = "Opción 1"] opcion_1: String,
    #[description = "Opción 2"] opcion_2: String,
) -> Result<(), PoiseError> {
    let embed = base_embed("📊 Encuesta", COLOR_PRIMARY)
        .description(format!("**{}**", pregunta.trim()))
        .field("1️⃣", opcion_1.trim(), false)
        .field("2️⃣", opcion_2.trim(), false);

    let reply = ctx.send(poise::CreateReply::default().embed(embed)).await?;
    let msg = reply.message().await?;
    let _ = msg
        .react(ctx.http(), serenity::ReactionType::Unicode("1️⃣".to_string()))
        .await;
    let _ = msg
        .react(ctx.http(), serenity::ReactionType::Unicode("2️⃣".to_string()))
        .await;
    Ok(())
}

/// Envía un mensaje como el bot sin menciones masivas
#[poise::command(slash_command, guild_only)]
async fn say(
    ctx: PoiseContext<'_>,
    #[description = "Mensaje"] mensaje: String,
) -> Result<(), PoiseError> {
    if !user_has_perm(&ctx, serenity::Permissions::MANAGE_MESSAGES).await {
        ctx.say("Necesitas el permiso **Gestionar mensajes**.").await?;
        return Ok(());
    }

    let clean = mensaje.trim();
    if clean.is_empty() {
        ctx.say("Escribe un mensaje no vacío.").await?;
        return Ok(());
    }

    let builder = poise::CreateReply::default()
        .content(clean)
        .allowed_mentions(CreateAllowedMentions::new());
    ctx.send(builder).await?;
    Ok(())
}

/// Expulsa a un miembro del servidor
#[poise::command(slash_command, guild_only)]
async fn kick(
    ctx: PoiseContext<'_>,
    #[description = "Miembro"] user: serenity::User,
    #[description = "Motivo"] razon: Option<String>,
) -> Result<(), PoiseError> {
    if !user_has_perm(&ctx, serenity::Permissions::KICK_MEMBERS).await {
        ctx.say("Necesitas el permiso **Expulsar miembros**.").await?;
        return Ok(());
    }

    let guild_id = match ctx.guild_id() {
        Some(id) => id,
        None => return Ok(()),
    };

    let bot_id = ctx.cache().current_user().id;
    if user.id == ctx.author().id || user.id == bot_id {
        ctx.say("No puedes expulsar a este usuario.").await?;
        return Ok(());
    }

    let motivo = razon.unwrap_or_else(|| "Sin motivo especificado".to_string());
    match guild_id.kick_with_reason(ctx.http(), user.id, &motivo).await {
        Ok(_) => {
            let _ = sqlx::query(
                "INSERT INTO sanctions (guild_id, user_id, moderator_id, action, reason) VALUES ($1, $2, $3, 'kick', $4)",
            )
            .bind(guild_id.get() as i64)
            .bind(user.id.get() as i64)
            .bind(ctx.author().id.get() as i64)
            .bind(&motivo)
            .execute(&ctx.data().db)
            .await;

            let embed = base_embed("👢 Expulsado", COLOR_DANGER)
                .field("Usuario", format!("{} (`{}`)", user.name, user.id), false)
                .field("Motivo", motivo, false);
            ctx.send(poise::CreateReply::default().embed(embed)).await?;
        }
        Err(e) => {
            ctx.say(format!("No pude expulsar a **{}**: {}", user.name, e)).await?;
        }
    }
    Ok(())
}

/// Banea a un miembro del servidor
#[poise::command(slash_command, guild_only)]
async fn ban(
    ctx: PoiseContext<'_>,
    #[description = "Miembro"] user: serenity::User,
    #[description = "Motivo"] razon: Option<String>,
) -> Result<(), PoiseError> {
    if !user_has_perm(&ctx, serenity::Permissions::BAN_MEMBERS).await {
        ctx.say("Necesitas el permiso **Banear miembros**.").await?;
        return Ok(());
    }

    let guild_id = match ctx.guild_id() {
        Some(id) => id,
        None => return Ok(()),
    };

    let bot_id = ctx.cache().current_user().id;
    if user.id == ctx.author().id || user.id == bot_id {
        ctx.say("No puedes banear a este usuario.").await?;
        return Ok(());
    }

    let motivo = razon.unwrap_or_else(|| "Sin motivo especificado".to_string());
    match guild_id.ban_with_reason(ctx.http(), user.id, 0, &motivo).await {
        Ok(_) => {
            let _ = sqlx::query(
                "INSERT INTO sanctions (guild_id, user_id, moderator_id, action, reason) VALUES ($1, $2, $3, 'ban', $4)",
            )
            .bind(guild_id.get() as i64)
            .bind(user.id.get() as i64)
            .bind(ctx.author().id.get() as i64)
            .bind(&motivo)
            .execute(&ctx.data().db)
            .await;

            let embed = base_embed("🔨 Baneado", COLOR_DANGER)
                .field("Usuario", format!("{} (`{}`)", user.name, user.id), false)
                .field("Motivo", motivo, false);
            ctx.send(poise::CreateReply::default().embed(embed)).await?;
        }
        Err(e) => {
            ctx.say(format!("No pude banear a **{}**: {}", user.name, e)).await?;
        }
    }
    Ok(())
}

/// Quita el baneo por ID de usuario
#[poise::command(slash_command, guild_only)]
async fn unban(
    ctx: PoiseContext<'_>,
    #[description = "ID de usuario"] user_id: String,
) -> Result<(), PoiseError> {
    if !user_has_perm(&ctx, serenity::Permissions::BAN_MEMBERS).await {
        ctx.say("Necesitas el permiso **Banear miembros**.").await?;
        return Ok(());
    }

    let guild_id = match ctx.guild_id() {
        Some(id) => id,
        None => return Ok(()),
    };

    let parsed_id: u64 = match user_id.trim().parse() {
        Ok(id) => id,
        Err(_) => {
            ctx.say("Escribe un ID numérico válido.").await?;
            return Ok(());
        }
    };

    let target_id = serenity::UserId::new(parsed_id);
    match guild_id.unban(ctx.http(), target_id).await {
        Ok(_) => {
            let embed = base_embed("✅ Desbaneado", COLOR_SUCCESS)
                .field("ID", format!("`{}`", target_id), false);
            ctx.send(poise::CreateReply::default().embed(embed)).await?;
        }
        Err(e) => {
            ctx.say(format!("No pude desbanear el ID `{}`: {}", target_id, e)).await?;
        }
    }
    Ok(())
}

/// Registra un aviso (warn) para un usuario
#[poise::command(slash_command, guild_only)]
async fn warn(
    ctx: PoiseContext<'_>,
    #[description = "Usuario"] user: serenity::User,
    #[description = "Motivo del aviso"] razon: Option<String>,
) -> Result<(), PoiseError> {
    if !user_has_perm(&ctx, serenity::Permissions::MODERATE_MEMBERS).await
        && !user_has_perm(&ctx, serenity::Permissions::KICK_MEMBERS).await
    {
        ctx.say("Necesitas permiso para moderar o expulsar miembros.").await?;
        return Ok(());
    }

    let guild_id = match ctx.guild_id() {
        Some(id) => id,
        None => return Ok(()),
    };

    let motivo = razon.unwrap_or_else(|| "Sin motivo especificado".to_string());
    let g_id = guild_id.get() as i64;
    let u_id = user.id.get() as i64;
    let m_id = ctx.author().id.get() as i64;

    let _ = sqlx::query(
        "INSERT INTO guilds (guild_id) VALUES ($1) ON CONFLICT (guild_id) DO NOTHING",
    )
    .bind(g_id)
    .execute(&ctx.data().db)
    .await;

    sqlx::query(
        "INSERT INTO warns (guild_id, user_id, moderator_id, reason) VALUES ($1, $2, $3, $4)",
    )
    .bind(g_id)
    .bind(u_id)
    .bind(m_id)
    .bind(&motivo)
    .execute(&ctx.data().db)
    .await?;

    let _ = sqlx::query(
        "INSERT INTO sanctions (guild_id, user_id, moderator_id, action, reason) VALUES ($1, $2, $3, 'warn', $4)",
    )
    .bind(g_id)
    .bind(u_id)
    .bind(m_id)
    .bind(&motivo)
    .execute(&ctx.data().db)
    .await;

    let row = sqlx::query("SELECT COUNT(*) AS total FROM warns WHERE guild_id = $1 AND user_id = $2")
        .bind(g_id)
        .bind(u_id)
        .fetch_one(&ctx.data().db)
        .await?;
    let total_warns: i64 = row.get("total");

    let embed = base_embed("⚠️ Aviso registrado", COLOR_WARN)
        .field("Usuario", format!("{} (`{}`)", user.name, user.id), false)
        .field("Total de avisos", format!("**{}**", total_warns), true)
        .field("Motivo", motivo, false);

    ctx.send(poise::CreateReply::default().embed(embed)).await?;
    Ok(())
}

/// Muestra los avisos activos de un usuario
#[poise::command(slash_command, guild_only)]
async fn warnings(
    ctx: PoiseContext<'_>,
    #[description = "Usuario"] user: serenity::User,
) -> Result<(), PoiseError> {
    let guild_id = match ctx.guild_id() {
        Some(id) => id,
        None => return Ok(()),
    };

    let rows = sqlx::query(
        "SELECT id, reason FROM warns WHERE guild_id = $1 AND user_id = $2 ORDER BY id DESC LIMIT 10",
    )
    .bind(guild_id.get() as i64)
    .bind(user.id.get() as i64)
    .fetch_all(&ctx.data().db)
    .await?;

    if rows.is_empty() {
        ctx.say(format!("**{}** no tiene avisos registrados.", user.name))
            .await?;
        return Ok(());
    }

    let mut lines = Vec::new();
    for r in rows {
        let id: i64 = r.get("id");
        let reason: String = r.get("reason");
        lines.push(format!("`#{}` • {}", id, reason));
    }

    let embed = base_embed(&format!("📋 Avisos de {}", user.name), COLOR_WARN)
        .description(lines.join("\n"));
    ctx.send(poise::CreateReply::default().embed(embed)).await?;
    Ok(())
}

/// Borra todos los avisos de un usuario
#[poise::command(slash_command, guild_only)]
async fn clearwarns(
    ctx: PoiseContext<'_>,
    #[description = "Usuario"] user: serenity::User,
) -> Result<(), PoiseError> {
    if !user_has_perm(&ctx, serenity::Permissions::MODERATE_MEMBERS).await
        && !user_has_perm(&ctx, serenity::Permissions::KICK_MEMBERS).await
    {
        ctx.say("Necesitas permiso para moderar o expulsar miembros.").await?;
        return Ok(());
    }

    let guild_id = match ctx.guild_id() {
        Some(id) => id,
        None => return Ok(()),
    };

    let res = sqlx::query("DELETE FROM warns WHERE guild_id = $1 AND user_id = $2")
        .bind(guild_id.get() as i64)
        .bind(user.id.get() as i64)
        .execute(&ctx.data().db)
        .await?;

    let embed = base_embed("🧹 Avisos limpiados", COLOR_SUCCESS)
        .description(format!(
            "Se eliminaron **{}** aviso(s) de **{}**.",
            res.rows_affected(),
            user.name
        ));
    ctx.send(poise::CreateReply::default().embed(embed)).await?;
    Ok(())
}

/// Muestra el historial de sanciones de un usuario
#[poise::command(slash_command, guild_only)]
async fn sanctions(
    ctx: PoiseContext<'_>,
    #[description = "Usuario"] user: serenity::User,
) -> Result<(), PoiseError> {
    let guild_id = match ctx.guild_id() {
        Some(id) => id,
        None => return Ok(()),
    };

    let rows = sqlx::query(
        "SELECT id, action, reason FROM sanctions WHERE guild_id = $1 AND user_id = $2 ORDER BY id DESC LIMIT 10",
    )
    .bind(guild_id.get() as i64)
    .bind(user.id.get() as i64)
    .fetch_all(&ctx.data().db)
    .await?;

    if rows.is_empty() {
        ctx.say(format!("**{}** no tiene sanciones en su historial.", user.name))
            .await?;
        return Ok(());
    }

    let mut lines = Vec::new();
    for r in rows {
        let id: i64 = r.get("id");
        let action: String = r.get("action");
        let reason: String = r.get("reason");
        lines.push(format!("`#{}` **[{}]** • {}", id, action.to_uppercase(), reason));
    }

    let embed = base_embed(&format!("📁 Historial de {}", user.name), COLOR_PRIMARY)
        .description(lines.join("\n"));
    ctx.send(poise::CreateReply::default().embed(embed)).await?;
    Ok(())
}

/// Configura el modo lento del canal actual (0 a 21600 segundos)
#[poise::command(slash_command, guild_only)]
async fn slowmode(
    ctx: PoiseContext<'_>,
    #[description = "Segundos de espera (0 para desactivar, máx 21600)"] segundos: u16,
) -> Result<(), PoiseError> {
    if !user_has_perm(&ctx, serenity::Permissions::MANAGE_CHANNELS).await {
        ctx.say("Necesitas el permiso **Gestionar canales**.").await?;
        return Ok(());
    }

    if segundos > 21600 {
        ctx.say("El modo lento no puede superar **21600** segundos (6 horas).")
            .await?;
        return Ok(());
    }

    let edit = EditChannel::new().rate_limit_per_user(segundos);
    match ctx.channel_id().edit(ctx.http(), edit).await {
        Ok(_) => {
            let desc = if segundos == 0 {
                "Modo lento **desactivado** en este canal.".to_string()
            } else {
                format!("Modo lento establecido en **{} segundo(s)**.", segundos)
            };
            let embed = base_embed("🐢 Modo lento actualizado", COLOR_PRIMARY).description(desc);
            ctx.send(poise::CreateReply::default().embed(embed)).await?;
        }
        Err(e) => {
            ctx.say(format!("No pude cambiar el modo lento: {}", e)).await?;
        }
    }
    Ok(())
}

/// Bloquea el canal actual para que @everyone no pueda enviar mensajes
#[poise::command(slash_command, guild_only)]
async fn lock(ctx: PoiseContext<'_>) -> Result<(), PoiseError> {
    if !user_has_perm(&ctx, serenity::Permissions::MANAGE_CHANNELS).await {
        ctx.say("Necesitas el permiso **Gestionar canales**.").await?;
        return Ok(());
    }

    let guild_id = match ctx.guild_id() {
        Some(id) => id,
        None => return Ok(()),
    };

    let everyone_role = serenity::RoleId::new(guild_id.get());
    let mut deny_perms = serenity::Permissions::empty();
    deny_perms.insert(serenity::Permissions::SEND_MESSAGES);

    let overwrite = PermissionOverwrite {
        allow: serenity::Permissions::empty(),
        deny: deny_perms,
        kind: PermissionOverwriteType::Role(everyone_role),
    };

    match ctx
        .channel_id()
        .create_permission(ctx.http(), overwrite)
        .await
    {
        Ok(_) => {
            let embed = base_embed("🔒 Canal bloqueado", COLOR_DANGER)
                .description("Se ha bloqueado el envío de mensajes para `@everyone` en este canal.");
            ctx.send(poise::CreateReply::default().embed(embed)).await?;
        }
        Err(e) => {
            ctx.say(format!("No pude bloquear el canal: {}", e)).await?;
        }
    }
    Ok(())
}

/// Desbloquea el canal actual para que @everyone pueda enviar mensajes
#[poise::command(slash_command, guild_only)]
async fn unlock(ctx: PoiseContext<'_>) -> Result<(), PoiseError> {
    if !user_has_perm(&ctx, serenity::Permissions::MANAGE_CHANNELS).await {
        ctx.say("Necesitas el permiso **Gestionar canales**.").await?;
        return Ok(());
    }

    let guild_id = match ctx.guild_id() {
        Some(id) => id,
        None => return Ok(()),
    };

    let everyone_role = serenity::RoleId::new(guild_id.get());
    let mut allow_perms = serenity::Permissions::empty();
    allow_perms.insert(serenity::Permissions::SEND_MESSAGES);

    let overwrite = PermissionOverwrite {
        allow: allow_perms,
        deny: serenity::Permissions::empty(),
        kind: PermissionOverwriteType::Role(everyone_role),
    };

    match ctx
        .channel_id()
        .create_permission(ctx.http(), overwrite)
        .await
    {
        Ok(_) => {
            let embed = base_embed("🔓 Canal desbloqueado", COLOR_SUCCESS)
                .description("Se ha restaurado el permiso de enviar mensajes para `@everyone`.");
            ctx.send(poise::CreateReply::default().embed(embed)).await?;
        }
        Err(e) => {
            ctx.say(format!("No pude desbloquear el canal: {}", e)).await?;
        }
    }
    Ok(())
}

/// Borra una cantidad de mensajes recientes del canal (1 a 100)
#[poise::command(slash_command, guild_only)]
async fn purge(
    ctx: PoiseContext<'_>,
    #[description = "Cantidad de mensajes a borrar (1 a 100)"] cantidad: u8,
) -> Result<(), PoiseError> {
    if !user_has_perm(&ctx, serenity::Permissions::MANAGE_MESSAGES).await {
        ctx.say("Necesitas el permiso **Gestionar mensajes**.").await?;
        return Ok(());
    }

    if cantidad == 0 || cantidad > 100 {
        ctx.say("Elige una cantidad entre **1** y **100**.").await?;
        return Ok(());
    }

    let channel_id = ctx.channel_id();
    let messages = match channel_id
        .messages(ctx.http(), serenity::GetMessages::new().limit(cantidad))
        .await
    {
        Ok(msgs) => msgs,
        Err(e) => {
            ctx.say(format!("No pude obtener los mensajes: {}", e))
                .await?;
            return Ok(());
        }
    };

    if messages.is_empty() {
        ctx.say("No hay mensajes recientes para borrar.").await?;
        return Ok(());
    }

    let mut deleted = 0usize;
    for msg in messages {
        if channel_id.delete_message(ctx.http(), msg.id).await.is_ok() {
            deleted += 1;
        }
    }

    let reply = poise::CreateReply::default()
        .content(format!("🧹 Se eliminaron **{}** mensaje(s).", deleted))
        .ephemeral(true);
    ctx.send(reply).await?;
    Ok(())
}

async fn handle_event(
    ctx: &serenity::Context,
    event: &serenity::FullEvent,
    _framework: poise::FrameworkContext<'_, BotState, PoiseError>,
    data: &BotState,
) -> Result<(), PoiseError> {
    match event {
        serenity::FullEvent::GuildMemberAddition { new_member } => {
            let guild_id = new_member.guild_id;
            let (guild_name, member_count) = match ctx.cache.guild(guild_id) {
                Some(g) => (g.name.clone(), g.member_count),
                None => ("Servidor".to_string(), 0),
            };
            let _ = ensure_guild_row(&data.db, guild_id.get()).await;
            let _ = send_welcome_message(
                &ctx.http,
                &data.db,
                guild_id,
                &guild_name,
                member_count,
                &new_member.user,
            )
            .await;
            update_member_counter(&ctx.http, &data.db, guild_id, &guild_name, member_count).await;
        }
        serenity::FullEvent::GuildMemberRemove {
            guild_id,
            user,
            member_data_if_available: _,
        } => {
            let (guild_name, member_count) = match ctx.cache.guild(*guild_id) {
                Some(g) => (g.name.clone(), g.member_count),
                None => ("Servidor".to_string(), 0),
            };
            let _ = ensure_guild_row(&data.db, guild_id.get()).await;
            send_goodbye_message(&ctx.http, &data.db, *guild_id, &guild_name, member_count, user)
                .await;
            update_member_counter(&ctx.http, &data.db, *guild_id, &guild_name, member_count).await;
        }
        _ => {}
    }
    Ok(())
}

#[tokio::main]
async fn main() -> Result<(), BotError> {
    let _ = dotenvy::dotenv();

    tracing_subscriber::registry()
        .with(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "info".into()),
        )
        .with(tracing_subscriber::fmt::layer())
        .init();

    let cfg = Config::from_env().map_err(BotError::Config)?;

    let pool = PgPoolOptions::new()
        .max_connections(5)
        .connect(&cfg.database_url)
        .await
        .map_err(|e| BotError::Database(e.to_string()))?;

    sqlx::migrate!("./migrations")
        .run(&pool)
        .await
        .map_err(|e| BotError::Database(e.to_string()))?;

    let bot_state = BotState::new(cfg.clone(), pool);
    let dev_guild_id = cfg.dev_guild_id;

    let app = Router::new().route("/health", get(health_check));
    let addr = SocketAddr::from(([0, 0, 0, 0], cfg.port));

    tokio::spawn(async move {
        if let Ok(listener) = tokio::net::TcpListener::bind(addr).await {
            let _ = axum::serve(listener, app).await;
        }
    });

    tracing::info!("Servidor /health escuchando en el puerto {}", cfg.port);

    let framework = poise::Framework::builder()
        .options(poise::FrameworkOptions {
            commands: vec![
                ping(),
                help(),
                setwelcome(),
                setgoodbye(),
                setcounter(),
                welcometest(),
                serverinfo(),
                userinfo(),
                avatar(),
                poll(),
                say(),
                kick(),
                ban(),
                unban(),
                warn(),
                warnings(),
                clearwarns(),
                sanctions(),
                slowmode(),
                lock(),
                unlock(),
                purge(),
            ],
            event_handler: |ctx, event, framework, data| {
                Box::pin(handle_event(ctx, event, framework, data))
            },
            ..Default::default()
        })
        .setup(move |ctx, ready, framework| {
            Box::pin(async move {
                tracing::info!("Bot conectado como {}", ready.user.name);
                if let Some(guild_id) = dev_guild_id {
                    poise::builtins::register_in_guild(
                        ctx,
                        &framework.options().commands,
                        serenity::GuildId::new(guild_id),
                    )
                    .await?;
                } else {
                    poise::builtins::register_globally(ctx, &framework.options().commands)
                        .await?;
                }
                Ok(bot_state)
            })
        })
        .build();

    let intents = serenity::GatewayIntents::non_privileged()
        | serenity::GatewayIntents::GUILD_MEMBERS
        | serenity::GatewayIntents::MESSAGE_CONTENT;

    let mut client = serenity::ClientBuilder::new(cfg.discord_token, intents)
        .framework(framework)
        .await
        .map_err(|e| BotError::Internal(e.to_string()))?;

    let shard_manager = client.shard_manager.clone();
    tokio::spawn(async move {
        let _ = tokio::signal::ctrl_c().await;
        shard_manager.shutdown_all().await;
    });

    client
        .start()
        .await
        .map_err(|e| BotError::Internal(e.to_string()))?;

    Ok(())
}
