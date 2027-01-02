//! Multi-turn local `/ask` packet assembly with optional tool definitions and
//! in-flight tool messages. Rebuild from originals at each budget tier.
use super::{Budget, Packet, Request};
use crate::{
    CleanStats, Error, Focus,
    clean::{clean_text, clean_value, walk},
};
use bd_praxis::{Check, StepProgress, Task};
use serde_json::{Value, json};

/// Who wrote a prior chat message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TurnRole {
    /// The person asking.
    User,
    /// The model answering.
    Assistant,
}

impl TurnRole {
    /// Chat role on the wire.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::User => "user",
            Self::Assistant => "assistant",
        }
    }
}

/// One prior interactive `/ask` exchange kept in bounded session memory.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Turn {
    /// Author of the message.
    pub role: TurnRole,
    /// Cleaned message text.
    pub content: String,
}

/// Inputs for a multi-turn, tool-capable local `/ask` request.
#[derive(Clone, Copy)]
pub struct ChatRequest<'a> {
    /// Selected model name.
    pub model: &'a str,
    /// System instructions for this round.
    pub system: &'a str,
    /// Prior `/ask` turns (trimmed oldest-first if needed to fit the budget).
    pub history: &'a [Turn],
    /// Current user question.
    pub question: &'a str,
    /// Optional pre-collected host observations (e.g. explicit `@guide` pin).
    pub observations: &'a [Value],
    /// In-flight assistant tool-call and tool-result messages for this `/ask`.
    pub tool_messages: &'a [Value],
    /// Optional OpenAI-compatible tool definitions offered on this round.
    pub tools: Option<&'a [Value]>,
    /// Plan to project read-only. Its presence excludes prior turns.
    pub task: Option<&'a Task>,
}

