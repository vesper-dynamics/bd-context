# Change history

## 0.7.1 · Unreleased

- The guides for processes, graphics, controllers, Bluetooth, USB and power describe what Weft now observes. `Ranking::Cpu` means use over a short interval, not over a process's lifetime.

## 0.7.0 · Unreleased

One path and one entry point for each operation, and typed failures. Packet bytes, messages, ranking and limits are unchanged. There are no compatibility aliases.

| 0.6 | 0.7 |
| --- | --- |
| `&'static str` errors | `Error`, with the same text from `message()` |
| `context::{Budget, Packet, …}` | `request::{Budget, Packet, …}` |
| `context::{clean_text, clean_value, compact_observation, CleanStats}` | the same names at the crate root |
| `context::EvidenceFocus` | `Focus` |
| `walk` | private; use `clean_value` or `clean_text` |
| `praxis::…` | depend on bd-praxis directly |
| `Budget::build(model, system, question, task, evidence)` | `Budget::build(&Request { … })` |
| `Budget::build_chat_for(&request, task)` | `Budget::build_chat(&request)` with `ChatRequest::task` |
| `Turn::role` as text | `TurnRole` |
| `evidence::Query::new("regex", term)` | `evidence::Query::parse(Mode::Regex, term)`; `Mode::parse` reads typed names |
| `Query::{scan, scan_from, search}` | `Query::scan(reader, &ScanOptions { … })` |

`Error::OverBudget` identifies a request that a smaller one could satisfy. `scope::Rejection` implements `Display` and `std::error::Error`.

## 0.6.0 · Unreleased

`evidence::fuzzy_cost` is gone. Use `bd_search::fuzzy_match(query, text)` and its `cost`. Evidence selection and ranking are unchanged.

## 0.5.0 · 2026-12-16 · unreleased

Derived from the tracked Weft source at `9ec77472c43c595b4a873b20128f6551098765f3`. Earlier history remains in the original repository.

Use evidence::Query with an authorized reader. Focus ranks known shapes. Cleaning masks common secrets but cannot guarantee their absence. Budget reserves output and framing, then checks actual encoded size. build_external produces the sealed text-only envelope. The guides feature adds Linux task methods without enabling I/O.

Recognize explicit hardware inventories and project typed progress and unresolved prior steps within the chat budget.

Recognize bounded local diagnostics independently from general guide selection. Include verified step numbers and the highest-priority evidence gap in task packets.

Include the focused check kind and exact byte and permission requirements in local task questions. Keep expected file bytes out of the check summary. Prefer host-provided MiB readings.
