# Lift-Up Plan: Scaena, 2026-12-19 (round 4)

> Baseline: `d532419c3e6949caab3fcabcf3629c8bbb040dbe`, clean `welshofer-scaena-improvement-loops` at `main`. Scope: Reading and editing single-column CSV sources in the data tab and operations (PLAN 2.55).
> One inline, source-only macOS pass within 20 minutes (instruction-only). No build, model call or visual assessment in the audit. Earlier plans, deferred items and open PRs excluded.
> Active owner `gpt-6.3-astra` for this narrow path. [Model guidance](https://developers.openai.com/api/docs/guides/model-selection) checked December 19; host defaults, no survey workers. Selected 1, ready 1, needs design 0, deferred 0. Evidence: session `lift-up-plan-20261219-4.json`.

## Performance

No separate finding in this path.

## Functionality

No separate finding in this path.

## Stability

No separate finding in this path.

## Reliability

### REL-1. Clearing a cell in a one-column CSV deletes the row

**Defect / ready, priority 1.** `crates/scaena-core/src/data/edit.rs:380–548` (`csv_field, records and csv`). Setting the sole field to empty writes a blank line. The reader discards it, and even discards a quoted empty field; the byte editor also marks both blank. The next edit can hit the wrong record. Adding an empty row from the Data tab has the same problem.

**Change.** Distinguish an explicit quoted empty field in a one-column source from a blank physical line, and emit that field for a cleared or newly empty row. Row indices must survive editing a value.

**Acceptance.** Given a one-column CSV with a blank physical line, CRLF and no final newline, when a cell is cleared or an empty row is added and subsequently filled, the row remains editable at its index; the surrounding records and line endings stay unchanged. The uncorrected writer and reader lose the row and shift later indices. Check: `cargo test -p scaena-core --lib --locked data::` and `just check`.

**Preserve:** True blank lines stay ignored; multi-column CSV, cell spelling, BOM and header handling stay intact. **Out of scope:** No new file format, spreadsheet policy or change to JSON rows.

**Scope:** `crates/scaena-core/src/data/edit.rs`, `crates/scaena-core/src/data.rs`, `docs/authoring.md` and this report. No dependencies. Strong: The decoder and byte-preserving writer must agree on every record boundary. Effort S / impact M.

## Security

No separate finding in this path.

## Usability

No separate finding in this path.

## Attractiveness / Sexiness

Keynote is the inferred reference. No visual claim from source alone.

## Dropped during verification

Merely quoting the empty value is insufficient: both the decoder and the edit index currently discard that spelling.

## Needs design / Deferred

None selected.

## First move

**REL-1** — Distinguish an explicit quoted empty field in a one-column source from a blank physical line, and emit that field for a cleared or newly empty row.
