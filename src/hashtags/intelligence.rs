use serde::Serialize;
use std::collections::{HashMap, HashSet};
use unicode_normalization::{char::canonical_combining_class, UnicodeNormalization};

const TOPICS: &[(&str, &[&str])] = &[
    (
        "Review",
        &["review", "riviu", "unbox", "danhgia", "trainghiem"],
    ),
    (
        "Gia dụng",
        &["giadung", "nhabep", "dodung", "nhacua", "meovatgiadinh"],
    ),
    (
        "TikTok Shop",
        &[
            "tiktokshop",
            "affiliate",
            "sanphamhot",
            "musthave",
            "tiktokmademebuyit",
        ],
    ),
    (
        "Crypto",
        &[
            "crypto",
            "bitcoin",
            "btc",
            "ethereum",
            "eth",
            "altcoin",
            "blockchain",
        ],
    ),
    (
        "Tài chính",
        &[
            "taichinh",
            "forex",
            "chungkhoan",
            "vnindex",
            "xauusd",
            "dautu",
        ],
    ),
    (
        "Làm đẹp",
        &["lamdep", "beauty", "skincare", "makeup", "mypham"],
    ),
    ("Thời trang", &["thoitrang", "fashion", "outfit", "phukien"]),
    ("Ẩm thực", &["amthuc", "food", "anuong", "monngon", "nauan"]),
    (
        "Công nghệ",
        &["congnghe", "technology", "tech", "gadget", "smartphone"],
    ),
    ("Du lịch", &["dulich", "travel", "checkin", "khampha"]),
];

#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct Analysis {
    pub new: Vec<String>,
    pub repeated: Vec<String>,
    pub topics: Vec<&'static str>,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct HashtagCount {
    pub hashtag: String,
    pub post_count: usize,
}

pub(crate) fn normalize(tags: &[String]) -> Vec<String> {
    let mut seen = HashSet::new();
    tags.iter()
        .map(|value| value.trim().trim_start_matches('#').to_lowercase())
        .filter(|tag| !tag.is_empty() && seen.insert(tag.clone()))
        .collect()
}

fn plain(value: &str) -> String {
    value
        .to_lowercase()
        .nfkd()
        .filter(|&ch| canonical_combining_class(ch) == 0)
        .collect()
}

pub fn analyze(tags: &[String], history: &[Vec<String>], description: &str) -> Analysis {
    let current = normalize(tags);
    let historical: HashSet<_> = history.iter().flat_map(|post| normalize(post)).collect();
    let normalized: Vec<_> = current.iter().map(|tag| plain(tag)).collect();
    let description = plain(description);
    let text_tokens: HashSet<_> = description
        .split(|ch: char| !ch.is_ascii_alphanumeric())
        .collect();
    let topics = TOPICS
        .iter()
        .filter_map(|(topic, keywords)| {
            keywords
                .iter()
                .any(|keyword| {
                    text_tokens.contains(keyword)
                        || normalized.iter().any(|tag| {
                            tag == keyword || (keyword.len() >= 4 && tag.contains(keyword))
                        })
                })
                .then_some(*topic)
        })
        .collect();
    let (repeated, new) = current
        .into_iter()
        .partition(|tag| historical.contains(tag));
    Analysis {
        new,
        repeated,
        topics,
    }
}

pub fn top_hashtags(posts: &[Vec<String>], limit: usize) -> Vec<HashtagCount> {
    let mut rows: Vec<HashtagCount> = Vec::new();
    let mut positions = HashMap::new();
    for tag in posts.iter().flat_map(|post| normalize(post)) {
        let index = *positions.entry(tag.clone()).or_insert(rows.len());
        if index == rows.len() {
            rows.push(HashtagCount {
                hashtag: tag,
                post_count: 1,
            });
        } else {
            rows[index].post_count += 1;
        }
    }
    rows.sort_by_key(|row| std::cmp::Reverse(row.post_count));
    rows.truncate(limit.max(1));
    rows
}
