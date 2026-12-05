mod hashtag_stats;
mod postgrest;

pub(crate) use hashtag_stats::post_tags;
pub use hashtag_stats::{HashtagCluster, HashtagStats};
pub use postgrest::{DatabaseError, Supabase};

use chrono::Utc;
use serde_json::{json, Value};

type Rows = Result<Vec<Value>, DatabaseError>;

fn equals(value: impl std::fmt::Display) -> String {
    format!("eq.{value}")
}

impl Supabase {
    pub fn upsert_bot_user(
        &self,
        user: i64,
        username: Option<&str>,
        first_name: Option<&str>,
    ) -> Result<(), DatabaseError> {
        self.write("POST", "bot_users", &[], json!({
            "telegram_user_id": user, "username": username, "first_name": first_name, "is_active": true
        }), Some("merge-duplicates"))?;
        Ok(())
    }

    pub fn active_bot_users(&self) -> Rows {
        self.read("bot_users", &[("select", "*"), ("is_active", "eq.true")])
    }

    fn creator(&self, username: &str, active_only: bool) -> Result<Option<Value>, DatabaseError> {
        let username = equals(username.to_lowercase());
        let mut query = vec![
            ("select", "*"),
            ("tiktok_username", username.as_str()),
            ("limit", "1"),
        ];
        if active_only {
            query.push(("is_active", "eq.true"));
        }
        Ok(self.read("tracked_creators", &query)?.into_iter().next())
    }

    pub fn tracked_creator(&self, username: &str) -> Result<Option<Value>, DatabaseError> {
        self.creator(username, true)
    }

    pub fn tracked_creators(&self, user: Option<i64>) -> Rows {
        let mut query = vec![("select", "*"), ("is_active", "eq.true")];
        let filter;
        if let Some(user) = user {
            let user = equals(user);
            if self.supports_subscriptions()? {
                let subscriptions = self.read(
                    "creator_subscriptions",
                    &[
                        ("select", "creator_id"),
                        ("telegram_user_id", &user),
                        ("is_active", "eq.true"),
                    ],
                )?;
                let ids = subscriptions
                    .iter()
                    .map(|row| field(row, "creator_id"))
                    .collect::<Result<Vec<_>, _>>()?;
                if ids.is_empty() {
                    return Ok(Vec::new());
                }
                filter = id_list(&ids)?;
                query.push(("id", &filter));
            } else {
                filter = user;
                query.push(("added_by_telegram_user", &filter));
            }
        }
        self.read("tracked_creators", &query)
    }

    pub fn subscribe(
        &self,
        username: &str,
        user: i64,
        tiktok_user_id: Option<&str>,
        display_name: Option<&str>,
    ) -> Result<Option<Value>, DatabaseError> {
        let username = username.to_lowercase();
        let subscriptions = self.supports_subscriptions()?;
        let existing = self.creator(&username, false)?;
        let creator = match existing {
            Some(creator) => creator,
            None => {
                let result = self.write(
                    "POST",
                    "tracked_creators",
                    &[("on_conflict", "tiktok_username")],
                    json!({
                        "tiktok_username": username, "tiktok_user_id": tiktok_user_id,
                        "added_by_telegram_user": user, "is_active": true
                    }),
                    Some("ignore-duplicates"),
                )?;
                match result.into_iter().next() {
                    Some(creator) => creator,
                    None => self
                        .creator(&username, false)?
                        .ok_or(DatabaseError::InvalidResponse)?,
                }
            }
        };
        if !subscriptions && creator["added_by_telegram_user"].as_i64() != Some(user) {
            return Ok(None);
        }
        let id = field(&creator, "id")?;
        if subscriptions {
            self.write("POST", "creator_subscriptions", &[("on_conflict", "creator_id,telegram_user_id")], json!({
                "creator_id": id, "telegram_user_id": user, "display_name": clean_name(display_name),
                "is_active": true, "updated_at": Utc::now().to_rfc3339()
            }), Some("merge-duplicates"))?;
        }
        if creator["is_active"] == false {
            let active = self.write(
                "PATCH",
                "tracked_creators",
                &[("id", &equals(id))],
                json!({"is_active": true}),
                None,
            )?;
            return Ok(active.into_iter().next().or(Some(creator)));
        }
        Ok(Some(creator))
    }

    pub fn unsubscribe(&self, username: &str, user: i64) -> Result<bool, DatabaseError> {
        let user = equals(user);
        if !self.supports_subscriptions()? {
            let touched = self.write(
                "PATCH",
                "tracked_creators",
                &[
                    ("tiktok_username", &equals(username.to_lowercase())),
                    ("added_by_telegram_user", &user),
                ],
                json!({"is_active": false}),
                None,
            )?;
            return Ok(!touched.is_empty());
        }
        let Some(creator) = self.creator(username, false)? else {
            return Ok(false);
        };
        let id = equals(field(&creator, "id")?);
        let touched = self.write(
            "PATCH",
            "creator_subscriptions",
            &[
                ("creator_id", &id),
                ("telegram_user_id", &user),
                ("is_active", "eq.true"),
            ],
            json!({"is_active": false, "updated_at": Utc::now().to_rfc3339()}),
            None,
        )?;
        if touched.is_empty() {
            return Ok(false);
        }
        if self
            .read(
                "creator_subscriptions",
                &[
                    ("select", "id"),
                    ("creator_id", &id),
                    ("is_active", "eq.true"),
                    ("limit", "1"),
                ],
            )?
            .is_empty()
        {
            self.write(
                "PATCH",
                "tracked_creators",
                &[("id", &id)],
                json!({"is_active": false}),
                None,
            )?;
        }
        Ok(true)
    }

