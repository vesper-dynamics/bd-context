//! One serialization boundary for model requests. The current operation must
//! fit on its own. Additional receipts are optional and remain attributable.
mod chat;
pub use chat::{ChatRequest, ExternalPacket, Turn, TurnRole};

use crate::{
    CleanStats, Error,
    clean::{clean_text, clean_value, walk},
    compact_observation,
};
use bd_praxis::{Receipt, Step, Task};
use serde::Serialize;
use serde_json::{Value, json};

/// The optional provider setting. Omitting it leaves the server in control.
/// Explicit `none` is a request to disable reasoning on supporting servers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReasoningEffort {
    /// Request no reasoning.
    None,
    /// Smallest reasoning budget.
    Minimal,
    /// Low reasoning budget.
    Low,
    /// Medium reasoning budget.
    Medium,
    /// High reasoning budget.
    High,
}

impl ReasoningEffort {
    /// Accept only the shared, exact wire vocabulary.
    pub fn parse(value: &str) -> Option<Self> {
        [
            Self::None,
            Self::Minimal,
            Self::Low,
            Self::Medium,
            Self::High,
        ]
        .into_iter()
        .find(|level| level.as_str() == value)
    }

    /// Value used in the configuration and on the wire.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Minimal => "minimal",
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
        }
    }
}

/// Independent wire and token limits. The token estimate is conservative.
#[derive(Clone, Copy, Debug)]
pub struct Budget {
    /// Maximum serialized request size, after JSON escaping.
    pub max_bytes: usize,
    /// Model context capacity including generation.
    pub context_tokens: usize,
    /// Reserved completion tokens.
    pub output_tokens: usize,
    /// Omitted unless explicitly requested by the user.
    pub reasoning_effort: Option<ReasoningEffort>,
}

impl Default for Budget {
    fn default() -> Self {
        Self {
            max_bytes: 16000,
            context_tokens: 32768,
            output_tokens: 4096,
            reasoning_effort: None,
        }
    }
}

/// The exact request bytes and the number of older receipts left out.
pub struct Packet {
    /// Complete provider envelope encoded as UTF-8 JSON, including framing fields.
    pub body: Vec<u8>,
    /// Count of earlier receipts excluded by the byte or count limit.
    pub dropped: usize,
    /// Encoded system string, including its JSON quotes.
    pub system_bytes: usize,
    /// Encoded request value, including both layers of escaping.
    pub request_bytes: usize,
    /// Encoded observation list including brackets.
    pub observations_bytes: usize,
    /// Encoded task fields and receipts beyond the empty envelope.
    pub task_bytes: usize,
    /// Removed controls and redundant whitespace.
    pub sanitized_chars: usize,
    /// Credentials replaced in automated observations.
    pub redacted_tokens: usize,
    /// Observation rows or strings were shortened.
    pub observations_clipped: bool,
}

impl Packet {
    /// On-wire section sizes plus protocol overhead sum to the body length.
    pub fn breakdown(&self) -> String {
        // Packet fields are public for transport clients. Even inconsistent
        // caller-supplied metrics must not underflow the diagnostics path.
        let frame = self
            .body
            .len()
            .saturating_sub(self.system_bytes)
            .saturating_sub(self.request_bytes)
            .saturating_sub(self.observations_bytes)
            .saturating_sub(self.task_bytes);
        format!(
            "Bytes · system {} · request {} · observations {} · task {} · framing {}\nSanitized {} · redacted {} · compacted {}",
            self.system_bytes,
            self.request_bytes,
            self.observations_bytes,
            self.task_bytes,
            frame,
            self.sanitized_chars,
            self.redacted_tokens,
            self.observations_clipped
        )
    }
}

/// Inputs for one self-contained local request.
#[derive(Clone, Copy)]
pub struct Request<'a> {
    /// Selected model name.
    pub model: &'a str,
    /// System instructions.
    pub system: &'a str,
    /// Current request. Never truncated.
    pub question: &'a str,
    /// Plan whose focus, rules and receipts accompany the request.
    pub task: Option<&'a Task>,
    /// Host observations. Cleaned, masked and compacted before encoding.
    pub observations: &'a [Value],
}

#[derive(Serialize)]
struct Content<'a> {
    request: &'a str,
    observations: &'a [Value],
    receipts: Vec<Execution<'a>>,
    #[serde(flatten)]
    plan: Option<PlanContext<'a>>,
}

#[derive(Serialize)]
struct PlanContext<'a> {
    task: FocusContext<'a>,
    user_findings: Vec<&'a String>,
    earlier_findings_omitted: usize,
    pending_step_count: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    latest_execution: Option<Execution<'a>>,
}

#[derive(Serialize)]
struct FocusContext<'a> {
    goal: &'a str,
    constraints: &'a [String],
    focus: Option<&'a Step>,
    step_index: usize,
    state: &'static str,
}

