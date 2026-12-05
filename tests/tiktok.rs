use hashtag_alert::tiktok::{parse_entries, Scraper};
use serde_json::Value;

#[test]
fn normalizes_post_metadata_like_the_python_scraper() {
    let cases: Vec<Value> =
        serde_json::from_str(include_str!("fixtures/tiktok-entries.json")).unwrap();
    for case in cases {
        let count = case["count"].as_u64().unwrap() as usize;
        let posts = parse_entries(&case["info"], "demo", count);
        assert_eq!(serde_json::to_value(posts).unwrap(), case["expected"]);
    }
}

#[test]
#[ignore = "requires network access to TikTok"]
fn reads_public_profile_with_native_scraper() {
    for username in ["tatemcrae", "khaby.lame", "meme"] {
        let posts = Scraper::default()
            .profile_posts(username, 5)
            .unwrap_or_else(|error| panic!("{username}: {error}"));
        assert_eq!(posts.len(), 5, "{username}");
        assert!(posts
            .iter()
            .all(|post| post.created_at.is_some() && post.author == username));
    }
}
