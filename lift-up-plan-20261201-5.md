# Lift-Up Plan — 2026-12-01 (Round 5)

- **Repository:** `/Users/welshofer/Developer/copilot-worktrees/welshofer_Scaena/welshofer-psychic-adventure` (`welshofer/Scaena`)
- **Baseline:** `main` @ `13cbd323754173966aa13f85d956a21354a67261` (clean worktree)
- **Domain:** `crates/scaena-export/src/{svg,video,html,lib}.rs`, `crates/scaena-paint/src/{lib,diff}.rs`, `crates/scaena-pixels/src/{adjust,jpeg,shader/*}.rs`
- **Excluded:** All items in `lift-up-plan-20261031.md` through `lift-up-plan-20261201-4.md` (including `pdf.rs` `STAB-2` and `scaena-paint` PNG `MAX_PIXELS`).
- **Model provenance:** Owner/surveyor `gemini-4-neon` (inline read-only survey; host lacks task cancellation; OpenAI catalog refreshed `2026-12-01 UTC`).
- **Timing:** Instruction-only 20-minute survey budget; completed in ~4 minutes.
- **JSON contract:** `<session_files>/lift-up-plan-20261201-5.json` (validated via `plan_contract.py --check-sources`).

---

## Performance

No findings selected in this domain.

## Functionality

No findings selected in this domain.

## Stability

### `STAB-1` — SVG stroke dashes bypass `scaena_core::displaylist::dashes` and SVG shaders bypass `MAX_PIXELS`

- **Kind:** `defect` · **Readiness:** `ready` · **Priority:** 1 · **Routing:** `strong` (parity + OOM bound across display-list SVG projection)
- **Where:** `crates/scaena-export/src/svg.rs:240-252` (`Cx::ops` `Op::Stroke`), `crates/scaena-export/src/svg.rs:472-484` (`Cx::shader`)
- **Problem:**
  1. Unlike `scaena-engine`, `scaena-paint`, and `scaena-export::pdf`, `svg.rs` writes raw `stroke-dasharray` for micro-dashes (e.g. `[0.01, 0.01]` on `width: 4.0`) instead of passing them through `scaena_core::displaylist::dashes(dash, *width)`, breaking solid-fallback parity (lift-up 20261031 REL-1) and emitting micro-dash patterns that stall SVG viewers.
  2. `svg()` allows viewports up to `65535 × 65535` px and calls `scaena_paint::shader_jobs(list, scale)` (which does not check `MAX_PIXELS`), so `Cx::shader` calls `job.render_on(...)` on unbounded shader boxes (hundreds of MB to 17 GB) instead of enforcing `scaena_paint::MAX_PIXELS`.
- **Desired outcome:** Route `Op::Stroke` dashes through `scaena_core::displaylist::dashes(dash, *width)` and reject shader boxes whose `w * h > scaena_paint::MAX_PIXELS` in `Cx::shader` before calling `job.render_on(...)`.
- **Preservation:** Valid SVG dashes (`period >= width / 20`), pure-vector SVGs, and golden/deterministic SVG output remain unchanged.
- **Write scope:** `crates/scaena-export/src/svg.rs`
- **Acceptance:** Given a display list with a micro-dash (`[0.01, 0.01]`, `width: 4.0`) and another with a shader covering `> MAX_PIXELS`, `svg()` omits `stroke-dasharray` on the micro-dash (matching painters/PDF) and returns `Err(ExportError::Svg(_))` before allocating on the oversized shader; normal dashes (`[4.0, 2.0]`) and normal shaders keep working.

### `STAB-2` — `video::metadata` panics on extreme chapter timestamps and `video::encode` spawns `ffmpeg` past `MAX_PIXELS` or negative scale

- **Kind:** `defect` · **Readiness:** `ready` · **Priority:** 2 · **Routing:** `strong` (integer overflow panic + subprocess pre-validation)
- **Where:** `crates/scaena-export/src/video.rs:193-209` (`encode`), `crates/scaena-export/src/video.rs:285-291` (`pump`), `crates/scaena-export/src/video.rs:535-543` (`metadata`)
- **Problem:**
  1. `metadata()` computes `start = c.start.round().max(0.0) as u64` and `end.max(start + 1)`, which panics with addition overflow when `c.start` is `f64::INFINITY` or `>= u64::MAX as f64`.
  2. `encode()` validates `size = canvas * scale` against `2..=65535` without validating positive finite `scale`/`canvas` (`canvas = [-100, -100], scale = -2.0` passes!) and without checking `u64::from(size[0]) * u64::from(size[1]) <= scaena_paint::MAX_PIXELS`, spawning `ffmpeg` and creating temp files for frames no painter can paint (and `pump` multiplies `size[0] * size[1] * 3` in `u32`, overflowing for large frames).