/// A prior attempt can explain a revision without proving the current step.
#[derive(Serialize)]
struct Execution<'a> {
    #[serde(flatten)]
    receipt: &'a Receipt,
    current: bool,
}

impl<'a> Execution<'a> {
    fn project(task: &Task, receipt: &'a Receipt) -> Self {
        Self {
            receipt,
            current: task.is_current(receipt),
        }
    }
}

impl<'a> From<&'a Task> for PlanContext<'a> {
    fn from(task: &'a Task) -> Self {
        const FINDINGS: usize = 4;
        Self {
            task: FocusContext {
                goal: task.goal(),
                constraints: task.constraints(),
                focus: task.focus(),
                step_index: task.index(),
                state: task.state().as_str(),
            },
            user_findings: task.findings().iter().rev().take(FINDINGS).collect(),
            earlier_findings_omitted: task.findings().len().saturating_sub(FINDINGS),
            pending_step_count: task.steps().len() - task.index(),
            latest_execution: task.receipts().last().map(|r| Execution::project(task, r)),
        }
    }
}

impl Budget {
    /// Reserve output and framing first. Exhaustion leaves no input budget.
    pub fn input_limit(&self) -> usize {
        self.max_bytes.min(
            self.context_tokens
                .saturating_sub(self.output_tokens.saturating_add(256)),
        )
    }

    /// Serialize a complete request. Mandatory content is never truncated.
    /// Try older receipts newest first, skipping any single oversized receipt.
    ///
    /// # Errors
    /// Returns an error before transmission when encoding fails or the mandatory
    /// request exceeds [the available input budget](Self::input_limit).
    pub fn build(&self, req: &Request<'_>) -> Result<Packet, Error> {
        const PRIOR_RECEIPTS: usize = 6;
        let mut request = serde_json::to_value(Content {
            request: req.question,
            observations: &[],
            receipts: Vec::new(),
            plan: req.task.map(PlanContext::from),
        })
        .map_err(|_| Error::Encode)?;
        let (system, mut stats) = clean_text(req.system, None);
        walk(&mut request, None, &mut stats);
        let mut observations = Vec::with_capacity(req.observations.len());
        let mut clipped = false;
        for item in req.observations {
            // Inspectors label their source. Worker/file packets have their
            // own sampling and must retain every referenced line number.
            let (value, delta) = if item.get("source").is_some() {
                compact_observation(item, 5600)?
            } else {
                clean_value(item, 5600)
            };
            clipped |= delta.clipped_strings > 0 || value.get("omitted_entries").is_some();
            stats += delta;
            observations.push(value);
        }
        request["observations"] = Value::Array(observations);
        let limit = self.input_limit();
        let mut body = self.encode(req.model, &system, &request)?;
        if body.len() > limit {
            return Err(Error::OverBudget);
        }
        let mut dropped = 0;
        if let Some(task) = req.task {
            for receipt in task.receipts().iter().rev().skip(1) {
                let receipts = request["receipts"].as_array_mut().ok_or(Error::Encode)?;
                if receipts.len() == PRIOR_RECEIPTS {
                    dropped += 1;
                    continue;
                }
                let mut row = json!(Execution::project(task, receipt));
                let mut delta = CleanStats::default();
                walk(&mut row, None, &mut delta);
                receipts.push(row);
                let candidate = self.encode(req.model, &system, &request)?;
                if candidate.len() > limit {
                    request["receipts"]
                        .as_array_mut()
                        .ok_or(Error::Encode)?
                        .pop();
                    dropped += 1;
                } else {
                    body = candidate;
                    stats += delta;
                }
            }
        }
        // Account in serialized bytes, not character counts or tokenizer estimates.
        // Subtract the outer pair of quotes shared by the entire content string.
        let escaped = |v: &Value| json!(v.to_string()).to_string().len() - 2;
        let baseline = json!({"request":request["request"],"observations":request["observations"],"receipts":[]});
        Ok(Packet {
            body,
            dropped,
            system_bytes: json!(system).to_string().len(),
            request_bytes: escaped(&request["request"]),
            observations_bytes: escaped(&request["observations"]),
            task_bytes: escaped(&request) - escaped(&baseline),
            sanitized_chars: stats.stripped_chars,
            redacted_tokens: stats.redacted_tokens,
            observations_clipped: clipped,
        })
    }

    fn encode(&self, model: &str, system: &str, content: &Value) -> Result<Vec<u8>, Error> {
        let mut body = json!({
            "model": model,
            "stream": true,
            "max_tokens": self.output_tokens,
            "messages": [
                {"role": "system", "content": system},
                {"role": "user", "content": content.to_string()}
            ]
        });
        if let Some(level) = self.reasoning_effort {
            body["reasoning_effort"] = json!(level.as_str());
        }
        serde_json::to_vec(&body).map_err(|_| Error::EncodeRequest)
    }
}
