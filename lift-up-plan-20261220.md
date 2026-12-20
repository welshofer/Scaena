# Lift-Up Plan: Scaena, 2026-12-20 (round 20)

> Baseline: `21d968e63ddb8be0c40bad732344ea4089057e6a`, clean `welshofer-scaena-improvement-loops` at `main`. Scope: SEC ticker and company-name matching before fetching a filing (PLAN G.4).
> One inline, source-only macOS pass within 20 minutes (instruction-only). No build, model call or visual assessment in the audit. Earlier plans, deferred items and open PRs excluded.
> Active owner `gpt-6.3-astra` for this narrow path. [Model guidance](https://developers.openai.com/api/docs/guides/model-selection) checked December 19; host defaults, no survey workers. Selected 1, ready 1, needs design 0, deferred 0. Evidence: session `lift-up-plan-20261220.json`.

## Performance

No separate finding in this path.

## Functionality

No separate finding in this path.

## Stability

No separate finding in this path.

## Reliability

### REL-1. A company name can select the wrong SEC issuer or reject two tickers for one issuer

**Defect / ready, priority 1.** `crates/scaena-sources/src/sec.rs:30–111` (`normalized, companies, resolve`). Exact normalized matches take the first ticker even when different issuers have the same normalized name. The partial match path counts ticker rows rather than issuers. Their CIK is already available.

**Change.** Keep ticker priority, prefer an exact company name, and require a unique CIK among equally good name matches. An ambiguous request must not ground a talk in another issuer's filings.

**Acceptance.** Given two share classes of one company and two unrelated companies whose names normalize alike, when the user supplies a partial name, a literal name or a ticker, resolve the shared CIK, refuse the ambiguous normalized name and honor a more specific exact name or ticker regardless of list order. Previously a short name of Alphabet matches two rows and fails, and different companies with the same normalized name select the first. Check: offline SEC resolution and fetch-plan tests and `just check`.

**Preserve:** Dollar-prefixed and case-insensitive tickers, company normalization and no-match behavior. **Out of scope:** No network calls or changes to filing selection or financial analysis.

**Scope:** `crates/scaena-sources/src/sec.rs` and this report. No dependencies. Strong: Verify issuer identity and source selection across multiple match strengths. Effort S / impact M.

## Security

No separate finding in this path.

## Usability

No separate finding in this path.

## Attractiveness / Sexiness

Keynote is the inferred reference. No visual claim from source alone.

## Dropped during verification

The index fetch already uses the CIK and has an explicit ambiguity diagnostic. It need not change.

## Needs design / Deferred

None selected.

## First move

**REL-1** — Keep ticker priority, prefer an exact company name, and require a unique CIK among equally good name matches.
