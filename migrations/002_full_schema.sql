ALTER TABLE guilds
    ADD COLUMN IF NOT EXISTS prefix VARCHAR(16) NOT NULL DEFAULT '!',
    ADD COLUMN IF NOT EXISTS timezone VARCHAR(64) NOT NULL DEFAULT 'UTC',
    ADD COLUMN IF NOT EXISTS dm_on_sanction BOOLEAN NOT NULL DEFAULT FALSE,
    ADD COLUMN IF NOT EXISTS embed_color INT NOT NULL DEFAULT 5793266,
    ADD COLUMN IF NOT EXISTS footer_text VARCHAR(128) NOT NULL DEFAULT 'FLAWLESSBOT',
    ADD COLUMN IF NOT EXISTS welcome_channel_id BIGINT NULL,
    ADD COLUMN IF NOT EXISTS welcome_message TEXT NOT NULL DEFAULT '¡Bienvenido/a {usuario} a {servidor}! Miembro #{miembro}',
    ADD COLUMN IF NOT EXISTS welcome_embed BOOLEAN NOT NULL DEFAULT TRUE,
    ADD COLUMN IF NOT EXISTS goodbye_channel_id BIGINT NULL,
    ADD COLUMN IF NOT EXISTS goodbye_message TEXT NOT NULL DEFAULT '{usuario} ha salido de {servidor}.',
    ADD COLUMN IF NOT EXISTS counter_channel_id BIGINT NULL,
    ADD COLUMN IF NOT EXISTS counter_goal INT NULL,
    ADD COLUMN IF NOT EXISTS mod_roles TEXT NOT NULL DEFAULT '',
    ADD COLUMN IF NOT EXISTS forbidden_self_roles TEXT NOT NULL DEFAULT '',
    ADD COLUMN IF NOT EXISTS require_reason BOOLEAN NOT NULL DEFAULT FALSE,
    ADD COLUMN IF NOT EXISTS ban_delete_days SMALLINT NOT NULL DEFAULT 0,
    ADD COLUMN IF NOT EXISTS warn_threshold SMALLINT NOT NULL DEFAULT 0;

CREATE TABLE IF NOT EXISTS config_channels (
    guild_id BIGINT NOT NULL,
    channel_type VARCHAR(32) NOT NULL,
    channel_id BIGINT NOT NULL,
    enabled BOOLEAN NOT NULL DEFAULT TRUE,
    PRIMARY KEY (guild_id, channel_type)
);

