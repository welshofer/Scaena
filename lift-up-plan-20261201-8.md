# Lift-Up Plan — 2026-12-01 (Round 8)

- **Repository:** `/Users/welshofer/Developer/copilot-worktrees/welshofer_Scaena/welshofer-psychic-adventure` (`welshofer/Scaena`)
- **Baseline:** `main` @ `18918091840193b8d9006cc8ee28ecb9ce928eca` (clean worktree)
- **Domain:** `apps/mac/ScaenaKit/Sources/ScaenaKit/` (native Apple Swift library)
- **Excluded:** All items in `lift-up-plan-20261031.md` through `lift-up-plan-20261201-7.md` (including `PNGWidth`, `MovieSize`, `Assistant.swift` `pick`, `Brief.minutes`, `ThemeText`).
- **Model provenance:** Owner/surveyor `gemini-4-neon` (inline read-only survey; host lacks task cancellation; OpenAI catalog refreshed `2026-12-01 UTC`).
- **Timing:** Instruction-only 20-minute survey budget; completed in ~4 minutes.
- **JSON contract:** `<session_files>/lift-up-plan-20261201-8.json` (validated via `plan_contract.py --check-sources`).

---

## Performance

No findings selected in this domain.

## Functionality

No findings selected in this domain.

## Stability

### `STAB-1` — `Cue.ticks` traps/OOMs on non-finite `scale`/`width` and `Cue.Bar.timing` traps on `Int(value)` for non-finite or huge deltas

- **Kind:** `defect` · **Readiness:** `ready` · **Priority:** 1 · **Routing:** `strong` (Swift runtime trap & infinite stride loop in cue timeline)
- **Where:** `apps/mac/ScaenaKit/Sources/ScaenaKit/Cues.swift:38-67` (`Cue.Bar.timing`, `Cue.ticks`)
- **Problem:**
  1. `Cue.ticks(across:width:)` checks `scale > 0, width > 0` without `isFinite`, so `scale == .infinity` (or `width == .infinity` with infinite scale) causes `stride(from: 0, through: scale, by: step)` to trap or allocate infinitely.
  2. `Cue.Bar.timing(_:by:in:)` converts `value` directly with `Int(value)` without finiteness or `Int(exactly:)` checks, trapping on `ms = .infinity` or `1e20`, and silently snapping `duration` to `0` on `ms = .nan` (`max(0, .nan) == 0`).
- **Desired outcome:** Require finite positive `scale`/`width` and finite positive `step` in `Cue.ticks`; require finite `ms`/`duration`/`delay` and `Int(exactly: value)` in `Cue.Bar.timing` (returning `nil` instead of trapping or zeroing).
- **Preservation:** All finite cue ticks and drag-timing patches behave identically.
- **Write scope:** `apps/mac/ScaenaKit/Sources/ScaenaKit/Cues.swift`, `apps/mac/ScaenaKit/Tests/ScaenaKitTests/StatesTests.swift`
- **Acceptance:** `Cue.ticks` returns `[]` for `.infinity`/`.nan` inputs; `Cue.Bar.timing` returns `nil` for `.nan`, `.infinity`, and `1e20` instead of trapping or silently zeroing; existing `StatesTests` pass on native Xcode Swift Testing.

### `STAB-2` — `Zoom.percent` traps on non-finite/huge scale, `Zoom.zoom`/`pan` poison `corner` with `NaN`, and `Matches.next`/`previous` return negative indices

- **Kind:** `defect` · **Readiness:** `ready` · **Priority:** 2 · **Routing:** `strong` (Swift float-to-Int trap, NaN geometry poisoning, negative index wrap)
- **Where:** `apps/mac/ScaenaKit/Sources/ScaenaKit/Views.swift:59` (`Zoom.percent`), `Views.swift:125-150` (`Zoom.zoom`, `Zoom.pan`), `Views.swift:313-325` (`Matches.next`, `Matches.previous`)
- **Problem:**
  1. `Zoom.percent` executes `Int((Double(scale) * 100).rounded())`, which traps when `scale` is non-finite or exceeds `Double(Int.max) / 100`.
  2. `Zoom.zoom(to:about:)` accepts `z.isInfinite` and non-finite `about`, and `Zoom.pan(by:)` accepts non-finite `dx`/`dy`, permanently poisoning `corner` with `NaN`/`Inf`.
  3. `Matches.next(after:)` and `Matches.previous(before:)` use Swift's truncated `%`, returning negative indices when `now < 0` (e.g. `now = -5` -> `-2`).
- **Desired outcome:** Compute `Zoom.percent` safely via `Int(exactly:)` without trapping; reject non-finite `z`/`about`/`by` in `Zoom.zoom` and `Zoom.pan`; wrap `Matches.next`/`previous` with positive Euclidean modulo.
- **Preservation:** All finite zoom/pan operations, fitted percent calculations, and in-range match stepping stay identical.
- **Write scope:** `apps/mac/ScaenaKit/Sources/ScaenaKit/Views.swift`, `apps/mac/ScaenaKit/Tests/ScaenaKitTests/ViewsTests.swift`
- **Acceptance:** `Zoom.percent` returns safe non-trapping `Int` on non-finite/huge desk sizes; non-finite `zoom`/`pan` leave `Zoom` valid and finite; `Matches.next`/`previous` with negative `now` always return `0..<all.count`; `ViewsTests` pass on native Xcode Swift Testing.

