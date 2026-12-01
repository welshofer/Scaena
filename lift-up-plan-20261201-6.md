# Lift-Up Plan — 2026-12-01 (Round 6)

- **Repository:** `/Users/welshofer/Developer/copilot-worktrees/welshofer_Scaena/welshofer-psychic-adventure` (`welshofer/Scaena`)
- **Baseline:** `main` @ `87c11f69ef1782ff9f79cf441d6d1afb98ec2192` (clean worktree)
- **Domain:** `crates/scaena-store/src/`, `crates/scaena-session/src/`, `crates/scaena-mcp/src/`, `crates/scaena-serve/src/`, `crates/scaena-cli/src/`
- **Excluded:** All items in `lift-up-plan-20261031.md` through `lift-up-plan-20261201-5.md` (including zip bounds and `deck_generate` bundle lock).
- **Model provenance:** Owner/surveyor `gemini-4-neon` (inline read-only survey; host lacks task cancellation; OpenAI catalog refreshed `2026-12-01 UTC`).
- **Timing:** Instruction-only 20-minute survey budget; completed in ~4 minutes.
- **JSON contract:** `<session_files>/lift-up-plan-20261201-6.json` (validated via `plan_contract.py --check-sources`).

---

## Performance

No findings selected in this domain.

## Functionality

No findings selected in this domain.

## Stability

### `STAB-1` — `Session::shading` and `shader_rows` allocate shader pixel buffers without enforcing `MAX_PIXELS`

- **Kind:** `defect` · **Readiness:** `ready` · **Priority:** 3 · **Routing:** `strong` (WASM/native OOM & `usize` overflow prevention)
- **Where:** `crates/scaena-session/src/lib.rs:2872-2885` (`Session::shading`), `crates/scaena-session/src/lib.rs:2942-2951` (`shader_rows`)
- **Problem:** `Session::shading` calls `scaena_paint::shader_specs(&dl, scale)?` (which only validates `u16::MAX` per side, not `MAX_PIXELS`) and immediately allocates `vec![0; w as usize * h as usize * 4]` for every shader op before `shaded()` ever checks `MAX_PIXELS`. Likewise, `shader_rows` allocates `vec![0; rows as usize * w as usize * 4]` from serialized `Spec` bytes without checking `MAX_PIXELS`. An oversized width (e.g. `10000` on 16:9 -> 56.25 MP, or `65535` -> 17 GB) OOMs or overflows 32-bit `usize` in the browser WASM worker.
- **Desired outcome:** Enforce `scaena_paint::MAX_PIXELS` on the target raster size and shader boxes in `Session::shading` (returning `PaintError::Size` / `Error::Shading` before allocating) and on shader row buffers in `shader_rows`.
- **Preservation:** All normal shader frames within `MAX_PIXELS` behave byte-for-byte identically.
- **Write scope:** `crates/scaena-session/src/lib.rs`
- **Acceptance:** `Session::shading` at `width = 10000` on a 16:9 slide and `shader_rows` on a `Spec` whose bbox exceeds `MAX_PIXELS` return `Err(...)` without allocating oversized buffers; normal widths stay green.

## Reliability

No additional findings beyond Security and Stability.

## Security

### `SEC-1` — `scaena-cli::sources` leaks credentials when `origin()` is `None` (`None == None`) and accepts empty DNS results

- **Kind:** `defect` · **Readiness:** `ready` · **Priority:** 1 · **Routing:** `strong` (redirect credential stripping + SSRF DNS resolution check)
- **Where:** `crates/scaena-cli/src/sources.rs:64-78` (`resolves_public`), `crates/scaena-cli/src/sources.rs:146-164` (`carried`, `origin`)
- **Problem:**
  1. `carried(from, to, headers)` checks `if origin(from) == origin(to)`. When both `origin(from)` and `origin(to)` return `None` (e.g. invalid port or relative/malformed URL), `None == None` evaluates to `true`, forwarding `Authorization`, `Proxy-Authorization`, and `Cookie` headers unchanged.
  2. `origin()` falls back to `authority.clone()` with trailing `:` intact on empty ports (`https://example.com:/`) and assigns port `80` to arbitrary non-HTTP schemes.
  3. `resolves_public()` returns `Ok(())` when `lookup` returns an empty address list instead of refusing an unresolvable host.
