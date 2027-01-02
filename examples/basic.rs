//! Minimal standalone use of bd-context.
use bd_context::{
    Error,
    request::{Budget, Request},
};
use serde_json::json;

fn main() -> Result<(), Error> {
    let observation = json!({"source":"sample", "count":3});
    let packet = Budget::default().build(&Request {
        model: "local",
        system: "Summarize the sample",
        question: "How many?",
        task: None,
        observations: &[observation],
    })?;
    println!("{}", packet.breakdown());
    Ok(())
}
