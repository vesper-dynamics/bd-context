# bd-context

<img align="right" src="assets/repo-mark.svg" alt="Layered context with selected evidence" width="96" height="96">

Select evidence and assemble requests within explicit budgets.

Part of the [Baby Dragon](https://github.com/vesper-dynamics/baby-dragon) Rust project family.

`request::Budget` encodes requests. Use evidence::Query with an authorized reader. Focus ranks known shapes. Cleaning masks common secrets but cannot guarantee their absence. Budget reserves output and framing, then checks actual encoded size. build_external produces the sealed text-only envelope. The guides feature adds Linux task methods without enabling I/O.

Use `skills::Diagnostic::from_question` with the guides feature to select a single bounded local measurement. A host must grant and collect the source. Local task packets include verified step numbers and a current evidence gap.

## Try it

Use Rust 1.100.1 on Linux. Keep local dependencies in sibling directories. Direct siblings — `bd-praxis`, `bd-search`. Each sibling has its own lockfile and lists its dependencies in turn. The [project guide](https://github.com/vesper-dynamics/baby-dragon/blob/main/README.md) can print the complete checkout set.

```sh
cargo run --locked --example basic
cargo test --locked --all-features
./scripts/check
```

Read the [working example](examples/basic.rs), [architecture](docs/architecture.md) or [current checkpoint](HANDOFF.md). Run `cargo doc --locked --no-deps --all-features` for the public API.

## Contract

Always retain the current request or reject it. Keep coverage and provenance visible. Keep prior dialogue out of task-specific context. Only explicit text and approved instructions may enter an external packet.

## Reuse of cached observations

For cached data, wrap the payload in a host-labeled `scope::Observation`. Call `scope::Scope::select` before ranking. It rejects future timestamps, expired samples, unknown sources and unrelated tasks. It uses a supplied monotonic time and borrows the original value. See [the boundary tests](tests/scope.rs).

This is an opt-in library API. Weft continues to refresh observations through its own inspectors. No cache or background collector was added.

### Evidence for task questions

The focus in a local task question names the intended check. An exact file
check reports byte count and whether owner execute permission is required.
Expected text is omitted from the check summary. The intended command can
still contain the same text. An intended check alone conveys no result.
Hosts supply process memory conversions and retain the original KiB values.

### Revolving working context

`working::compact_ranked` fits authorized, relevance-ordered groups into an exact JSON byte budget, preserving each group intact (including competing versions) and reporting omissions. Call it on fresh observations, attention changes or a freshness tick. Always recompute against original retained records. This is a model-neutral compaction primitive, not a persistent store or a background collector. bd-collaboration owns activity windows, their causal history, switching, and merging. A stable user/agent profile stays separate from the revolving evidence.
