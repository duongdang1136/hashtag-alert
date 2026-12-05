-- Multi-user subscriptions, creator health and hashtag cluster deduplication.
-- Run once in the Supabase SQL Editor before enabling the updated service.

ALTER TABLE tracked_creators
    ADD COLUMN IF NOT EXISTS last_check_at TIMESTAMP WITH TIME ZONE,
    ADD COLUMN IF NOT EXISTS last_success_at TIMESTAMP WITH TIME ZONE,
    ADD COLUMN IF NOT EXISTS last_check_status TEXT DEFAULT 'pending',
    ADD COLUMN IF NOT EXISTS last_error TEXT;

CREATE TABLE IF NOT EXISTS creator_subscriptions (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    creator_id UUID NOT NULL REFERENCES tracked_creators(id) ON DELETE CASCADE,
    telegram_user_id BIGINT NOT NULL REFERENCES bot_users(telegram_user_id) ON DELETE CASCADE,
    display_name TEXT,
    is_active BOOLEAN NOT NULL DEFAULT TRUE,
    created_at TIMESTAMP WITH TIME ZONE NOT NULL DEFAULT NOW(),
    updated_at TIMESTAMP WITH TIME ZONE NOT NULL DEFAULT NOW(),
    UNIQUE (creator_id, telegram_user_id)
);

ALTER TABLE creator_subscriptions
    ADD COLUMN IF NOT EXISTS display_name TEXT;

CREATE INDEX IF NOT EXISTS idx_creator_subscriptions_user
    ON creator_subscriptions(telegram_user_id) WHERE is_active = TRUE;
CREATE INDEX IF NOT EXISTS idx_creator_subscriptions_creator
    ON creator_subscriptions(creator_id) WHERE is_active = TRUE;

-- Older creator rows may predate /start registration in bot_users.
INSERT INTO bot_users (telegram_user_id, is_active)
SELECT DISTINCT added_by_telegram_user, TRUE
FROM tracked_creators
ON CONFLICT (telegram_user_id) DO NOTHING;

-- Preserve every existing owner as the first subscription.
INSERT INTO creator_subscriptions (creator_id, telegram_user_id, is_active)
SELECT id, added_by_telegram_user, is_active
FROM tracked_creators
ON CONFLICT (creator_id, telegram_user_id)
DO UPDATE SET is_active = EXCLUDED.is_active, updated_at = NOW();

CREATE TABLE IF NOT EXISTS hashtag_cluster_alerts (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    hashtag TEXT NOT NULL,
    window_key DATE NOT NULL,
    threshold SMALLINT NOT NULL CHECK (threshold IN (3, 5)),
    creator_count SMALLINT NOT NULL,
    created_at TIMESTAMP WITH TIME ZONE NOT NULL DEFAULT NOW(),
    UNIQUE (hashtag, window_key, threshold)
);

CREATE INDEX IF NOT EXISTS idx_hashtag_cluster_alerts_created
    ON hashtag_cluster_alerts(created_at DESC);