CREATE TABLE IF NOT EXISTS sanctions (
    id BIGSERIAL PRIMARY KEY,
    guild_id BIGINT NOT NULL,
    user_id BIGINT NOT NULL,
    moderator_id BIGINT NOT NULL,
    action VARCHAR(32) NOT NULL,
    reason TEXT NOT NULL,
    expires_at TIMESTAMPTZ NULL,
    active BOOLEAN NOT NULL DEFAULT TRUE,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE INDEX IF NOT EXISTS idx_sanctions_guild_user ON sanctions (guild_id, user_id);
CREATE INDEX IF NOT EXISTS idx_sanctions_active_exp ON sanctions (active, expires_at);

CREATE TABLE IF NOT EXISTS temp_channels (
    channel_id BIGINT PRIMARY KEY,
    guild_id BIGINT NOT NULL,
    owner_id BIGINT NOT NULL,
    expires_at TIMESTAMPTZ NOT NULL
);

CREATE TABLE IF NOT EXISTS temp_roles (
    id BIGSERIAL PRIMARY KEY,
    guild_id BIGINT NOT NULL,
    user_id BIGINT NOT NULL,
    role_id BIGINT NOT NULL,
    expires_at TIMESTAMPTZ NOT NULL,
    active BOOLEAN NOT NULL DEFAULT TRUE
);

CREATE INDEX IF NOT EXISTS idx_temp_roles_due ON temp_roles (active, expires_at);

CREATE TABLE IF NOT EXISTS automod_rules (
    guild_id BIGINT PRIMARY KEY,
    enabled BOOLEAN NOT NULL DEFAULT FALSE,
    blocked_words TEXT NOT NULL DEFAULT '',
    allowed_words TEXT NOT NULL DEFAULT '',
    block_invites BOOLEAN NOT NULL DEFAULT FALSE,
    block_links BOOLEAN NOT NULL DEFAULT FALSE,
    max_mentions SMALLINT NOT NULL DEFAULT 5,
    max_caps_pct SMALLINT NOT NULL DEFAULT 75,
    spam_msgs SMALLINT NOT NULL DEFAULT 5,
    spam_secs SMALLINT NOT NULL DEFAULT 5,
    raid_mode BOOLEAN NOT NULL DEFAULT FALSE,
    punishment VARCHAR(16) NOT NULL DEFAULT 'delete'
);

CREATE TABLE IF NOT EXISTS role_menus (
    id BIGSERIAL PRIMARY KEY,
    guild_id BIGINT NOT NULL,
    channel_id BIGINT NOT NULL,
    message_id BIGINT NOT NULL,
    role_id BIGINT NOT NULL
);

CREATE TABLE IF NOT EXISTS role_requests (
    id BIGSERIAL PRIMARY KEY,
    guild_id BIGINT NOT NULL,
    user_id BIGINT NOT NULL,
    role_id BIGINT NOT NULL,
    status VARCHAR(16) NOT NULL DEFAULT 'pending',
    reviewed_by BIGINT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE TABLE IF NOT EXISTS tickets (
    id BIGSERIAL PRIMARY KEY,
    guild_id BIGINT NOT NULL,
    channel_id BIGINT NOT NULL,
    author_id BIGINT NOT NULL,
    claimed_by BIGINT NULL,
    category VARCHAR(64) NOT NULL DEFAULT 'general',
    status VARCHAR(16) NOT NULL DEFAULT 'open',
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

CREATE TABLE IF NOT EXISTS giveaways (
    id BIGSERIAL PRIMARY KEY,
    guild_id BIGINT NOT NULL,
    channel_id BIGINT NOT NULL,
    message_id BIGINT NULL,
    prize TEXT NOT NULL,
    winners_count INT NOT NULL DEFAULT 1,
    ends_at TIMESTAMPTZ NOT NULL,
    req_role_id BIGINT NULL,
    req_min_msgs INT NOT NULL DEFAULT 0,
    req_min_level INT NOT NULL DEFAULT 0,
    ended BOOLEAN NOT NULL DEFAULT FALSE
);

CREATE TABLE IF NOT EXISTS voice_configs (
    guild_id BIGINT PRIMARY KEY,
    hub_channel_id BIGINT NULL,
    name_template VARCHAR(100) NOT NULL DEFAULT 'Sala de {usuario}',
    user_limit SMALLINT NOT NULL DEFAULT 0
);

CREATE TABLE IF NOT EXISTS temp_voice_channels (
    channel_id BIGINT PRIMARY KEY,
    guild_id BIGINT NOT NULL,
    owner_id BIGINT NOT NULL,
    locked BOOLEAN NOT NULL DEFAULT FALSE
);

CREATE TABLE IF NOT EXISTS reminders (
    id BIGSERIAL PRIMARY KEY,
    guild_id BIGINT NULL,
    channel_id BIGINT NOT NULL,
    user_id BIGINT NOT NULL,
    message TEXT NOT NULL,
    remind_at TIMESTAMPTZ NOT NULL,
    delivered BOOLEAN NOT NULL DEFAULT FALSE
);

CREATE TABLE IF NOT EXISTS custom_texts (
    guild_id BIGINT NOT NULL,
    text_key VARCHAR(64) NOT NULL,
    custom_value TEXT NOT NULL,
    PRIMARY KEY (guild_id, text_key)
);

CREATE TABLE IF NOT EXISTS scheduled_messages (
    id BIGSERIAL PRIMARY KEY,
    guild_id BIGINT NOT NULL,
    channel_id BIGINT NOT NULL,
    cron_or_interval VARCHAR(32) NOT NULL,
    content TEXT NOT NULL,
    enabled BOOLEAN NOT NULL DEFAULT TRUE
);

CREATE TABLE IF NOT EXISTS blacklist (
    guild_id BIGINT NOT NULL,
    target_type VARCHAR(16) NOT NULL,
    target_id BIGINT NOT NULL,
    PRIMARY KEY (guild_id, target_type, target_id)
);

CREATE TABLE IF NOT EXISTS user_stats (
    guild_id BIGINT NOT NULL,
    user_id BIGINT NOT NULL,
    messages_count BIGINT NOT NULL DEFAULT 0,
    xp BIGINT NOT NULL DEFAULT 0,
    level INT NOT NULL DEFAULT 1,
    balance BIGINT NOT NULL DEFAULT 0,
    last_daily TIMESTAMPTZ NULL,
    PRIMARY KEY (guild_id, user_id)
);

CREATE TABLE IF NOT EXISTS shop_items (
    id BIGSERIAL PRIMARY KEY,
    guild_id BIGINT NOT NULL,
    name VARCHAR(64) NOT NULL,
    price BIGINT NOT NULL,
    role_id BIGINT NULL
);

CREATE TABLE IF NOT EXISTS user_inventory (
    guild_id BIGINT NOT NULL,
    user_id BIGINT NOT NULL,
    item_id BIGINT NOT NULL,
    quantity INT NOT NULL DEFAULT 1,
    PRIMARY KEY (guild_id, user_id, item_id)
);

CREATE TABLE IF NOT EXISTS level_roles (
    guild_id BIGINT NOT NULL,
    level INT NOT NULL,
    role_id BIGINT NOT NULL,
    PRIMARY KEY (guild_id, level)
);

CREATE TABLE IF NOT EXISTS audit_log (
    id BIGSERIAL PRIMARY KEY,
    guild_id BIGINT NOT NULL,
    actor_id BIGINT NOT NULL,
    target_id BIGINT NULL,
    action VARCHAR(64) NOT NULL,
    details TEXT NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);
