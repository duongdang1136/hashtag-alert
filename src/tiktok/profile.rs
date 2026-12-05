use super::ORIGIN;
use chrono::{DateTime, Utc};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{collections::HashSet, sync::LazyLock};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Post {
    pub id: String,
    pub description: String,
    pub url: String,
    pub created_at: Option<DateTime<Utc>>,
    pub hashtags: Vec<String>,
    pub author: String,
}

pub fn extract_hashtags(text: &str) -> Vec<String> {
    static HASHTAG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"#([\p{L}\p{N}_]+)").unwrap());
    let mut seen = HashSet::new();
    HASHTAG
        .captures_iter(text)
        .filter_map(|capture| {
            let tag = capture.get(1)?.as_str();
            seen.insert(tag.to_lowercase()).then(|| tag.into())
        })
        .collect()
}

pub fn parse_entries(info: &Value, username: &str, count: usize) -> Vec<Post> {
    array(&info["entries"])
        .iter()
        .filter_map(|entry| parse_post(entry, username))
        .take(count)
        .collect()
}

fn parse_post(entry: &Value, username: &str) -> Option<Post> {
    let id = entry["id"]
        .as_str()
        .filter(|id| !id.is_empty() && id.bytes().all(|ch| ch.is_ascii_digit()))?;
    let description = ["description", "desc", "title"]
        .iter()
        .find_map(|field| entry[field].as_str().filter(|s| !s.is_empty()))
        .unwrap_or_default();
    let timestamp = ["timestamp", "createTime"].iter().find_map(|field| {
        entry[field]
            .as_i64()
            .or_else(|| entry[field].as_str()?.parse().ok())
    });
    let created_at = match timestamp {
        Some(seconds) if seconds != 0 => Some(DateTime::from_timestamp(seconds, 0)?),
        _ => None,
    };
    let url = ["url", "webpage_url"]
        .iter()
        .find_map(|field| entry[field].as_str().filter(|value| !value.is_empty()))
        .map_or_else(|| format!("{ORIGIN}/@{username}/video/{id}"), str::to_owned);
    Some(Post {
        id: id.into(),
        description: description.into(),
        url,
        created_at,
        hashtags: extract_hashtags(description),
        author: username.into(),
    })
}

pub(super) struct Entry {
    pub post: Post,
    pub complete: bool,
}

fn array(value: &Value) -> &[Value] {
    value.as_array().map(Vec::as_slice).unwrap_or_default()
}

fn embedded(page: &str) -> impl Iterator<Item = Value> + '_ {
    static SCRIPT: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?is)<script\b([^>]*)>(.*?)</script\s*>").unwrap());
    static ID: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
        r#"(?i)\bid\s*=\s*["'](?:__UNIVERSAL_DATA_FOR_REHYDRATION__|SIGI_STATE|__FRONTITY_CONNECT_STATE__)["']"#,
    ).unwrap()
    });
    SCRIPT.captures_iter(page).filter_map(|capture| {
        ID.is_match(capture.get(1)?.as_str()).then_some(())?;
        serde_json::from_str(capture.get(2)?.as_str().trim()).ok()
    })
}

pub(super) fn profile_entries(page: &str, username: &str) -> Vec<Entry> {
    let mut seen = HashSet::new();
    let mut output = Vec::new();
    for data in embedded(page) {
        let scope = &data["__DEFAULT_SCOPE__"];
        let embed = format!("/embed/@{username}");
        let profile = array(&scope["webapp.user-post"]["itemList"]);
        let preview = array(&data["source"]["data"][embed]["videoList"]);
        let item_module = &data["ItemModule"];
        let mut sigi: Vec<_> = array(&data["ItemList"]["user-post"]["list"])
            .iter()
            .filter_map(|id| item_module.get(id.as_str()?))
            .collect();
        if sigi.is_empty() {
            sigi.extend(
                item_module
                    .as_object()
                    .into_iter()
                    .flat_map(|items| items.values()),
            );
            sigi.sort_by_key(|item| {
                std::cmp::Reverse(item["id"].as_str().and_then(|id| id.parse::<u64>().ok()))
            });
        }
        for (entry, is_preview) in profile
            .iter()
            .chain(sigi)
            .map(|entry| (entry, false))
            .chain(preview.iter().map(|entry| (entry, true)))
        {
            let author = entry["author"]["uniqueId"]
                .as_str()
                .or_else(|| entry["author"].as_str())
                .or_else(|| entry["authorUniqueId"].as_str());
            if entry["privateItem"].as_bool() == Some(true)
                || author.is_some_and(|author| !author.eq_ignore_ascii_case(username))
            {
                continue;
            }
            if let Some(mut post) =
                parse_post(entry, username).filter(|post| seen.insert(post.id.clone()))
            {
                post.url = format!("{ORIGIN}/@{username}/video/{}", post.id);
                if is_preview && author.is_some() && post.created_at.is_none() {
                    // TikTok video IDs store the Unix timestamp in their upper 32 bits.
                    post.created_at = post
                        .id
                        .parse::<u64>()
                        .ok()
                        .and_then(|id| DateTime::from_timestamp((id >> 32) as i64, 0))
                        .filter(|date| {
                            date.timestamp() >= 1_451_606_400
                                && *date <= Utc::now() + chrono::Duration::days(1)
                        });
                }
                output.push(Entry {
                    complete: post.created_at.is_some()
                        && (entry["desc"].is_string() || entry["description"].is_string()),
                    post,
                });
            }
        }
    }
    static LINKS: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#"(?i)\bhref\s*=\s*["'](?:https://www\.tiktok\.com)?/@([a-z0-9_.]+)/video/([0-9]+)(?:[/?#][^"']*)?["']"#).unwrap()
    });
    for link in LINKS.captures_iter(page) {
        if !link[1].eq_ignore_ascii_case(username) || !seen.insert(link[2].to_owned()) {
            continue;
        }
        if let Some(post) = parse_post(&serde_json::json!({"id":&link[2]}), username) {
            output.push(Entry {
                post,
                complete: false,
            });
        }
    }
    output
}

pub(super) fn video_details(page: &str, username: &str, id: &str) -> Option<Post> {
    for data in embedded(page) {
        for item in [
            &data["__DEFAULT_SCOPE__"]["webapp.video-detail"]["itemInfo"]["itemStruct"],
            &data["ItemModule"][id],
        ] {
            if item["id"].as_str() == Some(id) {
                let mut post = parse_post(item, username)?;
                post.url = format!("{ORIGIN}/@{username}/video/{id}");
                return Some(post);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profile_preserves_list_order_and_excludes_other_creators() {
        let page = r##"<script id="SIGI_STATE" type="application/json">{
          "ItemList":{"user-post":{"list":["19","22","23"]}},
          "ItemModule":{
            "19":{"id":"19","author":"demo","desc":"#Food","createTime":1733270400},
            "22":{"id":"22","author":"demo","desc":"#Tech","createTime":1733270401},
            "23":{"id":"23","author":"other","desc":"#Viral","createTime":1733270401}
          }
        }</script>
        <a href="/@demo/video/22">duplicate</a>
        <a href="/@demo/video/25">missing metadata</a>"##;
        let entries = profile_entries(page, "demo");
        assert_eq!(
            entries
                .iter()
                .map(|entry| entry.post.id.as_str())
                .collect::<Vec<_>>(),
            ["19", "22", "25"]
        );
        assert_eq!(entries[0].post.hashtags, ["Food"]);
        assert!(entries[0].complete);
        assert!(!entries[2].complete);
    }
}
