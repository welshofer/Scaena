# Lift-Up Plan — 2026-12-01 (Round 7)

- **Repository:** `/Users/welshofer/Developer/copilot-worktrees/welshofer_Scaena/welshofer-psychic-adventure` (`welshofer/Scaena`)
- **Baseline:** `main` @ `4fa0fd53381296c31b93808d67cefb73a14259e5` (clean worktree)
- **Domain:** `crates/scaena-ffi/src/`, `crates/scaena-chat/src/`, `crates/scaena-objects/src/`, `crates/scaena-wasm/src/`, `crates/scaena-generator/src/`
- **Excluded:** All items in `lift-up-plan-20261031.md` through `lift-up-plan-20261201-6.md` (including `Stream::feed`).
- **Model provenance:** Owner/surveyor `gemini-4-neon` (inline read-only survey; host lacks task cancellation; OpenAI catalog refreshed `2026-12-01 UTC`).
- **Timing:** Instruction-only 20-minute survey budget; completed in ~4 minutes.
- **JSON contract:** `<session_files>/lift-up-plan-20261201-7.json` (validated via `plan_contract.py --check-sources`).

---

## Performance

No findings selected in this domain.

## Functionality

No findings selected in this domain.

## Stability

### `STAB-1` — `scaena-objects::map` emits `NaN` URLs and divides by zero on non-finite/out-of-range map inputs

- **Kind:** `defect` · **Readiness:** `ready` · **Priority:** 1 · **Routing:** `strong` (numeric validation across map geocoding, Mercator projection, and URL construction)
- **Where:** `crates/scaena-objects/src/map.rs:263-282` (`zoom`, `spot`), `crates/scaena-objects/src/map.rs:302-326` (`MapPlan::new`), `crates/scaena-objects/src/map.rs:404-419` (`found`)
- **Problem:**
  1. `MapPlan::new` checks `ask.size[0] > 0.0 && ask.size[1] > 0.0` without `is_finite()`, and never validates `ask.known`, `ask.center`, or `View::Zoom(z)` finiteness/bounds, emitting `zoom=NaN` / `center=lonlat:0,NaN` in Geoapify static map URLs.
  2. `zoom(width, lat, meters)` returns `NaN` when `|lat| > 90.0` (`cos(lat) < 0` -> `log2(negative) = NaN`) or `lat`/`meters` is non-finite (`NaN.clamp(1.0, 20.0) == NaN`).
  3. `spot(p, center, zoom, size)` divides by `0.0` when `size[0] == 0` or `size[1] == 0`.
  4. `found(result)` accepts non-finite or out-of-range geocoder `lat`/`lon`.
- **Desired outcome:** Validate finite positive `ask.size`, finite in-range `LatLon` (`-90..=90`, `-180..=180`) in `MapPlan::new` and `found()`, and finite `View::Zoom`; make `zoom()` clamp `lat` to Web Mercator limits and handle non-finite inputs cleanly; guard zero `size` and non-finite `zoom`/`LatLon` in `spot()`.
- **Preservation:** All valid coordinates, zoom values, Mercator pin positions, and Geoapify URLs remain identical.
- **Write scope:** `crates/scaena-objects/src/map.rs`
- **Acceptance:** `MapPlan::new` rejects non-finite `size`, non-finite `View::Zoom`, and invalid `known`/`center`; `zoom()` always returns finite `1.0..=20.0`; `spot()` returns finite coordinates even when `size` contains `0`.

### `STAB-2` — `scaena-ffi::generate::Generating::call` silently truncates HTTP `status` via `as u16`

- **Kind:** `defect` · **Readiness:** `ready` · **Priority:** 3 · **Routing:** `fast` (checked `u16::try_from` parity with `chat.rs` and `mapAnswered`)
- **Where:** `crates/scaena-ffi/src/generate.rs:274` (`Generating::call`), `crates/scaena-ffi/src/generate.rs:708` (`looked`)
- **Problem:** `Generating::call` parses `status` via `args.get("status").and_then(Value::as_u64).unwrap_or(0) as u16`, silently truncating `65736` (`65536 + 200`) to `200 OK` and silently coercing negative/string statuses to `0`, unlike `chat.rs:64` and `mapAnswered` (`generate.rs:572`).
- **Desired outcome:** Validate any present non-null `status` with `u16::try_from`, returning an error when out of range or non-integer (keeping omitted/`null` `status` as `0` for network-unreachable semantics).
- **Preservation:** All valid HTTP statuses (`0..=65535`) and omitted/`null` status behavior stay unchanged.
- **Write scope:** `crates/scaena-ffi/src/generate.rs`, `crates/scaena-ffi/tests/generate.rs`
- **Acceptance:** Passing `status: 65736` or `status: -1` to `imageModelsRead` / `answer` / `looked` returns an error instead of wrapping to `200` or coercing to `0`.

## Reliability

No additional findings beyond Stability and Security.

## Security

### `SEC-1` — `checked_base` accepts control chars/whitespace, backslashes, empty HTTPS hosts with port, and overflowing localhost ports

- **Kind:** `defect` · **Readiness:** `ready` · **Priority:** 2 · **Routing:** `strong` (API key endpoint validation across `scaena-chat` and `scaena-narrato`)
- **Where:** `crates/scaena-chat/src/providers.rs:210-237` (`checked_base`), `crates/scaena-narrato/src/providers.rs:446-473` (`checked_base`)
- **Problem:** Both twin `checked_base` functions only trim outer whitespace and check `!host.is_empty() && !host.contains('@')` for `https://`, and `d.bytes().all(is_ascii_digit)` for `http://localhost:PORT`. They therefore accept URLs containing interior whitespace/control characters (`\r\n`, `\t`, spaces), backslashes (`https://evil.example\\foo`), empty hosts with a port (`https://:443`), and overflowing `u16` ports (`http://localhost:99999`).
- **Desired outcome:** Reject interior whitespace/control chars and backslashes, require a valid non-empty host (rejecting `:443` / empty brackets) for `https://`, and validate non-empty ports as `u16` (preserving `http://localhost:` from `tests/assistant/bases.json`) in both `scaena-chat` and `scaena-narrato`.
- **Preservation:** Every `good` and `bad` case in `tests/assistant/bases.json` preserves its exact verdict.
- **Write scope:** `crates/scaena-chat/src/providers.rs`, `crates/scaena-narrato/src/providers.rs`
- **Acceptance:** All `tests/assistant/bases.json` cases pass, and `https://api.example.com\r\nX: 1`, `https://evil.example\\foo`, `https://:443`, and `http://localhost:99999` are rejected by both crates' `checked_base`.

## Usability

No findings selected in this domain.

## Attractiveness / Sexiness

No findings selected in this domain.

---

## Coverage

Surveyed inline (~4 min of a 20-min budget): `crates/scaena-objects/src/{lib,map}.rs`, `crates/scaena-chat/src/{lib,prompt,providers,tools}.rs`, `crates/scaena-ffi/src/{lib,chat,generate}.rs`, `crates/scaena-generator/src/lib.rs`, `crates/scaena-wasm/src/lib.rs`, and `crates/scaena-narrato/src/providers.rs` (`checked_base` twin).

## Dropped during verification

- **`crates/scaena-chat/src/providers.rs` `http://localhost:`**: explicitly listed as a `good` case in `tests/assistant/bases.json`, so empty port after `:` is preserved rather than rejected.

## Needs design / Deferred

None selected.

## First move

**STAB-1.** Validate coordinates, zoom, and box size in `crates/scaena-objects/src/map.rs` so `MapPlan`, `zoom()`, and `spot()` never emit `NaN` URLs or divide by zero.
