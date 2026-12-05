use super::{Commands, Telegram, TelegramError, ALLOWED_UPDATES};
use crate::database::Supabase;
use serde_json::{json, Value};

pub struct Poller<'a> {
    telegram: &'a Telegram,
    handlers: Commands<'a>,
    offset: Option<i64>,
}

impl<'a> Poller<'a> {
    pub fn start(
        db: &'a Supabase,
        telegram: &'a Telegram,
        bot_name: &'a str,
    ) -> Result<Self, TelegramError> {
        telegram.call("deleteWebhook", &json!({"drop_pending_updates":false}))?;
        let handlers = Commands::new(db, telegram, bot_name);
        if let Err(error) = handlers.register_menu() {
            log::warn!("Could not register Telegram command menu: {error}");
        }
        Ok(Self {
            telegram,
            handlers,
            offset: None,
        })
    }

    pub fn poll_once(&mut self, timeout_seconds: u32) -> Result<usize, TelegramError> {
        let mut request = json!({"timeout":timeout_seconds,"allowed_updates":ALLOWED_UPDATES});
        if let Some(offset) = self.offset {
            request["offset"] = json!(offset);
        }
        let updates = self.telegram.call("getUpdates", &request)?;
        let updates = updates.as_array().ok_or(TelegramError::InvalidResponse)?;
        let mut handled = 0;
        for update in updates {
            let Some(id) = update["update_id"].as_i64() else {
                continue;
            };
            if self.offset.is_some_and(|offset| id < offset) {
                continue;
            }
            if let Err(error) = self.handlers.handle(update) {
                log::warn!("Could not handle Telegram update: {error}");
            }
            self.offset = id.checked_add(1);
            handled += 1;
        }
        Ok(handled)
    }

    pub fn bot_name(telegram: &Telegram) -> Result<String, TelegramError> {
        telegram.call("getMe", &Value::Object(Default::default()))?["username"]
            .as_str()
            .map(str::to_owned)
            .ok_or(TelegramError::InvalidResponse)
    }
}
