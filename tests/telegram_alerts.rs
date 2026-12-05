use hashtag_alert::{
    hashtags::Analysis,
    telegram::{post_text, split_message},
    tiktok::Post,
};
use serde_json::Value;

#[test]
fn post_alert_text_and_splitting_match_python() {
    let cases: Vec<Value> =
        serde_json::from_str(include_str!("fixtures/telegram-alerts.json")).unwrap();
    for case in cases {
        let post: Post = serde_json::from_value(case["post"].clone()).unwrap();
        let topics = if case["insights"]["topics"].as_array().unwrap().is_empty() {
            Vec::new()
        } else {
            vec!["Review", "Crypto"]
        };
        let insights = Analysis {
            new: serde_json::from_value(case["insights"]["new"].clone()).unwrap(),
            repeated: serde_json::from_value(case["insights"]["repeated"].clone()).unwrap(),
            topics,
        };
        assert_eq!(serde_json::to_value(&insights).unwrap(), case["insights"]);
        let text = post_text(&post, &insights, case["display_name"].as_str());
        assert_eq!(
            serde_json::to_value(split_message(&text)).unwrap(),
            case["parts"]
        );
    }
}