- **Desired outcome:** Require `Some(a) == Some(b)` in `carried()`; restrict `origin()` to `http`/`https` schemes and normalize empty `:` ports properly; refuse `found.is_empty()` in `resolves_public()`.
- **Preservation:** Same-origin HTTPS/HTTP redirects keep headers; cross-origin redirects strip credentials; valid public IP/host resolution succeeds.
- **Write scope:** `crates/scaena-cli/src/sources.rs`
- **Acceptance:** `carried()` strips `Authorization`, `Proxy-Authorization`, and `Cookie` whenever either URL has `origin() == None`; `resolves_public()` rejects a `lookup` returning `Ok(vec![])`.

### `SEC-2` — `scaena-serve` reads `deck.scn` and allows writes over symlinks targeting outside the bundle

- **Kind:** `defect` · **Readiness:** `ready` · **Priority:** 2 · **Routing:** `strong` (symlink confinement parity with `scaena-store`)
- **Where:** `crates/scaena-serve/src/watch.rs:120-136` (`Shared::start`), `crates/scaena-serve/src/watch.rs:195-210` (`Shared::writable`), `crates/scaena-serve/src/watch.rs:250-290` (`Shared::tick`, `Shared::compile`)
- **Problem:** Scaena's invariant is that a symlink inside a bundle pointing outside it is neither read, written, nor walked. While `Shared::existing` and `walk()` enforce this, `Shared::start` and `Shared::tick` read `self.root.join(SOURCE)` via raw `std::fs::read` (loading an external symlink target into `state.source` and reporting `source: true`), `Shared::writable` accepts a leaf symlink targeting outside the bundle, and `Shared::compile` reads/writes `self.root.join(DECK)` without checking symlink confinement.
- **Desired outcome:** Read `deck.scn` through `self.existing(SOURCE)` in `start()` and `tick()`; refuse external leaf symlinks in `Shared::writable()` and before compiling into `deck.json` in `Shared::compile()`.
- **Preservation:** Normal bundle files, in-bundle symlinks, live `deck.scn` compilation, and browser `PUT`/`DELETE` saves work identically.
- **Write scope:** `crates/scaena-serve/src/watch.rs`
- **Acceptance:** A bundle containing `deck.scn -> /outside/secret` is not read by `start()`/`tick()` (`status()["source"] == false`), and `Shared::write` refuses a leaf symlink pointing outside the bundle.

## Usability

No findings selected in this domain.

## Attractiveness / Sexiness

No findings selected in this domain.

---

## Coverage

Surveyed inline (~4 min of a 20-min budget): `crates/scaena-cli/src/sources.rs`, `crates/scaena-serve/src/{lib,watch}.rs`, `crates/scaena-store/src/{lib,save}.rs`, `crates/scaena-mcp/src/{lib,maps}.rs`, `crates/scaena-session/src/{lib,movie,formats,data,making,editor}.rs`.

## Dropped during verification

- **`crates/scaena-serve/src/watch.rs:351` (`walk` `entry.metadata()`)**: Rust's `DirEntry::metadata` uses `lstat` and does not traverse symlinks, so `meta.is_dir()` and `meta.is_file()` are already `false` on symlinks.
- **`crates/scaena-mcp/src/lib.rs:285` (`Scaena::held`)**: Already canonicalizes existing ancestors and rejects `..` and hidden directories below root.

## Needs design / Deferred

None selected.

## First move

**SEC-1.** Fix `carried()` `None == None` credential forwarding, `origin()` empty-port/scheme parsing, and `resolves_public()` empty-DNS acceptance in `crates/scaena-cli/src/sources.rs`.