- **Desired outcome:** Sanitize non-finite chapter timestamps and use `start.saturating_add(1)` in `metadata()`; require finite positive `canvas`/`scale` and `w * h <= scaena_paint::MAX_PIXELS` in `encode()` before spawning `ffmpeg`, and compute expected frame byte length in `u64` in `pump()`.
- **Preservation:** Normal chapter timestamps, valid video sizes, and ffmpeg argument generation remain unchanged.
- **Write scope:** `crates/scaena-export/src/video.rs`
- **Acceptance:** Given chapters with `f64::INFINITY` / `1e30` timestamps, `metadata()` returns valid FFMETADATA without panicking; given negative `scale`/`canvas` or `10000 × 10000` (`> MAX_PIXELS`), `encode()` returns `Err(ExportError::Video(_))` before invoking `ffmpeg`.

### `STAB-3` — `Adjust::lerp` breaks `Adjust::named` round-trip on spring overshoot/`NaN`, and `diff::analyze` overflows `w * h * 4`

- **Kind:** `defect` · **Readiness:** `ready` · **Priority:** 3 · **Routing:** `fast` (surgical numeric bounds)
- **Where:** `crates/scaena-pixels/src/adjust.rs:51-59` (`Adjust::lerp`), `crates/scaena-paint/src/diff.rs:124-129` (`analyze`)
- **Problem:**
  1. `Adjust::lerp(a, b, p)` does not clamp interpolated thousandths to `[-1000, 1000]` or guard non-finite `p`, so a spring overshoot (e.g. `p = 1.2` toward `exposure = 1000`) produces `exposure = 1200`, whose `Adjust::name` fails `Adjust::named` (`v.abs() <= 1000` -> `None`), causing `Assets::image` to fail with `MissingImage`.
  2. `diff::analyze` computes `let n = w * h` and `n * 4` without checked arithmetic, panicking in debug (or wrapping in release) on extreme dimensions like `(u32::MAX, u32::MAX)` instead of returning `Err(PaintError::Mismatch)`.
- **Desired outcome:** Guard non-finite `p` (returning `a` clamped) and clamp interpolated fields to `[-1000, 1000]` in `Adjust::lerp` (preserving spring overshoot within valid bounds); use `checked_mul` for `w * h` and `n * 4` in `diff::analyze`.
- **Preservation:** All in-range `Adjust::lerp` values (`0.0..=1.0`, valid spring overshoot within `[-1000, 1000]`) and all valid raster comparisons remain identical.
- **Write scope:** `crates/scaena-pixels/src/adjust.rs`, `crates/scaena-paint/src/diff.rs`
- **Acceptance:** `Adjust::lerp(Adjust::default(), Adjust { exposure: 1000, .. }, 1.2)` clamps to `1000` and round-trips through `Adjust::named`; `Adjust::lerp(a, b, f32::NAN)` returns `a` clamped; `diff::compare` on `Raster { width: u32::MAX, height: u32::MAX, rgba: vec![] }` returns `Err(PaintError::Mismatch)` instead of panicking.

### `STAB-4` — `jpeg::Decoder::frame` multiplies sample budget in `usize` before casting to `u64` (32-bit `wasm32` overflow)

- **Kind:** `defect` · **Readiness:** `ready` · **Priority:** 4 · **Routing:** `fast` (1-line `u64` cast, planned after Batch 1)
- **Where:** `crates/scaena-pixels/src/jpeg.rs:667` (`Decoder::frame`)
- **Problem:** `(mcux * c.h * mcuy * c.v * 64) as u64` multiplies in `usize` before casting to `u64`. On 32-bit `wasm32`, a `65535 × 65535` header with `4×4` sampling reaches `2048 * 4 * 2048 * 4 * 64 = 2^32`, overflowing 32-bit `usize` during `Header::read`.
- **Desired outcome:** Perform the product in `u64` (`mcux as u64 * c.h as u64 * mcuy as u64 * c.v as u64 * 64`).
- **Write scope:** `crates/scaena-pixels/src/jpeg.rs`
- **Acceptance:** `Header::read` on a `65535 × 65535` `4×4`-sampled SOF header computes `samples` in `u64` without 32-bit overflow.

