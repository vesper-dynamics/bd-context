//! Assert the serialized contract a provider actually receives. This also
//! protects the more restrictive text-only envelope used by HTTPS.
use bd_context::{
    Error,
    request::{Budget, ChatRequest, Packet, ReasoningEffort, Request, Turn, TurnRole},
};
use bd_praxis::{Check, Outcome, Step, Task, Verdict};
use serde_json::{Value, json};

fn contents(packet: &Packet) -> Value {
    let wire: Value = serde_json::from_slice(&packet.body).unwrap();
    serde_json::from_str(wire["messages"][1]["content"].as_str().unwrap()).unwrap()
}

fn step() -> Step {
    Step {
        title: "Inspect".into(),
        command: "true".into(),
        verify: "read the result".into(),
        check: Default::default(),
    }
}

#[test]
fn text_only_request_has_no_task_fields_and_fits_exactly() {
    let mut budget = Budget::default();
    let request = "quote \" slash \\ 🦀\n";
    let build = |budget: Budget| {
        budget.build(&Request {
            model: "model",
            system: "guide",
            question: request,
            task: None,
            observations: &[],
        })
    };
    let packet = build(budget).unwrap();
    assert_eq!(
        contents(&packet),
        json!({"request":request,"observations":[],"receipts":[]})
    );
    budget.max_bytes = packet.body.len();
    assert_eq!(build(budget).unwrap().body, packet.body);
    budget.max_bytes -= 1;
    assert!(build(budget).is_err());
    budget.output_tokens = usize::MAX;
    assert_eq!(budget.input_limit(), 0);
}

#[test]
fn oversized_history_does_not_hide_smaller_evidence_or_drop_the_current_attempt() {
    let mut task = Task::new("test", vec![step(), step(), step()]).unwrap();
    task.record("small".into(), Outcome::exited(0)).unwrap();
    task.record("x".repeat(8192), Outcome::exited(0)).unwrap();
    task.record("failed".into(), Outcome::exited(7)).unwrap();
    for i in 1..=6 {
        task.add_finding(&format!("note {i}")).unwrap();
    }
    let budget = Budget {
        max_bytes: 2048,
        ..Budget::default()
    };
    let build = |task: &Task| {
        budget.build(&Request {
            model: "model",
            system: "guide",
            question: "next",
            task: Some(task),
            observations: &[],
        })
    };
    let packet = build(&task).unwrap();
    let request = contents(&packet);
    assert_eq!(packet.dropped, 1);
    assert_eq!(request["receipts"][0]["submitted"], "small");
    assert_eq!(
        request["user_findings"],
        json!(["note 6", "note 5", "note 4", "note 3"])
    );
    assert_eq!(request["earlier_findings_omitted"], 2);
    assert_eq!(request["latest_execution"]["current"], true);
    task.revise(vec![step()]).unwrap();
    assert_eq!(
        contents(&build(&task).unwrap())["latest_execution"]["current"],
        false
    );
    task.record("x".repeat(8192), Outcome::exited(0)).unwrap();
    assert!(build(&task).is_err());
}

#[test]
fn effort_is_opt_in_and_costs_wire_bytes_before_admission() {
    let mut b = Budget::default();
    let build = |budget: Budget| {
        budget.build(&Request {
            model: "m",
            system: "guide",
            question: "ask",
            task: None,
            observations: &[],
        })
    };
    let plain = build(b).unwrap();
    let value: Value = serde_json::from_slice(&plain.body).unwrap();
    assert!(value.get("reasoning_effort").is_none());
    assert_eq!(value["max_tokens"], 4096);
    b.reasoning_effort = Some(ReasoningEffort::None);
    let with = build(b).unwrap();
    assert!(with.body.len() > plain.body.len());
    assert_eq!(
        serde_json::from_slice::<Value>(&with.body).unwrap()["reasoning_effort"],
        "none"
    );
    b.max_bytes = with.body.len() - 1;
    assert!(build(b).is_err());
}

