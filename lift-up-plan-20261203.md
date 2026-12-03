# Lift-Up Plan: Scaena, 2026-12-03

> Baseline: `9315d5a54cf3eb6a57f2b5036367c41b387338b9`; branch `claude/beautiful-fermi-tqajmw` (at `main`); clean worktree
> Platform: Rust workspace, web (TS), Swift apps. Scope: what the sixteen earlier plans left unread: `crates/scaena-narrato`, `crates/scaena-fence`, `web/src/{webm,movie,most}.ts`, and the half of 20261201-10 STAB-3 its review cleared. Excluded: every item of `lift-up-plan-20261031.md` through `lift-up-plan-20261201-10.md`.
> Budget: one inline pass, instruction-only 20 minutes; about 12 used. No survey agents.
> Model catalog: the skill's dated OpenAI catalog (2026-09-30) not refreshed; this host is Claude-only. Owner and surveyor: the session's configured Claude model, effective model not attested.
> Attractiveness anchor: none taken; no visual surface was read.
> Selected: 3; ready: 3; needs-design: 0; deferred: 1
> JSON contract: session scratchpad `lift-up-20261203/lift-up-plan-20261203.json`, valid under `plan_contract.py --check-sources`.

## Performance

No finding selected.

## Functionality

No finding selected.

## Stability

### STAB-1. The notes reader panics on an answer whose last `}` comes before its first `{`
**Kind / readiness:** defect / ready
**Location:** `crates/scaena-narrato/src/notes.rs:459-463`, `notes::read_held`
**Evidence:** `let start = text.find('{')…; let end = text.rfind('}')…; serde_json::from_str(&text[start..=end])`, with no check that `start < end`. `answer::json_within` guards this for look, fit, outline, and one (lift-up 20261110 STAB-1); `notes.rs` never calls it (grep exit 1).
**Do / why:** Read the span through `answer::json_within`. An answer such as `} sorry {` is a slice panic today: a trap that stops the browser's generator worker after the deck's other calls were paid for. CLAUDE.md: an answer the engine cannot serve is an error that says why, never a panic.
**Acceptance:** given `} x {`, `}{`, and `}`; when `notes::read_all` reads each; then each is `Err("the answer holds no JSON object")`. Verification: a new unit test, `cargo test -p scaena-narrato`. Negative control: `} x {` panics on the code as it stands.
**Preserve / non-goals:** every answer that reads today reads the same; the error's words. Not `outline::read_claim`, which guards already.
**Write scope / dependencies / priority:** `crates/scaena-narrato/src/notes.rs`; none; 1
**Suggested implementation tier / reason:** fast; one call swapped for a guarded helper
**Effort / impact:** S / M

### STAB-2. `build_app_icon.unpng` decodes a damaged PNG without checking it
**Kind / readiness:** defect / ready
**Location:** `scripts/build_app_icon.py:336-372`, `unpng`
**Evidence:** chunks are walked with no bounds or CRC check, `IHDR` is unpacked without checking it is there or 13 bytes, the inflated length is never held to `h * (stride + 1)`, and a filter byte of 5 or more falls through as filter 0. Carried from 20261201-10 STAB-3, whose `unpng` half had no review findings.
**Do / why:** Validate each and raise `ValueError` naming what is wrong. `--check` reads committed icons through it; a damaged one should say so, not raise `struct.error` or decode wrongly.
**Acceptance:** given a valid icon and copies truncated, with a CRC byte flipped, without `IHDR`, a scanline short, and with filter 5; then the valid one decodes as before and each other raises `ValueError`. Verification: new tests in `scripts/test_build_app_icon.py`. Negative control: today they raise other errors or return rows.
**Preserve / non-goals:** every committed icon's rows; `png()`'s bytes. Not `build_icons.arc` (deferred below).
**Write scope / dependencies / priority:** `scripts/build_app_icon.py`, `scripts/test_build_app_icon.py`; none; 2
**Suggested implementation tier / reason:** fast; deterministic validation with the icons as oracle
**Effort / impact:** S / S

