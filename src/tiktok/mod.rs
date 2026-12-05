mod profile;

pub use profile::{extract_hashtags, parse_entries, Post};

use std::{fmt, io::Read, time::Duration};

const ORIGIN: &str = "https://www.tiktok.com";
const MAX_PAGE_BYTES: u64 = 8 * 1024 * 1024;

#[derive(Debug)]
pub enum ScrapeError {
    InvalidUsername,
    Request(Option<u16>),
    InvalidPage,
    NoVideos,
}

impl fmt::Display for ScrapeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidUsername => f.write_str("Invalid TikTok username"),
            Self::Request(Some(status)) => write!(f, "TikTok HTTP {status}"),
            Self::Request(None) => f.write_str("TikTok request failed"),
            Self::InvalidPage => f.write_str("Invalid TikTok page response"),
            Self::NoVideos => f.write_str("Không lấy được danh sách video"),
        }
    }
}

impl std::error::Error for ScrapeError {}

pub struct Scraper {
    agent: ureq::Agent,
    origin: String,
    max_retries: usize,
}

impl Default for Scraper {
    fn default() -> Self {
        Self::with_origin(ORIGIN)
    }
}

impl Scraper {
    pub fn with_origin(origin: &str) -> Self {
        Self {
            origin: origin.trim_end_matches('/').into(),
            max_retries: 0,
            agent: ureq::AgentBuilder::new()
                .timeout(Duration::from_secs(15))
                .redirects(0)
                .user_agent("Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 Chrome/131.0.0.0 Safari/537.36")
                .build(),
        }
    }

    pub fn with_max_retries(mut self, max_retries: usize) -> Self {
        self.max_retries = max_retries;
        self
    }
    pub fn profile_posts(&self, username: &str, count: usize) -> Result<Vec<Post>, ScrapeError> {
        let username = username.trim_start_matches('@');
        if username.is_empty()
            || username.len() > 24
            || !username
                .bytes()
                .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, b'_' | b'.'))
        {
            return Err(ScrapeError::InvalidUsername);
        }
        if count == 0 {
            return Ok(Vec::new());
        }

        let mut listing_error = ScrapeError::NoVideos;
        let mut posts = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for path in [format!("/@{username}"), format!("/embed/@{username}")] {
            let page = match self.page(&path) {
                Ok(page) => page,
                Err(error) => {
                    listing_error = error;
                    continue;
                }
            };
            for entry in profile::profile_entries(&page, username)
                .into_iter()
                .take(count)
            {
                let post = if entry.complete {
                    Some(entry.post)
                } else {
                    let id = entry.post.id;
                    let path = format!("/@{username}/video/{id}");
                    self.page(&path)
                        .ok()
                        .and_then(|page| profile::video_details(&page, username, &id))
                };
                if let Some(post) = post.filter(|post| seen.insert(post.id.clone())) {
                    posts.push(post);
                    if posts.len() == count {
                        return Ok(posts);
                    }
                }
            }
        }
        if posts.is_empty() {
            Err(listing_error)
        } else {
            Ok(posts)
        }
    }

    fn page(&self, path: &str) -> Result<String, ScrapeError> {
        for _ in 0..self.max_retries {
            match self.fetch_page(path) {
                Err(ScrapeError::Request(None | Some(500..=599))) => {
                    std::thread::sleep(Duration::from_secs(1));
                }
                result => return result,
            }
        }
        self.fetch_page(path)
    }

    fn fetch_page(&self, path: &str) -> Result<String, ScrapeError> {
        let response = self
            .agent
            .get(&format!("{}{path}", self.origin))
            .set("Accept", "text/html")
            .call()
            .map_err(|error| match error {
                ureq::Error::Status(code, _) => ScrapeError::Request(Some(code)),
                ureq::Error::Transport(_) => ScrapeError::Request(None),
            })?;
        if response.status() != 200 {
            return Err(ScrapeError::Request(Some(response.status())));
        }
        let mut body = String::new();
        response
            .into_reader()
            .take(MAX_PAGE_BYTES + 1)
            .read_to_string(&mut body)
            .map_err(|_| ScrapeError::InvalidPage)?;
        if body.len() as u64 > MAX_PAGE_BYTES {
            return Err(ScrapeError::InvalidPage);
        }
        Ok(body)
    }
}