#[test]
fn protect_observations_without_rewriting_user_commands() {
    use bd_context::{clean_text, clean_value};
    let text = "a\x1b]52;X\x07\x1b[31mhi\x1b[0m\u{202e}\u{e0051}\u{200b}\r\nb\r\x00\t";
    assert_eq!(clean_text(text, None).0, "ahi\nb\n\t");
    assert_eq!(clean_text("a\x1b]a\x1b\\b\x1b7c", None).0, "abc");
    assert_eq!(clean_text("a🦀", Some(4)).0, "a");
    let (v, stats) = clean_value(&json!(["🦀abc", "  a  \n\n\n\nb"]), 6);
    assert_eq!(v, json!(["🦀ab", "  a\n\n\n"]));
    assert_eq!(stats.clipped_strings, 2);
    let secret = "ghp_example0001";
    let row = json!({"hits":[[1,secret],[2,"Authorization: Bearer abcdef"],[3,"https://test/?password=abc&token=123"],[4,"-----BEGIN RSA PRIVATE KEY-----\nabc\n-----END RSA PRIVATE KEY-----"]]});
    let mut b = Budget::default();
    let build = |b: Budget| {
        b.build(&Request {
            model: "model",
            system: "guide",
            question: &format!("  {secret}\u{200c}\t  "),
            task: None,
            observations: std::slice::from_ref(&row),
        })
    };
    let p = build(b).unwrap();
    assert_eq!(p.redacted_tokens, 5);
    assert_eq!(p.sanitized_chars, 1);
    assert_eq!(contents(&p)["request"], format!("  {secret}\t  "));
    assert_eq!(
        contents(&p)["observations"]
            .to_string()
            .matches("[REDACTED]")
            .count(),
        5
    );
    assert!(!contents(&p)["observations"].to_string().contains(secret));
    assert_eq!(p.task_bytes, 0);
    assert_eq!(p.system_bytes, 7);
    assert!(p.breakdown().contains("redacted 5"));
    b.max_bytes = p.body.len();
    assert_eq!(build(b).unwrap().body, p.body);
    b.max_bytes -= 1;
    assert!(build(b).is_err());
}

#[test]
fn compact_arrays_before_clipping_leaves_and_keep_provenance() {
    use bd_context::compact_observation;
    let item = json!({"source":"fixture","data":{"events":vec!["alert";3000]}});
    let p = Budget::default()
        .build(&Request {
            model: "model",
            system: "guide",
            question: "ask",
            task: None,
            observations: &[item],
        })
        .unwrap();
    let v = &contents(&p)["observations"][0];
    assert!(p.observations_clipped && v["partial"] == true && v.get("prefix").is_none());
    assert_eq!(
        v["data"]["events"].as_array().unwrap().len() as u64
            + v["omitted_entries"].as_u64().unwrap(),
        3000
    );
    assert!(v.to_string().len() <= 5600 && v.get("clipped").is_none());
    let (v, _) =
        compact_observation(&json!({"source":"a","data":["🦀".repeat(1000)]}), 200).unwrap();
    assert!(v.to_string().len() <= 200 && v["clipped"] == true && v["source"] == "a");

    let (clean, _) = bd_context::clean_text("before\x1b]0;unterminated\nafter", None);
    assert_eq!(clean, "before\nafter");
    let (clean, _) = bd_context::clean_text("a\x1b[38;5;\nb", None);
    assert_eq!(clean, "a\nb");
}

#[test]
fn build_chat_drops_oldest_turns_before_failing_and_cleans_tool_results() {
    let budget = Budget {
        max_bytes: 900,
        ..Budget::default()
    };
    let history = vec![
        Turn {
            role: TurnRole::User,
            content: "old ".repeat(120),
        },
        Turn {
            role: TurnRole::Assistant,
            content: "reply ".repeat(120),
        },
        Turn {
            role: TurnRole::User,
            content: "recent question".into(),
        },
        Turn {
            role: TurnRole::Assistant,
            content: "recent answer".into(),
        },
    ];
    let tool_msgs = vec![json!({
        "role": "tool",
        "tool_call_id": "c1",
        "content": "Authorization: Bearer secret123456\x1b[31m ok\x1b[0m"
    })];
    let p = budget
        .build_chat(&ChatRequest {
            model: "demo",
            system: "You are Weft.",
            history: &history,
            question: "are they good?",
            observations: &[],
            tool_messages: &tool_msgs,
            tools: None,
            task: None,
        })
        .unwrap();
    assert_eq!(p.dropped, 2);
    assert_eq!(p.redacted_tokens, 1);
    let body = String::from_utf8(p.body).unwrap();
    assert!(!body.contains("secret123456"));
    assert!(body.contains("[REDACTED]"));
    assert!(body.contains("recent question"));
    assert!(!body.contains("old old"));
}

