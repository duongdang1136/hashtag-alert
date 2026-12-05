use hashtag_alert::hashtags::{analyze, top_hashtags};
use serde::Deserialize;
use serde_json::Value;

#[derive(Deserialize)]
struct Fixture {
    hashtags: Vec<String>,
    history: Vec<Vec<String>>,
    description: String,
    limit: usize,
    analysis: Value,
    top: Value,
}

#[test]
fn matches_python_hashtag_analysis_and_counts() {
    let cases: Vec<Fixture> =
        serde_json::from_str(include_str!("fixtures/hashtag-intelligence.json")).unwrap();
    for case in cases {
        let analysis = analyze(&case.hashtags, &case.history, &case.description);
        assert_eq!(serde_json::to_value(analysis).unwrap(), case.analysis);
        let counts = top_hashtags(&case.history, case.limit);
        assert_eq!(serde_json::to_value(counts).unwrap(), case.top);
    }
}
