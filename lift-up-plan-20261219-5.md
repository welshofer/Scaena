# Lift-Up Plan: Scaena, 2026-12-19 (round 5)

> Baseline: `26d6c788f556557506b766d2d28f143148f204d8`, clean `welshofer-scaena-improvement-loops` at `main`. Scope: Column inference, source loading, and the Data editor's typed cell checks (SPEC §3.10).
> One inline, source-only macOS pass within 20 minutes (instruction-only). No build, model call or visual assessment in the audit. Earlier plans, deferred items and open PRs excluded.
> Active owner `gpt-6.3-astra` for this narrow path. [Model guidance](https://developers.openai.com/api/docs/guides/model-selection) checked December 19; host defaults, no survey workers. Selected 1, ready 1, needs design 0, deferred 0. Evidence: session `lift-up-plan-20261219-5.json`.

## Performance

No separate finding in this path.

## Functionality

### FUNC-1. A blank boolean can be inferred but cannot be loaded or cleared

**Defect / ready, priority 1.** `crates/scaena-core/src/data.rs:235–324` (`cell and infer`). Inference allows an empty field in a column of true and false. The shared reader only treats empty numeric and date strings as missing, so both loading this inferred column and clearing a boolean can fail.

**Change.** Read empty boolean values as missing, as SPEC §3.10 requires. An attached table with gaps must remain readable and editable.

**Acceptance.** Given a boolean column with true, false and a blank, when the inferred type is used to load the table and the flag is cleared through the edit operation, the blank is null rather than false, and clearing persists an empty CSV field or JSON null. The former reader refuses the blank as not true or false. Check: `cargo test -p scaena-core --lib --locked data::` and `just check`.

**Preserve:** Nonempty invalid values still fail, literal false stays false and string whitespace stays text. **Out of scope:** No extra spellings or changes to inference, schema or data files on disk.

**Scope:** `crates/scaena-core/src/data.rs`, `crates/scaena-core/src/data/edit.rs` and this report. No dependencies. Strong: Exercise the same value through loading and file edits. Effort S / impact M.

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

Do not broaden booleans to yes and no: the existing edit tests require those to be refused.

## Needs design / Deferred

None selected.

## First move

**FUNC-1** — Read empty boolean values as missing, as SPEC §3.10 requires.
