//! Reject stale or unrelated cached evidence before inspecting its payload.
//! Only the host can issue trusted labels or authorize access to a source.
use std::time::{Duration, Instant};

/// Metadata supplied by the host at observation time. Keep this separate
/// from untrusted JSON fields, which may make arbitrary claims of origin.
pub struct Observation<'a, T> {
    /// Local source identifier.
    pub source: &'a str,
    /// Activity or task identity, unique for this session.
    pub task: &'a str,
    /// Monotonic timestamp recorded when the host sampled the source.
    pub sampled: Instant,
    /// Original record. No copy is needed to decide scope.
    pub value: &'a T,
}

/// One operation's permitted input and freshness window.
pub struct Scope<'a> {
    /// Exact host-assigned activity identity.
    pub task: &'a str,
    /// Source identifiers authorized for this specific request.
    pub sources: &'a [&'a str],
    /// Maximum age at reuse, inclusive.
    pub max_age: Duration,
}

/// Reasons to discard a cached record without inspecting its contents.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rejection {
    /// The record belongs to another activity or lacks an identity.
    Task,
    /// The source is absent from this operation's allowlist.
    Source,
    /// The recorded sample lies after the supplied reference time.
    Future,
    /// The host must refresh the sample before it can be used.
    Expired,
}

impl std::fmt::Display for Rejection {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Task => "the observation belongs to another activity",
            Self::Source => "the observation source is not allowed here",
            Self::Future => "the observation is newer than the reference time",
            Self::Expired => "the observation is too old",
        })
    }
}

impl std::error::Error for Rejection {}

impl Scope<'_> {
    /// Return a borrowed payload only for a fresh, in-scope sample.
    /// This check grants no permission to collect or export new data.
    pub fn select<'a, T>(
        &self,
        record: &Observation<'a, T>,
        now: Instant,
    ) -> Result<&'a T, Rejection> {
        if self.task.trim().is_empty() || record.task != self.task {
            return Err(Rejection::Task);
        }
        if record.source.trim().is_empty() || !self.sources.contains(&record.source) {
            return Err(Rejection::Source);
        }
        let age = now
            .checked_duration_since(record.sampled)
            .ok_or(Rejection::Future)?;
        if age > self.max_age {
            return Err(Rejection::Expired);
        }
        Ok(record.value)
    }
}