#[test]
fn external_packet_contains_only_explicit_text() {
    let ext = Budget::default()
        .build_external("remote-model", "External text only.", "explain df -h")
        .unwrap();
    let json: Value = serde_json::from_slice(ext.as_bytes()).unwrap();
    assert!(json.get("tools").is_none());
    let user: Value =
        serde_json::from_str(json["messages"][1]["content"].as_str().unwrap()).unwrap();
    assert_eq!(user["request"], "explain df -h");
    assert_eq!(user["observations"], json!([]));
    assert_eq!(user["receipts"], json!([]));
    assert!(user.get("task").is_none());
}

#[test]
fn chat_task_projection_is_scoped_and_never_drops_rules_to_fit() {
    let mut task = Task::new("investigate", vec![step(), step()]).unwrap();
    task.constrain("do not write").unwrap();
    task.record("raw-receipt-secret".into(), Outcome::exited(1))
        .unwrap();
    let history = [
        Turn {
            role: TurnRole::User,
            content: "failure unrelated".into(),
        },
        Turn {
            role: TurnRole::Assistant,
            content: "hidden".into(),
        },
    ];
    let req = ChatRequest {
        model: "m",
        system: "s",
        history: &history,
        question: "failure?",
        observations: &[],
        tool_messages: &[],
        tools: None,
        task: Some(&task),
    };
    let mut budget = Budget::default();
    let packet = budget.build_chat(&req).unwrap();
    assert_eq!(packet.dropped, 2);
    assert!(packet.task_bytes > 0);
    let projection = &contents(&packet)["praxis"];
    assert_eq!(projection["constraints"][0], "do not write");
    assert_eq!(projection["focus"]["status"], "failed");
    assert_eq!(projection["latest_attempt"]["exit"], 1);
    assert_eq!(
        projection["latest_attempt"]["edited_before_submission"],
        true
    );
    assert_eq!(projection["verified_steps"], 0);
    assert!(!String::from_utf8_lossy(&packet.body).contains("raw-receipt-secret"));
    budget.max_bytes = packet.body.len() - 1;
    assert_eq!(budget.build_chat(&req).err(), Some(Error::OverBudget));
    assert_eq!(task.receipts().len(), 1);
}

#[test]
fn escaped_tool_messages_stay_structured_and_paired_under_pressure() {
    let mut messages = vec![];
    for id in ["one", "two"] {
        messages.push(
            json!({"role":"assistant","tool_calls":[{"id":id,"type":"function",
            "function":{"name":"read_file","arguments":"{}"}}]}),
        );
        messages.push(json!({"role":"tool","tool_call_id":id,
            "content":json!({"path":"test","content":format!("Authorization: Bearer abcdefghijklmnop\n{}","🦀\"".repeat(2000))}).to_string()}));
    }
    let req = ChatRequest {
        model: "m",
        system: "s",
        history: &[],
        question: "test",
        observations: &[],
        tool_messages: &messages,
        tools: None,
        task: None,
    };
    let p = Budget {
        max_bytes: 2300,
        ..Default::default()
    }
    .build_chat(&req)
    .unwrap();
    assert!(p.body.len() <= 2300 && p.observations_clipped);
    assert!(!String::from_utf8_lossy(&p.body).contains("abcdefghijklmnop"));
    let wire: Value = serde_json::from_slice(&p.body).unwrap();
    let rows = &wire["messages"];
    for n in [2, 4] {
        assert_eq!(rows[n]["tool_calls"][0]["id"], rows[n + 1]["tool_call_id"]);
        let data: Value = serde_json::from_str(rows[n + 1]["content"].as_str().unwrap()).unwrap();
        assert_eq!(data["partial"], true);
        assert_eq!(data["path"], "test");
    }
}

