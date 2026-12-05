use serde_json::{json, Value};
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
    process::{Child, Command, Stdio},
    sync::mpsc,
    thread,
    time::Duration,
};

struct RunningChild(Child);

impl Drop for RunningChild {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
fn executable_starts_monitoring_and_serves_telegram_commands() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let (observed, events) = mpsc::channel();
    let fixture = thread::spawn(move || {
        let mut sent_update = false;
        let mut got_alert = false;
        let mut got_cluster = false;
        let mut claimed_cluster = false;
        let mut got_help = false;
        let mut profile_attempted = false;
        while !got_alert || !got_help || !got_cluster {
            let (connection, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(connection);
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            let mut request = line.split_whitespace();
            let method = request.next().unwrap().to_owned();
            let path = request.next().unwrap().to_owned();
            let mut length = 0;
            let mut prefer = String::new();
            loop {
                line.clear();
                assert!(reader.read_line(&mut line).unwrap() > 0);
                if line == "\r\n" {
                    break;
                }
                if let Some(value) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                    length = value.trim().parse().unwrap();
                }
                if let Some(value) = line.to_ascii_lowercase().strip_prefix("prefer:") {
                    prefer = value.trim().to_owned();
                }
            }
            let mut body = vec![0; length];
            reader.read_exact(&mut body).unwrap();
            let reply = match path.split('?').next().unwrap() {
                "/rest/v1/tracked_creators" if method == "PATCH" => {
                    let payload: Value = serde_json::from_slice(&body).unwrap();
                    assert_eq!(payload["last_check_status"], "active");
                    json!([])
                }
                "/rest/v1/tracked_creators" if path.contains("id=in.") => json!([
                    {"id":"11111111-1111-1111-1111-111111111111","tiktok_username":"demo"},
                    {"id":"22222222-2222-2222-2222-222222222222","tiktok_username":"other"},
                    {"id":"33333333-3333-3333-3333-333333333333","tiktok_username":"third"}
                ]),
                "/rest/v1/tracked_creators" => {
                    json!([{"id":"11111111-1111-1111-1111-111111111111","tiktok_username":"demo"}])
                }
                "/@demo" if !profile_attempted => {
                    profile_attempted = true;
                    write!(
                        reader.get_mut(),
                        "HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                    )
                    .unwrap();
                    continue;
                }
                "/@demo" => {
                    let timestamp = chrono::Utc::now().timestamp();
                    let profile = json!({"ItemModule":{"123":{
                        "id":"123","author":"demo","desc":"New #Tech","createTime":timestamp
                    }}});
                    let page = format!("<script id=\"SIGI_STATE\">{profile}</script>");
                    write!(
                        reader.get_mut(),
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{page}",
                        page.len()
                    )
                    .unwrap();
                    continue;
                }
                "/rest/v1/posts" if method == "POST" => {
                    let payload: Value = serde_json::from_slice(&body).unwrap();
                    assert_eq!(payload["tiktok_post_id"], "123");
                    assert_eq!(payload["hashtags"], json!(["Tech"]));
                    json!([payload])
                }
                "/rest/v1/posts" if path.contains("limit=5000") => {
                    let timestamp = chrono::Utc::now().to_rfc3339();
                    json!([
                        {"creator_id":"11111111-1111-1111-1111-111111111111","hashtags":["Tech"],"created_at":timestamp},
                        {"creator_id":"22222222-2222-2222-2222-222222222222","hashtags":["tech"],"created_at":timestamp},
                        {"creator_id":"33333333-3333-3333-3333-333333333333","hashtags":["TECH"],"created_at":timestamp}
                    ])
                }
                "/rest/v1/posts" => json!([]),
                "/rest/v1/creator_subscriptions" if path.contains("creator_id=in.") => {
                    json!([{"telegram_user_id":42},{"telegram_user_id":42}])
                }
                "/rest/v1/creator_subscriptions" => {
                    json!([{"telegram_user_id":42,"display_name":"Tech Desk"}])
                }
                "/rest/v1/hashtag_cluster_alerts" => {
                    assert_eq!(method, "POST");
                    assert!(path.contains("on_conflict=hashtag%2Cwindow_key%2Cthreshold"));
                    assert!(prefer.contains("resolution=ignore-duplicates"));
                    let payload: Value = serde_json::from_slice(&body).unwrap();
                    assert_eq!(payload["hashtag"], "tech");
                    assert_eq!(payload["threshold"], 3);
                    assert_eq!(payload["creator_count"], 3);
                    claimed_cluster = true;
                    json!([payload])
                }
                "/botfixture/getMe" => json!({"ok":true,"result":{"username":"fixture_bot"}}),
                "/botfixture/deleteWebhook" | "/botfixture/setMyCommands" => {
                    json!({"ok":true,"result":true})
                }
                "/botfixture/getUpdates" if !sent_update => {
                    sent_update = true;
                    json!({"ok":true,"result":[{"update_id":5,"message":{
                        "chat":{"id":23},"from":{"id":23},"text":"/help@fixture_bot"
                    }}]})
                }
                "/botfixture/getUpdates" => json!({"ok":true,"result":[]}),
                "/botfixture/sendMessage" => {
                    let payload: Value = serde_json::from_slice(&body).unwrap();
                    let text = payload["text"].as_str().unwrap();
                    if payload["chat_id"] == 42 && text.contains("#tech") && !text.contains("/video/") {
                        assert!(claimed_cluster);
                        assert!(!got_cluster);
                        assert!(text.contains("@demo") && text.contains("@other") && text.contains("@third"));
                        got_cluster = true;
                        observed.send("cluster").unwrap();
                    } else if payload["chat_id"] == 42 {
                        assert!(text.contains("Tech Desk"));
                        assert!(text.contains("https://www.tiktok.com/@demo/video/123"));
                        got_alert = true;
                        observed.send("alert").unwrap();
                    } else {
                        assert_eq!(payload["chat_id"], 23);
                        assert!(text.contains("/hashtags"));
                        got_help = true;
                        observed.send("help").unwrap();
                    }
                    json!({"ok":true,"result":{}})
                }
                other => panic!("Unexpected fixture request {other}"),
            }
            .to_string();
            write!(
                reader.get_mut(),
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}",
                reply.len()
            )
            .unwrap();
        }
    });
    let child = Command::new(env!("CARGO_BIN_EXE_hashtag-alert"))
        .env("TELEGRAM_BOT_TOKEN", "fixture")
        .env("TELEGRAM_API_BASE_URL", &base)
        .env("SUPABASE_URL", &base)
        .env("SUPABASE_KEY", "fixture")
        .env("TIKTOK_ORIGIN", &base)
        .env("TIKTOK_MAX_RETRIES", "1")
        .env("LOG_LEVEL", "WARNING")
        .env("MAX_POSTS_PER_CHECK", "1")
        .env("MONITOR_INTERVAL_MINUTES", "10")
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    let _child = RunningChild(child);
    let mut observed = [
        events.recv_timeout(Duration::from_secs(10)).unwrap(),
        events.recv_timeout(Duration::from_secs(10)).unwrap(),
        events.recv_timeout(Duration::from_secs(10)).unwrap(),
    ];
    observed.sort_unstable();
    assert_eq!(observed, ["alert", "cluster", "help"]);
    fixture.join().unwrap();
}
