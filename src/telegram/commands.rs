use super::{split_message, Telegram, TelegramError};
use crate::database::Supabase;
use serde_json::{json, Value};
use std::{collections::HashSet, error::Error, fmt::Write};

pub const ALLOWED_UPDATES: [&str; 2] = ["message", "callback_query"];

const MENU: &[(&str, &str)] = &[
    ("start", "Bắt đầu sử dụng bot"),
    ("add", "Thêm TikToker: /add username"),
    ("remove", "Xóa TikToker: /remove username"),
    ("list", "Xem TikToker đang theo dõi"),
    ("hashtags", "Top hashtag 7/30 ngày"),
    ("help", "Xem hướng dẫn sử dụng"),
];

const ADD_HINT: &str = "Gửi username hoặc link profile TikTok cần theo dõi + tên gợi nhớ.\nVí dụ: @khaby.lame foodreviewer hoặc https://www.tiktok.com/@khaby.lame foodreviewer";
const STATS_HINT: &str = "Dùng: /hashtags <username> 7 hoặc /hashtags <username> 30";
const HELP: &str = concat!(
    "Hướng dẫn sử dụng\n\n",
    "1. Thêm TikToker\n/add <username hoặc link TikTok> <tên gợi nhớ>\n",
    "Ví dụ: /add khaby.lame foodreviewer\n\n",
    "2. Xóa TikToker\n/remove <username>\n\n",
    "3. Xem danh sách và trạng thái\n/list\n\n",
    "4. Xem hashtag dùng nhiều nhất\n/hashtags <username> 7\n/hashtags <username> 30\n\n",
    "Bot tự động kiểm tra bài viết mới và gửi alert bằng tin nhắn Telegram."
);

pub struct Commands<'a> {
    db: &'a Supabase,
    telegram: &'a Telegram,
    bot_name: &'a str,
    awaiting_creator: HashSet<i64>,
}

impl<'a> Commands<'a> {
    pub fn new(db: &'a Supabase, telegram: &'a Telegram, bot_name: &'a str) -> Self {
        Self {
            db,
            telegram,
            bot_name,
            awaiting_creator: HashSet::new(),
        }
    }

    pub fn register_menu(&self) -> Result<(), TelegramError> {
        let commands: Vec<_> = MENU
            .iter()
            .map(|(command, description)| json!({"command":command,"description":description}))
            .collect();
        self.telegram
            .call("setMyCommands", &json!({"commands":commands}))?;
        Ok(())
    }

    pub fn handle(&mut self, update: &Value) -> Result<(), Box<dyn Error>> {
        if let Some(action) = update["callback_query"]["data"]
            .as_str()
            .and_then(|value| value.strip_prefix("onboarding:"))
        {
            return self.callback(&update["callback_query"], action);
        }
        let message = &update["message"];
        let user = &message["from"];
        let (Some(chat), Some(user_id), Some(text)) = (
            message["chat"]["id"].as_i64(),
            user["id"].as_i64(),
            message["text"].as_str(),
        ) else {
            return Ok(());
        };
        let text = text.trim();
        let Some(command) = text.strip_prefix('/') else {
            if self.awaiting_creator.remove(&user_id) {
                self.add(chat, user, user_id, text)?;
            }
            return Ok(());
        };
        let (verb, args) = command
            .split_once(char::is_whitespace)
            .unwrap_or((command, ""));
        let args = args.trim();
        let verb = match verb.split_once('@') {
            Some((verb, target)) if target.eq_ignore_ascii_case(self.bot_name) => verb,
            Some(_) => return Ok(()),
            None => verb,
        };
        match verb.to_ascii_lowercase().as_str() {
            "start" => self.start(chat, user, user_id)?,
            "help" => self.reply(chat, HELP)?,
            "add" if args.is_empty() => self.prompt_add(chat, user_id)?,
            "add" => self.add(chat, user, user_id, args)?,
            "remove" => self.remove(chat, user_id, args)?,
            "list" => self.list(chat, user_id)?,
            "hashtags" => self.hashtags(chat, user_id, args)?,
            _ => {}
        }
        Ok(())
    }

