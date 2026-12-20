# Lift-Up Plan: Scaena, 2026-12-20 (round 28)

> Baseline: `1740b69425f33a575919742b398139c4532d9c11`, clean `welshofer-scaena-improvement-loops` at `main`. Scope: Existing worksheet and shared text parts read into Excel sources, PLAN G.3.
> One inline, source-only macOS pass within 20 minutes (instruction-only). No build, model call or visual assessment in the audit. Earlier plans, deferred items and open PRs excluded.
> Active owner `gpt-6.3-astra` for this narrow path. [Model guidance](https://developers.openai.com/api/docs/guides/model-selection) checked December 19; host defaults, no survey workers. Selected 1, ready 1, needs design 0, deferred 0. Evidence: session `lift-up-plan-20261220-9.json`.

## Performance

No separate finding in this path.

## Functionality

No separate finding in this path.

## Stability

No separate finding in this path.

## Reliability

### REL-1. A workbook with a broken worksheet can appear to import successfully

**Defect / ready, priority 1.** `crates/scaena-sources/src/xlsx.rs:73–104` (`sheets: reading present workbook parts`). Package::xml drops parse failures as None. The worksheet loop skips them; an unreadable shared-string table becomes an empty one. Unlike workbook.xml, present parts can vanish from the source without a diagnosis.

**Change.** Distinguish absent parts from unreadable present parts and propagate the existing bounded part reader’s errors for worksheets and the string table. A whole tab of figures should not disappear from a successful import.

**Acceptance.** Given a valid first sheet and malformed XML in the second sheet or shared strings, when opening the workbook as a source, return the part path and XML cause. Preserve handling of absent optional entries and reading a repeated sheet once. The old workbook read succeeds without the broken part. Check: packaged workbook regressions, source crate suite and `just check`.

**Preserve:** Package and cell budgets, absent optional parts, tab order, deduplication, other Office clients. **Out of scope:** No change to relationship traversal, chart/slide recovery, file schemas or dependencies.

**Scope:** `crates/scaena-sources/src/xlsx.rs`, `crates/scaena-sources/src/ooxml.rs`, `crates/scaena-sources/tests/office.rs` and this report. No dependencies. Strong: Reuse the package reader with its existing bounded read and named errors. Effort S / impact M.

## Security

No separate finding in this path.

## Usability

No separate finding in this path.

## Attractiveness / Sexiness

Keynote is the inferred reference. No visual claim from source alone.

## Dropped during verification

Requiring a shared strings file unconditionally would reject valid inline-only workbooks.

## Needs design / Deferred

None selected.

## First move

**REL-1** — Distinguish absent parts from unreadable present parts and propagate the existing bounded part reader’s errors for worksheets and the string table.
