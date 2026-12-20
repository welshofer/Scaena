# Lift-Up Plan: Scaena, 2026-12-19 (round 9)

> Baseline: `dc502a96dbb8873668e389ffd98426ed6233b4a2`, clean `welshofer-scaena-improvement-loops` at `main`. Scope: Formatted date columns and round-trip behavior of the quarter and month directives (SPEC §3.10).
> One inline, source-only macOS pass within 20 minutes (instruction-only). No build, model call or visual assessment in the audit. Earlier plans, deferred items and open PRs excluded.
> Active owner `gpt-6.3-astra` for this narrow path. [Model guidance](https://developers.openai.com/api/docs/guides/model-selection) checked December 19; host defaults, no survey workers. Selected 1, ready 1, needs design 0, deferred 0. Evidence: session `lift-up-plan-20261219-9.json`.

## Performance

No separate finding in this path.

## Functionality

### FUNC-1. A quarter label after a month can move a chart point two months earlier

**Defect / ready, priority 1.** `crates/scaena-core/src/format.rs:944–1063` (`DateFormat::format and DateFormat::read`). Reading %q assigns the quarter's first month immediately. After %m, %b or %B it overwrites the more precise month, so March 5 followed by Q1 reads as January 5.

**Change.** Use the quarter's first month only where no explicit month is given. A printed date must read back to the same day independent of directive order.

**Acceptance.** Given a date in March and a format containing a numeric or named month and a quarter, when the formatted date is read back, it stays in March with either ordering. A quarter alone still starts on its first month and invalid quarters still fail. On the baseline, a trailing Q1 moves March 5 to January 5. Check: `cargo test -p scaena-core --lib --locked format::` plus `just check`.

**Preserve:** Year rules, weekday names, language handling, day-of-year precedence and quarter-only defaults. **Out of scope:** No new directives, wire formats or time zones.

**Scope:** `crates/scaena-core/src/format.rs`, `docs/spec/format.md` and this report. No dependencies. Strong: Cover every way a month can be written using round trips through the reader and printer. Effort S / impact M.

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

The default ISO reader does not use quarters; it does not need changing for this defect.

## Needs design / Deferred

None selected.

## First move

**FUNC-1** — Use the quarter's first month only where no explicit month is given.
