# Lift-Up Plan: Scaena, 2026-12-20 (round 26)

> Baseline: `69b96c90448892cc92813ca4a426ec3f43866886`, clean `welshofer-scaena-improvement-loops` at `main`. Scope: GitHub source omission reporting in browser and archive packs, PLAN G.4.
> One inline, source-only macOS pass within 20 minutes (instruction-only). No build, model call or visual assessment in the audit. Earlier plans, deferred items and open PRs excluded.
> Active owner `gpt-6.3-astra` for this narrow path. [Model guidance](https://developers.openai.com/api/docs/guides/model-selection) checked December 19; host defaults, no survey workers. Selected 1, ready 1, needs design 0, deferred 0. Evidence: session `lift-up-plan-20261220-7.json`.

## Performance

No separate finding in this path.

## Functionality

No separate finding in this path.

## Stability

No separate finding in this path.

## Reliability

### REL-1. The GitHub source omits unread READMEs and blames failed reads on size

**Defect / ready, priority 1.** `crates/scaena-sources/src/github.rs:799–917` (`compose: unread documents and the manifest`). A README has its own quoting path, but is missing from the unread list. A browser file request returning non-200 leaves data absent; compose calls every such guide too large, even a small one.

**Change.** Include unread nonempty root READMEs and use a neutral unread description unless the file size proves the cause. Keep naming truly oversized files. The source should distinguish unavailable text from a file that is definitely too large.

**Acceptance.** Given a tree with a README beyond the per-file cap and a small guide that returns 404, when the browser plan finishes, name both unread files without attributing the failed guide to its size or quoting the error body. A purely oversized list keeps its existing description. At baseline only the small guide appears, under too large. Check: offline Fetch::answer through compose and `just check`.

**Preserve:** No additional reads, unchanged continuation on a failed file, unchanged list, byte and rank bounds. **Out of scope:** No transport retries or API changes.

**Scope:** `crates/scaena-sources/src/github.rs`, `crates/scaena-sources/src/fetch.rs` and this report. No dependencies. Strong: Test the manifest produced by the real fetch state transition. Effort S / impact M.

## Security

No separate finding in this path.

## Usability

No separate finding in this path.

## Attractiveness / Sexiness

Keynote is the inferred reference. No visual claim from source alone.

## Dropped during verification

Simply adding the README to the old list would still falsely claim a failed GET exceeded a byte limit.

## Needs design / Deferred

None selected.

## First move

**REL-1** — Include unread nonempty root READMEs and use a neutral unread description unless the file size proves the cause. Keep naming truly oversized files.
