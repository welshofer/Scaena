# Lift-Up Plan: Scaena (2026-12-01, Round 3)

> Baseline: `main`@`ae61db53a9f4807ef47948a76bab376033a4cf92` (2026-12-01, after Round 2 PR #1365); branch `welshofer-lift-up-audit-20261124` (synced to `origin/main`, clean tree).
> Platform: mixed — Rust core (`crates/`), web (`web/`), Mac/iPad (`apps/`). Round 3 survey scope: `crates/scaena-core/src/{format,expr,transform,lists,quotes,palette,color,pose,tracking,weather,builds}.rs`, `timeline/`, `dsl/{lex,parse}.rs`, `patch/`. Excludes all prior plans (`20261031` through `20261201-2`, including Deferred lists) and open PRs (#421–#1359).
> Deadline: 20 minutes from 2026-12-01T06:06:00Z (instruction-only timing; completed at 06:10Z, ~4 min).
> Model catalog checked: 2026-12-01 UTC via `https://developers.openai.com/api/docs/guides/latest-model` — `gpt-6.2-astra` and `gpt-6.2-sol` are latest.
> Survey routing: active owner `gemini-4-neon` (user-selected session model; no autonomous workers launched because host lacks task cancellation).
> Attractiveness anchor: Keynote and native Apple macOS/iOS 26 Liquid Glass chrome; no new item selected this run.
> Selected: 3; ready: 3; needs-design: 0; deferred: 0. Contract and raw evidence: `~/.copilot/session-state/66c9c28e-da9c-4f3b-a2c7-f3a81d1c98ad/files/lift-up-plan-20261201-3.json` and `evidence-20261201-3/`, validated with `plan_contract.py --check-sources`.

## Performance

### PERF-1. Data transform `"distinct"` aggregation deduplicates rows with an O(N²) `Vec::contains` scan
**Kind / readiness:** defect / ready
**Location:** `crates/scaena-core/src/transform.rs:430-444`, `transform::compute`
**Evidence:** The `"distinct"` arm pushes into `Vec<&Datum>` only when `!seen.contains(v)`, performing O(N²) linear comparisons on large tables.
**Do / why:** Deduplicate via a `HashSet` of borrowed value keys (normalizing `-0.0` to `0.0` and counting `NaN` separately for exact `PartialEq` equivalence), eliminating quadratic blowup across CLI, browser WASM worker, and Mac/iPad without introducing any `BTreeMap`/sort (clean under `scaena-wasm` `sorts`).
**Acceptance:** 30,000 distinct string rows aggregate in linear time, and `-0.0`/`+0.0` collapse to 1 distinct value while `Null` is excluded. Verification: `cargo test -p scaena-core --lib --locked` + `scaena-wasm` `sorts` + `wasm32` clippy. Negative control: baseline runs ~450M `Vec::contains` comparisons on 30,000 distinct rows.
**Preserve / non-goals:** Exact distinct counts for `Number`, `Text`, `Bool`, `Date`, `Null`; `sorts.rs` clean.
**Write scope / dependencies / priority:** `crates/scaena-core/src/transform.rs`; none; 3.
**Suggested implementation tier / reason:** fast; small `HashSet` deduplication replacement with exact equivalence tests.
**Effort / impact:** S / M

## Functionality

No new item selected outside prior plans.

## Stability

### STAB-1. `NumberFormat` `Kind::Percent` panics on finite values above `f64::MAX / 100` because `x * 100.0` overflows to infinity before `Decimal::of`
**Kind / readiness:** defect / ready
**Location:** `crates/scaena-core/src/format.rs:576-595`, `NumberFormat::body` (`Kind::Percent`)
**Evidence:** `NumberFormat::format` checks `x.is_infinite()` before calling `body()`, so finite `1e307` enters `Kind::Percent`, multiplies `x * 100.0` to `f64::INFINITY`, and panics inside `Decimal::of` at `s.split_once('e').expect("exponent form")`.
**Do / why:** When `(x * 100.0).is_finite()`, keep `fixed(x * 100.0, p)` unchanged; otherwise round `x` directly via `Decimal::round_significant(x, exponent_of(x) + 1 + p as i32 + 2)` and shift `Decimal.exp` by `+2` before `fixed(p)` (matching `Kind::Si`/`Kind::Compact`).
**Acceptance:** Formatting `1e307`, `-1e307`, and `f64::MAX` with `.1%`, `,.0%`, and `.2~%` returns exact finite formatted percentages without panicking, and all existing format tests stay identical. Verification: `cargo test -p scaena-core --lib --locked` + `wasm32` clippy. Negative control: baseline panics with `exponent form`.
**Preserve / non-goals:** Identical formatting for every value with finite `x * 100.0`, plus sign/currency/grouping/trimming/locale suffix rules.
**Write scope / dependencies / priority:** `crates/scaena-core/src/format.rs`; none; 1.
**Suggested implementation tier / reason:** fast; localized overflow fallback matching existing `Kind::Si`/`Kind::Compact` pattern.
**Effort / impact:** S / L

### STAB-2. `lists::redrawn` overflows on `u64::MAX` paragraph spans during text edits and truncates `u64` indices on `wasm32`
**Kind / readiness:** defect / ready
**Location:** `crates/scaena-core/src/lists.rs:43` (`drawn`) and `:187-213` (`redrawn`)
**Evidence:** `redrawn` narrows `u64` via `n as usize - 1` (underflowing `0 - 1` on `wasm32` for `4294967296`) and adds `q - (last + 1) + first + typed` and `a + 1` unchecked (panicking on `u64::MAX` when inserting a newline). `drawn` also narrows `n as usize` unchecked.
**Do / why:** Compute 0-based paragraph indices in `redrawn` using `u64` with `checked_sub(1)` and `saturating_add`, and convert via `usize::try_from(n).unwrap_or(usize::MAX)` in `drawn`.
**Acceptance:** `redrawn`/`refocused` on `u64::MAX` and `4294967296` saturate cleanly without panic or truncation, `drawn` handles `4294967296` consistently across 32/64-bit, and all normal spans stay identical. Verification: `cargo test -p scaena-core --lib --locked` + `wasm32` clippy. Negative control: baseline panics on `redrawn(&json!(u64::MAX), "a\nb", 0..0, "x\n")`.
**Preserve / non-goals:** Exact existing behavior for all normal paragraph/focus spans; JSON representation unchanged.
**Write scope / dependencies / priority:** `crates/scaena-core/src/lists.rs`; none; 2.
**Suggested implementation tier / reason:** fast; small `u64` saturating arithmetic cleanup.
**Effort / impact:** S / M

## Reliability

No new item selected outside prior plans.

## Security

No new item selected outside prior plans.

## Usability

No new item selected outside prior plans.

## Attractiveness / Sexiness

No new item selected outside prior plans.

## Coverage

Surveyed inline (~4 min of a 20-min budget): `crates/scaena-core/src/{format,expr,transform,lists,quotes,palette,color,pose,tracking,weather,builds}.rs`, `timeline/`, `dsl/{lex,parse}.rs`, `patch/`.

## Dropped during verification

- **`crates/scaena-core/src/format.rs:521` `NumberFormat::parse` precision**: already capped at `.min(100)`.
- **`crates/scaena-core/src/dsl/parse.rs:163` `number()` `.expect(...)`**: lexer `checked_numeral` (`lex.rs:212`) already validates via `serde_json::from_str`.
- **`crates/scaena-core/src/quotes.rs:66` `rows as i64 + i`**: `rows >= 0` and `i < 0`, so addition cannot underflow `i64::MIN`.
- **`crates/scaena-core/src/timeline/mod.rs:120` `Spring::position` near `zeta = 1.0`**: numerical difference at `1.0 - eps/2` is only `6.9e-17` (noise floor, no crash or NaN).

## Needs design / Deferred

None selected.

## First move

**STAB-1.** `NumberFormat::format` panics inside `Decimal::of` (`expect("exponent form")`) on any finite value above `f64::MAX / 100` (e.g. `1e307`) formatted as a percentage. Localized Decimal-exponent shift fallback matching `Kind::Si`/`Kind::Compact`.

## Burn-Down Checkpoints & Final Manifest (Round 3 Batch 1, 2026-12-01)

- **Run ledger:** `~/.copilot/session-state/66c9c28e-da9c-4f3b-a2c7-f3a81d1c98ad/files/run-20261201-3.json` (`run_id`: `3597e323-47a0-435e-ba20-f4ff616f6552`)
- **Mode & grant:** `bounded` (60 min total, 30 min/item, 3 items/batch, 2 reworks/item, 800 changed source lines/item, 10 min checkpoints); owner/executor `gemini-4-neon`; independent reviewer `gpt-6.2-astra`. Edit, publish, and merge authorized; deploy not requested.
- **Outcome (3/3 Batch 1 items shipped via PR #1366, 0 reworks each):**
  - `STAB-1` (`c0043d771`, 0 reworks, approved r1): `NumberFormat` `Kind::Percent` shifts `Decimal.exp` by `+2` when `x * 100.0` overflows `f64`; negative control panicked at `format.rs:248:49`.
  - `STAB-2` (`7c97bf16d`, 0 reworks, approved r1): `lists::redrawn` uses `u64` + `checked_sub`/`saturating_add` and `lists::drawn` uses `usize::try_from`; negative control panicked at `lists.rs:210:53`.
  - `PERF-1` (`e21d85c4d`, 0 reworks, approved r1): `transform::compute` `"distinct"` uses `HashSet` over borrowed keys (20k distinct rows: 2.23s → 0.02s, >110× faster).
- **Combined-tree gates (on `e21d85c4d`, 06:20Z):** `cargo fmt --check`, `cargo test -p scaena-core --locked` + `cargo test -p scaena-wasm --test sorts --locked` (525 passed, 0 failed), native + `wasm32` clippy `-D warnings` all green. Full `just check` not run; `.github/workflows/ci.yml` is disabled; no auto-deploy on merge.