### `STAB-3` — `Generator.Stage.retrying(seconds:tried:)` traps on `Int(seconds.rounded())`

- **Kind:** `defect` · **Readiness:** `ready` · **Priority:** 3 · **Routing:** `fast` (Swift float-to-Int trap in status formatter)
- **Where:** `apps/mac/ScaenaKit/Sources/ScaenaKit/Generator.swift:267-269` (`Generator.Stage.said`)
- **Problem:** `Generator.Stage.retrying(seconds:tried:).said` converts `seconds.rounded()` with `Int(...)`, trapping whenever `seconds` is `.nan`, `.infinity`, or `>= Double(Int.max)`.
- **Desired outcome:** Convert via `rounded.isFinite ? (Int(exactly: max(0, rounded)) ?? Int.max) : 0` so every `Double` formats safely.
- **Preservation:** All finite positive retry intervals format identically (e.g., `5.6 -> "6 s"`).
- **Write scope:** `apps/mac/ScaenaKit/Sources/ScaenaKit/Generator.swift`, `apps/mac/ScaenaKit/Tests/ScaenaKitTests/GeneratorTests.swift`
- **Acceptance:** `Generator.Stage.retrying(seconds: .nan / .infinity / 1e30, tried: 0).said` returns formatted strings without trapping while `5.6` still formats `"6 s"`.

## Reliability

No additional findings beyond Stability above.

## Security

No findings selected in this domain.

## Usability

No findings selected in this domain.

## Attractiveness / Sexiness

No findings selected in this domain.

---

## Coverage

Surveyed inline (~4 min of a 20-min budget): `apps/mac/ScaenaKit/Sources/ScaenaKit/*.swift`, with deep inspection of `Cues.swift`, `Views.swift`, `Generator.swift`, `Show.swift`, `Handles.swift`, and `Movies.swift`.

## Dropped during verification

- **`apps/mac/ScaenaKit/Sources/ScaenaKit/Show.swift` `NotesSize.stepped`**: `firstIndex` and `min(sizes.count - 1, max(0, from + by))` handle `NaN` (falls back to `sizes.count - 1`) and clamp bounds safely.
- **`apps/mac/ScaenaKit/Sources/ScaenaKit/Generator.swift:554-584` (`reached(v4:)`/`reached(v6:)`)**: already matches `scaena_sources::fetch::reached` IPv4/IPv6 mapping tables.

## Needs design / Deferred

None selected.

## First move

**STAB-1.** Guard non-finite inputs and `Int(exactly:)` conversions in `apps/mac/ScaenaKit/Sources/ScaenaKit/Cues.swift`, verified natively via Xcode Swift Testing.

---

## Burn-Down Execution — Batch 1 (2026-12-01)

- **Run ID:** `478fb1d4-4870-4754-912b-2f040cdd35b0`
- **Owner / executor:** `gemini-4-neon` (owner-driven bounded batch; host lacks task cancellation for autonomous implementation workers).
- **Independent reviewer:** `gpt-6.2-astra` (`task(agent_type="code-review")`, distinct from executor).
- **Pull request:** [#1371](https://github.com/welshofer/Scaena/pull/1371)
- **Deployment:** None (native Swift library only; no auto-deploy on merge).
- **Combined-tree native gates:** Xcode 27.2 `swift-gate.sh warnings Cues.swift Views.swift Generator.swift StatesTests.swift ViewsTests.swift GeneratorTests.swift` (0 warnings), `swift-gate.sh test` targeted combined suite (7 passed), `cargo test -p scaena-ffi --test chrome --locked` (2 passed). Full workspace `just check` not run; `.github/workflows/ci.yml` is disabled on this repository.

### Item Manifest

| Item | State | Executor | Reviewer | Reworks | Commit | Acceptance Evidence |
| --- | --- | --- | --- | --- | --- | --- |
| `STAB-1` | `merged` | `gemini-4-neon` | `gpt-6.2-astra` | 0/2 | `7745cc8c9` | Negative control failed on `bar.timing(.duration, by: .nan)` (2 issues); fix guards finite `Cue.ticks` & `Bar.timing` with `Int(exactly:)`; native Xcode Swift Testing green, 0 warnings. |
| `STAB-2` | `merged` | `gemini-4-neon` | `gpt-6.2-astra` | 1/2 | `55a58b072` | Negative control failed (4 issues on non-finite pan/zoom & negative `Matches` wrap); rework 1/2 distinguished `!scale.isFinite && percent == 0` from finite `Int.max` overflow; native Xcode Swift Testing green, 0 warnings. |
| `STAB-3` | `merged` | `gemini-4-neon` | `gpt-6.2-astra` | 0/2 | `8049d912f` | Negative control failed on `-2.0` wait; fix uses `wholeSeconds` with `Int(exactly: max(0, rounded))`; native Xcode Swift Testing green, 0 warnings. |

