# Lift-Up Plan: Scaena, 2026-12-20 (round 21)

> Baseline: `f5abe3661c924d37b4ceab810aa0e3795cf3c042`, clean `welshofer-scaena-improvement-loops` at `main`. Scope: Tab-separated rows extracted from SEC filing HTML (PLAN G.4).
> One inline, source-only macOS pass within 20 minutes (instruction-only). No build, model call or visual assessment in the audit. Earlier plans, deferred items and open PRs excluded.
> Active owner `gpt-6.3-astra` for this narrow path. [Model guidance](https://developers.openai.com/api/docs/guides/model-selection) checked December 19; host defaults, no survey workers. Selected 1, ready 1, needs design 0, deferred 0. Evidence: session `lift-up-plan-20261220-2.json`.

## Performance

No separate finding in this path.

## Functionality

No separate finding in this path.

## Stability

No separate finding in this path.

## Reliability

### REL-1. Trimming a filing can shift financial values under the wrong heading

**Defect / ready, priority 1.** `crates/scaena-sources/src/sec.rs:239–424` (`filing_text, table, tidy`). The table reader joins cells with tabs, including empty cells. The final whitespace trim removes tab delimiters at each line's edges, including a blank top-left header or missing first amount.

**Change.** Reserve tabs for column boundaries, including empty edge cells, while keeping prose whitespace normalized. Removing a leading delimiter shifts a figure to another period or label.

**Acceptance.** Given a filing table with an empty corner, a missing first observation, a blank last cell and prose indented with tabs, when the document is read, retain each row's column positions, including at the start and end of the filing, without introducing blank prose or empty rows. The old reader discards the leading and trailing separators. Check: the offline filing extraction cases and `just check`.

**Preserve:** Row order, all-empty row suppression, normal prose and existing malformed-tag behavior. **Out of scope:** No inference of spanned columns, numeric conversions or network calls.

**Scope:** `crates/scaena-sources/src/sec.rs` and this report. No dependencies. Strong: The final cleanup must distinguish source whitespace from structural table tabs. Effort S / impact M.

## Security

No separate finding in this path.

## Usability

No separate finding in this path.

## Attractiveness / Sexiness

Keynote is the inferred reference. No visual claim from source alone.

## Dropped during verification

The table collector already builds the correct cells. Only their final cleanup loses positions.

## Needs design / Deferred

None selected.

## First move

**REL-1** — Reserve tabs for column boundaries, including empty edge cells, while keeping prose whitespace normalized.