#[test]
fn inconsistent_client_counters_cannot_break_diagnostics() {
    let mut packet = Budget::default()
        .build(&Request {
            model: "local",
            system: "review",
            question: "status",
            task: None,
            observations: &[],
        })
        .unwrap();
    packet.system_bytes = usize::MAX;
    assert!(packet.breakdown().contains("framing 0"));
}

#[test]
fn task_uses_current_proof_even_when_last_execution_succeeded() {
    let mut task = Task::new("test", vec![step(), step(), step()]).unwrap();
    task.record("true".into(), Outcome::exited(0)).unwrap();
    task.record(
        "true".into(),
        Outcome {
            verdict: Verdict::ExitZero,
            ..Outcome::exited(0)
        },
    )
    .unwrap();
    task.attest(1, Verdict::Contradicted("later mismatch".into()))
        .unwrap();
    let build = |task: &Task| {
        let req = ChatRequest {
            model: "m",
            system: "s",
            history: &[],
            question: "next?",
            observations: &[],
            tool_messages: &[],
            tools: None,
            task: Some(task),
        };
        contents(&Budget::default().build_chat(&req).unwrap())
    };
    let data = build(&task);
    assert_eq!(
        data["praxis"]["unverified_prior_steps"],
        json!({"contradicted":[1], "exit_zero_only":[2]})
    );
    assert_eq!(data["praxis"]["focus"]["number"], 3);
    assert_eq!(
        data["praxis"]["evidence_gap"],
        json!({"step":1,"execution":1,"status":"contradicted"})
    );
    task.attest(1, Verdict::Confirmed("confirmed".into()))
        .unwrap();
    let updated = build(&task);
    assert_eq!(updated["praxis"]["verified_step_numbers"], json!([1]));
    assert_eq!(updated["praxis"]["evidence_gap"]["step"], 2);
    task.reopen(0).unwrap();
    let reopened = build(&task);
    assert_eq!(reopened["praxis"]["verified_step_numbers"], json!([]));
    assert_eq!(reopened["praxis"]["evidence_gap"], Value::Null);
}

#[test]
fn a_full_task_keeps_early_gaps_under_a_small_wire_limit() {
    let mut task = Task::new("audit", vec![step()]).unwrap();
    for _ in 1..128 {
        task.skip().unwrap();
        task.append(step()).unwrap();
    }
    let req = ChatRequest {
        model: "m",
        system: "s",
        history: &[],
        question: "unverified?",
        observations: &[],
        tool_messages: &[],
        tools: None,
        task: Some(&task),
    };
    let budget = Budget {
        max_bytes: 1600,
        ..Budget::default()
    };
    let packet = budget.build_chat(&req).unwrap();
    let data = contents(&packet);
    assert_eq!(
        data["praxis"]["unverified_prior_steps"]["skipped"],
        json!((1..128).collect::<Vec<_>>())
    );
    assert_eq!(data["praxis"]["focus"]["status"], "proposed");
    assert!(packet.body.len() <= 1600);
}

#[test]
fn task_focus_names_the_proof_without_copying_check_text() {
    let mut file = step();
    file.check = Check::FileExact {
        path: "run.sh".into(),
        text: "private-expectation\n".into(),
        executable: true,
    };
    let task = Task::new("Test", vec![file]).unwrap();
    let request = ChatRequest {
        model: "model",
        system: "test",
        question: "which check?",
        history: &[],
        observations: &[],
        tool_messages: &[],
        tools: None,
        task: Some(&task),
    };
    let packet = Budget::default().build_chat(&request).unwrap();
    let data = contents(&packet);
    assert_eq!(
        data["praxis"]["focus"]["check"],
        json!({"kind":"file_exact","bytes":20,"executable":true})
    );
    assert!(!data.to_string().contains("private-expectation"));
}
