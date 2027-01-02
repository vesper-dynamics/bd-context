# bd-context · handoff

Updated 2027-01-02.

## True now

- Selects evidence and builds requests within explicit byte budgets.
- Task projections stay small: 128 steps with 127 skipped fit in 1,600 bytes.
- `request` is the only encoder; cleaning and `Focus` live at the crate root.
- The shell supplies every real observation.

## Broken or untested

- Answer quality, missing counterexamples and latency are unmeasured on large logs.

## Next

- Measure those on synthetic logs and short follow-ups.
- Try the opt-in scope and freshness API with a second consumer before adding
  persistent activity indexes.
