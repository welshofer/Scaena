# Lift-Up Plan — 2026-12-01 (Round 9)

- **Repository:** `/Users/welshofer/Developer/copilot-worktrees/welshofer_Scaena/welshofer-psychic-adventure` (`welshofer/Scaena`)
- **Baseline:** `main` @ `5d2f989fcbc7795c9fae84ac108f743cf55ea126` (clean worktree)
- **Domain:** `apps/mac/ScaenaKit/Sources/ScaenaRemote/` and remaining unaudited `ScaenaKit` modules (`ScaenaSession.swift`, `Pictures.swift`, `Movies.swift`, `Markdown.swift`, `LoopReport.swift`)
- **Excluded:** All items in `lift-up-plan-20261031.md` through `lift-up-plan-20261201-8.md` (including `Cues.swift`, `Views.swift`, `Generator.swift`, `PNGWidth`, `MovieSize.width`).
- **Model provenance:** Owner/surveyor `gemini-4-neon` (inline read-only survey; host lacks task cancellation; OpenAI catalog refreshed `2026-12-01 UTC`).
- **Timing:** Instruction-only 20-minute survey budget; completed in ~4 minutes.
- **JSON contract:** `<session_files>/lift-up-plan-20261201-9.json` (validated via `plan_contract.py --check-sources`).

---

## Performance

No findings selected in this domain.

## Functionality

No findings selected in this domain.

## Stability

### `STAB-1` — `RemoteTimer.reads(at:)` traps on non-finite/huge `elapsed` and `NWConnection.send(frame:)` traps on `UInt32(body.count)`

- **Kind:** `defect` · **Readiness:** `ready` · **Priority:** 1 · **Routing:** `strong` (network-decoded timer runtime trap & framing length trap)
- **Where:** `apps/mac/ScaenaKit/Sources/ScaenaRemote/Remote.swift:420-424` (`RemoteTimer.reads`), `apps/mac/ScaenaKit/Sources/ScaenaRemote/Remote.swift:454-458` (`NWConnection.send`)
- **Problem:**
  1. `RemoteTimer.reads(at:)` converts `elapsed + ...` via `Int(...)` without checking finiteness or `Int` bounds, trapping if `elapsed` is `.nan`, `.infinity`, or `>= Double(Int.max)`.
  2. `NWConnection.send(frame:)` converts `body.count` via `UInt32(body.count)` without `UInt32(exactly:)`.
- **Desired outcome:** Guard finiteness and use `Int(exactly: raw.rounded(.towardZero)) ?? Int.max` (with non-finite / `<= 0` returning `0`) in `RemoteTimer.reads(at:)`, and guard `UInt32(exactly: body.count)` in `NWConnection.send(frame:)`.
- **Preservation:** All normal timer readings and remote framing work identically.
- **Write scope:** `apps/mac/ScaenaKit/Sources/ScaenaRemote/Remote.swift`, `apps/mac/ScaenaKit/Tests/ScaenaKitTests/RemoteTests.swift`
- **Acceptance:** `RemoteTimer(elapsed: .nan / .infinity / 1e30 / -5, ...).reads(at:)` returns formatted time strings without trapping while normal durations format identically; `RemoteTests` pass natively (including TSan on remote).

### `STAB-2` — `Slot.Story.pace(elapsed:)` traps on non-finite deltas & `abs(Int.min)`, and `ScaenaSession.pixels` traps on out-of-range `width`

- **Kind:** `defect` · **Readiness:** `ready` · **Priority:** 2 · **Routing:** `strong` (Swift float-to-Int, `abs(Int.min)`, and `UInt32(width)` traps)
- **Where:** `apps/mac/ScaenaKit/Sources/ScaenaKit/ScaenaSession.swift:218-224` (`Slot.Story.pace`), `ScaenaSession.swift:257-262` (`ScaenaSession.pixels`)
- **Problem:**
  1. `Slot.Story.pace(elapsed:)` calls `Int((elapsed - before).rounded())` (trapping on `.nan`/`.infinity`/`>= Double(Int.max)`) and then `abs(off)` (trapping on `Int.min` = `-2^63`).
  2. `ScaenaSession.pixels(_:at:width:)` calls `UInt32(width)`, trapping on negative `width` or `width > UInt32.max` instead of throwing `ScaenaError`.
- **Desired outcome:** Guard `delta.isFinite`, take `abs(rounded)` in `Double` before `Int(exactly:) ?? Int.max` in `pace(elapsed:)`; validate `UInt32(exactly: width)` in `ScaenaSession.pixels`, throwing `ScaenaError` when out of range.
- **Preservation:** All normal pacing labels (`On plan`, `1:20 behind`, `0:45 ahead`) and valid `pixels()` calls behave identically.
- **Write scope:** `apps/mac/ScaenaKit/Sources/ScaenaKit/ScaenaSession.swift`, `apps/mac/ScaenaKit/Tests/ScaenaKitTests/SessionTests.swift`
- **Acceptance:** `pace(elapsed:)` handles `.nan`, `.infinity`, `1e30`, and `-9223372036854775808.0` (`-2^63`) without trapping; `session.pixels(..., width: -1)` throws `ScaenaError` instead of trapping.

### `STAB-3` — `PictureSize.fitted` and `MovieSize.pixels` trap on degenerate or non-finite dimensions

