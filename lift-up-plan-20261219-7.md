# Lift-Up Plan: Scaena, 2026-12-19 (round 7)

> Baseline: `afd22c77fcf0d9812380a00202963105f92d568c`, clean `welshofer-scaena-improvement-loops` at `main`. Scope: CSV header addressing in data_edit and its byte-preserving writer (PLAN 2.55).
> One inline, source-only macOS pass within 20 minutes (instruction-only). No build, model call or visual assessment in the audit. Earlier plans, deferred items and open PRs excluded.
> Active owner `gpt-6.3-astra` for this narrow path. [Model guidance](https://developers.openai.com/api/docs/guides/model-selection) checked December 19; host defaults, no survey workers. Selected 1, ready 1, needs design 0, deferred 0. Evidence: session `lift-up-plan-20261219-7.json`.

## Performance

No separate finding in this path.

## Functionality

No separate finding in this path.

## Stability

No separate finding in this path.

## Reliability

### REL-1. A CSV rename can change the wrong column when headers differ by spaces

**Defect / ready, priority 1.** `crates/scaena-core/src/data/edit.rs:722–738` (`csv_renamed`). The edit validates a name exactly but searches a second time using decoded(f).trim(). A preceding spaced name can steal the rename, and a request for that spaced name itself can fail.

**Change.** Use the column index found by the original reader to locate the exact header field. The source and its chart must rename the same column.

**Acceptance.** Given quoted spaced and unspaced headings with otherwise identical names, when either is renamed by its exact spelling, only that field changes, with its quoting and every unrelated byte intact. Previously the plain name selects the first, spaced header. Check: `cargo test -p scaena-core --lib --locked data::edit` and `just check`.

**Preserve:** BOM, CRLF, escaped quotes, surrounding columns, validation of the new name and JSON rename semantics. **Out of scope:** No input normalization or policy for genuinely identical headings.

**Scope:** `crates/scaena-core/src/data/edit.rs` and this report. No dependencies. Strong: The decoded position must map to the same raw field as in the data sheet. Effort S / impact M.

## Security

No separate finding in this path.

## Usability

No separate finding in this path.

## Attractiveness / Sexiness

Keynote is the inferred reference. No visual claim from source alone.

## Dropped during verification

Trimming all column names during loading would change the existing names and reference semantics.

## Needs design / Deferred

None selected.

## First move

**REL-1** — Use the column index found by the original reader to locate the exact header field.
