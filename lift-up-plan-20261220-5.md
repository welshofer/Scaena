# Lift-Up Plan: Scaena, 2026-12-20 (round 24)

> Baseline: `00a245526c61e1026cb173b4fc4933865f06b72f`, clean `welshofer-scaena-improvement-loops` at `main`. Scope: How a GitHub file link becomes quoted material, PLAN G.4.
> One inline, source-only macOS pass within 20 minutes (instruction-only). No build, model call or visual assessment in the audit. Earlier plans, deferred items and open PRs excluded.
> Active owner `gpt-6.3-astra` for this narrow path. [Model guidance](https://developers.openai.com/api/docs/guides/model-selection) checked December 19; host defaults, no survey workers. Selected 1, ready 1, needs design 0, deferred 0. Evidence: session `lift-up-plan-20261220-5.json`.

## Performance

No separate finding in this path.

## Functionality

### FUNC-1. An explicitly selected short GitHub document contributes no text

**Defect / ready, priority 1.** `crates/scaena-sources/src/github.rs:715–854` (`compose: scoped path and candidate selection`). Both archive and tree readers hand compose the requested docs file, but it applies the 200-byte discovery cutoff even if that one file is the entire requested source. The pack says zero documents.

**Change.** Quote a nonempty eligible document explicitly named by its complete path even when short. Keep the discovery cutoff for directory and repository links. A short decision or release note can itself be the source the user asked to cite.

**Acceptance.** Given one short decision file in docs and another sibling, when composing the file link, directory and full repository from the archive, quote the selected file alone for the file link, not in discovery. Never quote empty or excluded material. The unchanged code omits the decision for every link. Check: offline GitHub pack tests and `just check`.

**Preserve:** All reader limits, path eligibility, markdown cleanup, exclusions and ranking for automatic discovery. **Out of scope:** No broader file eligibility or network changes.

**Scope:** `crates/scaena-sources/src/github.rs` and this report. No dependencies. Strong: Inspect both scope projection and the final source, not just the request URL. Effort S / impact M.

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

The browser has already requested the short document. More GETs would not restore its text.

## Needs design / Deferred

None selected.

## First move

**FUNC-1** — Quote a nonempty eligible document explicitly named by its complete path even when short. Keep the discovery cutoff for directory and repository links.
