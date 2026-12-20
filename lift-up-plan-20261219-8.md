# Lift-Up Plan: Scaena, 2026-12-19 (round 8)

> Baseline: `0acbfc1cd2c6c0e19ce6b7b1702191f638eaa6e6`, clean `welshofer-scaena-improvement-loops` at `main`. Scope: Column references written in deck overrides (PLAN 2.55, ADR-0019).
> One inline, source-only macOS pass within 20 minutes (instruction-only). No build, model call or visual assessment in the audit. Earlier plans, deferred items and open PRs excluded.
> Active owner `gpt-6.3-astra` for this narrow path. [Model guidance](https://developers.openai.com/api/docs/guides/model-selection) checked December 19; host defaults, no survey workers. Selected 1, ready 1, needs design 0, deferred 0. Evidence: session `lift-up-plan-20261219-8.json`.

## Performance

No separate finding in this path.

## Functionality

No separate finding in this path.

## Stability

No separate finding in this path.

## Reliability

### REL-1. Column renaming misses the deck's overriding fields and quotes

**Defect / ready, priority 1.** `crates/scaena-core/src/data/rename.rs:10–155` (`renaming, reader, quotes`). The operation walks nodes and state props but not overrides. The renderer merges the overrides last and the quote reader includes them. Those references can still name the removed header.

**Change.** Walk overriding deltas too, using the existing reader and quote logic for the named source. A renamed column should remain usable in charts, transforms and live quotations.

**Acceptance.** Given a revenue chart with an overriding field and filter, plus a quote written in the overrides, when data_edit renames revenue, the edit is accepted and the saved overriding references name the new column. Explicitly unrelated readers are left alone. The original patch never writes an overrides path and the old field remains there. Check: the `a_column_renamed` data operation test, core rename cases and `just check`.

**Preserve:** Column order, literal words, quoting, transform semantics, unrelated sources and atomic refusal. **Out of scope:** No new transform types or redesign of tracking for a chart that switches sources by state.

**Scope:** `crates/scaena-core/src/data/rename.rs`, `crates/scaena-ops/tests/data.rs` and this report. No dependencies. Strong: Reuse the transform-aware reader and check the stored file and deck together. Effort S / impact M.

## Security

No separate finding in this path.

## Usability

No separate finding in this path.

## Attractiveness / Sexiness

Keynote is the inferred reference. No visual claim from source alone.

## Dropped during verification

The quote scanner already sees overriding runs. It is the rename patch, not the scanner, which omits them.

## Needs design / Deferred

None selected.

## First move

**REL-1** — Walk overriding deltas too, using the existing reader and quote logic for the named source.
