use super::{equals, field, id_list, DatabaseError, Supabase};
use crate::hashtags::{normalize, top_hashtags, HashtagCount};
use chrono::{DateTime, Duration, NaiveDateTime, Utc};
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap};

const GENERIC_TAGS: &[&str] = &[
    "fyp",
    "foryou",
    "foryoupage",
    "viral",
    "tiktok",
    "xuhuong",
    "trending",
];

#[derive(Debug, Serialize)]
pub struct HashtagStats {
    pub creator: Value,
    pub days: i64,
    pub post_count: usize,
    pub hashtags: Vec<HashtagCount>,
}

#[derive(Debug, Serialize)]
pub struct HashtagCluster {
    pub hashtag: String,
    pub creator_ids: Vec<String>,
    pub creators: Vec<String>,
    pub creator_count: usize,
    pub hours: i64,
}

impl Supabase {
    pub fn creator_hashtag_stats(
        &self,
        username: &str,
        days: i64,
        limit: usize,
    ) -> Result<Option<HashtagStats>, DatabaseError> {
        let Some(creator) = self.tracked_creator(username)? else {
            return Ok(None);
        };
        let since = since(Duration::try_days(days))?;
        let posts = self.read(
            "posts",
            &[
                ("select", "hashtags,scraped_at,created_at"),
                ("creator_id", &equals(field(&creator, "id")?)),
                ("order", "scraped_at.desc"),
                ("limit", "1000"),
            ],
        )?;
        let tags: Vec<_> = posts
            .iter()
            .filter(|post| is_recent(post, since))
            .map(post_tags)
            .collect();
        Ok(Some(HashtagStats {
            creator,
            days,
            post_count: tags.len(),
            hashtags: top_hashtags(&tags, limit),
        }))
    }

    pub fn recent_hashtag_clusters(
        &self,
        hashtags: &[String],
        hours: i64,
    ) -> Result<Vec<HashtagCluster>, DatabaseError> {
        let requested: BTreeSet<_> = normalize(hashtags)
            .into_iter()
            .filter(|tag| !GENERIC_TAGS.contains(&tag.as_str()))
            .collect();
        if requested.is_empty() {
            return Ok(Vec::new());
        }
        let since = since(Duration::try_hours(hours))?;
        let posts = self.read(
            "posts",
            &[
                ("select", "creator_id,hashtags,scraped_at,created_at"),
                ("order", "scraped_at.desc"),
                ("limit", "5000"),
            ],
        )?;
        let grouped = group_creators(&posts, &requested, since);
        if grouped.is_empty() {
            return Ok(Vec::new());
        }
        let ids: BTreeSet<_> = grouped
            .values()
            .flat_map(|ids| ids.iter().map(String::as_str))
            .collect();
        let ids: Vec<_> = ids.into_iter().collect();
        let creators = self.read(
            "tracked_creators",
            &[("select", "id,tiktok_username"), ("id", &id_list(&ids)?)],
        )?;
        let names: HashMap<_, _> = creators
            .iter()
            .filter_map(|row| Some((row["id"].as_str()?, row["tiktok_username"].as_str()?)))
            .collect();
        let mut clusters: Vec<_> = grouped
            .into_iter()
            .map(|(hashtag, ids)| {
                let creators = ids
                    .iter()
                    .filter_map(|id| names.get(id.as_str()).map(|name| name.to_string()))
                    .collect();
                HashtagCluster {
                    hashtag,
                    creator_count: ids.len(),
                    creator_ids: ids.into_iter().collect(),
                    creators,
                    hours,
                }
            })
            .collect();
        clusters.sort_by(|a, b| {
            b.creator_count
                .cmp(&a.creator_count)
                .then_with(|| a.hashtag.cmp(&b.hashtag))
        });
        Ok(clusters)
    }

    pub fn claim_hashtag_cluster_alert(
        &self,
        hashtag: &str,
        threshold: usize,
        creator_count: usize,
    ) -> Result<bool, DatabaseError> {
        match self.write(
            "POST",
            "hashtag_cluster_alerts",
            &[("on_conflict", "hashtag,window_key,threshold")],
            json!({
                "hashtag": hashtag.to_lowercase(),
                "window_key": Utc::now().date_naive().to_string(),
                "threshold": if threshold >= 5 { 5 } else { 3 },
                "creator_count": creator_count,
            }),
            Some("ignore-duplicates"),
        ) {
            Ok(rows) => Ok(!rows.is_empty()),
            Err(DatabaseError::Http {
                code: Some(code), ..
            }) if matches!(code.as_str(), "PGRST205" | "42P01") => Ok(false),
            Err(error) => Err(error),
        }
    }
}

fn since(duration: Option<Duration>) -> Result<DateTime<Utc>, DatabaseError> {
    duration
        .and_then(|duration| Utc::now().checked_sub_signed(duration))
        .ok_or(DatabaseError::InvalidWindow)
}

fn is_recent(post: &Value, since: DateTime<Utc>) -> bool {
    let Some(value) = post["created_at"]
        .as_str()
        .filter(|value| !value.is_empty())
        .or_else(|| post["scraped_at"].as_str())
    else {
        return false;
    };
    DateTime::parse_from_rfc3339(value)
        .map(|timestamp| timestamp.to_utc())
        .or_else(|_| {
            NaiveDateTime::parse_from_str(value, "%Y-%m-%dT%H:%M:%S%.f")
                .map(|value| value.and_utc())
        })
        .is_ok_and(|timestamp| timestamp >= since)
}

pub(crate) fn post_tags(post: &Value) -> Vec<String> {
    post["hashtags"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|value| value.as_str().map(str::to_owned))
        .collect()
}

fn group_creators(
    posts: &[Value],
    requested: &BTreeSet<String>,
    since: DateTime<Utc>,
) -> BTreeMap<String, BTreeSet<String>> {
    let mut grouped = BTreeMap::<String, BTreeSet<String>>::new();
    for post in posts.iter().filter(|row| is_recent(row, since)) {
        let Some(creator) = post["creator_id"].as_str().filter(|id| !id.is_empty()) else {
            continue;
        };
        for tag in normalize(&post_tags(post))
            .into_iter()
            .filter(|tag| requested.contains(tag))
        {
            grouped.entry(tag).or_default().insert(creator.into());
        }
    }
    grouped.retain(|_, creators| creators.len() >= 3);
    grouped
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cluster_counts_distinct_creators_and_keeps_the_window_boundary() {
        let since = "2026-12-04T00:00:00Z".parse().unwrap();
        let posts = [
            json!({"creator_id":"a","hashtags":["#Review","review"],"created_at":"2026-12-04T00:00:00Z"}),
            json!({"creator_id":"a","hashtags":["review"],"scraped_at":"2026-12-04T01:00:00Z"}),
            json!({"creator_id":"b","hashtags":["Review"],"created_at":null,"scraped_at":"2026-12-04T02:00:00"}),
            json!({"creator_id":"c","hashtags":["review"],"created_at":"2026-12-04T09:00:00+07:00"}),
            json!({"creator_id":"d","hashtags":["review"],"created_at":"2026-12-03T23:59:59Z","scraped_at":"2026-12-04T03:00:00Z"}),
        ];
        let grouped = group_creators(&posts, &BTreeSet::from(["review".into()]), since);
        assert_eq!(
            grouped["review"],
            BTreeSet::from(["a".into(), "b".into(), "c".into()])
        );
    }
}