    pub fn subscribers(&self, username: &str) -> Rows {
        let Some(creator) = self.tracked_creator(username)? else {
            return Ok(Vec::new());
        };
        if !self.supports_subscriptions()? {
            return Ok(vec![json!({
                "telegram_user_id": creator["added_by_telegram_user"], "display_name": null
            })]);
        }
        let mut rows = self.read(
            "creator_subscriptions",
            &[
                ("select", "telegram_user_id,display_name"),
                ("creator_id", &equals(field(&creator, "id")?)),
                ("is_active", "eq.true"),
            ],
        )?;
        for row in &mut rows {
            row["display_name"] = json!(clean_name(row["display_name"].as_str()));
        }
        Ok(rows)
    }

    pub fn is_tracking(&self, username: &str, user: i64) -> Result<bool, DatabaseError> {
        Ok(self
            .subscribers(username)?
            .iter()
            .any(|row| row["telegram_user_id"].as_i64() == Some(user)))
    }

    pub fn rename_subscription(
        &self,
        username: &str,
        user: i64,
        name: &str,
    ) -> Result<bool, DatabaseError> {
        if !self.supports_subscriptions()? {
            return Ok(false);
        }
        let Some(creator) = self.creator(username, false)? else {
            return Ok(false);
        };
        let rows = self.write(
            "PATCH",
            "creator_subscriptions",
            &[
                ("creator_id", &equals(field(&creator, "id")?)),
                ("telegram_user_id", &equals(user)),
                ("is_active", "eq.true"),
            ],
            json!({"display_name": clean_name(Some(name)), "updated_at": Utc::now().to_rfc3339()}),
            None,
        )?;
        Ok(!rows.is_empty())
    }

    pub fn subscriber_ids(&self, creator_ids: &[&str]) -> Result<Vec<i64>, DatabaseError> {
        if creator_ids.is_empty() {
            return Ok(Vec::new());
        }
        let filter = id_list(creator_ids)?;
        let (table, field, rows) = if self.supports_subscriptions()? {
            (
                "creator_subscriptions",
                "telegram_user_id",
                self.read(
                    "creator_subscriptions",
                    &[
                        ("select", "telegram_user_id"),
                        ("creator_id", &filter),
                        ("is_active", "eq.true"),
                    ],
                )?,
            )
        } else {
            (
                "tracked_creators",
                "added_by_telegram_user",
                self.read(
                    "tracked_creators",
                    &[("select", "added_by_telegram_user"), ("id", &filter)],
                )?,
            )
        };
        let mut result = rows
            .iter()
            .map(|row| row[field].as_i64().ok_or(DatabaseError::InvalidRow(table)))
            .collect::<Result<Vec<_>, _>>()?;
        result.sort_unstable();
        result.dedup();
        Ok(result)
    }

    pub fn update_check_status(
        &self,
        id: &str,
        status: &str,
        error: Option<&str>,
    ) -> Result<(), DatabaseError> {
        let now = Utc::now().to_rfc3339();
        let error: Option<String> = error
            .filter(|message| !message.is_empty())
            .map(|message| message.chars().take(500).collect());
        let mut data =
            json!({"last_check_at": now, "last_check_status": status, "last_error": error});
        if status == "active" {
            data["last_success_at"] = json!(now);
        }
        match self.write(
            "PATCH",
            "tracked_creators",
            &[("id", &equals(id))],
            data,
            None,
        ) {
            Ok(_) => Ok(()),
            Err(DatabaseError::Http {
                code: Some(code), ..
            }) if code == "PGRST204" || code == "42703" => Ok(()),
            Err(error) => Err(error),
        }
    }

    pub fn add_post(&self, post: Value) -> Result<bool, DatabaseError> {
        Ok(!self
            .write(
                "POST",
                "posts",
                &[("on_conflict", "tiktok_post_id")],
                post,
                Some("ignore-duplicates"),
            )?
            .is_empty())
    }

    pub fn post_exists(&self, post_id: &str) -> Result<bool, DatabaseError> {
        Ok(!self
            .read(
                "posts",
                &[
                    ("select", "id"),
                    ("tiktok_post_id", &equals(post_id)),
                    ("limit", "1"),
                ],
            )?
            .is_empty())
    }

    pub fn creator_posts(&self, creator_id: &str, limit: usize) -> Rows {
        self.read(
            "posts",
            &[
                ("select", "*"),
                ("creator_id", &equals(creator_id)),
                ("order", "created_at.desc"),
                ("limit", &limit.to_string()),
            ],
        )
    }
}

fn clean_name(name: Option<&str>) -> Option<&str> {
    name.map(str::trim).filter(|name| !name.is_empty())
}

fn field<'a>(row: &'a Value, name: &'static str) -> Result<&'a str, DatabaseError> {
    row[name].as_str().ok_or(DatabaseError::InvalidRow(name))
}

fn id_list(ids: &[&str]) -> Result<String, DatabaseError> {
    if ids.iter().any(|id| {
        id.is_empty()
            || !id
                .bytes()
                .all(|byte| byte.is_ascii_hexdigit() || byte == b'-')
    }) {
        return Err(DatabaseError::InvalidRow("creator_id"));
    }
    Ok(format!("in.({})", ids.join(",")))
}