impl Budget {
    /// Build a multi-turn local `/ask` packet with optional tool schemas,
    /// in-flight tool messages and a read-only plan projection.
    ///
    /// Prior turns are dropped oldest-first to fit, and a request about a task
    /// is isolated from them entirely. The question, plan constraints, protocol
    /// IDs and assistant call arguments are never clipped.
    ///
    /// # Errors
    /// Returns [`Error::OverBudget`] when mandatory current input, tool
    /// definitions, or tool observations exceed
    /// [the available input budget](Self::input_limit).
    pub fn build_chat(&self, req: &ChatRequest<'_>) -> Result<Packet, Error> {
        let task = req.task;
        let topic = task
            .map(|t| {
                format!(
                    "{} {}",
                    t.focus()
                        .map_or_else(String::new, |s| format!("{} {}", s.title, s.verify)),
                    t.goal()
                )
            })
            .unwrap_or_default();
        let focus = Focus::new(req.question, &topic);
        let chosen = if task.is_some() {
            Vec::new()
        } else {
            focus.exchanges(
                req.history
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|p| (p[0].content.as_str(), p[1].content.as_str())),
            )
        };
        let projection = task.map(|t| project(t, &focus));
        // Reserve room for schemas and framing, then share evidence space.
        // Exact escaped wire size below is always the final authority.
        let count = req.observations.len()
            + req
                .tool_messages
                .iter()
                .filter(|m| m["role"] == "tool")
                .count();
        let ceiling = (self.input_limit() / 2 / count.max(1)).clamp(384, 3200);
        for (rows, bytes) in [
            (6, ceiling),
            (4, ceiling.min(1400)),
            (3, ceiling.min(720)),
            (3, 320),
        ] {
            if let Some(packet) =
                self.try_chat(req, projection.as_ref(), &focus, &chosen, rows, bytes)?
            {
                return Ok(packet);
            }
            if count == 0 {
                break;
            }
        }
        Err(Error::OverBudget)
    }

    fn try_chat(
        &self,
        req: &ChatRequest<'_>,
        task: Option<&Value>,
        focus: &Focus,
        chosen: &[usize],
        rows: usize,
        bytes: usize,
    ) -> Result<Option<Packet>, Error> {
        let (system, mut stats) = clean_text(req.system, None);
        let (question, q_stats) = clean_text(req.question, None);
        stats += q_stats;

        let mut clean_obs = Vec::with_capacity(req.observations.len());
        let mut clipped = false;
        for item in req.observations {
            let (value, delta) = evidence(item, focus, rows, bytes)?;
            clipped |= delta.clipped_strings > 0 || value["partial"] == true;
            stats += delta;
            clean_obs.push(value);
        }

        let mut clean_tool_msgs = Vec::with_capacity(req.tool_messages.len());
        for msg in req.tool_messages {
            let mut m = msg.clone();
            if m.get("role").and_then(Value::as_str) == Some("tool") {
                let text = m["content"].as_str().ok_or(Error::MissingToolResult)?;
                if let Ok(data @ Value::Object(_)) = serde_json::from_str(text) {
                    let (value, delta) = evidence(&data, focus, rows, bytes)?;
                    clipped |= value["partial"] == true;
                    stats += delta;
                    m["content"] = Value::String(value.to_string());
                } else {
                    let (v, delta) = clean_value(&m["content"], bytes);
                    clipped |= delta.clipped_strings > 0;
                    stats += delta;
                    m["content"] = v;
                }
            } else {
                walk(&mut m, None, &mut stats);
            }
            clean_tool_msgs.push(m);
        }

        let mut user = json!({"request":question});
        if !clean_obs.is_empty() {
            user["observations"] = json!(clean_obs);
        }
        let mut task_bytes = 0;
        if let Some(snapshot) = task {
            let (data, delta) = clean_value(snapshot, usize::MAX);
            stats += delta;
            let before = json!(user.to_string()).to_string().len();
            user["praxis"] = data;
            task_bytes = json!(user.to_string()).to_string().len() - before;
        }
        let user_content = if task.is_none() && clean_obs.is_empty() {
            question.clone()
        } else {
            user.to_string()
        };
        let mut clean_history = Vec::new();
        for turn in chosen.iter().flat_map(|i| &req.history[2 * i..2 * i + 2]) {
            let (content, delta) = clean_text(&turn.content, Some(768));
            clean_history.push((
                Turn {
                    role: turn.role,
                    content,
                },
                delta,
            ));
        }

        let limit = self.input_limit();
        let mut start = 0;
        let body = loop {
            let mut messages = Vec::with_capacity(
                2 + clean_history.len().saturating_sub(start) + clean_tool_msgs.len(),
            );
            messages.push(json!({"role": "system", "content": system}));
            for (turn, _) in &clean_history[start..] {
                messages.push(json!({"role": turn.role.as_str(), "content": turn.content}));
            }
            messages.push(json!({"role": "user", "content": user_content}));
            messages.extend(clean_tool_msgs.iter().cloned());

            let mut envelope = json!({
                "model": req.model,
                "stream": true,
                "max_tokens": self.output_tokens,
                "messages": messages,
            });
            if let Some(level) = self.reasoning_effort {
                envelope["reasoning_effort"] = json!(level.as_str());
            }
            if let Some(defs) = req.tools
                && !defs.is_empty()
            {
                envelope["tools"] = Value::Array(defs.to_vec());
            }
            let encoded = serde_json::to_vec(&envelope).map_err(|_| Error::EncodeRequest)?;
            if encoded.len() <= limit {
                for (_, delta) in &clean_history[start..] {
                    stats += *delta;
                }
                break encoded;
            }
            if start >= clean_history.len() {
                return Ok(None);
            }
            start = (start + 2).min(clean_history.len());
        };

        let system_bytes = json!(system).to_string().len();
        let request_bytes = json!(question).to_string().len();
        let observations_bytes = if clean_obs.is_empty() && clean_tool_msgs.is_empty() {
            0
        } else {
            let obs_len = if clean_obs.is_empty() {
                0
            } else {
                serde_json::to_vec(&clean_obs).map_or(0, |v| v.len())
            };
            let tool_len: usize = clean_tool_msgs
                .iter()
                .filter(|m| m.get("role").and_then(Value::as_str) == Some("tool"))
                .map(|m| serde_json::to_vec(m).map_or(0, |v| v.len()))
                .sum();
            (obs_len + tool_len).min(
                body.len()
                    .saturating_sub(system_bytes + request_bytes + task_bytes),
            )
        };

        Ok(Some(Packet {
            body,
            dropped: req.history.len() - clean_history.len() + start,
            system_bytes,
            request_bytes,
            observations_bytes,
            task_bytes,
            sanitized_chars: stats.stripped_chars,
            redacted_tokens: stats.redacted_tokens,
            observations_clipped: clipped,
        }))
    }

    /// Build a strictly explicit-text-only packet for external HTTPS providers.
    /// Guarantees empty observations, empty receipts, no task state, no tools
    /// and no prior turns.
    ///
    /// # Errors
    /// Returns an error before transmission if the mandatory explicit request
    /// exceeds [the available input budget](Self::input_limit).
    pub fn build_external(
        &self,
        model: &str,
        system: &str,
        question: &str,
    ) -> Result<ExternalPacket, Error> {
        self.build(&Request {
            model,
            system,
            question,
            task: None,
            observations: &[],
        })
        .map(ExternalPacket)
    }
}

