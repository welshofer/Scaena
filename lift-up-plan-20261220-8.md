# Lift-Up Plan: Scaena, 2026-12-20 (round 27)

> Baseline: `f6efd535966969de1fae06f583d16f6ed3f1dd97`, clean `welshofer-scaena-improvement-loops` at `main`. Scope: Shared strings in workbook grounding and retained tabular data, PLAN G.3.
> One inline, source-only macOS pass within 20 minutes (instruction-only). No build, model call or visual assessment in the audit. Earlier plans, deferred items and open PRs excluded.
> Active owner `gpt-6.3-astra` for this narrow path. [Model guidance](https://developers.openai.com/api/docs/guides/model-selection) checked December 19; host defaults, no survey workers. Selected 1, ready 1, needs design 0, deferred 0. Evidence: session `lift-up-plan-20261220-8.json`.

## Performance

No separate finding in this path.

## Functionality

No separate finding in this path.

## Stability

No separate finding in this path.

## Reliability

### REL-1. Unresolved workbook text can turn a heading into an empty cell

**Defect / ready, priority 1.** `crates/scaena-sources/src/xlsx.rs:157–216` (`rows: shared string indices`). A nonempty shared-string reference that fails to parse or points past the table becomes an empty cell. This can remove a row or turn the wrong row into the header of a retained CSV.

**Change.** Report an unreadable workbook at the referenced cell for an invalid nonempty shared string index. Distinguish a genuinely blank cell. Never silently reinterpret values as labels because a label could not be read.

**Acceptance.** Given a workbook whose A1 names an out-of-range or malformed string index above numeric data, when read as a source, return an error naming the cell and shared string problem, preserving valid strings and blank cells. The old reader imports the numbers under a missing header. Check: Office package tests and `just check`.

**Preserve:** Valid rich and inline strings, blank caches, sheet dimensions, read limits, workbook order and CSV conventions. **Out of scope:** No formula evaluation, workbook writing or model changes.

**Scope:** `crates/scaena-sources/src/xlsx.rs`, `crates/scaena-sources/tests/office.rs` and this report. No dependencies. Strong: Use the public workbook read so both text and data are covered. Effort S / impact M.

## Security

No separate finding in this path.

## Usability

No separate finding in this path.

## Attractiveness / Sexiness

Keynote is the inferred reference. No visual claim from source alone.

## Dropped during verification

A missing shared-string part alone is not an error: many valid workbooks only have inline text.

## Needs design / Deferred

None selected.

## First move

**REL-1** — Report an unreadable workbook at the referenced cell for an invalid nonempty shared string index. Distinguish a genuinely blank cell.
