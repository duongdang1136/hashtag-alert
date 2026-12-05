use hashtag_alert::database::Supabase;
use serde_json::{json, Value};
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
    thread,
};

#[test]
fn legacy_subscriptions_and_post_dedup_use_expected_postgrest_requests() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let server = thread::spawn(move || {
        let responses = [
            (404, json!({"code":"PGRST205"})),
            (
                200,
                json!([{"id":"abc","tiktok_username":"creator","added_by_telegram_user":42}]),
            ),
            (201, json!([{"id":"123"}])),
            (201, json!([])),
            (201, json!([{"id":"alert"}])),
            (201, json!([])),
        ];
        let mut requests = Vec::new();
        for (status, body) in responses {
            let (stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(stream);
            let mut request = String::new();
            let mut length = 0;
            loop {
                let mut line = String::new();
                assert!(reader.read_line(&mut line).unwrap() > 0);
                if line == "\r\n" {
                    break;
                }
                if let Some(value) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                    length = value.trim().parse().unwrap();
                }
                request.push_str(&line);
            }
            let mut payload = vec![0; length];
            reader.read_exact(&mut payload).unwrap();
            let body = body.to_string();
            write!(
                reader.get_mut(),
                "HTTP/1.1 {status} Test\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
            .unwrap();
            requests.push((request, payload));
        }
        requests
    });

    let db = Supabase::new(&format!("http://{address}"), "fixture-key").unwrap();
    assert_eq!(
        db.tracked_creators(Some(42)).unwrap()[0]["tiktok_username"],
        "creator"
    );
    let post = json!({"tiktok_post_id":"video","creator_id":"abc","post_url":"https://example.test/video"});
    assert!(db.add_post(post.clone()).unwrap());
    assert!(!db.add_post(post.clone()).unwrap());
    assert!(db.claim_hashtag_cluster_alert("Review", 3, 4).unwrap());
    assert!(!db.claim_hashtag_cluster_alert("review", 3, 4).unwrap());

    let requests = server.join().unwrap();
    assert!(requests[0]
        .0
        .starts_with("GET /rest/v1/creator_subscriptions?"));
    assert!(requests[1].0.starts_with("GET /rest/v1/tracked_creators?"));
    assert!(requests[1].0.contains("added_by_telegram_user=eq.42"));
    for (headers, body) in &requests[2..4] {
        assert!(headers.starts_with("POST /rest/v1/posts?on_conflict=tiktok_post_id"));
        let headers = headers.to_ascii_lowercase();
        assert!(headers.contains("apikey: fixture-key"));
        assert!(headers.contains("prefer: return=representation,resolution=ignore-duplicates"));
        assert_eq!(serde_json::from_slice::<Value>(body).unwrap(), post);
    }
    for (headers, body) in &requests[4..] {
        assert!(headers.starts_with("POST /rest/v1/hashtag_cluster_alerts?"));
        assert!(headers.contains("on_conflict=hashtag%2Cwindow_key%2Cthreshold"));
        let claim: Value = serde_json::from_slice(body).unwrap();
        assert_eq!(claim["hashtag"], "review");
        assert_eq!(claim["threshold"], 3);
        assert_eq!(claim["creator_count"], 4);
    }
}
