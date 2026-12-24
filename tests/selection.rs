//! Check relevance, scope, order and loss accounting on synthetic snapshots.
use bd_context::Focus;
use serde_json::json;

#[test]
fn keep_anchors_and_rare_target_among_repetitions() {
    let mut input = json!({"source":"boot","data":{"events":(0..40).map(|i|json!({
        "priority":if i==0{1}else{4},"count":if i==15{30}else{1},
        "message":if i==39{"bluetooth timeout"}else{"noise"}
    })).collect::<Vec<_>>()}});
    Focus::new("why is bluetooth down?", "").select(&mut input, 3);
    let rows = &input["data"]["events"];
    assert_eq!(rows[0]["priority"], 1);
    assert_eq!(rows[1]["count"], 30);
    assert_eq!(rows[2]["message"], "bluetooth timeout");
    assert_eq!(input["omitted_entries"], 37);
    assert_eq!(input["partial"], true);
}

#[test]
fn task_and_query_preserve_process_rank_and_headers() {
    let sample = json!([
        "PID RSS COMMAND",
        "1 999 leader",
        "2 900 other",
        "3 800 other",
        "4 700 weft"
    ]);
    let report = json!({"source":"processes","observation":{"data":{"rss_kib":sample}}});
    let (out, _) = Focus::new("show memory", "profile weft")
        .compact(&report, 3, 400)
        .unwrap();
    assert_eq!(
        out["observation"]["data"]["rss_kib"],
        json!(["PID RSS COMMAND", "1 999 leader", "4 700 weft"])
    );
    assert_eq!(out["omitted_entries"], 2);
    assert_eq!(report["observation"]["data"]["rss_kib"], sample);
    let (top, _) = Focus::new("top 4 processes", "")
        .compact(&report, 3, 400)
        .unwrap();
    assert_eq!(top["observation"]["data"]["rss_kib"], sample);
}

#[test]
fn related_history_is_not_just_the_last_two_questions() {
    let pairs = [
        ("bluetooth", "radio"),
        ("files", "folder"),
        ("GPU", "graphics"),
    ];
    assert_eq!(
        Focus::new("bluetooth status", "").exchanges(pairs.into_iter()),
        [0]
    );
    assert_eq!(
        Focus::new("what about it?", "").exchanges(pairs.into_iter()),
        [2]
    );
    assert!(
        Focus::new("sort a spreadsheet", "")
            .exchanges(pairs.into_iter())
            .is_empty()
    );
    assert!(
        Focus::new("why is coffee bitter?", "")
            .exchanges(pairs.into_iter())
            .is_empty()
    );
    let notes = [
        "bluetooth firmware".into(),
        "network".into(),
        "latest".into(),
    ];
    assert_eq!(
        Focus::new("bluetooth", "").findings(&notes),
        ["bluetooth firmware", "latest"]
    );
}