- **Kind:** `defect` · **Readiness:** `ready` · **Priority:** 3 · **Routing:** `fast` (Swift division-by-zero & float-to-Int traps)
- **Where:** `apps/mac/ScaenaKit/Sources/ScaenaKit/Pictures.swift:28-33` (`PictureSize.fitted`), `apps/mac/ScaenaKit/Sources/ScaenaKit/Movies.swift:115-120` (`MovieSize.pixels`)
- **Problem:**
  1. `PictureSize.fitted` divides by `Double(max(width, height))` when `width <= 0, height <= 0, largest < 0`, yielding `-inf` and trapping `Int(...)`.
  2. `MovieSize.pixels(width:canvas:)` computes `Int((canvas.height * Double(even) / canvas.width).rounded())` without checking finiteness or `Int` bounds, trapping on infinite/extreme `canvas` aspect ratios.
- **Desired outcome:** Guard positive `width`/`height`/`largest` and use `Int(exactly:)` in `PictureSize.fitted`; require finite positive `canvas.width`/`canvas.height` and use `Int(exactly:)` in `MovieSize.pixels`.
- **Preservation:** All normal image downscaling and H.264 even-pixel aspect calculations remain identical.
- **Write scope:** `apps/mac/ScaenaKit/Sources/ScaenaKit/Pictures.swift`, `apps/mac/ScaenaKit/Sources/ScaenaKit/Movies.swift`, `apps/mac/ScaenaKit/Tests/ScaenaKitTests/PicturesTests.swift`, `apps/mac/ScaenaKit/Tests/ScaenaKitTests/MovieTests.swift`
- **Acceptance:** Degenerate `PictureSize` (`0, 0, -1`) and extreme/non-finite `MovieSize.pixels` (`canvas.height = .infinity`, `1e308 / 1e-10`) return safe dimensions without trapping while existing `PicturesTests` and `MovieTests` stay green.

## Reliability

No additional findings beyond Stability above.

## Security

No additional findings selected in this domain.

## Usability

No findings selected in this domain.

## Attractiveness / Sexiness

No findings selected in this domain.

---

## Coverage

Surveyed inline (~4 min of a 20-min budget): `apps/mac/ScaenaKit/Sources/ScaenaRemote/{Remote,RemoteServer,RemoteView}.swift` and `apps/mac/ScaenaKit/Sources/ScaenaKit/{ScaenaSession,Pictures,Movies,Markdown,LoopReport}.swift`.

## Dropped during verification

- **`apps/mac/ScaenaKit/Sources/ScaenaKit/Markdown.swift`**: `host(of:)` + `names(_:_:)` already match browser `webLink` semantics tested in `MarkdownTests`.

## Needs design / Deferred

None selected.

## First move

**STAB-1.** Fix `RemoteTimer.reads(at:)` float-to-Int trap and `NWConnection.send(frame:)` `UInt32` length guard in `apps/mac/ScaenaKit/Sources/ScaenaRemote/Remote.swift`.

---

## Burn-Down Manifest (Batch 1)

- **Ledger:** `<session_files>/run-20261201-9.json` (`run_id`: `476d92f1-a5e7-44dd-a377-0f4a038c04f2`)
- **Mode:** Owner-driven bounded batch (host lacks task cancellation; no autonomous implementation workers dispatched).
- **Models:** Owner/executor `gemini-4-neon`; independent code reviewer `gpt-6.2-astra` (verified distinct from executor on every item).
- **Pull request:** [#1372](https://github.com/welshofer/Scaena/pull/1372)
- **Disclosures:** Full `just check` not run and `.github/workflows/ci.yml` disabled; no auto-deploy on merge. Native Xcode 27.2 Swift Testing (`swift-gate.sh`) + zero compiler warnings across all 8 touched Swift files + `cargo test -p scaena-ffi --test chrome --locked` verified on combined tree.

| Item | State | Reworks | Executor → Reviewer | Commit | Summary & Evidence |
|---|---|---:|---|---|---|
| `STAB-1` | `pr-open` → merging | 1 | `gemini-4-neon` → `gpt-6.2-astra` | `69e62ac6b` | Guarded `RemoteTimer.reads(at:)` against non-finite/huge `elapsed`; added `Sealed.canFrame` pre-seal check (preserving nonce sync) and `NWConnection.frameHeader` + `cancel()` fallback. Negative control trapped natively; native Swift tests + 0 warnings green. |
| `STAB-2` | `pr-open` → merging | 0 | `gemini-4-neon` → `gpt-6.2-astra` | `76df6694a` | Guarded `Slot.Story.pace(elapsed:)` against non-finite deltas & `abs(Int.min)`; guarded `ScaenaSession.pixels(_:at:width:)` with `UInt32(exactly:)` throwing `ScaenaError`. Negative control trapped natively; native Swift tests + 0 warnings green. |
| `STAB-3` | `pr-open` → merging | 1 | `gemini-4-neon` → `gpt-6.2-astra` | `ccb434af1` | Hardened `PictureSize.fitted` (exact 128-bit integer scaling, preserves zero-height fitting and never enlarges shorter side near `Int.max`) and `MovieSize.pixels(width:canvas:)` (non-finite guards + ratio fallback for `1e308` square canvases). Negative controls trapped natively; native Swift tests + 0 warnings green. |

