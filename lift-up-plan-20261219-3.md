# Lift-Up Plan: Scaena, 2026-12-19 (round 3)

> Baseline: `328f1fae8d35e8a54cc96a0c88b56a7809a5ff95`, clean `welshofer-scaena-improvement-loops` at `main`. Scope: Tabular clipboard import through Session::cells and data::cells::read, especially heading collisions (PLAN 2.96).
> One inline, source-only macOS pass within 20 minutes (instruction-only). No build, model call or visual assessment in the audit. Earlier plans, deferred items and open PRs excluded.
> Active owner `gpt-6.3-astra` for this narrow path. [Model guidance](https://developers.openai.com/api/docs/guides/model-selection) checked December 19; host defaults, no survey workers. Selected 1, ready 1, needs design 0, deferred 0. Evidence: session `lift-up-plan-20261219-3.json`.

## Performance

### PERF-1. A paste with repeated spreadsheet headings rechecks every earlier suffix

**Defect / ready, priority 1.** `crates/scaena-core/src/data/cells.rs:40–96` (`read and names`). For each occurrence of Value, names restarts at 1 and scans the entire output vector for each candidate. Even rejected suffixes scan an increasing prefix, making comparisons cubic on a repeated heading.

**Change.** Track occupied names and the next suffix per base in insertion order. This removes repeated scans before a pasted table can be attached.

**Acceptance.** Given a tab-separated range with duplicate, pre-numbered and blank headings, when the clipboard reader makes its schema and CSV, the first unused suffix wins in source order, including collisions with generated names. Compare the same wide repeated-heading fixture before and after. The old allocator restarts its candidate search for every column; compare its run on the identical fixture without a wall-clock threshold in CI. Check: `cargo test -p scaena-core --lib --locked data::cells` and `just check`.

**Preserve:** Exact existing column spellings, order, values, format inference and source slug. **Out of scope:** No change to file parsing, schema inference, limits or language handling.

**Scope:** `crates/scaena-core/src/data/cells.rs` and this report. No dependencies. Strong: Ambiguous collisions require checking the result through CSV and schema creation. Effort S / impact M.

## Functionality

No separate finding in this path.

## Stability

No separate finding in this path.

## Reliability

No separate finding in this path.

## Security

No separate finding in this path.

## Usability

No separate finding in this path.

## Attractiveness / Sexiness

Keynote is the inferred reference. No visual claim from source alone.

## Dropped during verification

Column renaming on an attached sheet uses a different path; it is not needed to change how clipboard headings are assigned.

## Needs design / Deferred

None selected.

## First move

**PERF-1** — Track occupied names and the next suffix per base in insertion order.
