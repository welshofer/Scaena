# Lift-Up Plan: Scaena, 2026-12-19 (round 6)

> Baseline: `45f83b78a7816b620ae4585b58d3369900ebe0ff`, clean `welshofer-scaena-improvement-loops` at `main`. Scope: SPEC §3.10 numeric source loading, data edits, validation and chart inputs.
> One inline, source-only macOS pass within 20 minutes (instruction-only). No build, model call or visual assessment in the audit. Earlier plans, deferred items and open PRs excluded.
> Active owner `gpt-6.3-astra` for this narrow path. [Model guidance](https://developers.openai.com/api/docs/guides/model-selection) checked December 19; host defaults, no survey workers. Selected 1, ready 1, needs design 0, deferred 0. Evidence: session `lift-up-plan-20261219-6.json`.

## Performance

No separate finding in this path.

## Functionality

No separate finding in this path.

## Stability

No separate finding in this path.

## Reliability

### REL-1. Number columns read non-finite text that a data edit refuses

**Defect / ready, priority 1.** `crates/scaena-core/src/data.rs:156–260` (`load and cell`). The reader wraps a successful float parse as a datum even for NaN, infinity or an overflowing exponent. The editor alone then checks finiteness; validation and chart loading use the earlier result.

**Change.** Enforce finite numeric values in the common cell reader instead of only in the edit path. Files and inline data should have the same diagnostics as the Data tab.

**Acceptance.** Given a number column containing NaN, inf or an overflowing exponent in a CSV or inline string, when the source is loaded, reject the cell with the column name and offending value; keep valid scientific notation and missing cells. The original production loader returns a non-finite datum instead of the editor's error. Check: `cargo test -p scaena-core --lib --locked data::` and `just check`.

**Preserve:** Editor messages, repairability of malformed cells, ordinary numeric and text columns. **Out of scope:** No schema change or restriction on literal text, and no changes to chart math.

**Scope:** `crates/scaena-core/src/data.rs`, `crates/scaena-core/src/data/edit.rs` and this report. No dependencies. Strong: Shared parser used by file loading, editing and E103 validation. Effort S / impact M.

## Security

No separate finding in this path.

## Usability

No separate finding in this path.

## Attractiveness / Sexiness

Keynote is the inferred reference. No visual claim from source alone.

## Dropped during verification

Inference already requires a finite result and does not fix a column explicitly typed number.

## Needs design / Deferred

None selected.

## First move

**REL-1** — Enforce finite numeric values in the common cell reader instead of only in the edit path.
