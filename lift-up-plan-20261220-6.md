# Lift-Up Plan: Scaena, 2026-12-20 (round 25)

> Baseline: `b2d5761ec40ef01aa6225280114ce52314d5344e`, clean `welshofer-scaena-improvement-loops` at `main`. Scope: Manifest and documentation paths in the shared GitHub source, PLAN G.4.
> One inline, source-only macOS pass within 20 minutes (instruction-only). No build, model call or visual assessment in the audit. Earlier plans, deferred items and open PRs excluded.
> Active owner `gpt-6.3-astra` for this narrow path. [Model guidance](https://developers.openai.com/api/docs/guides/model-selection) checked December 19; host defaults, no survey workers. Selected 1, ready 1, needs design 0, deferred 0. Evidence: session `lift-up-plan-20261220-6.json`.

## Performance

No separate finding in this path.

## Functionality

No separate finding in this path.

## Stability

No separate finding in this path.

## Reliability

### REL-1. Python requirements consume the GitHub source budget twice

**Defect / ready, priority 1.** `crates/scaena-sources/src/github.rs:802–850` (`compose, manifest and document passes`). requirements.txt is both a named package manifest and a .txt candidate. At 200 bytes it is quoted twice, counted twice, and can exceed the per-manifest limit. Nested requirements can enter as docs though only top manifests are wanted.

**Change.** Classify eligible named manifests before ordinary documents in both composition and browser selection. Keep top manifests once under the manifest limits, not as ranked docs. Keep the bounded excerpt and its accounting accurate, including when a link names a subproject.

**Acceptance.** Given a Python requirements file longer than the document cutoff, a nested one and an ordinary text guide, when building the source from an archive and choosing tree files, quote the root manifest once, keep the guide, skip the nested manifest unless its folder is selected, and keep the manifest byte limit. Beforehand both root and nested requirements can be quoted through the document pass. Check: GitHub archive and tree tests, `just check`.

**Preserve:** Manifest ordering, document ranking, ordinary .txt files, oversized-file reporting and all budget ceilings. **Out of scope:** No archive reader or network changes.

**Scope:** `crates/scaena-sources/src/github.rs` and this report. No dependencies. Strong: Verify the actual pack and the browser read list against the same classification. Effort S / impact M.

## Security

No separate finding in this path.

## Usability

No separate finding in this path.

## Attractiveness / Sexiness

Keynote is the inferred reference. No visual claim from source alone.

## Dropped during verification

The archive has one entry per path. The duplicate comes from two independent quoting passes, not duplicate file retrieval.

## Needs design / Deferred

None selected.

## First move

**REL-1** — Classify eligible named manifests before ordinary documents in both composition and browser selection. Keep top manifests once under the manifest limits, not as ranked docs.
