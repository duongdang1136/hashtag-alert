use hashtag_alert::{
    database::Supabase,
    telegram::{Poller, Telegram},
};
use serde_json::{json, Value};
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
    thread,
};

#[test]
fn polling_preserves_onboarding_after_callback_and_menu_errors() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let fixture = thread::spawn(move || {
        let message = |id, text| {
            json!({
                "update_id":id,"message":{"chat":{"id":23},"from":{"id":23},"text":text}
            })
        };
        let updates = json!([
            {"update_id":9,"callback_query":{"id":"cb","data":"onboarding:add","from":{"id":23},"message":{"chat":{"id":23}}}},
            message(10, "@demo"),
            message(11, "/help@other_bot"),
            message(12, "/help@fixture_bot")
        ]);
        let responses = [
            (
                "getMe",
                200,
                json!({"ok":true,"result":{"username":"fixture_bot"}}),
            ),
            ("deleteWebhook", 200, json!({"ok":true,"result":true})),
            ("setMyCommands", 503, json!({"ok":false})),
            ("getUpdates", 200, json!({"ok":true,"result":updates})),
            ("answerCallbackQuery", 400, json!({"ok":false})),
            ("sendMessage", 200, json!({"ok":true,"result":{}})),
            ("sendMessage", 200, json!({"ok":true,"result":{}})),
            ("sendMessage", 200, json!({"ok":true,"result":{}})),
            ("getUpdates", 200, json!({"ok":true,"result":[]})),
        ];
        let mut requests: Vec<Value> = Vec::new();
        for (method, status, reply) in responses {
            let (connection, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(connection);
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            assert!(
                line.starts_with(&format!("POST /botfixture/{method} ")),
                "{line}"
            );
            let mut length = 0;
            loop {
                line.clear();
                assert!(reader.read_line(&mut line).unwrap() > 0);
                if line == "\r\n" {
                    break;
                }
                if let Some(value) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                    length = value.trim().parse().unwrap();
                }
            }
            let mut payload = vec![0; length];
            reader.read_exact(&mut payload).unwrap();
            requests.push(serde_json::from_slice(&payload).unwrap());
            let reply = reply.to_string();
            write!(reader.get_mut(), "HTTP/1.1 {status} Fixture\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}", reply.len()).unwrap();
        }
        requests
    });
    let base = format!("http://{address}");
    let telegram = Telegram::with_base_url(&base, "fixture").unwrap();
    let db = Supabase::new(&base, "unused").unwrap();
    let bot_name = Poller::bot_name(&telegram).unwrap();
    let mut bot = Poller::start(&db, &telegram, &bot_name).unwrap();
    assert_eq!(bot.poll_once(0).unwrap(), 4);
    assert_eq!(bot.poll_once(0).unwrap(), 0);
    let calls = fixture.join().unwrap();
    assert_eq!(calls[1]["drop_pending_updates"], false);
    let commands: Vec<_> = calls[2]["commands"]
        .as_array()
        .unwrap()
        .iter()
        .map(|command| command["command"].as_str().unwrap())
        .collect();
    assert_eq!(
        commands,
        ["start", "add", "remove", "list", "hashtags", "help"]
    );
    assert_eq!(
        calls[3]["allowed_updates"],
        json!(["message", "callback_query"])
    );
    assert_eq!(calls[4]["callback_query_id"], "cb");
    assert!(calls[5]["text"].as_str().unwrap().contains("Gửi username"));
    assert!(calls[6]["text"]
        .as_str()
        .unwrap()
        .contains("Thiếu username"));
    assert!(calls[7]["text"].as_str().unwrap().contains("Hướng dẫn"));
    assert_eq!(calls[8]["offset"], 13);
}
