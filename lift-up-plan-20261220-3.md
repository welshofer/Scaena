# Lift-Up Plan: Scaena, 2026-12-20 (round 22)

> Baseline: `f6bc91eb5ac9fbb9e11c80172e6df206883cbaec`, clean `welshofer-scaena-improvement-loops` at `main`. Scope: Resolving file and folder links for documentation-based repository sources, PLAN G.4.
> One inline, source-only macOS pass within 20 minutes (instruction-only). No build, model call or visual assessment in the audit. Earlier plans, deferred items and open PRs excluded.
> Active owner `gpt-6.3-astra` for this narrow path. [Model guidance](https://developers.openai.com/api/docs/guides/model-selection) checked December 19; host defaults, no survey workers. Selected 1, ready 1, needs design 0, deferred 0. Evidence: session `lift-up-plan-20261220-3.json`.

## Performance

No separate finding in this path.

## Functionality

### FUNC-1. Copied GitHub document links fail to select the intended source

**Defect / ready, priority 1.** `crates/scaena-sources/src/github.rs:30–167` (`parse, wanted and raw_url`). The parser keeps query strings and anchors in paths and compares URL escapes to decoded tree names. The remote classifier recognizes mixed-case hosts but the parser strips only lowercase prefixes. A copied link can select nothing or a different repository.

**Change.** Recognize the supported address prefixes consistently, remove URL-only decorations, and decode the path after the ref exactly once for matching. Documentation files containing spaces or accented letters can be selected from a shared browser link.

**Acceptance.** Given a mixed-case host and a blob link with UTF-8 escapes, a plus, a query and an anchor, when the offline browser source plan selects from a tree, match the exact filename and encode its bytes once in the raw file request. Preserve path case, literal plus and shorthand names. The old parse leaves escapes and fragments in the subpath, so the listed file is not selected. Check: offline GitHub and fetch-plan tests plus `just check`.

**Preserve:** Existing shorthand, scope restrictions, file ranking, public host rules and read budgets. **Out of scope:** No live requests or new network hosts; no guessing slash-containing branch boundaries.

**Scope:** `crates/scaena-sources/src/github.rs`, `crates/scaena-sources/src/fetch.rs` and this report. No dependencies. Strong: Match URL spelling to actual paths without changing request scope. Effort S / impact M.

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

The outgoing file URL already escapes bytes; re-encoding the whole input would widen the mismatch.

## Needs design / Deferred

None selected.

## First move

**FUNC-1** — Recognize the supported address prefixes consistently, remove URL-only decorations, and decode the path after the ref exactly once for matching.
