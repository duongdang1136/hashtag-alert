use crate::{database::HashtagCluster, hashtags::Analysis, tiktok::Post};

pub fn post_text(post: &Post, insights: &Analysis, display_name: Option<&str>) -> String {
    let mut first = format!("🔔 Bài viết mới từ @{}", post.author);
    if let Some(name) = display_name.map(str::trim).filter(|name| !name.is_empty()) {
        first.push(' ');
        first.push_str(name);
    }
    let mut sections = vec![first];
    let description = post.description.trim();
    if !description.is_empty() {
        sections.push(description.to_owned());
    }
    for (title, tags) in [
        ("Hashtag mới", &insights.new),
        ("Hashtag lặp lại", &insights.repeated),
    ] {
        if !tags.is_empty() {
            let tags = tags
                .iter()
                .map(|tag| format!("#{tag}"))
                .collect::<Vec<_>>()
                .join("  ");
            sections.push(format!("{title}\n{tags}"));
        }
    }
    if !insights.topics.is_empty() {
        sections.push(format!("Chủ đề\n{}", insights.topics.join(" · ")));
    }
    if !post.url.is_empty() {
        sections.push(format!("Xem bài viết: {}", post.url));
    }
    sections.join("\n\n")
}

pub fn cluster_text(cluster: &HashtagCluster) -> String {
    let creators = cluster
        .creators
        .iter()
        .map(|name| format!("@{name}"))
        .collect::<Vec<_>>()
        .join(" · ");
    format!(
        "Hashtag đang được nhiều TikToker cùng dùng\n\n#{}\n{} TikToker trong {} giờ\n{creators}",
        cluster.hashtag, cluster.creator_count, cluster.hours
    )
}

pub fn split_message(mut remaining: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    while let Some((boundary, next)) = remaining.char_indices().nth(4000) {
        let split = if next == '\n' {
            boundary
        } else {
            remaining[..boundary]
                .rfind('\n')
                .filter(|&index| index > 0)
                .unwrap_or(boundary)
        };
        parts.push(&remaining[..split]);
        remaining = remaining[split..]
            .strip_prefix('\n')
            .unwrap_or(&remaining[split..]);
    }
    if !remaining.is_empty() || parts.is_empty() {
        parts.push(remaining);
    }
    parts
}