## Reliability

No additional findings beyond Stability above.

## Security

No additional findings beyond `STAB-1` / `STAB-2` memory-exhaustion bounds above.

## Usability

No findings selected in this domain.

## Attractiveness / Sexiness

No findings selected in this domain.

---

## Coverage

Surveyed inline (~4 min of a 20-min budget): `crates/scaena-export/src/{html,lib,photos,svg,video}.rs`, `crates/scaena-paint/src/{diff,lib}.rs`, and `crates/scaena-pixels/src/{adjust,jpeg,shader/{mod,caustics,gradient,grain,mesh,noise,particles}}.rs`.

## Dropped during verification

- **`crates/scaena-pixels/src/jpeg.rs:206` (`exif_orientation` `entry + 2`)**: `u16_at(entry)` already validates `entry..entry+2` against `tiff.len()` before `entry + 2` is evaluated.
- **`crates/scaena-export/src/html.rs:88` (`</script>` injection)**: `.replace('<', "\\u003c")` already neutralizes `</script>` in the config JSON, and `attr()` escapes quotes/angle brackets.

## Needs design / Deferred

None selected.

## First move

**STAB-1.** Route `svg.rs` `Op::Stroke` dashes through `scaena_core::displaylist::dashes` and guard `Cx::shader` against `scaena_paint::MAX_PIXELS`, fixing both renderer parity and unbounded SVG shader allocation.

---

## Burn-Down Execution — Batch 1 (2026-12-01)

- **Run ID:** `99bb202a-4c9c-4fe6-a3d4-5e9c2ca46c49`
- **Owner / executor:** `gemini-4-neon` (owner-driven bounded batch; host lacks task cancellation for autonomous implementation workers).
- **Independent reviewer:** `gpt-6.2-astra` (`task(agent_type="code-review")`, distinct from executor).
- **Pull request:** [#1368](https://github.com/welshofer/Scaena/pull/1368)
- **Deployment:** None (library crates only; no auto-deploy on merge).
- **Combined-tree gates:** `cargo test -p scaena-export --lib --locked` (20 passed), `cargo test -p scaena-paint --lib --locked` (24 passed), `cargo test -p scaena-pixels --lib --locked` (49 passed, 3 ignored), `cargo test -p scaena-wasm --test sorts --locked` (2 passed), `cargo clippy -p scaena-export -p scaena-paint -p scaena-pixels --all-targets --all-features --locked -- -D warnings`, `cargo clippy -p scaena-pixels -p scaena-paint --target wasm32-unknown-unknown --locked -- -D warnings`, `cargo fmt --check`. Full workspace `just check` not run; `.github/workflows/ci.yml` is disabled on this repository.

### Item Manifest

| Item | State | Executor | Reviewer | Reworks | Commit | Acceptance Evidence |
| --- | --- | --- | --- | --- | --- | --- |
| `STAB-1` | `merged` | `gemini-4-neon` | `gpt-6.2-astra` | 0/2 | `92a5c315a` | Negative control emitted `stroke-dasharray="0.01 0.01"` on width 4.0; fix routes dashes through `displaylist::dashes`, rejects `scale <= 0.0`, and caps SVG shaders at `MAX_PIXELS`; `svg::tests` (5/5) green. |
| `STAB-2` | `merged` | `gemini-4-neon` | `gpt-6.2-astra` | 1/2 | `7be7689ea` | Negative control panicked at `video.rs:539:21: attempt to add with overflow`; rework 1/2 clamped chapter timestamps to FFmpeg's signed `i64::MAX - 1..=i64::MAX` (verified with `ffprobe`); `video::tests` (11/11) green. |
| `STAB-3` | `merged` | `gemini-4-neon` | `gpt-6.2-astra` | 0/2 | `9915efb25` | Negative controls emitted `exposure: 1200` (failing `Adjust::named`) and panicked at `diff.rs:124:70: attempt to multiply with overflow`; fix clamps `Adjust::lerp` to `[-1000, 1000]` and uses `checked_mul` in `diff::analyze`; `adjust::tests` (8/8) & `diff::tests` (6/6) green. |
| `STAB-4` | `planned` | — | — | 0/2 | — | Not scheduled in Batch 1 (`jpeg::Decoder::frame` `wasm32` `u64` cast). |