    fn callback(&mut self, callback: &Value, action: &str) -> Result<(), Box<dyn Error>> {
        if let Some(id) = callback["id"].as_str() {
            if let Err(error) = self
                .telegram
                .call("answerCallbackQuery", &json!({"callback_query_id":id}))
            {
                log::warn!("Could not acknowledge Telegram callback: {error}");
            }
        }
        let (Some(chat), Some(user)) = (
            callback["message"]["chat"]["id"].as_i64(),
            callback["from"]["id"].as_i64(),
        ) else {
            return Ok(());
        };
        match action {
            "add" => self.prompt_add(chat, user)?,
            "list" => self.list(chat, user)?,
            "help" => self.reply(chat, HELP)?,
            _ => {}
        }
        Ok(())
    }

    fn prompt_add(&mut self, chat: i64, user: i64) -> Result<(), TelegramError> {
        self.awaiting_creator.insert(user);
        self.reply(chat, ADD_HINT)
    }

    fn start(&self, chat: i64, user: &Value, user_id: i64) -> Result<(), Box<dyn Error>> {
        self.register_user(user, user_id)?;
        let name = user["first_name"]
            .as_str()
            .filter(|name| !name.is_empty())
            .unwrap_or("bạn");
        let text = format!("Chào {name}! 👋\n\nTikTok Hashtag Alert\n\nTheo dõi TikToker và nhận alert khi họ đăng video mới. Bot sẽ tách hashtag mới, hashtag lặp lại và chủ đề nội dung.\n\nChọn một thao tác bên dưới để bắt đầu.");
        self.telegram.call(
            "sendMessage",
            &json!({
                "chat_id":chat,"text":text,
                "reply_markup":{"inline_keyboard":[
                    [{"text":"Thêm TikToker","callback_data":"onboarding:add"}],
                    [{"text":"Đang theo dõi","callback_data":"onboarding:list"},
                     {"text":"Hướng dẫn","callback_data":"onboarding:help"}]
                ]}
            }),
        )?;
        Ok(())
    }

    fn register_user(
        &self,
        user: &Value,
        user_id: i64,
    ) -> Result<(), crate::database::DatabaseError> {
        self.db.upsert_bot_user(
            user_id,
            user["username"].as_str(),
            user["first_name"].as_str(),
        )
    }

    fn add(
        &self,
        chat: i64,
        user: &Value,
        user_id: i64,
        value: &str,
    ) -> Result<(), Box<dyn Error>> {
        let Some((username, label)) = parse_creator_input(value) else {
            self.reply(
                chat,
                "Thiếu username/link hoặc tên gợi nhớ.\nVí dụ: @khaby.lame foodreviewer",
            )?;
            return Ok(());
        };
        self.register_user(user, user_id)?;
        let text = if self.db.is_tracking(&username, user_id)? {
            if self.db.rename_subscription(&username, user_id, &label)? {
                format!("Đã cập nhật tên gợi nhớ @{username}: {label}")
            } else {
                "Chưa thể lưu tên gợi nhớ. Cần apply migration multi-user trước.".into()
            }
        } else if self
            .db
            .subscribe(&username, user_id, None, Some(&label))?
            .is_some()
        {
            format!("Đã thêm @{username} {label} vào danh sách theo dõi.\nBạn sẽ nhận thông báo khi họ đăng bài mới.")
        } else {
            format!("Không thể thêm @{username}. Vui lòng thử lại sau.")
        };
        self.reply(chat, &text)?;
        Ok(())
    }

    fn remove(&self, chat: i64, user: i64, args: &str) -> Result<(), Box<dyn Error>> {
        let Some(first) = args.split_whitespace().next() else {
            self.reply(
                chat,
                "❌ Vui lòng cung cấp username TikTok!\nVí dụ: /remove khaby.lame",
            )?;
            return Ok(());
        };
        let Some(username) = normalize_username(first) else {
            self.reply(chat, "Username TikTok không hợp lệ.")?;
            return Ok(());
        };
        let text = if self.db.unsubscribe(&username, user)? {
            format!("Đã xóa @{username} khỏi danh sách theo dõi.")
        } else {
            format!("Không tìm thấy @{username} trong danh sách của bạn.")
        };
        self.reply(chat, &text)?;
        Ok(())
    }

