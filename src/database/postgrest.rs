use super::Rows;
use serde_json::Value;
use std::{fmt, io::Read, sync::OnceLock, time::Duration};
use url::Url;

#[derive(Debug, PartialEq, Eq)]
pub enum DatabaseError {
    InvalidConfiguration,
    Transport,
    Http { status: u16, code: Option<String> },
    InvalidResponse,
    InvalidWindow,
    InvalidRow(&'static str),
}

impl fmt::Display for DatabaseError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidConfiguration => formatter.write_str("Invalid Supabase configuration"),
            Self::Transport => formatter.write_str("Supabase request failed"),
            Self::Http {
                status,
                code: Some(code),
            } => write!(formatter, "Supabase HTTP {status} ({code})"),
            Self::Http { status, code: None } => write!(formatter, "Supabase HTTP {status}"),
            Self::InvalidResponse => formatter.write_str("Invalid Supabase response"),
            Self::InvalidWindow => formatter.write_str("Invalid hashtag statistics window"),
            Self::InvalidRow(field) => {
                write!(formatter, "Missing or invalid Supabase field: {field}")
            }
        }
    }
}

impl std::error::Error for DatabaseError {}

pub struct Supabase {
    agent: ureq::Agent,
    endpoint: Url,
    key: String,
    subscriptions_supported: OnceLock<bool>,
}

impl Supabase {
    pub fn new(base: &str, key: &str) -> Result<Self, DatabaseError> {
        let mut endpoint = Url::parse(base).map_err(|_| DatabaseError::InvalidConfiguration)?;
        if !matches!(endpoint.scheme(), "http" | "https")
            || endpoint.host().is_none()
            || !endpoint.username().is_empty()
            || endpoint.password().is_some()
            || key.is_empty()
            || key.bytes().any(|byte| !byte.is_ascii_graphic())
        {
            return Err(DatabaseError::InvalidConfiguration);
        }
        endpoint.set_query(None);
        endpoint.set_fragment(None);
        endpoint
            .path_segments_mut()
            .map_err(|_| DatabaseError::InvalidConfiguration)?
            .pop_if_empty()
            .extend(["rest", "v1", ""]);
        Ok(Self {
            agent: ureq::AgentBuilder::new()
                .timeout(Duration::from_secs(20))
                .redirects(0)
                .build(),
            endpoint,
            key: key.into(),
            subscriptions_supported: OnceLock::new(),
        })
    }

    pub(super) fn read(&self, table: &str, query: &[(&str, &str)]) -> Rows {
        self.request("GET", table, query, None, None)
    }

    pub(super) fn write(
        &self,
        method: &str,
        table: &str,
        query: &[(&str, &str)],
        payload: Value,
        resolution: Option<&str>,
    ) -> Rows {
        self.request(method, table, query, Some(payload), resolution)
    }

    fn request(
        &self,
        method: &str,
        table: &str,
        query: &[(&str, &str)],
        payload: Option<Value>,
        resolution: Option<&str>,
    ) -> Rows {
        let mut url = self
            .endpoint
            .join(table)
            .map_err(|_| DatabaseError::InvalidConfiguration)?;
        if !query.is_empty() {
            url.query_pairs_mut().extend_pairs(query.iter().copied());
        }
        let request = self
            .agent
            .request(method, url.as_str())
            .set("apikey", &self.key)
            .set("Authorization", &format!("Bearer {}", self.key))
            .set("Accept", "application/json");
        let response = match payload {
            Some(payload) => {
                let prefer = resolution.map_or_else(
                    || "return=representation".to_owned(),
                    |mode| format!("return=representation,resolution={mode}"),
                );
                request
                    .set("Content-Type", "application/json")
                    .set("Prefer", &prefer)
                    .send_string(&payload.to_string())
            }
            None => request.call(),
        };
        let response = match response {
            Ok(response) if (200..300).contains(&response.status()) => response,
            Ok(response) => {
                return Err(DatabaseError::Http {
                    status: response.status(),
                    code: None,
                })
            }
            Err(ureq::Error::Status(status, response)) => {
                let body: Option<Value> =
                    serde_json::from_reader(response.into_reader().take(16_384)).ok();
                let code = body
                    .as_ref()
                    .and_then(|body| body["code"].as_str())
                    .filter(|code| {
                        code.len() <= 12
                            && code
                                .bytes()
                                .all(|byte| byte.is_ascii_uppercase() || byte.is_ascii_digit())
                    })
                    .map(str::to_owned);
                return Err(DatabaseError::Http { status, code });
            }
            Err(ureq::Error::Transport(_)) => return Err(DatabaseError::Transport),
        };
        if response.status() == 204 {
            return Ok(Vec::new());
        }
        serde_json::from_reader(response.into_reader().take(16 * 1024 * 1024))
            .map_err(|_| DatabaseError::InvalidResponse)
    }

    pub(super) fn supports_subscriptions(&self) -> Result<bool, DatabaseError> {
        if let Some(supported) = self.subscriptions_supported.get() {
            return Ok(*supported);
        }
        let supported =
            match self.read("creator_subscriptions", &[("select", "id"), ("limit", "1")]) {
                Ok(_) => true,
                Err(DatabaseError::Http {
                    code: Some(code), ..
                }) if code == "42P01" || code == "PGRST205" => false,
                Err(error) => return Err(error),
            };
        let _ = self.subscriptions_supported.set(supported);
        Ok(supported)
    }
}
