//! Recognize small, explicit inventory questions. Host policy still decides
//! whether to read each source. Unknown words deliberately stop prefetch.
use super::normalize;

/// Return the requested hardware sources, once each and in question order.
/// Do not infer local scope from a device name or a fuzzy guide match.
pub fn inventory(question: &str) -> Vec<&'static str> {
    let words = normalize(question);
    let padded = format!(" {words} ");
    let local = [
        "do i have",
        "my",
        "this machine",
        "this computer",
        "this pc",
        "this system",
    ]
    .iter()
    .any(|cue| padded.contains(&format!(" {cue} ")));
    if !local || words.len() > 180 {
        return Vec::new();
    }

    let mut ids = Vec::new();
    let mut asks = false;
    for word in words.split_whitespace() {
        let source = match word {
            "ram" | "memory" => "memory",
            "cpu" | "processor" | "cpus" | "processors" => "cpu",
            "gpu" | "gpus" | "graphics" => "graphics",
            "what" | "which" | "how" | "show" | "list" | "tell" | "identify" => {
                asks = true;
                continue;
            }
            "i" | "me" | "my" | "the" | "this" | "system" | "pc" | "computer" | "machine"
            | "have" | "do" | "does" | "is" | "are" | "in" | "on" | "and" | "much" | "many"
            | "card" | "cards" | "model" | "installed" | "physical" | "about" | "please"
            | "brief" | "briefly" | "keep" | "it" | "short" | "kind" | "of" | "s" => continue,
            _ => return Vec::new(),
        };
        if !ids.contains(&source) {
            ids.push(source);
        }
    }
    if asks { ids } else { Vec::new() }
}

/// Refresh only the immediately preceding inventory for short, unambiguous
/// references. The previous assistant's answer cannot authorize a source.
pub fn refresh_inventory(question: &str, prior: &[&str]) -> bool {
    match normalize(question).as_str() {
        "check again" | "refresh" | "check that again" => !prior.is_empty(),
        "are they both being used"
        | "are they both in use"
        | "are they being used"
        | "are they in use"
        | "which one is being used"
        | "is it being used" => prior == ["graphics"],
        _ => false,
    }
}

#[test]
fn only_explicit_local_inventory_is_collected() {
    assert_eq!(
        inventory("How much RAM and what CPU does this machine have? Keep it brief."),
        ["memory", "cpu"]
    );
    assert_eq!(
        inventory("Which CPU, RAM and GPUs do I have?"),
        ["cpu", "memory", "graphics"]
    );
    assert_eq!(inventory("What is my CPU and processor model?"), ["cpu"]);
    for q in [
        "RAM and CPU",
        "What is a CPU?",
        "What is my friend's CPU?",
        "What GPU does this machine need?",
        "How much RAM would my VM have?",
        "What CPU is in my other computer?",
        "What CPU and RAM do I have on my server?",
        "What is the temperature of my CPU and GPU?",
        "Do not show my CPU",
    ] {
        assert!(inventory(q).is_empty(), "{q}");
    }
    assert!(refresh_inventory(
        "Are they both being used?",
        &["graphics"]
    ));
    assert!(!refresh_inventory(
        "Are they both being used?",
        &["memory", "cpu"]
    ));
}
