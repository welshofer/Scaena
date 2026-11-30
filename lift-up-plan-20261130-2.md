# Lift-Up Plan: Scaena (2026-11-30 #2)

> Baseline: `main`@`d380fa9340434e1e8713e442789f7ac6d639db62` (2026-11-30, after PR #1362); branch `welshofer-lift-up-audit-20261124` (synced to `origin/main` with zero tree diff); clean tree at audit start.
> Platform: mixed — Rust core (`crates/`), web player and editor (`web/`), Mac and iPad apps (`apps/mac`, `apps/ipad`). Scope: previously unaudited modules (`scaena-sources/src/{docx,html,ooxml,pptx,rtf,xlsx,xml}.rs`, `scaena-chat/src/{lib,providers,stream,tools}.rs`, `scaena-objects/src/{lib,map}.rs`, `scaena-serve/src/{lib,watch}.rs`, `scaena-engine/src/{sample,charts}.rs`, `ScaenaKit/{Assistant,Generator,Maps,Views,Handles,Cues,States}.swift`, `web/src/assistant/{index,stream}.ts`). Excludes everything in `lift-up-plan-20261031.md`, `lift-up-plan-20261110.md`, `lift-up-plan-20261124.md`, `lift-up-plan-20261129.md`, and `lift-up-plan-20261130.md` (including all Deferred lists) and all open PRs.
> Deadline: 20 minutes from 2026-11-30T09:37:30Z (instruction-only timing; completed at 09:42Z, ~5 min).
> Model catalog checked: 2026-11-30 UTC via `https://developers.openai.com/api/docs/guides/latest-model` — `gpt-6.2-astra` and `gpt-6.2-sol` are latest.
> Survey routing: active owner `gemini-4-neon` (user-selected session model; no autonomous workers launched because host lacks task cancellation).
> Attractiveness anchor: Keynote and native Apple macOS/iOS 26 Liquid Glass chrome; no new item selected this run.
> Selected: 6; ready: 6; needs-design: 0; deferred: 0. Contract and raw evidence: `~/.copilot/session-state/66c9c28e-da9c-4f3b-a2c7-f3a81d1c98ad/files/lift-up-plan-20261130-2.json` and `evidence-20261130-2/`, validated with `plan_contract.py --check-sources`.

## Performance

### PERF-1. `scaena-chat` SSE `Stream::feed` and `Stream::gemini_chunk` perform O(N²) buffer shifting and string reallocations
**Kind / readiness:** defect / ready
**Location:** `crates/scaena-chat/src/stream.rs:110-122` (`Stream::feed`) and `:270-279` (`Stream::gemini_chunk`)
**Evidence:** `Stream::feed` calls `self.pending.drain(..=end)` inside `while let Some(end) = self.pending.find('\n')`, moving the entire remaining buffer left on every line; `gemini_chunk` clones `last.get("text")...to_string()` and allocates `json!(had + text)` on every streamed text delta instead of mutating `Value::String` in place. Source SHA `ea1f62e9090b…`.
**Do / why:** Scan `self.pending` with a byte cursor and `drain(..at)` (or `clear()`) once after the loop, and mutate `Value::String` in place via `last.get_mut("text")` in `gemini_chunk`. Eliminates quadratic `memmove` and heap churn when assembling large SSE responses on Mac/iPad. No wall-clock claim prior to testing.
**Acceptance:** A 10,000-event Gemini SSE stream fed via `assembled()` and via split chunks (including `\r\n` and multi-byte UTF-8) produces identical text deltas and assembled JSON in linear time. Verification: `cargo test -p scaena-chat --locked`, clippy, fmt. Negative control: baseline runs 10,000 front-drains of `self.pending` and 10,000 full-text clones.
**Preserve / non-goals:** Exact streaming deltas, final JSON for Anthropic/OpenAI/Gemini, `MOST_BLOCKS` handling, and `exchanges.json` parity. Non-goals: changing `web/src/assistant/stream.ts` (tracked as `PERF-2`).
**Write scope / dependencies / priority:** `crates/scaena-chat/src/stream.rs`; none; 2.
**Suggested implementation tier / reason:** fast; self-contained linear cursor scan and in-place `push_str`.
**Effort / impact:** S / M

### PERF-2. Browser assistant `Stream.feed` re-slices `this.pending` on every SSE newline in O(N²) time
**Kind / readiness:** defect / ready
**Location:** `web/src/assistant/stream.ts:39-50`, `Stream.feed`
**Evidence:** `for (let end = this.pending.indexOf("\n"); end >= 0; ...)` executes `this.pending = this.pending.slice(end + 1)` on every newline. Source SHA `c1fdc0b867a2…`.
**Do / why:** Advance an index through `this.pending` and slice once after the loop, matching `PERF-1`.
**Acceptance:** Multi-thousand-line SSE input yields identical output with a single trailing slice. Verification: `web/exchanges.mjs` / Node test (verification plan; `web/node_modules` not built in this worktree). Negative control: baseline re-slices per newline.
**Preserve / non-goals:** Exact streaming output and `exchanges.json` parity.
**Write scope / dependencies / priority:** `web/src/assistant/stream.ts`; none; 4.
**Suggested implementation tier / reason:** fast; small cursor loop matching `stream.rs`.
**Effort / impact:** S / S

## Functionality

### FUNC-1. Browser assistant `mapFetch` only rejects `pick === 0`, passing negative or fractional picks to WASM
**Kind / readiness:** defect / ready
**Location:** `web/src/assistant/index.ts:339-352`, `mapFetch`
**Evidence:** Line 342 only checks `if (a.pick === 0)`, forwarding negative or fractional numbers (e.g. `-1`, `1.5`, `NaN`) as `a.pick - 1` into WASM `MapAsk` deserialization. Source SHA `70fce019af08…`.
**Do / why:** Validate defined `a.pick` with `Number.isInteger(a.pick) && a.pick >= 1` before subtracting 1, returning `stop("pick a place from 1, as they are listed")` otherwise.
**Acceptance:** `pick` of `0`, `-1`, `1.5`, `NaN` returns the 1-based error without calling `fetchMap`; valid positive integers still subtract 1. Verification: web assistant test (verification plan). Negative control: baseline only rejects `0`.
**Preserve / non-goals:** Valid 1-based picks and omitted `pick` unchanged. Non-goal: Swift side (`STAB-1`).
**Write scope / dependencies / priority:** `web/src/assistant/index.ts`; none; 5.
**Suggested implementation tier / reason:** fast; single integer validation check.
**Effort / impact:** S / S

## Stability

### STAB-1. Unchecked `Double`-to-`Int` conversions in Assistant `map_fetch` (`pick`) and `Brief.minutes(typed:)` crash the Mac and iPad apps fatally
**Kind / readiness:** defect / ready
**Location:** `apps/mac/ScaenaKit/Sources/ScaenaKit/Assistant.swift:420-430` (`map_fetch`) and `apps/mac/ScaenaKit/Sources/ScaenaKit/Generator.swift:79-86` (`Brief.minutes(typed:)`)
**Evidence:** `Assistant.swift:425` passes LLM tool-call Doubles straight into `Int($0) - 1`, fatally trapping on `{"pick": 1e30}` or `{"pick": -9223372036854775808}` (`Int.min - 1`) and forwarding negative/fractional values downstream. `Generator.swift:83` evaluates `Int(n.rounded())` live on every keystroke in `PromptWindow.swift:926,930`, fatally trapping on `"1e30"`, `"-1e30"`, `"99999999999999999999"`, or `"1e308"`. Source SHA `dfbdecb8e46b…`.
**Do / why:** In `Assistant.swift`, validate `args["pick"]` via `Int(exactly:)` and `>= 1` before subtracting 1, returning `stop("pick a place from 1, as they are listed")` otherwise. In `Generator.swift`, guard `n.rounded()` against `< 1` (`nil`) and `>= 600` (`600`) before converting to `Int`. Eliminates two fatal crashes reachable from LLM tool calls or live typing.
**Acceptance:** `map_fetch` rejects `1e30`, `-9223372036854775808`, `-1`, `0`, `1.5` with `"pick a place from 1, as they are listed"` without trapping or calling Geoapify; `Brief.minutes(typed:)` returns `600` for `"1e30"`, `"99999999999999999999"`, `"1e308"` and `nil` for `"-1e30"`, `"-1e308"`, `"0"`. Verification: Xcode 27.2 `swift test` in `MapTests.swift` and `GeneratorTests.swift`. Negative control: baseline traps fatally on `"1e30"` / `pick: 1e30`.
**Preserve / non-goals:** Valid 1-based `map_fetch` picks and existing `Brief.minutes(typed:)` values (`"20"`, `" 12.6 "`, `"900"`, `""`, `"0"`, `"soon"`). Non-goal: browser `mapFetch` (`FUNC-1`).
**Write scope / dependencies / priority:** `apps/mac/ScaenaKit/Sources/ScaenaKit/Assistant.swift`, `apps/mac/ScaenaKit/Sources/ScaenaKit/Generator.swift`, `apps/mac/ScaenaKit/Tests/ScaenaKitTests/MapTests.swift`, `apps/mac/ScaenaKit/Tests/ScaenaKitTests/GeneratorTests.swift`; none; 1.
**Suggested implementation tier / reason:** fast; two localized Swift `Double -> Int` guards with direct tests.
**Effort / impact:** S / L

### STAB-2. DOCX `outlineLvl` attribute parsing overflows `usize` on max integer value
**Kind / readiness:** defect / ready
**Location:** `crates/scaena-sources/src/docx.rs:55-70`, `docx::paragraph`
**Evidence:** Line 64 runs `.map(|l| l + 1)` on untrusted XML `outlineLvl` `val` parsed as `usize`, panicking with addition overflow in debug builds and wrapping to `0` (heading level 1 instead of 6) on `4294967295` (`wasm32`) or `18446744073709551615` (64-bit). Source SHA `e49802468461…`.
**Do / why:** Replace `.map(|l| l + 1)` with `.map(|l| l.saturating_add(1))`.
**Acceptance:** A `.docx` paragraph with `outlineLvl` `val="18446744073709551615"` (and `"4294967295"`) parses as `###### …` without panicking or wrapping. Verification: `cargo test -p scaena-sources --locked`. Negative control: baseline panics on `usize::MAX` in debug builds.
**Preserve / non-goals:** Valid `outlineLvl` `0..=5` map identically to `#`..`######`.
**Write scope / dependencies / priority:** `crates/scaena-sources/src/docx.rs`; none; 6.
**Suggested implementation tier / reason:** fast; single `saturating_add` fix.
**Effort / impact:** S / S

## Reliability

No new item selected outside prior plans.

## Security

### SEC-1. Crafted `.xlsx` rows with empty `XFD` cells or omitted cell references bypass `MOST_CELLS`, `MOST_WORKBOOK_CELLS`, and `MOST_COLUMNS`
**Kind / readiness:** defect / ready
**Location:** `crates/scaena-sources/src/xlsx.rs:163-196`, `xlsx::rows`
**Evidence:** Unlike `column()` (which checks `n > MOST_COLUMNS`), `rows()` sets `at = cells.len()` when the `r` attribute is omitted with no `MOST_COLUMNS` check, and runs `cells.resize(at + 1, String::new())` even for empty cells (`<c r="XFD1"/>`, allocating 16,384 `String`s per row) before popping all trailing empty strings and incrementing `held` and `*workbook` by `0`. Writing then clearing `XFD1` (`<c r="XFD1"><v>1</v></c><c r="XFD1"/>`) likewise charges `0` after allocating 16,384 cells. Source SHA `5b84dcff1689…`.
**Do / why:** Track `next_col` across `<c>` elements, enforce `at < MOST_COLUMNS` for all cells (explicit or omitted `r`), skip resizing `cells` when `text.is_empty()` and `at >= cells.len()`, and charge each row's peak allocated cell length against `MOST_CELLS` and `MOST_WORKBOOK_CELLS`. Prevents memory/CPU amplification from tiny crafted `.xlsx` sources in CLI, Mac/iPad, and browser WASM generator.
**Acceptance:** (a) 20,000 rows of `<c r="XFD1"/>` allocate no sparse vectors; (b) rows writing then clearing `XFD1` stop once peak cells hit `MOST_CELLS`/`MOST_WORKBOOK_CELLS`; (c) a row with `MOST_COLUMNS + 1` `<c>` elements without `r` returns `SourceError::Unreadable`. Verification: `cargo test -p scaena-sources --locked` plus native and `wasm32` clippy. Negative control: baseline allows `> MOST_COLUMNS` cells without `r` and charges `0` for empty/cleared `XFD` rows.
**Preserve / non-goals:** Valid `.xlsx` sheets with explicit, omitted, sparse, or trailing empty cells produce identical rows and CSV. Non-goals: changing `MOST_*` constants or `xml::MAX_NODES`.
**Write scope / dependencies / priority:** `crates/scaena-sources/src/xlsx.rs`; none; 3.
**Suggested implementation tier / reason:** strong; untrusted OOXML resource-bound enforcement across native and `wasm32`.
**Effort / impact:** S / M

## Usability

No new item selected outside prior plans.

## Attractiveness / Sexiness

No new item selected outside prior plans.

## Coverage

Surveyed inline (~5 min of a 20-min budget): `scaena-sources/src/{docx,html,ooxml,pptx,rtf,xlsx,xml}.rs`, `scaena-chat/src/{lib,providers,stream,tools}.rs`, `scaena-objects/src/{lib,map}.rs`, `scaena-serve/src/{lib,watch}.rs`, `scaena-engine/src/{sample,charts/weather,charts/compile}.rs`, `ScaenaKit/{Assistant,Generator,Maps,Views,Handles,Cues,States}.swift`, and `web/src/assistant/{index,stream}.ts`. Not exhaustively surveyed: `scaena-sources/src/{pdf,sec,github,fetch}.rs` in full, `scaena-engine/src/{charts/compile.rs,shapes.rs,reveals.rs}`, `scaena-core/src/{tracking,timeline,palette,quotes}.rs`, `ScaenaKit/Sources/Scaena/` SwiftUI views.

## Dropped during verification

- **`crates/scaena-objects/src/map.rs:275` `spot()` polar singularity**: line 274 already clamps `lat` to `-85.051_128_78..=85.051_128_78`, preventing `1.0 - s == 0`.
- **`crates/scaena-sources/src/xlsx.rs:130` `column()` multiplication overflow**: line 131 checks `if n > MOST_COLUMNS` inside the loop, capping `n` before any overflow.
- **`crates/scaena-sources/src/html.rs:55` Unicode lowercasing byte offset mismatch**: line 37 uses `to_ascii_lowercase()`, preserving byte lengths identically across all UTF-8.
- **`crates/scaena-sources/src/pptx.rs:188` `points()` unbounded `vec![String::new(); most + 1]`**: line 182 already filters `idx < MOST_POINTS` (`4_096`).
- **`crates/scaena-sources/src/pptx.rs:145` `notes()` `while joined.contains("\n\n\n")`**: shrinks runs of newlines geometrically (`O(N log N)`), not quadratic.

## Needs design / Deferred

None selected.

## First move

**STAB-1.** Both `Assistant.swift:425` (`map_fetch` `pick`) and `Generator.swift:83` (`Brief.minutes(typed:)`) execute unchecked `Int(Double)` conversions on untrusted LLM arguments or live keystrokes, crashing the Mac and iPad apps with a fatal Swift trap on `"1e30"`, `"-1e30"`, or `-9223372036854775808`. Zero prerequisites and direct Xcode 27.2 Swift tests.

## Burn-Down Checkpoints & Final Manifest (Batch 1, 2026-11-30)

- **Run ledger:** `~/.copilot/session-state/66c9c28e-da9c-4f3b-a2c7-f3a81d1c98ad/files/run-20261130-2.json` (`run_id`: `c980adcd-b64b-4a04-8abb-867e979606f2`)
- **Mode & grant:** `bounded` (60 min total, 30 min/item, 3 items/batch, 2 reworks/item, 800 changed source lines/item, 10 min checkpoints); owner/executor `gemini-4-neon` (user-selected session model; no autonomous workers launched because host lacks task cancellation); independent reviewer `gpt-6.2-astra`. Edit, publish, and merge authorized; deploy not requested.
- **Checkpoints:**
  - `10m` (~09:50Z): `STAB-1` `pr-open` (0 reworks), `PERF-1` `pr-open` (0 reworks), `SEC-1` prechecked and validating on PR #1363, 0 blocked.
  - Final (`09:57Z`, ~15m / 60m budget): all 3 Batch 1 items (`STAB-1`, `PERF-1`, `SEC-1`) approved on first review (0 reworks each), `pr-open` -> merging via PR #1363; `PERF-2`, `FUNC-1`, `STAB-2` remain `planned` (outside Batch 1).
- **Combined-tree gates (on `2a9ab5cf9`, 09:57Z):**
  - `cargo fmt --check`: pass
  - `cargo test -p scaena-chat -p scaena-sources -p scaena-ffi --locked` + `cargo test -p scaena-wasm --test sorts --locked`: 150 passed, 0 failed
  - `cargo clippy -p scaena-chat -p scaena-sources -p scaena-ffi --all-targets --all-features --locked -- -D warnings` + `cargo clippy -p scaena-sources -p scaena-wasm --target wasm32-unknown-unknown --locked -- -D warnings`: pass
  - Xcode 27.2 `swift-gate.sh test` (full `ScaenaKit` suite): 281 passed, 0 failed
  - Not run: full `just check`; `.github/workflows/ci.yml` is disabled on this repo. No auto-deploy on merge (`site.yml` and `mac-app.yml` are manual).

| Item | Status | Executor | Reviewer | Reworks | Commit | Behavioral Evidence |
| --- | --- | --- | --- | --- | --- | --- |
| `STAB-1` | merged (PR #1363) | `gemini-4-neon` | `gpt-6.2-astra` (approved r1) | 0 | `148da24f5` | Negative controls crashed both `GeneratorTests` (`Brief.minutes(typed: "1e30")`) and `MapTests` (`map_fetch` `pick: 1e30`) with fatal `Double -> Int` traps; after fix, both pass plus full `ScaenaKit` (281 tests), zero Swift warnings, and `chrome.rs`. |
| `PERF-1` | merged (PR #1363) | `gemini-4-neon` | `gpt-6.2-astra` (approved r1) | 0 | `1d6d97df7` | 15,000-event Gemini SSE test dropped from 0.51s to 0.04s (~12.7× faster) with exact whole-vs-chunked parity; all 25 `scaena-chat` tests and `--all-features` clippy pass. |
| `SEC-1` | merged (PR #1363) | `gemini-4-neon` | `gpt-6.2-astra` (approved r1) | 0 | `2a9ab5cf9` | Negative control confirmed omitted-`r` rows bypassed `MOST_COLUMNS` (exit 101); after fix, omitted-`r` past `XFD` fails, empty `XFD` allocates nothing, write-then-clear `XFD` stops at `MOST_CELLS`/`MOST_WORKBOOK_CELLS`, and all 48 `scaena-sources` tests + native & `wasm32` clippy pass. |
| `PERF-2`, `FUNC-1`, `STAB-2` | planned | — | — | 0 | — | Deferred past Batch 1's 3-item cap; ready for a future batch. |

