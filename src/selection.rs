//! Workers can name observations, never supply replacement facts. All lines
//! are projected from the original in-memory page, including after fallback.
use crate::{
    Error,
    evidence::{Hit, Page, excerpt},
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeSet;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Selection {
    lines: Vec<u64>,
    insufficient: bool,
}

/// Typed inspectors already own their bounded source rows. Assign stable
/// one-based references for a single request without parsing text as a file.
pub fn numbered(records: impl IntoIterator<Item = String>) -> Page {
    let mut page = Page {
        from_line: 1,
        ..Page::default()
    };
    for (index, row) in records.into_iter().take(17).enumerate() {
        if index == 16 {
            return page;
        }
        page.matches += 1;
        page.hits.push(Hit {
            line: page.matches,
            location: None,
            excerpt: excerpt(&row, 0),
            score: 0,
            represented: 1,
            similarity: None,
            whole: row.chars().nth(240).is_none(),
        });
    }
    page.reached_end = true;
    page
}

/// Offer the worker only numbered excerpts. Keep file coordinates local.
pub fn candidates(page: &Page) -> Value {
    json!({"hits":page.hits.iter().map(|h|json!([h.line,h.excerpt])).collect::<Vec<_>>()})
}

/// Strip one optional Markdown fence. The caller must still validate the
/// entire JSON payload, including the schema and any selected references.
pub fn payload(s: &str) -> &str {
    let text = s.trim();
    if let Some(inner) = text.strip_prefix("```").and_then(|s| s.strip_suffix("```")) {
        return inner.strip_prefix("json").unwrap_or(inner).trim();
    }
    text
}

/// Accept one to six distinct references to the supplied page. Reject
/// malformed, insufficient, duplicate or unknown references as a unit.
pub fn validate(page: &Page, answer: &str) -> Result<BTreeSet<u64>, Error> {
    let selection: Selection =
        serde_json::from_str(payload(answer)).map_err(|_| Error::InvalidSelection)?;
    let ids: BTreeSet<_> = selection.lines.iter().copied().collect();
    if selection.insufficient
        || ids.is_empty()
        || ids.len() > 6
        || ids.len() != selection.lines.len()
    {
        return Err(Error::UnusableSelection);
    }
    if ids
        .iter()
        .any(|id| !page.hits.iter().any(|h| h.line == *id))
    {
        return Err(Error::UnknownReference);
    }
    Ok(ids)
}

/// Project validated IDs onto original text and preserve boundary samples.
/// With no selection, use the deterministic leading sample and last row.
pub fn project(page: &Page, selected: Option<&BTreeSet<u64>>) -> Value {
    let mut lines = Vec::new();
    for (index, h) in page.hits.iter().enumerate() {
        // Retain independent boundary samples even if the model overlooks them.
        if selected.map_or(index < 7, |ids| ids.contains(&h.line))
            || index == 0
            || index + 1 == page.hits.len()
        {
            let mut row = json!({"line":h.line,"excerpt":h.excerpt});
            if h.represented > 1 {
                row["observed_copies_including_this_line"] = json!(h.represented);
            }
            lines.push(row);
        }
    }
    json!({"from_line":page.from_line, "candidates":page.hits.len(), "matches_scanned":page.matches,"reached_eof":page.reached_end,"skipped":page.skipped,
        "excerpts_only":true,"selected_by_worker":selected.is_some(),"lines":lines})
}

#[test]
fn worker_cannot_fabricate_or_hide_boundaries() {
    let data = (1..=15).map(|i| format!("event {i}\n")).collect::<String>();
    let page = crate::evidence::Query::parse(crate::evidence::Mode::Literal, "event")
        .unwrap()
        .scan(
            data.as_bytes(),
            &crate::evidence::ScanOptions::new(1024, std::time::Duration::from_secs(1)),
        )
        .unwrap();
    for bad in [
        r#"{"lines":[16],"insufficient":false}"#,
        r#"{"lines":[2,2],"insufficient":false}"#,
        r#"{"lines":[1],"insufficient":true}"#,
    ] {
        assert!(validate(&page, bad).is_err());
    }
    let good = validate(&page, r#"{"lines":[5],"insufficient":false}"#).unwrap();
    for fence in ["```json", "```"] {
        let fenced = format!("{fence}\n{{\"lines\":[5],\"insufficient\":false}}\n```");
        assert_eq!(validate(&page, &fenced).unwrap(), good);
        assert!(validate(&page, &format!("extra {fenced}")).is_err());
        assert!(validate(&page, &fenced.replace("[5]", "[5,5]")).is_err());
        assert!(validate(&page, &fenced.replace("false", "false,\"other\":1")).is_err());
    }
    let p = project(&page, Some(&good));
    assert_eq!(p["lines"][1]["excerpt"], "event 5");
    assert_eq!(p["lines"][2]["line"], 15);
}

#[test]
fn a_numbered_row_cannot_create_extra_references_by_embedding_newlines() {
    let page = numbered(["first\nsecond".into(), "last".into()]);
    assert_eq!(page.hits.len(), 2);
    assert!(validate(&page, r#"{"lines":[3],"insufficient":false}"#).is_err());
    assert_eq!(
        validate(&page, r#"{"lines":[2],"insufficient":false}"#).unwrap(),
        [2].into()
    );
}
