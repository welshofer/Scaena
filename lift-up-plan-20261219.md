# Lift-Up Plan: Scaena, 2026-12-19

> Baseline: `6db8181f3bb3a34627d2124e82a2b073ee18db1d`, clean `welshofer-scaena-improvement-loops`, even with `main`.
> Scope: code on a slide, PLAN 2.139–2.140. The shared Rust operations, editor and patch callers, and their tests. Earlier plans including Deferred, open PRs, format changes and new phase work excluded.
> Coverage: source-only on macOS, 16:19–16:24 Pacific; instruction-only deadline 16:39. No survey agents, builds, visual or device run in the audit. The rest of the product was not re-audited.
> Survey and implementation: active `gpt-6.3-astra`, directly for the shared code path. OpenAI's [model guide](https://developers.openai.com/api/docs/guides/latest-model) and [selection guidance](https://developers.openai.com/api/docs/guides/model-selection) checked December 19. Host defaults for reviews; advertised models are not execution evidence.
> Selected: 2; ready: 2; needs design: 0; deferred: 0. Full evidence in the session's `lift-up-plan-20261219.json`.

## Performance

No separate finding. Reading the gutter need not resolve the deck twice. No timing claim.

## Functionality

### FUNC-1. Focus and walk the lines the slide shows

**Defect, ready, priority 1.** `crates/scaena-ops/src/coding.rs:164–278`, `numbered` and `code_in`. The inspector merges overrides before counting and numbering lines (`crates/scaena-core/src/choices.rs:375–378,499–502`); the commands read the tracked text and `code.start` without them. A visible line can be refused, or an overlapping number can select another line.

Read code status, first line and count together after applying overrides. Override the example's ten lines with three numbered 41–43. Through `patching`, 42 must select relative line 2, 41–43 must show the whole block, 44 must be refused with the visible range, and a walk must leave the next state unchanged. Originally, 42 was refused with “1 to 10”. Preserve state resets, no-ops and globally fixed focus; no parser, tracking or format change.

Scope: `crates/scaena-ops/src/coding.rs` and `crates/scaena-ops/src/patch.rs`. No dependencies. Strong: check state and override precedence in actual patches. Effort S / impact M.

## Stability

No separate finding. The range parser already refuses backward spans.

## Reliability

### REL-1. Tidy Code leaves a blank line at one end

**Defect, ready, priority 2.** `crates/scaena-ops/src/coding.rs:92–162`, `tidying` and `changed_runs`. Deleting a run of whole lines omits a separator. For `a\n`, the command replaces characters 2..2 with nothing.

Take the adjoining break and leave unchanged inner lines out of the edit. Apply the session patch to `café` and a second line with blanks before, after or at both ends. The result must match a tidy paste, `café` must stay in focus and a second invocation must return no edits. Previously the final newline survived. Keep character offsets, distinct runs and reverse application order. No change to formatting rules or generic text editing.

Scope: `crates/scaena-ops/src/coding.rs`, `crates/scaena-session/src/lib.rs` and this report. After FUNC-1 in the same module. Strong: verify text and focus together. Effort S / impact M.

## Security

No boundary change. Both commands operate on the open deck.

## Usability

The wrong range in the refusal is part of FUNC-1, not a separate wording issue.

## Attractiveness / Sexiness

Keynote's stepped presentations are the inferred reference. No visual claim from source alone.

## Dropped during verification

The native commands are already wired through ScaenaKit. Paste already trims blank ends; the defect is in translating that result into edits.

## Needs design / Deferred

None selected. PLAN 2.140's outstanding window evidence is outside this pass.

## First move

**FUNC-1** — match the inspector's gutter before adjusting edits that change its line count.

## Burn-down checkpoints

Run `a4a78e02-87ae-4855-94a1-74a91d908156`. One owner, no unattended workers. No deployment. The original run stopped after two reworks: the Mac's shell failed the Linux apt fixtures, and a reviewer identified an explicit `code: null` reset that a partial focus edit could undo. The renewed run retained both counts.

- **FUNC-1:** reproduced both the line 42 refusal and the inherited line 10 and card returning after a reset. All three `walk_and_focus` cases and `just check` passed after the correction. Independent `claude-opus-5.5` approval on scope `a3d97e35f8fc9c2b5b3f1a4a33cce05c9f6933b2ef6aee0f81ecb226bbd71aea`. Integrated in `525c31261160bd941b56270ae030e3eddbce508c`.
- **REL-1:** rechecked the unchanged `tidying` span at that commit. The session reproduced the empty 10..10 replacement. `code_commands_make_and_take_code_and_tidy_it` and `a_run_of_lines_is_replaced_where_it_changes` passed with the separator and focus corrections. The combined review and delivery record belongs to the pull request.
