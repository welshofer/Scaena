# Lift-Up Plan: Scaena, 2026-12-19 (round 2)

> Baseline: `c5020c28023d34185e680990f638a274c5ec5d42`, clean `welshofer-scaena-improvement-loops` at `main`. Scope: Shared code editing keys from the browser and Apple bindings to the Rust editor (PLAN 2.139).
> One inline, source-only macOS pass within 20 minutes (instruction-only). No build, model call or visual assessment in the audit. Earlier plans, deferred items and open PRs excluded.
> Active owner `gpt-6.3-astra` for this narrow path. [Model guidance](https://developers.openai.com/api/docs/guides/model-selection) checked December 19; host defaults, no survey workers. Selected 1, ready 1, needs design 0, deferred 0. Evidence: session `lift-up-plan-20261219-2.json`.

## Performance

No separate finding in this path.

## Functionality

### FUNC-1. Tab can replace a selection that spans visible lines

**Defect / ready, priority 1.** `crates/scaena-core/src/code/keyed.rs:1–206` (`keyed, line_start, line_end, lines_of, edit_lines`). Tab treats only LF as a line break. A selection across CR or U+2028 goes to the single-line replacement branch, unlike the lines read by lists::paragraphs, the inspector and the browser.

**Change.** Use the deck's mandatory breaks for the key commands, counting CRLF once. Indenting a selection must not erase its code.

**Acceptance.** Given a selection of two lines separated by CR, CRLF, LF or any other mandatory paragraph break, when Tab and Shift+Tab are pressed, both lines move without losing words or changing separators. A selection ending at the next line's start excludes it. Return inherits only the current line's indentation. With CR the old Tab branch deletes both selected words. Check: `cargo test -p scaena-core --test keys --locked` and `just check`.

**Preserve:** Single-line Tab, byte boundaries, tab stops, Makefile tabs and blank lines. **Out of scope:** No format, layout or client changes.

**Scope:** `crates/scaena-core/src/code/keyed.rs`, `crates/scaena-core/tests/keys.rs` and this report. No dependencies. Strong: Selections are byte offsets but the separators may occupy several bytes. Effort S / impact M.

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

Client-side normalization is insufficient: the session explicitly forwards the selected raw text and converts only the offsets.

## Needs design / Deferred

None selected.

## First move

**FUNC-1** — Use the deck's mandatory breaks for the key commands, counting CRLF once.