/// Sealed wire packet guaranteed to contain only explicit user text and static
/// instructions—never host observations, task receipts, tools or chat history.
pub struct ExternalPacket(Packet);

impl ExternalPacket {
    /// Inspect the underlying cleaned wire packet and byte accounting.
    pub fn packet(&self) -> &Packet {
        &self.0
    }

    /// Exact UTF-8 JSON bytes ready for an explicit-text external endpoint.
    pub fn as_bytes(&self) -> &[u8] {
        &self.0.body
    }
}

/// Keep the task ledger authoritative. A receipt records an attempt, not proof.
/// Never copy submitted shell text, the full plan or the entire receipt log.
fn project(t: &Task, focus: &Focus) -> Value {
    let current = t.focus().map(|step| {
        json!({
            "number": t.index() + 1,
            "status": t.progress(t.index()),
            "title": step.title,
            "intended_command": step.command,
            "verify": step.verify,
            // Disclose the kind and strength of the check. The expected
            // file bytes need not be repeated in a question about progress.
            "check": match &step.check {
                Check::FileExact { text, executable, .. } =>
                    json!({"kind":"file_exact","bytes":text.len(),"executable":executable}),
                Check::FileContains { .. } => json!({"kind":"file_contains"}),
                Check::Executable { .. } => json!({"kind":"executable"}),
                Check::File { .. } => json!({"kind":"file"}),
                Check::Dir { .. } => json!({"kind":"dir"}),
                Check::Cwd { .. } => json!({"kind":"cwd"}),
                Check::EnvSet { .. } => json!({"kind":"env_set"}),
                Check::ExitZero => json!({"kind":"exit_zero"}),
            },
        })
    });
    let last = t.receipts().last().map(|r| {
        json!({
            "execution": r.execution,
            "step": r.step + 1,
            "revision": r.revision,
            "edited_before_submission": r.submitted != r.intended.command,
            "current": t.is_current(r),
            "exit": r.exit,
            "verdict": r.verdict,
            "file_check": r.file_check,
        })
    });

    // Group by status so a long prefix of exit-only successes cannot crowd
    // an earlier contradiction out of a small request. Omit actual commands.
    let mut gaps = std::collections::BTreeMap::new();
    let mut confirmed = Vec::new();
    for index in 0..t.index() {
        match t.progress(index) {
            Some(StepProgress::Verified) => confirmed.push(index + 1),
            Some(status) => gaps.entry(status).or_insert_with(Vec::new).push(index + 1),
            None => continue,
        }
    }
    let gap = t
        .evidence_gap()
        .map(|g| json!({"step":g.step + 1, "status":g.status, "execution":g.execution}));

    let proof = t.proof_counts();
    json!({
        "verified_steps": proof.verified,
        "verified_step_numbers": confirmed,
        "evidence_gap": gap,
        "exit_zero_only": proof.exit_only,
        "goal": t.goal(),
        "constraints": t.constraints(),
        "state": t.state().as_str(),
        "focus": current,
        "steps": t.steps().len(),
        "latest_attempt": last,
        "unverified_prior_steps": gaps,
        "user_findings": focus.findings(t.findings()),
        "findings_omitted": t.findings().len().saturating_sub(2),
    })
}

fn evidence(
    item: &Value,
    focus: &Focus,
    rows: usize,
    bytes: usize,
) -> Result<(Value, CleanStats), Error> {
    if !item.is_object() {
        return Ok(clean_value(item, bytes));
    }
    focus.compact(item, rows, bytes)
}