    fn list(&self, chat: i64, user: i64) -> Result<(), Box<dyn Error>> {
        let creators = self.db.tracked_creators(Some(user))?;
        if creators.is_empty() {
            self.reply(
                chat,
                "Danh sách trống.\n\nDùng /add <username> để thêm TikToker vào danh sách theo dõi.",
            )?;
            return Ok(());
        }
        let mut message = "Danh sách TikToker đang theo dõi:\n\n".to_owned();
        for (index, creator) in creators.iter().enumerate() {
            let username = creator["tiktok_username"].as_str().unwrap_or_default();
            let _ = writeln!(
                message,
                "{}. @{username} - {}",
                index + 1,
                creator_status(creator)
            );
        }
        let _ = write!(message, "\nTổng: {} TikToker", creators.len());
        self.reply(chat, &message)?;
        Ok(())
    }

    fn hashtags(&self, chat: i64, user: i64, args: &str) -> Result<(), Box<dyn Error>> {
        let mut args = args.split_whitespace();
        let username = args.next().and_then(normalize_username);
        let days = args
            .next()
            .map_or(Some(7), |value| value.parse::<i64>().ok());
        let (Some(username), Some(days @ (7 | 30))) = (username, days) else {
            self.reply(chat, STATS_HINT)?;
            return Ok(());
        };
        if !self.db.is_tracking(&username, user)? {
            self.reply(chat, &format!("Bạn chưa theo dõi @{username}."))?;
            return Ok(());
        }
        let Some(stats) = self
            .db
            .creator_hashtag_stats(&username, days, 10)?
            .filter(|stats| !stats.hashtags.is_empty())
        else {
            self.reply(
                chat,
                &format!("Chưa có đủ hashtag của @{username} trong {days} ngày gần nhất."),
            )?;
            return Ok(());
        };
        let mut text = format!("Hashtag dùng nhiều nhất · @{username} · {days} ngày\n\n");
        for (index, row) in stats.hashtags.iter().enumerate() {
            let _ = writeln!(
                text,
                "{}. #{} - {} bài",
                index + 1,
                row.hashtag,
                row.post_count
            );
        }
        let _ = write!(text, "\nDữ liệu: {} bài", stats.post_count);
        self.reply(chat, &text)?;
        Ok(())
    }

    fn reply(&self, chat: i64, text: &str) -> Result<(), TelegramError> {
        for part in split_message(text) {
            self.telegram.send_text(chat, part, false)?;
        }
        Ok(())
    }
}

fn normalize_username(value: &str) -> Option<String> {
    let value = value.trim();
    let path;
    let raw = if value.to_ascii_lowercase().contains("tiktok.com/") {
        let url = if value.contains("://") {
            value.to_owned()
        } else {
            format!("https://{value}")
        };
        let url = url::Url::parse(&url).ok()?;
        let host = url.host_str()?;
        if !matches!(url.scheme(), "https" | "http")
            || (host != "tiktok.com" && !host.ends_with(".tiktok.com"))
        {
            return None;
        }
        path = url
            .path_segments()?
            .find(|part| part.starts_with('@'))?
            .to_owned();
        path.as_str()
    } else {
        value
    };
    let name = raw.trim_start_matches('@').trim().to_ascii_lowercase();
    ((2..=24).contains(&name.len())
        && name
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'_')))
    .then_some(name)
}

fn parse_creator_input(value: &str) -> Option<(String, String)> {
    let (raw, label) = value.trim().split_once(char::is_whitespace)?;
    let label: String = label
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(60)
        .collect();
    if label.is_empty() {
        return None;
    }
    Some((normalize_username(raw)?, label))
}

fn creator_status(creator: &Value) -> &'static str {
    match creator["last_check_status"]
        .as_str()
        .unwrap_or_default()
        .to_ascii_lowercase()
        .as_str()
    {
        "error" => "error",
        "pending" => "pending",
        "active" => "active",
        _ if creator["is_active"] != false => "active",
        _ => "inactive",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn creator_input_accepts_profiles_and_normalizes_labels() {
        assert_eq!(
            parse_creator_input(" https://www.tiktok.com/@Khaby.Lame?lang=en  Review  Team"),
            Some(("khaby.lame".into(), "Review Team".into()))
        );
        assert_eq!(parse_creator_input("@khaby.lame"), None);
        assert_eq!(normalize_username("https://not-tiktok.com/@wrong"), None);
        assert_eq!(
            creator_status(&json!({"is_active":true,"last_check_status":"error"})),
            "error"
        );
    }
}
