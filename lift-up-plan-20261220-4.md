# Lift-Up Plan: Scaena, 2026-12-20 (round 23)

> Baseline: `93fae2f20bd9c6a8ab4af730964a79effa1c69e3`, clean `welshofer-scaena-improvement-loops` at `main`. Scope: Recursive tree responses used for browser repository sources, PLAN G.4.
> One inline, source-only macOS pass within 20 minutes (instruction-only). No build, model call or visual assessment in the audit. Earlier plans, deferred items and open PRs excluded.
> Active owner `gpt-6.3-astra` for this narrow path. [Model guidance](https://developers.openai.com/api/docs/guides/model-selection) checked December 19; host defaults, no survey workers. Selected 1, ready 1, needs design 0, deferred 0. Evidence: session `lift-up-plan-20261220-4.json`.

## Performance

No separate finding in this path.

## Functionality

No separate finding in this path.

## Stability

No separate finding in this path.

## Reliability

### REL-1. A truncated GitHub file list is presented as the whole repository

**Defect / ready, priority 1.** `crates/scaena-sources/src/fetch.rs:421–458` (`Fetch::answer, State::Tree`). GitHub's [tree API](https://docs.github.com/en/rest/git/trees#get-a-tree) can return HTTP 200 with truncated true. The fetch plan passes those entries into the ordinary whole-repository inventory, which reports exact counts and missing paths.

**Change.** Stop on an explicitly truncated list before selecting files. Explain that the listing is incomplete and suggest providing the documents directly. Never attribute a partial listing's file count or apparent omissions to the whole project.

**Acceptance.** Given a successful but truncated tree listing a readable README, when the offline browser plan reads it, return an actionable error naming the repository before another GET. Preserve complete and empty tree behavior. The old plan requests the README and could compose an unqualified inventory. Check: offline source fetch tests and `just check`.

**Preserve:** Existing complete-tree ordering, archive path, request bounds and all document filters. **Out of scope:** No new network calls, recursive traversal or extension of fetch budgets.

**Scope:** `crates/scaena-sources/src/fetch.rs` and this report. No dependencies. Strong: Check the state transition, not just the JSON field. Effort S / impact M.

## Security

No separate finding in this path.

## Usability

No separate finding in this path.

## Attractiveness / Sexiness

Keynote is the inferred reference. No visual claim from source alone.

## Dropped during verification

A content-length limit cannot decide completeness. The API explicitly signals the truncated result inside a valid response.

## Needs design / Deferred

None selected.

## First move

**REL-1** — Stop on an explicitly truncated list before selecting files. Explain that the listing is incomplete and suggest providing the documents directly.
