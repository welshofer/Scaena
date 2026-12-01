# Lift-Up Plan: Scaena (2026-12-01, Round 4)

> Baseline: `main`@`02feed989eb2f4cd4a79d7f913909005fad7ac47` (2026-12-01, after Round 3 PR #1366); branch `welshofer-lift-up-audit-20261124` (synced to `origin/main`, clean tree).
> Platform: mixed — Rust core (`crates/`), web (`web/`), Mac/iPad (`apps/`). Round 4 survey scope: `crates/scaena-ops/src/{arrange,clipboard,coding,diagrams,files,find,history,icons,ink,layouts,maps,pictures,states,stock}.rs` and `narrative/`. Excludes all prior plans (`20261031` through `20261201-3`, including Deferred lists) and open PRs (#421–#1359).
> Deadline: 20 minutes from 2026-12-01T06:22:10Z (instruction-only timing; completed at 06:24Z, ~2 min).
> Model catalog checked: 2026-12-01 UTC via `https://developers.openai.com/api/docs/guides/latest-model` — `gpt-6.2-astra` and `gpt-6.2-sol` are latest.
> Survey routing: active owner `gemini-4-neon` (user-selected session model; no autonomous workers launched because host lacks task cancellation).
> Attractiveness anchor: Keynote and native Apple macOS/iOS 26 Liquid Glass chrome; no new item selected this run.
> Selected: 3; ready: 3; needs-design: 0; deferred: 0. Contract and raw evidence: `~/.copilot/session-state/66c9c28e-da9c-4f3b-a2c7-f3a81d1c98ad/files/lift-up-plan-20261201-4.json` and `evidence-20261201-4/`, validated with `plan_contract.py --check-sources`.

## Performance

No new item selected outside prior plans.

## Functionality

No new item selected outside prior plans.

## Stability

### STAB-1. `clipboard::class_named` panics on UTF-8 boundary when pasted HTML exceeds 4096 bytes
**Kind / readiness:** defect / ready
**Location:** `crates/scaena-ops/src/clipboard.rs:266-284`, `clipboard::class_named`
**Evidence:** Line 271 slices `&html[..html.len().min(4096)]` BEFORE line 272 tries to find a UTF-8 char boundary, panicking immediately with `byte index 4096 is not a char boundary` whenever a multi-byte UTF-8 character straddles byte 4096.
**Do / why:** Compute `cut = (0..=html.len().min(4096)).rev().find(|&i| html.is_char_boundary(i)).unwrap_or(0)` on `html` before slicing `&html[..cut]`. Eliminates a paste crash in browser WASM and Mac/iPad editors.
**Acceptance:** >4 KB HTML whose byte 4096 sits inside a multi-byte UTF-8 character returns `Some("rust")` / `None` cleanly without panicking. Verification: `cargo test -p scaena-ops --lib --locked` + `wasm32` clippy. Negative control: baseline panics with `byte index 4096 is not a char boundary`.
**Preserve / non-goals:** All existing HTML language detection rules and 4096-byte prefix cap unchanged.
**Write scope / dependencies / priority:** `crates/scaena-ops/src/clipboard.rs`; none; 1.
**Suggested implementation tier / reason:** fast; two-line UTF-8 boundary fix with direct unit test.
**Effort / impact:** S / L

### STAB-2. `ink::Drawing::frame` bypasses scale validation on zero-width/non-finite views, and `ink::inking` emits non-finite SVG paths on extreme strokes
**Kind / readiness:** defect / ready
**Location:** `crates/scaena-ops/src/ink.rs:28-116`, `Drawing::frame` and `ink::inking`
**Evidence:** `Drawing::frame` computes `s = (bw / vw).min(bh / vh)` without checking `vw > 0.0 && vh > 0.0 && bw > 0.0 && bh > 0.0` or finiteness: for `view: [0, 0, 0, 100]`, `(+inf).min(1.0) == 1.0` bypasses the `scale.is_finite() && scale > 0.0` check. Extreme finite stroke coordinates like `[[-1e38, 0], [1e38, 0]]` also overflow `x1 - x0` to `+inf`, emitting `"inf"` into SVG path data.
**Do / why:** Require finite `view`/`rect` with `vw, vh, bw, bh > 0.0` in `Drawing::frame` (returning `(0.0, [0.0, 0.0])` otherwise), and reject non-finite `origin`, `own_box`, `rect`, `view`, or smoothed stroke coordinates in `inking()`.
**Acceptance:** Zero-width/non-finite `Drawing` views and extreme overflow strokes return `Err(OpsError)` cleanly instead of emitting invalid SVG `"inf"` paths. Verification: `cargo test -p scaena-ops --lib --locked` + `wasm32` clippy. Negative control: baseline `Drawing::frame` returns `scale = 1.0` on `view = [0, 0, 0, 100]` and `inking` emits `"inf"` on extreme strokes.
**Preserve / non-goals:** All valid ink strokes and multi-stroke appends produce identical SVG paths and patches.
**Write scope / dependencies / priority:** `crates/scaena-ops/src/ink.rs`; none; 2.
**Suggested implementation tier / reason:** fast; localized finiteness/positivity validation.
**Effort / impact:** S / M

### STAB-3. `stock`, `pictures`, and `maps` accept non-finite box coordinates and `stock` accepts non-positive `base` prices
**Kind / readiness:** defect / ready
**Location:** `crates/scaena-ops/src/stock.rs:135-155, 226`, `crates/scaena-ops/src/pictures.rs:117`, `crates/scaena-ops/src/maps.rs:154`
**Evidence:** `stock::checked` omits `r.base > 0.0`, allowing `last.close / 0.0 - 1.0` to write `"up ∞"` / `"up NaN"` into chart alt text; `stock.rs:226`, `pictures.rs:117`, and `maps.rs:154` test only `rect[2] > 0.0 && rect[3] > 0.0`, accepting `f32::INFINITY`/`NaN` coordinates that serialize to JSON `null`.
**Do / why:** Require `r.base > 0.0` in `stock::checked`, and require `rect.iter().all(|v| v.is_finite()) && rect[2] > 0.0 && rect[3] > 0.0` in `stock::stocking`, `pictures::adding`, and `maps::aim`.
**Acceptance:** `base <= 0.0` and non-finite `at` rects return `Err(OpsError)` across `stock`, `pictures`, and `maps`. Verification: `cargo test -p scaena-ops --locked` + `wasm32` clippy. Negative control: baseline `stock::stocking` accepts `base: 0.0` and non-finite `at` passes `rect[2] > 0.0`.
**Preserve / non-goals:** All valid stock, picture, and map operations and existing error messages stay unchanged.
**Write scope / dependencies / priority:** `crates/scaena-ops/src/stock.rs`, `crates/scaena-ops/src/pictures.rs`, `crates/scaena-ops/src/maps.rs`, `crates/scaena-ops/tests/stock.rs`; none; 3.
**Suggested implementation tier / reason:** fast; small uniform finiteness/positivity validation across three sibling ops.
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

Surveyed inline (~2 min of a 20-min budget): `crates/scaena-ops/src/{arrange,clipboard,coding,diagrams,files,find,history,icons,ink,layouts,maps,pictures,states,stock}.rs` and `narrative/`.

## Dropped during verification

- **`crates/scaena-ops/src/diagrams.rs:517` `rows[b - 1]`**: line 514 already guards `if a > b || b > rows.len() { return None; }`.
- **`crates/scaena-ops/src/clipboard.rs:297` `custom_data` `len.div_ceil(4) * 4`**: line 297 `bytes.get(*at + 4..(*at + 4).checked_add(len)?)?` bounds `len` to the actual slice length first.

## Needs design / Deferred

None selected.

## First move

**STAB-1.** `clipboard::class_named` slices `&html[..4096]` before checking `is_char_boundary`, panicking immediately when multi-byte UTF-8 straddles byte 4096 in pasted HTML. Two-line fix with direct unit test.

---

## Burn-Down Execution — Batch 1 (2026-12-01)

- **Run ID:** `6230f184-79ae-4a9a-a34d-53d738beaf50`
- **Owner / executor:** `gemini-4-neon` (owner-driven bounded batch; host lacks task cancellation for autonomous implementation workers).
- **Independent reviewer:** `gpt-6.2-astra` (`task(agent_type="code-review")`, distinct from executor).
- **Pull request:** [#1367](https://github.com/welshofer/Scaena/pull/1367)
- **Deployment:** None (library crates only; no auto-deploy on merge).
- **Combined-tree gates:** `cargo test -p scaena-ops --lib --test stock --test pictures --test maps --locked` (73 passed), `cargo test -p scaena-wasm --test sorts --locked` (2 passed), `cargo clippy -p scaena-ops --all-targets --locked -- -D warnings`, `cargo clippy -p scaena-ops --target wasm32-unknown-unknown --no-default-features --locked -- -D warnings`, `cargo fmt --check`. Full workspace `just check` not run; `.github/workflows/ci.yml` is disabled on this repository.

### Item Manifest

| Item | State | Executor | Reviewer | Reworks | Commit | Acceptance Evidence |
| --- | --- | --- | --- | --- | --- | --- |
| `STAB-1` | `merged` | `gemini-4-neon` | `gpt-6.2-astra` | 0/2 | `8db55012e` | Negative control panicked at `clipboard.rs:270:21` on byte 4096 inside `'é'`; fix computes char boundary on `html` before slicing; `clipboard::tests` green. |
| `STAB-2` | `merged` | `gemini-4-neon` | `gpt-6.2-astra` | 1/2 | `4faa032a7` | Negative control failed (`zero_view.frame().0 == 1.0`); rework 1/2 also rejects tiny views rounding to zero serialized `/view` width/height; `ink::tests` (4/4) green. |
| `STAB-3` | `merged` | `gemini-4-neon` | `gpt-6.2-astra` | 0/2 | `7d35924bb` | Negative control produced `"up ∞"` on `base: 0.0` and accepted `[NaN, 0, 200, 200]` in `maps::aiming`; fix enforces positive finite bases/ratios and finite positive rounded boxes; `stock`/`pictures`/`maps` tests (12/12) green. |

