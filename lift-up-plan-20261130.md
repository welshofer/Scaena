# Lift-Up Plan: Scaena

> Baseline: `main`@`642b18ea575336ad0e0e5d0a562bb5100f4d87f6` (2026-11-29); branch `welshofer-lift-up-audit-20261124` (synced to `origin/main` with zero tree diff); clean tree at audit start.
> Platform: mixed — Rust core (`crates/`), web player and editor (`web/`, Vite + TS + WASM), Mac and iPad apps (`apps/mac`, `apps/ipad`, SwiftUI over C ABI + `ScaenaRemote`). Scope: full repo, focusing on previously unaudited modules (`scaena-export/src/pdf.rs`, `scaena-core/src/dsl/`, `scaena-core/src/code/`, `scaena-core/src/data/`, `scaena-ops/src/{create,export,history,maps,stock}.rs`, `scaena-ffi/src/lib.rs`, `scaena-engine/src/{tables,text,charts/weather}.rs`, `ScaenaKit/{PNGWidth,Movies,Keychain,Exports,Assistant}.swift`, `web/src/{movie,webm,within}.ts`). Excludes everything in `lift-up-plan-20261031.md`, `lift-up-plan-20261110.md`, `lift-up-plan-20261124.md`, and `lift-up-plan-20261129.md` (including all Deferred lists) and all open PRs (#442–#1359).
> Deadline: 20 minutes from 2026-11-30T08:44:45Z (instruction-only timing; completed at 08:56Z, ~12 min, checkpoint at 10 min).
> Model catalog checked: 2026-11-30 UTC via `https://developers.openai.com/api/docs/guides/latest-model` — `gpt-6.2-astra` and `gpt-6.2-sol` supersede the skill's 2026-09-30 catalog. Host `task` schema advertises `gpt-6.2-astra`, `gpt-6.2-sol`, `gpt-6.1-sol`, `gpt-6-luna` (advertised, not entitlement proof).
> Survey routing: active owner `gemini-4-neon` (user-selected session model; skill prefers `gpt-6-astra` / `gpt-6.2-astra`, kept without silent switch). No autonomous survey workers dispatched because this host exposes no cancellation control for `task` agents; all survey work was performed inline.
> Attractiveness anchor: Keynote and native Apple macOS/iOS 26 Liquid Glass chrome (inferred from Scaena's category and `Glass.swift`); no new item selected this run.
> Selected: 6; ready: 6; needs-design: 0; deferred: 0. Contract and raw evidence: `~/.copilot/session-state/66c9c28e-da9c-4f3b-a2c7-f3a81d1c98ad/files/lift-up-plan-20261130.json` and `evidence-20261130/`, validated with `plan_contract.py --check-sources`.

## Performance

### PERF-1. `scaena_core::code::focus::read` collapses spaces around dashes in an O(N²) reallocation loop and uses unchecked `u64` gutter arithmetic
**Kind / readiness:** defect / ready
**Location:** `crates/scaena-core/src/code/focus.rs:46-68`, `focus::read` (and `:30-37`, `focus::said`)
**Evidence:** Lines 50–52 run `while spaced.contains(" -") || spaced.contains("- ") { spaced = spaced.replace(" -", "-").replace("- ", "-"); }`, stripping at most one space per full-string copy, and lines 48/32/66 compute `start + lines.max(1) - 1`, `line + start.max(1) - 1`, and `a + start - 1` without saturating arithmetic. Source SHA `693a19a59151…`.
**Do / why:** Collapse spaces around `-` in one O(N) linear pass and use `saturating_add` for gutter line numbers. Every client (browser WASM editor, Mac/iPad inspector/walkthrough, CLI/MCP `focus`/`walk` ops) routes untrusted focus strings here; a run of spaces next to `-` causes quadratic allocations and hangs the worker/main thread, and large `start` values overflow `u64` in debug builds. No wall-clock timing is claimed.
**Acceptance:** Existing focus inputs/errors match identically; `"2" + " ".repeat(50_000) + "-" + " ".repeat(50_000) + "4"` parses as `Ok(vec![(2, 4)])` in one linear pass; `start = u64::MAX - 2, lines = 8` does not overflow. Verification: `cargo test -p scaena-core --locked` + `wasm32` clippy. Negative control: baseline runs 50,000 full-string reallocations and panics on debug `u64` addition overflow.
**Preserve / non-goals:** All accepted focus syntaxes (`2–4, 7`, `2-4 7`, `2 to 4`, `2 – 4,7`, empty/whitespace), all existing error sentences, zero new dependencies. Non-goals: changing `code.focus` JSON schema or lint W204/E106.
**Write scope / dependencies / priority:** `crates/scaena-core/src/code/focus.rs`; none; 3.
**Suggested implementation tier / reason:** fast; small pure-Rust string parser and arithmetic cleanup with clear equivalence and stress tests.
**Effort / impact:** S / M

## Functionality

### FUNC-1. Uppercase `.CSV` and `.JSON` data files are accepted by `data_attach` and `scaena_drop` but immediately rejected by `scaena-core::data`
**Kind / readiness:** defect / ready
**Location:** `crates/scaena-core/src/data.rs:180-193` (`load`, and `:282-284`, `infer`), `crates/scaena-core/src/data/edit.rs:155, 165, 326, 363` (`raw`, `edit`)
**Evidence:** `scaena_ops::create::source` (`create.rs:138`), `scaena_store::place` (`save.rs:527`), and `scaena_drop` (`ffi/lib.rs:596`) lowercase the extension to accept `.CSV`/`.JSON` while keeping original casing (`data/Q3.CSV`), then `data::infer`, `data::load`, and `data::edit` check case-sensitive `path.ends_with(".csv")` / `path.ends_with(".json")` and fail with `"expected a .csv or .json file"`. Source SHA `3577fe842dd7…`.
**Do / why:** Use ASCII case-insensitive extension matching (`.csv` / `.json`) in `data.rs` and `data/edit.rs` so uppercase filenames from Windows/Excel/enterprise tools attach, load, and edit cleanly across all clients.
**Acceptance:** `Q3.CSV` and `SALES.JSON` succeed through `data::infer`, `data::load`, `data::edit::sheet`, `data::edit::edit`, and `create::attaching`, while `notes.TXT` is still rejected. Verification: `cargo test -p scaena-core -p scaena-ops --locked`. Negative control: baseline fails with `"expected a .csv or .json file"` on `Q3.CSV` and `SALES.JSON`.
**Preserve / non-goals:** Lowercase `.csv`/`.json` behavior, error wording for unsupported formats, and byte-preserving file edits. Non-goals: renaming files on disk or adding TSV support.
**Write scope / dependencies / priority:** `crates/scaena-core/src/data.rs`, `crates/scaena-core/src/data/edit.rs`, `crates/scaena-ops/src/create.rs`; none; 4.
**Suggested implementation tier / reason:** fast; small case-insensitive helper across two core files plus an end-to-end attach test.
**Effort / impact:** S / M

## Stability

### STAB-1. Typing or pasting a large number into the Mac/iPad PNG or Movie export width field crashes the app with an `Int(Double)` fatal trap
**Kind / readiness:** defect / ready
**Location:** `apps/mac/ScaenaKit/Sources/ScaenaKit/PNGWidth.swift:6-15`, `PNGWidth.width` (and `apps/mac/ScaenaKit/Sources/ScaenaKit/Movies.swift:106-110`, `MovieSize.width`)
**Evidence:** Both call `guard let read = FieldNumber.read(typed), read == read.rounded(), widths.contains(Int(read)) else { return nil }`. `PicturesSheet.swift:47` and `MovieSheet.swift:35` call them live on every keystroke. `FieldNumber.read` accepts any finite `Double` (e.g., `"1e30"` or 20 nines), where `read == read.rounded()` is `true` and `Int(read)` traps fatally before `widths.contains(...)` runs. Source SHA `5ebc00f60f19…`.
**Do / why:** Check `(Double(widths.lowerBound)...Double(widths.upperBound)).contains(read)` before converting via `Int(read)` in both `PNGWidth.width` and `MovieSize.width`. Eliminates an instant user-triggerable crash in both export sheets on macOS and iPadOS.
**Acceptance:** `PNGWidth.width` and `MovieSize.width` return `nil` without trapping for `"1e30"`, `"-1e30"`, `"99999999999999999999"`, and `"1e308"`, while preserving exact results for boundary integers (`"1"`, `"2"`, `"8192"`, `"0"`, `"8193"`, `"12.5"`). Verification: Xcode 27.2 `swift test` in `ExportTests.swift` and `MovieTests.swift`. Negative control: baseline traps fatally on `"1e30"`.
**Preserve / non-goals:** Valid integer parsing in `1...8192` / `2...8192`, whitespace trimming, and all existing `ExportTests` / `MovieTests`. Non-goals: changing `FieldNumber.read` or allowed width ranges.
**Write scope / dependencies / priority:** `apps/mac/ScaenaKit/Sources/ScaenaKit/PNGWidth.swift`, `apps/mac/ScaenaKit/Sources/ScaenaKit/Movies.swift`, `apps/mac/ScaenaKit/Tests/ScaenaKitTests/ExportTests.swift`, `apps/mac/ScaenaKit/Tests/ScaenaKitTests/MovieTests.swift`; none; 1.
**Suggested implementation tier / reason:** fast; localized Swift bounds guard before `Double`-to-`Int` conversion with direct unit tests.
**Effort / impact:** S / M

### STAB-2. PDF export panics inside `krilla` when a shadow or shader sits under a singular transform or an image has zero-sized `src`/`dst`
**Kind / readiness:** defect / ready
**Location:** `crates/scaena-export/src/pdf.rs:819-889`, `PageWriter::image`, `shadow`, and `shader`
**Evidence:** Unlike `svg.rs:440` (`sw <= 0.0 || sh <= 0.0 || dw <= 0.0 || dh <= 0.0`) and `svg.rs:536` (`xf.determinant().abs() < 1e-12`), `pdf.rs` divides `dw / sw`, `dh / sh` unchecked (line 824) and calls `xf.inverse()` unchecked in `shadow()` (line 864) and `shader()` (line 884). Under a singular `scale: [0, 1]` transform at fractional `x` (e.g. `10.5`, passing `x1 - x0 >= 1.0`), `xf.inverse()` emits `NaN`/`inf` into `surface.push_transform`, which panics at `krilla-0.8.2/src/graphics/graphics_state.rs:249` (`bbox.transform(self.cur().transform()).unwrap()`). Source SHA `60181b05ab8c…`.
**Do / why:** Guard `image()` against non-positive/non-finite `sw`/`sh`/`dw`/`dh` and guard `shadow()` and `shader()` with `xf.determinant().abs() < 1e-12` (and finite inverse) before `xf.inverse()`, matching `svg.rs`. Prevents PDF export panics across CLI, MCP, Mac/iPad, and browser `scaena-pdf` WASM.
**Acceptance:** Exporting a display list containing (a) `Op::Shadow` under `[0.0, 0.0, 0.0, 1.0, 10.5, 0.0]` and (b) `Op::Image` with `sw == 0.0` returns `Ok` (`%PDF-`) without panicking, while valid shadows/images export unchanged. Verification: `cargo test -p scaena-export --locked` + `wasm32` clippy on `scaena-pdf`. Negative control: baseline panics inside `krilla`'s `transform_bbox().unwrap()`.
**Preserve / non-goals:** Identical PDF bytes for all valid non-singular exports; existing `scaena-export` and `scaena-pdf` suites unchanged. Non-goals: modifying `krilla` or `svg.rs`, or forbidding `scale: 0` in deck validation.
**Write scope / dependencies / priority:** `crates/scaena-export/src/pdf.rs`; none; 2.
**Suggested implementation tier / reason:** strong; PDF geometry and `krilla` invariants shared by CLI, MCP, Mac/iPad, and `wasm32` `scaena-pdf`.
**Effort / impact:** S / M

## Reliability

### REL-1. `MovieWriter` on Mac and iPad spins forever if `AVAssetWriter` fails mid-encode, drops `AVAssetReader` audio errors, and leaves padded rows uninitialized on 1-px-tall frames
**Kind / readiness:** defect / ready
**Location:** `apps/mac/ScaenaKit/Sources/ScaenaKit/Movies.swift:220-245`, `MovieWriter.write` (plus `:269-286` `buffer`, `:441-455` `Sound.feed`)
**Evidence:** Both readiness spin-loops (`while !input.isReadyForMoreMediaData` and `while let open = feeds.first(where: { !$0.done })`) check `stopping.asked` but never `writer.status == .writing`, so a mid-encode `AVAssetWriter` failure hangs the export thread indefinitely; `Sound.feed` treats `copyNextSampleBuffer() == nil` as EOF even when `reader.status == .failed`; `buffer(of:)` leaves row 1 uninitialized when `pixels.height == 1` (`height = 2`, `rows = 1`). Source SHA `a74a821670e5…`.
**Do / why:** Abort both loops immediately when `writer.status != .writing` (throwing `writer.error`), throw `reader.error` in `Sound.feed` when `reader.status == .failed`, and deterministically clear any extra row in `buffer(of:)` when `rows < height`.
**Acceptance:** Export exits immediately with error when writer status leaves `.writing`, `Sound.feed` surfaces `AVAssetReader` errors instead of silent truncation, and a 1-px-tall frame into a 2-px-tall `CVPixelBuffer` leaves row 1 zeroed/opaque instead of pool garbage. Verification: Xcode 27.2 `swift test --filter MovieTests`. Negative control: baseline lacks both status checks and row clearing.
**Preserve / non-goals:** Normal H.264 movie export with chapters, sound, custom widths/fps, and user cancellation. Non-goals: changing codec/bitrate settings or refactoring deprecated `AVAsset.tracks` APIs.
**Write scope / dependencies / priority:** `apps/mac/ScaenaKit/Sources/ScaenaKit/Movies.swift`, `apps/mac/ScaenaKit/Tests/ScaenaKitTests/MovieTests.swift`; depends on `STAB-1` (same file); 5.
**Suggested implementation tier / reason:** strong; AVFoundation writer/reader error paths and `CVPixelBuffer` memory handling.
**Effort / impact:** S / M

### REL-2. Browser WebM movie export hangs permanently if `VideoEncoder` errors while `encodeQueueSize > 4`
**Kind / readiness:** defect / ready
**Location:** `web/src/movie.ts:58-93`, `movie`
**Evidence:** Line 88 awaits `new Promise((ok) => encoder.addEventListener("dequeue", ok, { once: true }))` while `encoder.encodeQueueSize > 4`, with no wake-up from the `error: (e) => (failed = e)` callback (line 64). When `VideoEncoder` fails asynchronously while queued, WebCodecs closes the encoder without firing `dequeue`, hanging the export promise forever. Source SHA `ee84532cee68…`.
**Do / why:** Keep a pending `wake` callback invoked from `error`, guard `while (!failed && encoder.encodeQueueSize > 4)`, and throw `failed` right after awaiting.
**Acceptance:** Under a stubbed `VideoEncoder` whose queue stays `> 4` and fires `error` without `dequeue`, `movie(...)` rejects promptly with that error instead of hanging. Verification: Node test with stubbed `VideoEncoder`/`VideoFrame` (verification plan). Negative control: baseline promise never settles.
**Preserve / non-goals:** Normal WebM encoding, backpressure at queue size `> 4`, `finally` encoder cleanup, and WebM bytes. Non-goal: adding a movie Cancel button (`20261110` Deferred).
**Write scope / dependencies / priority:** `web/src/movie.ts`; none; 6.
**Suggested implementation tier / reason:** fast; small async wake-up fix in `movie.ts`.
**Effort / impact:** S / S

## Security

No new item selected outside prior plans (`20261031`, `20261110`, `20261124`, `20261129`).

## Usability

No new item selected outside prior plans (`20261031`, `20261110`, `20261124`, `20261129`).

## Attractiveness / Sexiness

No new item selected outside prior plans (`20261031`, `20261110`, `20261124`, `20261129`).

## Coverage

Surveyed inline (~12 min of a 20-min budget): `scaena-export` (`pdf.rs`, `svg.rs` vs `krilla-0.8.2` & `tiny-skia-path-0.12.0`), `scaena-core` (`dsl/lex.rs`, `dsl/parse.rs`, `code/keyed.rs`, `code/focus.rs`, `code/clike.rs`, `data.rs`, `data/edit.rs`, `pose.rs`), `scaena-ffi` (`lib.rs` entry points, `deep()` coverage, `scaena_drop`/`scaena_export`), `scaena-ops` (`create.rs`, `export.rs`, `history.rs`, `maps.rs`, `stock.rs`), `scaena-session` (`data.rs`, `lib.rs`), `scaena-engine` (`tables.rs`, `text.rs`, `charts/weather.rs`), `scaena-store` (`save.rs`), `scaena-pixels` (`jpeg.rs::stripped`), `ScaenaKit` (`PNGWidth.swift`, `Movies.swift`, `Keychain.swift`, `Exports.swift`, `Assistant.swift`, `Panels.swift`), `Scaena` (`Exporting.swift`, `ThemePanel.swift`, `PicturesSheet.swift`, `MovieSheet.swift`), and `web/src` (`movie.ts`, `webm.ts`, `within.ts`). Not exhaustively surveyed: `scaena-engine/src/sample.rs`, `charts/compile.rs`, `shapes.rs`, `scaena-ops/src/narrative.rs` heuristics, `web/src/editor.ts`/`canvas.ts`/`worker.ts` in full, and `apps/ipad/` UI tests.

## Dropped during verification

- **`scaena-core/src/dsl/lex.rs:264` backslash before newline / EOF**: `Some(b'\\') => i += 2` never panics (`b.get(i)` handles `i >= b.len()`), and a string crossing a newline is rejected by `serde_json::from_str` as an unescaped control character.
- **`scaena-core/src/data/edit.rs:593` `skip_value` unbounded nesting**: `array()` validates via `serde_json::from_str::<Value>(text)` first (line 664), which already enforces serde_json's recursion limit (128).
- **`scaena-ops/src/export.rs:394` `unnoted` leaving `meta.narrative` in single-file HTML**: explicitly matches Jay's 2026-10-25 call (`CLAUDE.md`: strips speaker notes, beat evidence, and `media.narrato`).
- **`scaena-pixels/src/jpeg.rs:146` `stripped` dropping Adobe APP14 marker on CMYK/YCCK**: line 146 skips `0xE1..=0xED | 0xEF | 0xFE`, deliberately preserving `0xEE` (APP14 Adobe marker) and `0xE0` (JFIF).
- **`web/src/within.ts:15` sibling-prefix confusion**: `new URL(".", base)` guarantees `folder.pathname` ends with `/`, preventing `/bundle` from matching `/bundle-other`.
- **`scaena-ffi/src/lib.rs:1518` `scaena_export` missing `deep()`**: Swift callers run exports on `OffMain` (16 MB stack thread, `Exports.swift:32`); `scaena_snapshot_save` was already deferred in `20261110`.

## Needs design / Deferred

None selected.

## First move

**STAB-1.** Both `PNGWidth.width` and `MovieSize.width` execute live on every keystroke inside the Mac and iPad export sheets (`PicturesSheet.swift:47`, `MovieSheet.swift:35`) and crash the entire app with a Swift `Int(Double)` fatal trap if a user types or pastes a 20-digit or scientific-notation number (e.g., `"1e30"`). The fix is a two-line bounds guard before `Int(read)` with zero prerequisites and direct Xcode 27.2 Swift tests.

## Burn-Down Checkpoints & Final Manifest (Batch 1, 2026-11-30)

- **Run ledger:** `~/.copilot/session-state/66c9c28e-da9c-4f3b-a2c7-f3a81d1c98ad/files/run-20261130.json` (`run_id`: `215244ca-d965-4216-b9e7-0c1daeff1c66`)
- **Mode & grant:** `bounded` (60 min total, 30 min/item, 3 items/batch, 2 reworks/item, 800 changed source lines/item, 10 min checkpoints); owner/executor `gemini-4-neon` (user-selected session model; no autonomous workers launched because host lacks task cancellation); independent reviewer `gpt-6.2-astra`. Edit, publish, and merge authorized; deploy not requested.
- **Checkpoints:**
  - `10m` (~09:10Z): `STAB-1` `pr-open` (PR #1362, 1 rework from script basename arg), `STAB-2` implementing (krilla SIGABRT negative control confirmed), `PERF-1` planned, 0 blocked.
  - `20m` (~09:20Z): `STAB-1` `pr-open`, `STAB-2` rework 1/2 ready for validation after `gpt-6.2-astra` review requested 4 fixes, `PERF-1` planned.
  - Final (`09:36Z`, ~38m / 60m budget): `STAB-1` `pr-open` -> merging via PR #1362, `PERF-1` `pr-open` -> merging via PR #1362, `STAB-2` `blocked` at 2/2 reworks with WIP preserved at `refs/wip/lift-up-20261130-STAB-2` (`219eff764`); `FUNC-1`, `REL-1`, `REL-2` remain `planned` (outside Batch 1).
- **Combined-tree gates (on `f0731e3ac`, 09:36Z):**
  - `cargo fmt --check`: pass
  - `cargo test -p scaena-core -p scaena-ffi --locked` + `cargo test -p scaena-wasm --test sorts --locked`: 588 passed, 0 failed
  - `cargo clippy -p scaena-core -p scaena-ffi --all-targets --all-features --locked -- -D warnings` + `cargo clippy -p scaena-core -p scaena-wasm --target wasm32-unknown-unknown --locked -- -D warnings`: pass
  - Xcode 27.2 `swift-gate.sh test` (full `ScaenaKit` suite): 281 passed, 0 failed
  - Editor WASM module size checked during `PERF-1` review: 2,877,191 bytes gzipped (122,809 bytes under SPEC §15 3 MB cap).
  - Not run: full `just check` (includes GPU painter/schema/python scripts/C harness); `.github/workflows/ci.yml` is disabled on this repo. No auto-deploy on merge (`site.yml` and `mac-app.yml` are manual).

| Item | Status | Executor | Reviewer | Reworks | Commit / Ref | Behavioral Evidence |
| --- | --- | --- | --- | --- | --- | --- |
| `STAB-1` | merged (PR #1362) | `gemini-4-neon` | `gpt-6.2-astra` (approved r1) | 1 (tooling arg) | `2ce7e5ea2` | Negative control crashed `MovieTests` with fatal `Double -> Int` trap on `"1e30"`; after `Int(exactly:)` fix, `ExportTests` + `MovieTests` (16 tests) and full `ScaenaKit` (281 tests), `swift-gate.sh warnings`, and `chrome.rs` pass. |
| `STAB-2` | blocked | `gemini-4-neon` | `gpt-6.2-astra` (changes requested r1) | 2 / 2 | WIP `refs/wip/lift-up-20261130-STAB-2` (`219eff764`) | Negative control confirmed double-panic `SIGABRT` in `krilla` (`graphics_state.rs:249` + `surface.rs:623`). Review 1 caught 4 edge cases (composed transform overflow, valid small-det shaders, `+inf` `src`, shader test reachability); rework 2 hit limit when an added negative assertion matched `/ImageB` in `/ProcSet`. |
| `PERF-1` | merged (PR #1362) | `gemini-4-neon` | `gpt-6.2-astra` (approved r1) | 0 | `f0731e3ac` | Baseline negative control took 37.53s (50,000 copies) on 100k spaces around `-` and panicked on `u64::MAX - 2 + 8 - 1`; after `tighten_dashes` + `saturating_add`, all 3 `code::focus::tests` pass in 0.01s, plus 276 `scaena-core` tests, `sorts`, and native+wasm32 clippy. |
| `FUNC-1`, `REL-1`, `REL-2` | planned | — | — | 0 | — | Deferred past Batch 1's 3-item cap; ready for a future batch. |

