# Lift-Up Plan: Scaena (2026-12-01, Round 2)

> Baseline: `main`@`9f1fcedbe00b2f4ff362d36b3828dd023221f404` (2026-12-01, after Round 1 PR #1364); branch `welshofer-lift-up-audit-20261124` (synced to `origin/main`, clean tree).
> Platform: mixed — Rust core (`crates/`), web (`web/`), Mac/iPad (`apps/`). Round 2 survey scope: `crates/scaena-engine/src/{guides,scale,reveals,code,shadows,shapes,tables,images,containers,geometry,marks,motion,carets}.rs`. Excludes all prior plans (`20261031` through `20261201`, including Deferred lists) and open PRs (#421–#1359).
> Deadline: 20 minutes from 2026-12-01T05:48:58Z (instruction-only timing; completed at 05:52Z, ~3.5 min).
> Model catalog checked: 2026-12-01 UTC via `https://developers.openai.com/api/docs/guides/latest-model` — `gpt-6.2-astra` and `gpt-6.2-sol` are latest.
> Survey routing: active owner `gemini-4-neon` (user-selected session model; no autonomous workers launched because host lacks task cancellation).
> Attractiveness anchor: Keynote and native Apple macOS/iOS 26 Liquid Glass chrome; no new item selected this run.
> Selected: 4; ready: 4; needs-design: 0; deferred: 0. Contract and raw evidence: `~/.copilot/session-state/66c9c28e-da9c-4f3b-a2c7-f3a81d1c98ad/files/lift-up-plan-20261201-2.json` and `evidence-20261201-2/`, validated with `plan_contract.py --check-sources`.

## Performance

No new item selected outside prior plans.

## Functionality

No new item selected outside prior plans.

## Stability

### STAB-1. `guides::grid` panics on `usize` overflow when a theme specifies a tiny positive `grid.baseline`
**Kind / readiness:** defect / ready
**Location:** `crates/scaena-engine/src/guides.rs:66-81`, `guides::grid`
**Evidence:** Line 72 runs `let lines = ((bottom - top) / pitch).floor() as usize + 1;`. A valid theme with `grid.baseline: 1e-35` saturates `as usize` to `usize::MAX`, causing `+ 1` to panic in debug builds (`attempt to add with overflow`) and wrap to `0` in release.
**Do / why:** Use `(((bottom - top) / pitch).floor() as usize).saturating_add(1)` so pitches finer than `BASELINES` safely yield empty baselines without panicking.
**Acceptance:** `guides::grid` with `grid.baseline = 1e-35` returns `Ok` with empty baselines without panicking, while normal pitches (e.g. `8.0`) produce identical baseline positions. Verification: `cargo test -p scaena-engine --locked` + native/`wasm32` clippy. Negative control: baseline panics with `attempt to add with overflow`.
**Preserve / non-goals:** All valid baseline guides and `BASELINES` cap unchanged.
**Write scope / dependencies / priority:** `crates/scaena-engine/src/guides.rs`; none; 1.
**Suggested implementation tier / reason:** fast; one-line `saturating_add` fix with direct unit test.
**Effort / impact:** S / M

### STAB-2. `scale::nice` turns finite subnormal chart domains into `(NaN, NaN)` and extreme finite domains into infinity
**Kind / readiness:** defect / ready
**Location:** `crates/scaena-engine/src/scale.rs:114-147`, `scale::nice`
**Evidence:** Unlike `scale::ticks`, `scale::nice` omits finiteness checks on `lo`, `hi`, `hi - lo`, `inc`, and widened results. For finite subnormal `(1e-320, 2e-320)`, `pow10(321)` overflows to `+inf`, `inc` becomes `-inf`, and `(lo * inc).ceil() / inc` yields `(NaN, NaN)`. For `(0.0, 1.79e308)`, widening overflows `hi` to `+inf`.
**Do / why:** Guard entry on `lo.is_finite() && hi.is_finite() && lo < hi && count > 0 && (hi - lo).is_finite()`, break when `!inc.is_finite() || inc == 0.0`, and commit widened `(next_lo, next_hi)` only when both and `next_hi - next_lo` remain finite.
**Acceptance:** `(1e-320, 2e-320)`, `(0.0, 1.79e308)`, and `(-1e308, 1e308)` stay finite with finite span, while all normal domains return identical bounds. Verification: `cargo test -p scaena-engine --locked` + native/`wasm32` clippy. Negative control: baseline returns `(NaN, NaN)` and `(0.0, inf)`.
**Preserve / non-goals:** Exact d3 `nice` output on all normal finite domains; `ticks` and `tick_spec` unchanged.
**Write scope / dependencies / priority:** `crates/scaena-engine/src/scale.rs`; none; 2.
**Suggested implementation tier / reason:** fast; localized finiteness guards inside `scale::nice`.
**Effort / impact:** S / M

### STAB-3. `reveals::cells` and `reveals::radial` fail to guard non-finite canvas dimensions, causing infinite loop / OOM or `NaN` paths
**Kind / readiness:** defect / ready
**Location:** `crates/scaena-engine/src/reveals.rs:70-146`, `reveals::cells` and `reveals::radial`
**Evidence:** `cells()` computes `s = w.min(h) / CELLS` and checks only `s.is_nan() || s <= 0.0`. For `[f32::INFINITY, 1080.0]`, `s` is `120.0`, so `(w / s).ceil() as usize` saturates to `usize::MAX` and hangs/OOMs. `radial()` performs no finiteness or positivity checks on `[w, h]`, emitting `NaN`/`inf` path coordinates.
**Do / why:** Guard both `cells()` and `radial()` at entry with `!(w.is_finite() && h.is_finite() && w > 0.0 && h > 0.0 && p.is_finite())`, returning an empty `Path`.
**Acceptance:** Non-finite or non-positive sizes (`[f32::INFINITY, 1080.0]`, `[1920.0, f32::INFINITY]`, `[f32::NAN, 1080.0]`, `[0.0, 1080.0]`, `[-10.0, 1080.0]`) and `NaN` progress return an empty `Path` immediately, while all valid reveal masks stay bit-for-bit identical. Verification: `cargo test -p scaena-engine --locked` + native/`wasm32` clippy. Negative control: baseline `radial` emits non-finite coordinates on `[f32::INFINITY, 1080.0]`.
**Preserve / non-goals:** All valid reveal transition geometries and `CELLS = 9.0` unchanged.
**Write scope / dependencies / priority:** `crates/scaena-engine/src/reveals.rs`; none; 3.
**Suggested implementation tier / reason:** fast; small entry guards with unit tests.
**Effort / impact:** S / M

### STAB-4. `code::focus` narrows `u64` line numbers via `n as usize - 1`, panicking or breaking `wasm32`/native determinism past `2^32`
**Kind / readiness:** defect / ready
**Location:** `crates/scaena-engine/src/code.rs:203-217`, `code::focus`
**Evidence:** Line 207 runs `v.as_u64().filter(|&n| n >= 1).map(|n| n as usize - 1)`. On 32-bit `wasm32`, `4294967296` truncates to `0usize` and underflows `0 - 1`, and `4294967297` highlights line 1 in browser while native 64-bit highlights nothing.
**Do / why:** Delegate parsing to `scaena_core::code::focus::spans` and map each 1-based `u64` bound via `usize::try_from(n - 1).unwrap_or(usize::MAX)`.
**Acceptance:** Oversized and backward spans behave deterministically across 32/64-bit targets without underflow. Verification: `cargo test -p scaena-engine --locked` + `wasm32` clippy.
**Preserve / non-goals:** `PlacedText.focus` keeps 0-based `Option<Vec<(usize, usize)>>` and exact normal-line behavior.
**Write scope / dependencies / priority:** `crates/scaena-engine/src/code.rs`; none; 4.
**Suggested implementation tier / reason:** fast; 5-line delegation to `scaena_core::code::focus::spans`.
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

Surveyed inline (~3.5 min of a 20-min budget): `crates/scaena-engine/src/{guides,scale,reveals,code,shadows,shapes,tables,images,containers,geometry,marks,motion,carets}.rs`.

## Dropped during verification

- **`crates/scaena-engine/src/shapes.rs:399` `length(&outline) / head(s).0.min(full)`**: `(0.0 / 0.0).min(1.0)` returns `1.0` in Rust IEEE `f32::min`, never propagating `NaN`.
- **`crates/scaena-engine/src/tables.rs:405` `(size[1] - head) / pitch` with 0 body rows**: `y > size[1] + 0.5` with `y == head` ensures `size[1] - head < 0`, so `(-x / 0.0).floor().max(0.0)` resolves to `0.0`.

## Needs design / Deferred

None selected.

## First move

**STAB-1.** `guides::grid` panics with `attempt to add with overflow` on any theme with a tiny positive `grid.baseline` (e.g. `1e-35`). One-line `saturating_add(1)` fix with zero risk to existing guides and fast local Rust + `wasm32` verification.

## Burn-Down Checkpoints & Final Manifest (Round 2 Batch 1, 2026-12-01)

- **Run ledger:** `~/.copilot/session-state/66c9c28e-da9c-4f3b-a2c7-f3a81d1c98ad/files/run-20261201-2.json` (`run_id`: `65d9657b-8ff6-4be1-9ba7-b24b7311214c`)
- **Mode & grant:** `bounded` (60 min total, 30 min/item, 3 items/batch, 2 reworks/item, 800 changed source lines/item, 10 min checkpoints); owner/executor `gemini-4-neon`; independent reviewer `gpt-6.2-astra`. Edit, publish, and merge authorized; deploy not requested.
- **Outcome (3/3 Batch 1 items shipped via PR #1365, 1 remaining planned):**
  - `STAB-1` (`8c78d4161`, 0 reworks, approved r1): `guides::grid` uses `.saturating_add(1)`; negative control confirmed overflow panic on `1e-35`.
  - `STAB-2` (`e15272588`, 0 reworks, approved r1): `scale::nice` guards non-finite bounds/steps and widening overflow; negative control confirmed `(1e-320, 2e-320) -> (NaN, NaN)`.
  - `STAB-3` (`4b1d2f253`, 1 rework, approved r2): `reveals::cells` & `reveals::radial` guard non-finite dimensions/progress, cap cells at `MAX_CELLS = 16_384`, and verify all generated `PathEl` vertices are finite.
  - `STAB-4` remains `planned` (outside Batch 1's 3-item cap).
- **Combined-tree gates (on `4b1d2f253`, 06:05Z):** `cargo fmt --check`, `cargo test -p scaena-engine --lib --locked` (122 passed), `cargo test -p scaena-wasm --test sorts --locked` (2 passed), native + `wasm32` clippy `-D warnings` all green. Full `just check` not run; `.github/workflows/ci.yml` is disabled; no auto-deploy on merge.
