# Working on bd-context

Select evidence and assemble requests within explicit budgets.

1. Check `git status -sb`, recent commits and [HANDOFF.md](HANDOFF.md). Preserve local work.
2. Start in [src/context/chat.rs](src/context/chat.rs) and [tests/packets.rs](tests/packets.rs). Read [ownership](docs/architecture.md) when the change touches another subsystem. Keep requests narrow and examples synthetic.
3. Always retain the current request or reject it. Keep coverage and provenance visible. Keep prior dialogue out of task-specific context. Only explicit text and approved instructions may enter an external packet.
4. Keep modules focused. Use a `//!` ownership header, Rustdoc for public APIs, blank lines between decisions and comments explaining constraints or unusual behavior. Format with Rustfmt.
5. Run `./scripts/check`. Check callers for changed behavior and document any missed coverage. Never collect credentials, personal logs or session material as test data.
6. Review the staged diff. Include `Agent:` and `Requested-by:` trailers on each commit. Keep commits local unless publishing is explicitly requested.

Next design question — Measure answer quality, missing counterexamples, latency and bytes for synthetic large logs and short follow-ups. Exercise the opt-in scope and freshness API with a second consumer before considering persistent activity indexes.
