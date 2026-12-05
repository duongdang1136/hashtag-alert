use crate::{
    config::Settings,
    database::{post_tags, DatabaseError, Supabase},
    hashtags::analyze,
    telegram::{cluster_text, post_text, split_message, Telegram},
    tiktok::{Post, Scraper},
};
use chrono::{DateTime, TimeDelta, Utc};
use serde_json::{json, Value};
use std::{
    collections::{BTreeSet, HashSet},
    error::Error,
    thread,
    time::Duration,
};

pub struct Monitor<'a> {
    pub settings: &'a Settings,
    pub db: &'a Supabase,
    pub scraper: &'a Scraper,
    pub telegram: &'a Telegram,
}

impl Monitor<'_> {
    pub fn check_all_until(&self, stopped: impl Fn() -> bool) -> Result<usize, DatabaseError> {
        let creators = self.db.tracked_creators(None)?;
        let mut changed = BTreeSet::new();
        let mut added = 0;
        for (index, creator) in creators.iter().enumerate() {
            if stopped() {
                return Ok(added);
            }
            if index > 0 {
                thread::sleep(self.settings.tiktok_request_delay);
            }
            let (Some(id), Some(username)) =
                (creator["id"].as_str(), creator["tiktok_username"].as_str())
            else {
                log::warn!("Skipping creator row with missing ID or username");
                continue;
            };
            match self.check_creator(id, username, &mut changed) {
                Ok(count) => added += count,
                Err(error) => {
                    log::warn!("Creator check failed: {error}");
                    if let Err(status_error) =
                        self.db
                            .update_check_status(id, "error", Some(&error.to_string()))
                    {
                        log::warn!("Could not record creator check status: {status_error}");
                    }
                }
            }
        }
        if !changed.is_empty() && !stopped() {
            self.send_clusters(&changed.into_iter().collect::<Vec<_>>())?;
        }
        Ok(added)
    }

    fn check_creator(
        &self,
        id: &str,
        username: &str,
        changed: &mut BTreeSet<String>,
    ) -> Result<usize, Box<dyn Error>> {
        let history = self.db.creator_posts(id, 50)?;
        let seen: HashSet<_> = history
            .iter()
            .filter_map(|row| row["tiktok_post_id"].as_str())
            .collect();
        let history_tags: Vec<_> = history.iter().map(post_tags).collect();
        let posts = self
            .scraper
            .profile_posts(username, self.settings.max_posts_per_check)?;
        self.db.update_check_status(id, "active", None)?;
        let mut added = 0;
        for post in posts
            .into_iter()
            .filter(|post| !seen.contains(post.id.as_str()))
        {
            if !self.db.add_post(json!({
                "creator_id":id, "tiktok_post_id":post.id, "post_url":post.url,
                "description":post.description, "hashtags":post.hashtags, "created_at":post.created_at
            }))? {
                continue;
            }
            added += 1;
            if eligible(
                &post,
                Utc::now(),
                self.settings.monitor_interval,
                self.settings.alert_only_recent_posts,
            ) {
                changed.extend(post.hashtags.iter().cloned());
                match self.db.subscribers(username) {
                    Ok(subscribers) => self.send_post(&post, &history_tags, &subscribers),
                    Err(error) => log::warn!("Could not look up post subscribers: {error}"),
                }
            }
        }
        Ok(added)
    }

    fn send_post(&self, post: &Post, history_tags: &[Vec<String>], subscribers: &[Value]) {
        let insights = analyze(&post.hashtags, history_tags, &post.description);
        for subscriber in subscribers {
            let Some(id) = subscriber["telegram_user_id"].as_i64() else {
                continue;
            };
            let text = post_text(post, &insights, subscriber["display_name"].as_str());
            for part in split_message(&text) {
                if let Err(error) = self.telegram.send_text(id, part, true) {
                    log::warn!("Could not send post alert: {error}");
                    break;
                }
            }
        }
    }

    fn send_clusters(&self, tags: &[String]) -> Result<(), DatabaseError> {
        for cluster in self.db.recent_hashtag_clusters(tags, 24)? {
            let creator_ids: Vec<_> = cluster.creator_ids.iter().map(String::as_str).collect();
            let threshold = if cluster.creator_count >= 5 { 5 } else { 3 };
            let recipients = self.db.subscriber_ids(&creator_ids)?;
            if recipients.is_empty()
                || !self.db.claim_hashtag_cluster_alert(
                    &cluster.hashtag,
                    threshold,
                    cluster.creator_count,
                )?
            {
                continue;
            }
            let text = cluster_text(&cluster);
            for recipient in recipients {
                for part in split_message(&text) {
                    if let Err(error) = self.telegram.send_text(recipient, part, false) {
                        log::warn!("Could not send hashtag cluster alert: {error}");
                        break;
                    }
                }
            }
        }
        Ok(())
    }
}

fn eligible(post: &Post, now: DateTime<Utc>, interval: Duration, only_recent: bool) -> bool {
    if !only_recent {
        return true;
    }
    let oldest = TimeDelta::from_std(interval.saturating_mul(2))
        .ok()
        .and_then(|age| now.checked_sub_signed(age));
    match (post.created_at, oldest) {
        (Some(created), Some(oldest)) => created >= oldest,
        _ => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notifications_include_the_boundary_and_allow_unknown_timestamps() {
        let now: DateTime<Utc> = "2026-12-05T00:20:00Z".parse().unwrap();
        let mut post: Post = serde_json::from_value(json!({
            "id":"1","description":"","url":"","hashtags":[],"author":"demo",
            "created_at":"2026-12-05T00:00:00Z"
        }))
        .unwrap();
        let interval = Duration::from_secs(600);
        assert!(eligible(&post, now, interval, true));
        assert!(!eligible(
            &post,
            now + TimeDelta::seconds(1),
            interval,
            true
        ));
        assert!(eligible(&post, now + TimeDelta::days(1), interval, false));
        post.created_at = None;
        assert!(eligible(&post, now, interval, true));
    }
}
