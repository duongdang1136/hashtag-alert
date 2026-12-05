-- TikTok Hashtag Alert Bot - Database Schema
-- Run this in Supabase SQL Editor

-- Table: tracked_creators
-- Stores TikTok creators being monitored
CREATE TABLE IF NOT EXISTS tracked_creators (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    tiktok_username TEXT NOT NULL UNIQUE,
    tiktok_user_id TEXT,
    added_by_telegram_user BIGINT NOT NULL,
    created_at TIMESTAMP WITH TIME ZONE DEFAULT NOW(),
    is_active BOOLEAN DEFAULT TRUE,
    last_check_at TIMESTAMP WITH TIME ZONE,
    last_success_at TIMESTAMP WITH TIME ZONE,
    last_check_status TEXT DEFAULT 'pending',
    last_error TEXT
);

-- Index for faster lookups
CREATE INDEX IF NOT EXISTS idx_tracked_creators_username ON tracked_creators(tiktok_username);
CREATE INDEX IF NOT EXISTS idx_tracked_creators_active ON tracked_creators(is_active) WHERE is_active = TRUE;

-- Table: posts
-- Stores historical posts to prevent duplicate alerts
CREATE TABLE IF NOT EXISTS posts (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    creator_id UUID REFERENCES tracked_creators(id) ON DELETE CASCADE,
    tiktok_post_id TEXT NOT NULL UNIQUE,
    post_url TEXT NOT NULL,
    description TEXT,
    hashtags TEXT[] DEFAULT '{}',
    created_at TIMESTAMP WITH TIME ZONE,
    scraped_at TIMESTAMP WITH TIME ZONE DEFAULT NOW()
);

-- Indexes for faster queries
CREATE INDEX IF NOT EXISTS idx_posts_creator_id ON posts(creator_id);
CREATE INDEX IF NOT EXISTS idx_posts_tiktok_post_id ON posts(tiktok_post_id);
CREATE INDEX IF NOT EXISTS idx_posts_scraped_at ON posts(scraped_at DESC);

-- Table: bot_users
-- Stores Telegram users subscribed to alerts
CREATE TABLE IF NOT EXISTS bot_users (
    telegram_user_id BIGINT PRIMARY KEY,
    username TEXT,
    first_name TEXT,
    subscribed_at TIMESTAMP WITH TIME ZONE DEFAULT NOW(),
    is_active BOOLEAN DEFAULT TRUE
);

-- Index for active users
CREATE INDEX IF NOT EXISTS idx_bot_users_active ON bot_users(is_active) WHERE is_active = TRUE;

-- Table: creator_subscriptions
-- A creator is scraped once and can be followed by many Telegram users.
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

CREATE INDEX IF NOT EXISTS idx_creator_subscriptions_user
    ON creator_subscriptions(telegram_user_id) WHERE is_active = TRUE;
CREATE INDEX IF NOT EXISTS idx_creator_subscriptions_creator
    ON creator_subscriptions(creator_id) WHERE is_active = TRUE;

INSERT INTO bot_users (telegram_user_id, is_active)
SELECT DISTINCT added_by_telegram_user, TRUE
FROM tracked_creators
ON CONFLICT (telegram_user_id) DO NOTHING;

-- Deduplicates rolling hashtag-cluster alerts at 3 and 5 creators.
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

-- View: creator_stats
-- Helpful view for monitoring
CREATE OR REPLACE VIEW creator_stats AS
SELECT 
    tc.tiktok_username,
    tc.added_by_telegram_user,
    tc.created_at,
    COUNT(p.id) as total_posts,
    MAX(p.created_at) as latest_post_date
FROM tracked_creators tc
LEFT JOIN posts p ON tc.id = p.creator_id
WHERE tc.is_active = TRUE
GROUP BY tc.id, tc.tiktok_username, tc.added_by_telegram_user, tc.created_at
ORDER BY latest_post_date DESC NULLS LAST;