### STAB-3. A look's or a notes answer's slide number past 2³² names another slide in the browser
**Kind / readiness:** defect / ready
**Location:** `crates/scaena-narrato/src/look.rs:254`, `look::read`; `crates/scaena-narrato/src/notes.rs:469`, `notes::read_held`
**Evidence:** `.and_then(Value::as_u64).map(|n| n as usize)`: on wasm32 4294967297 becomes 1.
**Do / why:** `usize::try_from`, skipping what does not fit, so the browser's generator and the CLI read one answer alike.
**Acceptance:** given an answer whose one entry names slide 4294967297 with slide 1 seen; then nothing is read for slide 1. Verification: unit tests, which pass natively before and after, so the defect's oracle is review of the conversion and `cargo clippy --target wasm32-unknown-unknown`; a stated limit.
**Preserve / non-goals:** in-range numbers; skipped entries stay skipped, not errors. Not the crate's float casts, which saturate.
**Write scope / dependencies / priority:** `crates/scaena-narrato/src/look.rs`, `crates/scaena-narrato/src/notes.rs`; STAB-1 (same file); 3
**Suggested implementation tier / reason:** fast; two one-line conversions
**Effort / impact:** S / S

## Reliability

No finding selected.

## Security

No finding selected. `scaena-fence` was read whole: a text can close no fence and a label cannot leave its attribute.

## Usability

No finding selected.

## Attractiveness / Sexiness

No finding selected; no visual surface was read in this pass.

## Coverage

Read: `scaena-fence` whole; `scaena-narrato`'s `duration.rs`, its answer readers' JSON spans, and every integer cast; `web/src/{webm,movie,most}.ts`; `scripts/build_app_icon.py`'s `unpng`. Not read: the rest of `web/src`, `scaena-resources`, `scaena-history`, `scaena-subset`, `scaena-pdf`, the Mac app's own sources. No build or test was run to gather evidence.

## Dropped during verification

- `web/src/webm.ts` `uint` loops forever on `Infinity` and wraps a negative: every caller passes an encoder's timestamp, a painted frame's size, or a constant, all finite and non-negative. Unreachable.
- `scaena-narrato/src/prompt.rs:523` prints a whole number between 9.2e18 and 1e21 as `i64::MAX`: no chart figure a deck writes is near it.
- `web/src/most.ts`: a `Content-Length` that is not a number is ignored and the stream is still bounded as it is read.

## Needs design / Deferred

- `scripts/build_icons.py` `arc()`'s subnormal radii and overflowing `num/den` (20261201-10 STAB-3, blocked at its rework limit): needs a numerical design before it is ready.

## First move

**STAB-1.**

---

## Burn-Down Manifest (Batch 1)

- **Mode:** one owner-driven batch, direct; no implementation workers, no `run_guard` ledger (this host gives the guard no tool gating, so unattended enforcement was not claimed). About 25 minutes of the 60 granted.
- **Models:** owner and executor the session's Claude model; reviewer a fresh-context agent of the same model, not a cross-model review. Merge authorized by the request ("merge onto main").
- **Gates run on the combined tree:** `cargo fmt --all --check`; `cargo test -p scaena-narrato -p scaena-ops --features scaena-ops/narrato` (all green); `cargo clippy -p scaena-narrato --all-targets -- -D warnings` natively and for `wasm32-unknown-unknown`; `python3 -m unittest scripts/test_build_app_icon.py` (11/11); `build_app_icon.py --check` (18 files match). Not run: the whole of `just check`. `scripts/test_build_layouts.py` cannot run here (`fontTools` is not installed in this container), as before this change.
- **Deploy:** none; nothing here releases on merge.

| Item | State | Reworks | Evidence |
|---|---|---:|---|
| STAB-1 | reviewed | 0 | `notes::read_held` reads its span through `answer::json_within`. Negative control: `} x {` panicked at `notes.rs:463` before the fix; the new test passes after. |
| STAB-2 | reviewed | 1 | `unpng` checks chunk bounds, CRCs, IHDR, the inflated length, and the filter bytes, each a `ValueError`. Negative control: 11 damage cases failed before. Rework: the review found bytes after `IEND`, which decoded before, refused; `unpng` now stops at `IEND`, with a test, and two damage cases were re-aimed at the branch they name. |
| STAB-3 | reviewed | 0 | `usize::try_from` in `look::read` and `notes::read_held`. The tests pass natively before and after, as the plan said: on 64-bit they guard nothing, and the wasm32 build is checked by clippy only. |
