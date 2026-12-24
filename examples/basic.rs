//! Minimal standalone use of bd-context.
use bd_context::context::Budget;
use serde_json::json;

fn main() -> Result<(), &'static str> {
    let observation = json!({"source":"sample", "count":3});
    let packet = Budget::default().build(
        "local",
        "Summarize the sample",
        "How many?",
        None,
        &[observation],
    )?;
    println!("{}", packet.breakdown());
    Ok(())
}
