# Working on bd-context

Select evidence and assemble requests within explicit budgets.

Follow the [shared rules](../baby-dragon/AGENTS.md). [HANDOFF.md](HANDOFF.md) says what is true now.

**Start in** [src/request/chat.rs](src/request/chat.rs) and [tests/packets.rs](tests/packets.rs); [ownership](docs/architecture.md).

**Rules here**

- Always retain the current request or reject it.
- Keep coverage and provenance visible, and prior dialogue out of task-specific context.
- Only explicit text and approved instructions may enter an external packet.
