# Lift-Up Plan: Scaena

> Baseline: `main`@`a724c0b550b2a1bede06de48d66de4308204f39e` (2026-11-24); branch `welshofer-lift-up-audit-20261124` (synced to `origin/main` with zero tree diff); clean tree at audit start.
> Platform: mixed — Rust core (`crates/`), web player and editor (`web/`, Vite + TS + WASM), Mac and iPad apps (`apps/mac`, `apps/ipad`, SwiftUI over C ABI + `ScaenaRemote`). Scope: full repo, focusing on areas not covered by the partial 2026-11-24 survey (store/zip, paint/images, serve, objects, remote, export, web cue/slides/strip, Mac/iPad generator & chrome). Excludes everything in `lift-up-plan-20261031.md`, `lift-up-plan-20261110.md`, and `lift-up-plan-20261124.md` (including all Deferred lists) and all 20 open PRs (#1132–#1359).
> Deadline: 20 minutes from 2026-11-30T07:11:11Z (instruction-only timing; completed at 07:24Z, ~13 min, checkpoint at 10 min).
> Model catalog checked: 2026-11-30 UTC via `https://developers.openai.com/api/docs/guides/latest-model` — `gpt-6.2-astra` and `gpt-6.2-sol` supersede the skill's 2026-09-30 catalog. Host `task` schema advertises `gpt-6.2-astra`, `gpt-6.2-sol`, `gpt-6.1-sol`, `gpt-6-luna` (advertised, not entitlement proof).
> Survey routing: active owner `gemini-4-neon` (user-selected session model; skill prefers `gpt-6-astra` / `gpt-6.2-astra`, kept without silent switch). No autonomous survey workers dispatched because this host exposes no cancellation control for `task` agents; all survey work was performed inline.
> Attractiveness anchor: Keynote and native Apple macOS/iOS 26 Liquid Glass chrome (inferred from Scaena's category and `apps/mac/ScaenaKit/Sources/Scaena/Glass.swift`).
> Selected: 8; ready: 8; needs-design: 0; deferred: 0. Contract and raw evidence: `~/.copilot/session-state/66c9c28e-da9c-4f3b-a2c7-f3a81d1c98ad/files/lift-up-plan-20261129.json` and `evidence-20261129/`, validated with `plan_contract.py --check-sources`.

## Performance

### PERF-1. `GeneratorReply.made` on Mac and iPad reads bounded network sources one byte at a time via `AsyncBytes`
**Kind / readiness:** defect / ready
**Location:** `apps/mac/ScaenaKit/Sources/ScaenaKit/Generator.swift:441-467`, `GeneratorReply.made`
**Evidence:** When `request.most` is set (every bounded web page, PDF, SEC filing, Google export, and GitHub archive up to 64–256 MiB), lines 456–463 run `for try await byte in bytes { read.append(byte); if read.count > most { ... } }`. Source SHA `bdd8cffd5de6…`.
**Do / why:** Replace the byte-by-byte `AsyncBytes` loop with a chunked `URLSessionDataDelegate` (on `Held` or a subclass) that appends received `Data` chunks directly and cancels as soon as `expectedContentLength > most` or `read.count > most`. Avoids millions of async iterator hops and 1-byte appends per source. No wall-clock timing is claimed.
**Acceptance:** Given a `URLProtocol` server streaming 64 KB chunks over and under `most`, `GeneratorReply.made` cancels past `most` with the exact existing error, returns all bytes within `most`, preserves `reachesPublic` rejection, and `grep 'for try await byte' Generator.swift` exits 1. Verification: Xcode `swift test --filter GeneratorTests` (existing + exact-limit multi-chunk test). Negative control: baseline grep matches line 457.
**Preserve / non-goals:** Exact refusal wording, redirect filtering (`follows`/`resolvesPublic`), and `reachesPublic` transaction metrics. Non-goals: CLI/browser fetchers or changing `MOST`/`MOST_ARCHIVE`.
**Write scope / dependencies / priority:** `apps/mac/ScaenaKit/Sources/ScaenaKit/Generator.swift`, `apps/mac/ScaenaKit/Tests/ScaenaKitTests/GeneratorTests.swift`; none; 4.
**Suggested implementation tier / reason:** strong; `URLSession` delegate + Swift 6 `Sendable` continuations with SSRF metrics preserved.
**Effort / impact:** S / M

## Functionality

No item selected: no unaddressed, concrete Functionality gap outside prior plans and open PRs stood out in the areas surveyed.

## Stability

### STAB-1. A cancelled pointer on a web timeline bar commits the interrupted drag as an undoable edit instead of reverting it
**Kind / readiness:** defect / ready
**Location:** `web/src/cue.ts:322-336`, `drag`
**Evidence:** `el.addEventListener("pointercancel", up)` shares the `pointerup` commit callback, which calls `void time(b, part, moved)` whenever `moved !== 0`. Source SHA `c55d616f0c06…`.
**Do / why:** Separate `pointercancel` from `pointerup` so a cancelled pointer (palm rejection, OS gesture takeover, window blur) removes listeners and calls `draw()` to restore the bar without editing the deck or pushing an undo step.
**Acceptance:** Given `#cue` open on a slide with a motion bar, when `pointerdown`, `pointermove`, and `pointercancel` fire, the deck source is unchanged and the bar resets. Verification: new check in `web/cue.mjs` after `just web` (verification plan; `web/dist` not built locally). Negative control: baseline `pointercancel` calls `time()` and edits the deck.
**Preserve / non-goals:** Normal `pointerup` commits and zero-movement node selection. Non-goal: `canvas.ts` (already fixed in `20261110 STAB-5`).
**Write scope / dependencies / priority:** `web/src/cue.ts`, `web/cue.mjs`; none; 5.
**Suggested implementation tier / reason:** fast; small listener split with clear behavioral check.
**Effort / impact:** S / S

## Reliability

### REL-1. `RemoteServer` re-enters handshake framing (`hear`) on every `.ready` transition, breaking a paired remote that recovers from `.waiting`
**Kind / readiness:** defect / ready
**Location:** `apps/mac/ScaenaKit/Sources/ScaenaRemote/RemoteServer.swift:241-262`, `PresenterCore.join` (and `RemoteClient.swift:231-244`, `RemoteLink.changed`)
**Evidence:** `PresenterCore.join` handles `case .ready: self.hear(id)` unconditionally with no started/paired guard. `RemoteClient.swift:235` explicitly expects paired connections to recover `.waiting` → `.ready` (`if joined { hand(.reconnecting(false)); return }`), while `RemoteLink.changed` also re-runs `hello()` on a repeated `.ready` before `joined`. Source SHA `cb0564d636cf…`.
**Do / why:** Guard handshake startup with a per-connection `started` flag in both `PresenterCore.Joining` and `RemoteLink` so `hear(id)` and `hello()` run at most once per connection. Prevents a transient Wi-Fi hiccup from queueing a plaintext `Pairing.Hello` read onto a live sealed stream and cancelling the paired remote mid-talk.
**Acceptance:** Given a paired `RemoteServer` and `RemoteClient` over loopback, when the presenter's `.ready` handler fires again and the remote sends a command, the connection stays open and the command arrives; likewise a repeated `.ready` mid-handshake on `RemoteLink` neither re-sends `Hello` nor drops the link. Verification: new tests in `RemoteTests.swift` run via Xcode `swift test --filter RemoteTests` and `--sanitize=thread`. Negative control: before the fix, a second `.ready` on the presenter queues `hear(id)`, steals the sealed frame, fails JSON decode, and cancels the connection.
**Preserve / non-goals:** SPEKE pairing, constant-time proofs, cooldown/rotation limits, ChaCha20-Poly1305 sealing, and `RemoteClient` clearing `reconnecting` when already joined. Non-goals: wire protocol version or `RemoteView` reconnect backoff.
**Write scope / dependencies / priority:** `apps/mac/ScaenaKit/Sources/ScaenaRemote/RemoteServer.swift`, `apps/mac/ScaenaKit/Sources/ScaenaRemote/RemoteClient.swift`, `apps/mac/ScaenaKit/Tests/ScaenaKitTests/RemoteTests.swift`; none; 3.
**Suggested implementation tier / reason:** strong; concurrent `Network.framework` state machine validated under ThreadSanitizer.
**Effort / impact:** S / M

## Security

### SEC-1. `.scaena` zip unpacking pre-allocates up to 256 MiB per entry from untrusted headers and reads past the total bundle budget
**Kind / readiness:** defect / ready
**Location:** `crates/scaena-store/src/lib.rs:441-476`, `unzip_within`
**Evidence:** Line 460–462 computes `room = entry.size().min(most.entry).min(most.total - total)`, allocates `Vec::with_capacity(room)` from the untrusted ZIP header `entry.size()` (`zip-8.6.0` returns raw central-directory `uncompressed_size`), and calls `(&mut entry).take(most.entry + 1)`. Source SHA `292905ddfa5b…`.
**Do / why:** Start with `Vec::new()` (allocating only as bytes actually unpack, capped cleanly) and clamp `.take(...)` to `most.entry.min(most.total - total) + 1`, matching `ooxml.rs:64-66`. Every client (CLI, MCP, Mac/iPad `scaena_open_zip`, browser WASM `Player::from_zip`) opens `.scaena` zips here: today, 100 empty entries with forged 256 MiB headers leave `total == 0` while retaining 25.6 GiB of `Vec` capacity in `out` (up to 2.5 TB at 10,000 entries), and an entry near the total cap still reads up to 256 MiB past `most.total`.
**Acceptance:** (1) A crafted zip of 20 empty entries whose headers each claim `256 MiB` unpacks each to empty bytes with `capacity() == 0`. (2) With `most.entry == 1000`, `most.total == 1500`, a 1400-byte entry followed by a 900-byte entry stops after 101 bytes read on the second entry and returns the total-bundle `TooLarge` error. Verification: new unit tests in `crates/scaena-store/src/lib.rs` via `cargo test -p scaena-store --locked`. Negative control: before the fix, forged empty entries retain `most.entry` capacity each, and the second entry reads all 900 bytes.
**Preserve / non-goals:** Exact bytes/keys for valid `.scaena` bundles, existing `StoreError::TooLarge` messages, and path normalization. Non-goals: changing `UNZIPPED` constants or streaming zips to disk.
**Write scope / dependencies / priority:** `crates/scaena-store/src/lib.rs`; none; 1.
**Suggested implementation tier / reason:** strong; shared security boundary across all four clients; needs exact error discrimination and hostile-zip tests.
**Effort / impact:** S / L

### SEC-2. The PNG decoder enforces only `MAX_IMAGE_SIDE` (8,192 px) and skips `MAX_PIXELS` (`1 << 25`), admitting 67 MP PNGs (536 MB) that JPEG refuses
**Kind / readiness:** defect / ready
**Location:** `crates/scaena-paint/src/lib.rs:274-306`, `Picture::decode_file`
**Evidence:** Lines 284–289 check `width.max(height) > MAX_IMAGE_SIDE` (8,192) and then allocate `vec![0; size]` and `buf.to_vec()` without checking `width * height > MAX_PIXELS` (`1 << 25 = 33,554,432`), unlike `crates/scaena-pixels/src/jpeg.rs:646` (added in `20261110 SEC-1`). Source SHA `ab5ff7d0e12a…`.
**Do / why:** Reject PNGs where `u64::from(width) * u64::from(height) > MAX_PIXELS` immediately after `read_info()` (before `output_buffer_size()` / `vec![0; size]`), returning `PaintError::Png` with the same pixel-budget wording as `jpeg.rs`. Prevents a ~65 KB 8192 × 8192 PNG from allocating 536 MB and crashing the 32-bit browser WASM worker, while degrading cleanly to an empty box + lint E107 via `PaintError::undecodable()`.
**Acceptance:** Given a 1-bit grayscale 8192 × 4097 PNG (33,562,624 > `MAX_PIXELS`, within `MAX_IMAGE_SIDE`), `Picture::decode` returns `Err(PaintError::Png(_))` naming the dimensions and `MAX_PIXELS` with `undecodable() == true`; valid PNGs within both limits (including 8192 × 1) decode normally. Verification: new unit test in `crates/scaena-paint/src/lib.rs` via `cargo test -p scaena-paint --locked`. Negative control: before the fix, `Picture::decode` returns `Ok` and allocates the 134 MB RGBA buffer.
**Preserve / non-goals:** Valid PNGs within `MAX_PIXELS`, `Picture::check` / `scaena_engine::images::Picture::read` header inspection for downscaling on drop, and `undecodable()` behavior. Non-goal: removing the `buf.to_vec()` RGBA copy (`20261110` Deferred).
**Write scope / dependencies / priority:** `crates/scaena-paint/src/lib.rs`; none; 2.
**Suggested implementation tier / reason:** fast; concise guard mirroring `jpeg.rs:646`.
**Effort / impact:** S / M

## Usability

### USE-1. The web editor's light table and state strip omit slide headlines from accessible names
**Kind / readiness:** enhancement / ready
**Location:** `web/src/slides.ts:133-144`, `slides render` (and `web/src/strip.ts:100-108`, `tile`)
**Evidence:** `slides.ts:135` constructs `aria-label` from slide number and step count alone (`Slide 1`, `Slide 2, 2 steps`), and `strip.ts` never reads `Slot.headline`, whereas `web/src/player.ts:1114` and the Mac/iPad apps read slides by `Slot.headline`. Source SHA `41db276b6113…`.
**Do / why:** Propagate `Slot.headline` onto `Slide` in `slides.ts` and include it in light-table `aria-label` and strip tile accessible names/tooltips so screen-reader users can identify slides without opening each one.
**Acceptance:** On `revenue.deck.json` in the web editor, light-table option `aria-label`s and strip option accessible labels include each slide's headline when present. Verification: assertions in `web/slides.mjs` and `web/strip.mjs` after `just web` (verification plan; `web/dist` not built locally). Negative control: baseline `#slides li` `aria-label` is `"Slide 1"`.
**Preserve / non-goals:** Visual tile layout, numbering, step counts, finding badges, and existing `a11y.mjs` pass. Non-goal: changing `scaena_core::reading::headline`.
**Write scope / dependencies / priority:** `web/src/slides.ts`, `web/src/strip.ts`, `web/slides.mjs`, `web/strip.mjs`; none; 6.
**Suggested implementation tier / reason:** fast; `Slot.headline` is already supplied by the engine.
**Effort / impact:** S / M

### USE-2. Timeline bar sliders in `web/src/cue.ts` omit `aria-valuemax` while setting `aria-valuenow` in milliseconds
**Kind / readiness:** defect / ready
**Location:** `web/src/cue.ts:164-179`, `cue draw`
**Evidence:** Both `delay` and `duration` `role="slider"` elements set `aria-valuemin="0"` and `aria-valuenow` in milliseconds without `aria-valuemax`, so ARIA defaults `aria-valuemax` to `100`. Source SHA `c55d616f0c06…`.
**Do / why:** Set `aria-valuemax` to `Math.max(scale, Math.round(value))` on both sliders so assistive technology reports a valid range rather than values exceeding 100.
**Acceptance:** Every `[role="slider"]` in `#cue` has `aria-valuemax` as a positive integer `>= Number(aria-valuenow)`. Verification: assertion in `web/cue.mjs` after `just web` (verification plan; `web/dist` not built locally). Negative control: baseline `getAttribute("aria-valuemax")` is `null`.
**Preserve / non-goals:** Existing `aria-valuemin`, `aria-valuenow`, `aria-valuetext`, arrow-key stepping, and axe-core clean status.
**Write scope / dependencies / priority:** `web/src/cue.ts`, `web/cue.mjs`; depends on `STAB-1` (same file); 7.
**Suggested implementation tier / reason:** fast; two-attribute ARIA fix.
**Effort / impact:** S / S

## Attractiveness / Sexiness

### ATTR-1. The Remote's floating "Reconnecting…" pill uses plain `.regularMaterial` instead of Liquid Glass on iOS/macOS 26
**Kind / readiness:** enhancement / ready
**Location:** `apps/mac/ScaenaKit/Sources/ScaenaRemote/RemoteView.swift:239-253`, `RemoteShow.reconnecting`
**Evidence:** Line 250 hardcodes `.background(.regularMaterial, in: Capsule())` whereas `Glass.swift` uses `glassEffect(.regular, in: shape)` on macOS/iOS 26 for every other floating capsule. Source SHA `39220002d42c…`.
**Do / why:** Match the app's floating Liquid Glass capsules on macOS/iOS 26 (`#available(macOS 26, iOS 26, *)`) with `.regularMaterial` fallback on older OSes.
**Acceptance:** `RemoteView.swift` applies `glassEffect(.regular, in: Capsule())` on macOS/iOS 26 and `.regularMaterial` otherwise; `ScaenaRemote` builds with zero warnings and passes `RemoteTests`. Limitation: visual rendering on physical iOS/macOS 26 hardware is not verified here. Negative control: baseline contains no `glassEffect`.
**Preserve / non-goals:** `ScaenaRemote` stays engine-free (do not import the `Scaena` target); macOS 15 fallback and `remote-reconnecting` accessibility ID unchanged.
**Write scope / dependencies / priority:** `apps/mac/ScaenaKit/Sources/ScaenaRemote/RemoteView.swift`; none; 8.
**Suggested implementation tier / reason:** fast; small localized SwiftUI modifier mirroring `Glass.swift`.
**Effort / impact:** S / S

## Coverage

Surveyed inline (within 13 minutes of a 20-minute budget): `scaena-store` (zip unpacking, save, history), `scaena-paint` (PNG/JPEG decode, pixel budgets, asset cache), `scaena-serve` (auth, headers, watcher), `scaena-objects` (map plans, coordinates, credits), `scaena-sources` (`fetch.rs`, `github.rs`, `ooxml.rs`, `xml.rs`, `rtf.rs`, `xlsx.rs`), `scaena-export` (`html.rs`, `video.rs`, `svg.rs`), `scaena-core` (`reading.rs`, `links.rs`, `expr.rs`, `code/`, `lint/document.rs`, `validate.rs`), `scaena-chat` (`lib.rs`, `stream.rs`), `scaena-engine` (`images.rs`, `fonts.rs`, `render.rs`, `lint/contrast.rs`), `scaena-cli/src/sources.rs`, `ScaenaRemote` (`Remote.swift`, `RemoteServer.swift`, `RemoteClient.swift`, `RemoteView.swift`), `ScaenaKit/Generator.swift`, `Scaena/Presenting.swift`, `LightTable.swift`, `Glass.swift`, and `web/src/` (`cue.ts`, `slides.ts`, `strip.ts`, `player.ts`, `marks.ts`). Not exhaustively surveyed: `scaena-engine/src/text.rs`, `charts/compile.rs`, `sample.rs`, `scaena-ops/src/narrative.rs` heuristics, `web/src/editor.ts` / `canvas.ts` / `worker.ts` in full, and `apps/ipad/` Xcode project scripts.

## Dropped during verification

- **`scaena-serve/src/watch.rs:334` `walk` following symlinks**: `DirEntry::metadata()` uses `lstat` on Unix and does not follow symlinks; safe.
- **`scaena-core/src/reading.rs:440` `javascript:` href injection into `<template>` / live region**: `scaena_core::links::target` and `reading::credited` already gate every `LinkTarget::Href` through `links::followable` (`https://`, `http://`, `mailto:`, no whitespace); `svg.rs:728` also gates through `followable`.
- **`scaena-core/src/code/python.rs:208` and `detect.rs:1137` UTF-8 slicing**: `lower` is `[0u8; 2]` with `j < i + 2`, and `$ ` / `# ` are ASCII bytes (`< 0x80`), which are always valid UTF-8 boundaries.
- **`apps/mac/ScaenaKit/Sources/Scaena/Presenting.swift:78` `screens[0]` out-of-bounds**: line 77 guards via `Staging(home:among:)`, which returns `nil` when `screens` is empty.
- **`scaena-objects/src/map.rs:248` `coordinates("90, 0")` NaN zoom**: `cos(90°)` in IEEE `f64` is ~`6.12e-17`, not zero, so `log2` clamps cleanly to `1.0`; JSON cannot pass NaN into `Asked`.
- **`scaena-sources/src/github.rs:259` `size as usize` 32-bit overflow in `unpack`**: `fetch.rs:413` uses GitHub's tree API (not tarball `unpack`) on browser/wasm32, and CLI/Mac targets are 64-bit where 12 octal digits (`68 GiB`) cannot overflow `usize`.

## Needs design / Deferred

None selected.

## First move

**SEC-1.** Every client (CLI, MCP, Mac/iPad, and browser WASM) opens `.scaena` zip bundles through `unzip_within`. A ~10 KB zip with 100 empty entries claiming 256 MiB each currently retains 25.6 GiB of `Vec` capacity while keeping `total == 0`, and entries near the 1 GiB cap still read up to 256 MiB past it before refusing. The fix is localized to `crates/scaena-store/src/lib.rs`, mirrors `ooxml.rs:64-66`, has zero prerequisites, and is immediately testable with `cargo test -p scaena-store`.

## Burn-down manifest, run 1 (a5332380), 2026-11-30 07:25 UTC

> Grant: explicit user request `/lift-up, /burn-down, then stage, commit, push, and merge to main.` (2026-11-30T07:10Z). Default bounded batch grant: 60 minutes total, 30 minutes per item, 3 items per batch (`SEC-1`, `SEC-2`, `REL-1`), 2 reworks per item, 800 changed lines per item, 10-minute checkpoints. Merge to `main` granted; no auto-deploy surface triggers on merge to `main` (`site.yml` and `mac-app.yml` are manual/`pull_request`-only).
> Mode: bounded and owner-driven (no autonomous implementation workers; host lacks agent cancellation and preToolUse gating).
> Executor: Gemini 4 Neon (`gemini-4-neon`). Independent reviewers: read-only `code-review` agents requested with `gpt-6.2-astra` (reported as `gpt-6.2-astra` by host status; agents themselves did not expose a self-identifier).
> Checkpoints: 07:25 (start), 07:33, 07:42, 07:47 UTC (~28 of 60 min used).

| Item | State | Reworks | Commit / WIP | Acceptance evidence | Review |
|---|---|---|---|---|---|
| SEC-1 | merged (via PR) | 1 of 2 | `6614cf3` | Negative control failed before fix (`room kept by the header's claim: 1000`). After fix: 20 forged empty entries claiming 1 MiB and 256 MiB (`UNZIPPED`) unpack with capacity 0; counting reader confirms unpacking stops at remaining-total + 1; both-limits and tie error precedence and summed retained capacity (<= 16,386) verified. `cargo test -p scaena-store`, native + wasm32 clippy, and fmt pass. | rejected once (document/test both-limits precedence and compact finished vectors), then approved (`gpt-6.2-astra`) |
| SEC-2 | merged (via PR) | 1 of 2 | `b7391cf` | Negative control failed before fix (`decoded a 33.6 MP PNG`). After fix: both `Picture::decode_file` and `Raster::from_png` refuse 8192 x 4097 PNGs past `MAX_PIXELS` before frame allocation; `Picture::check` stays header-only (E107 / empty-box parity with JPEG); exact 8192 x 4096 boundary, 8192 x 1, and RGBA raster round-trip pass. `cargo test -p scaena-paint` (CPU + GPU), native + wasm32 clippy, and fmt pass. | rejected once (`Raster::from_png` also decoded PNGs without `MAX_PIXELS`), then approved (`gpt-6.2-astra`) |
| REL-1 | blocked | 2 of 2 | WIP at `refs/wip/lift-up-20261129-REL-1` (`34e5eef`), not committed | Negative control failed before fix with 3 issues. First fix passed all 282 ScaenaKit tests and all 20 `RemoteTests` under ThreadSanitizer. Review 1 found two test gaps (duplicate Hello detection + timeout race; no production-logic issues). Reworked test hit a Swift 6 `@Sendable` capture error (`var connStarted` at `RemoteTests.swift:662`) on the wrapped acceptance run, reaching the 2-rework limit. To finish: move `connStarted` onto `Box` in `RemoteTests.swift`, re-run `RemoteTests` + TSan, and re-review. | rejected once on test coverage; reworked test blocked at rework limit |
| PERF-1 | planned | 0 | — | Outside batch 1 (`batch_size = 3`). | — |
| STAB-1 | planned | 0 | — | Outside batch 1 (`batch_size = 3`); requires `just web` / Playwright. | — |
| USE-1 | planned | 0 | — | Outside batch 1 (`batch_size = 3`); requires `just web` / Playwright. | — |
| USE-2 | planned | 0 | — | Outside batch 1 (`batch_size = 3`); depends on `STAB-1`. | — |
| ATTR-1 | planned | 0 | — | Outside batch 1 (`batch_size = 3`). | — |

Combined tree (verified at 07:53 UTC): 377 Rust tests passed, 0 failed (`scaena-store`, `scaena-paint` CPU and Metal GPU, `scaena-session`, `scaena-ffi`, `scaena-wasm` `sorts`); `cargo clippy --all-targets --all-features -- -D warnings` clean across 8 crates; `wasm32-unknown-unknown` clippy clean across `scaena-store`, `scaena-paint`, `scaena-wasm`; `cargo fmt --check` clean; all 281 ScaenaKit Swift tests passed under Xcode 27.2. Full `just check` was not run, and GitHub Actions `ci.yml` remains disabled in this repository.

Shipped: `SEC-1` and `SEC-2` merged to `main`. Not shipped: `REL-1` (blocked, WIP saved at `refs/wip/lift-up-20261129-REL-1`) and `PERF-1`, `STAB-1`, `USE-1`, `USE-2`, `ATTR-1` (planned for follow-up batches). Deployment: none. Ledger, receipts, and reviews live in the session folder (`run-20261129.json`, `SEC-*-20261129*`, `REL-1-20261129*`, `integration-20261129.log`).
