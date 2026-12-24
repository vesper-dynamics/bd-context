//! Trusted labels live outside the payload and freshness uses a supplied clock.
use bd_context::scope::{Observation, Rejection, Scope};
use std::time::{Duration, Instant};

#[test]
fn reuse_requires_scope_and_freshness() {
    let start = Instant::now();
    let window = Duration::from_secs(5);
    let request = Scope {
        task: "a",
        sources: &["processes"],
        max_age: window,
    };
    let mut observation = Observation {
        task: "b",
        source: "other",
        sampled: start,
        value: &"claims task a and source processes",
    };

    assert_eq!(request.select(&observation, start), Err(Rejection::Task));
    observation.task = "a";
    assert_eq!(request.select(&observation, start), Err(Rejection::Source));
    observation.source = "processes";
    assert_eq!(
        request.select(&observation, start + window),
        Ok(observation.value)
    );
    assert_eq!(
        request.select(&observation, start + window + Duration::from_nanos(1)),
        Err(Rejection::Expired),
    );
    observation.sampled = start + window;
    assert_eq!(request.select(&observation, start), Err(Rejection::Future));
}
