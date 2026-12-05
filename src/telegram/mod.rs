mod alerts;
mod commands;
mod polling;

pub use alerts::{cluster_text, post_text, split_message};
pub use commands::{Commands, ALLOWED_UPDATES};
pub use polling::Poller;

use serde_json::{json, Value};
use std::{fmt, io::Read, time::Duration};

#[derive(Debug)]
pub enum TelegramError {
    InvalidConfiguration,
    RequestFailed(Option<u16>),
    InvalidResponse,
}

impl fmt::Display for TelegramError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidConfiguration => f.write_str("Invalid Telegram bot configuration"),
            Self::RequestFailed(Some(status)) => write!(f, "Telegram request failed ({status})"),
            Self::RequestFailed(None) => f.write_str("Telegram request failed"),
            Self::InvalidResponse => f.write_str("Invalid Telegram response"),
        }
    }
}

impl std::error::Error for TelegramError {}

pub struct Telegram {
    endpoint: String,
    agent: ureq::Agent,
}

impl Telegram {
    pub fn new(token: &str) -> Result<Self, TelegramError> {
        Self::with_base_url("https://api.telegram.org", token)
    }

    pub fn with_base_url(base: &str, token: &str) -> Result<Self, TelegramError> {
        let base = url::Url::parse(base).map_err(|_| TelegramError::InvalidConfiguration)?;
        if !matches!(base.scheme(), "http" | "https")
            || base.host().is_none()
            || !base.username().is_empty()
            || base.password().is_some()
            || base.query().is_some()
            || base.fragment().is_some()
            || token.is_empty()
            || !token
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b":_-".contains(&c))
        {
            return Err(TelegramError::InvalidConfiguration);
        }
        Ok(Self {
            endpoint: format!("{}/bot{token}", base.as_str().trim_end_matches('/')),
            agent: ureq::AgentBuilder::new()
                .timeout(Duration::from_secs(60))
                .redirects(0)
                .build(),
        })
    }

    pub fn call(&self, method: &str, payload: &Value) -> Result<Value, TelegramError> {
        if method.is_empty() || !method.bytes().all(|c| c.is_ascii_alphanumeric()) {
            return Err(TelegramError::InvalidConfiguration);
        }
        let response = self
            .agent
            .post(&format!("{}/{method}", self.endpoint))
            .set("Content-Type", "application/json")
            .send_string(&payload.to_string())
            .map_err(|error| match error {
                ureq::Error::Status(status, _) => TelegramError::RequestFailed(Some(status)),
                ureq::Error::Transport(_) => TelegramError::RequestFailed(None),
            })?;
        if response.status() != 200 {
            return Err(TelegramError::RequestFailed(Some(response.status())));
        }
        let mut body: Value = serde_json::from_reader(response.into_reader().take(4 * 1024 * 1024))
            .map_err(|_| TelegramError::InvalidResponse)?;
        if body["ok"] != true {
            let status = body["error_code"]
                .as_u64()
                .and_then(|code| u16::try_from(code).ok());
            return Err(TelegramError::RequestFailed(status));
        }
        Ok(body["result"].take())
    }

    pub fn send_text(
        &self,
        chat_id: i64,
        text: &str,
        disable_preview: bool,
    ) -> Result<(), TelegramError> {
        let mut payload = json!({"chat_id":chat_id,"text":text});
        if disable_preview {
            payload["disable_web_page_preview"] = json!(true);
        }
        self.call("sendMessage", &payload)?;
        Ok(())
    }
}
