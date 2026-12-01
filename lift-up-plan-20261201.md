# Lift-Up Plan: Scaena (2026-12-01, Round 1)

> Baseline: `main`@`78ca9d96b157c0d4f92baebcc30e7b3eda85bd90` (2026-11-30, after PR #1363); branch `welshofer-lift-up-audit-20261124` (synced to `origin/main`, clean tree).
> Platform: mixed — Rust core (`crates/`), web (`web/`), Mac/iPad (`apps/`). Round 1 survey scope: `scaena-sources/src/{pdf,fetch,github,sec}.rs` and `scaena-narrato/src/{outline,containment,notes,research,look,fit,beats,providers}.rs`. Excludes all prior plans (`20261031` through `20261130-2`, including Deferred lists) and open PRs (#421–#1359).
> Deadline: 20 minutes from 2026-12-01T05:14:07Z (instruction-only timing; completed at 05:17Z, ~3 min).
> Model catalog checked: 2026-12-01 UTC via `https://developers.openai.com/api/docs/guides/latest-model` — `gpt-6.2-astra` and `gpt-6.2-sol` are latest.
> Survey routing: active owner `gemini-4-neon` (user-selected session model; no autonomous workers launched because host lacks task cancellation).
> Attractiveness anchor: Keynote and native Apple macOS/iOS 26 Liquid Glass chrome; no new item selected this run.
> Selected: 4; ready: 4; needs-design: 0; deferred: 0. Contract and raw evidence: `~/.copilot/session-state/66c9c28e-da9c-4f3b-a2c7-f3a81d1c98ad/files/lift-up-plan-20261201.json` and `evidence-20261201/`, validated with `plan_contract.py --check-sources`.

## Performance

No new item selected outside prior plans.

## Functionality

No new item selected outside prior plans.

## Stability

### STAB-1. PDF ToUnicode CMap empty key causes infinite loop / OOM in `File::show`, and text bound is unchecked during string expansion
**Kind / readiness:** defect / ready
**Location:** `crates/scaena-sources/src/pdf.rs:635-658` (`File::show`) and `:1295-1326` (`cmap`)
**Evidence:** `cmap()` inserts `code.clone()` for `beginbfchar` entries without requiring `!code.is_empty()`. An entry `<> <0041>` places width `0` in `widths`; `File::show` loops `while at < raw.len()`, matches `raw.get(at..at + 0)`, pushes `"A"`, executes `at += 0`, and loops forever until OOM without ever reaching `if self.out.len() > self.bounds.text` (line 654). Even with non-empty keys, expanding one `Tj` string can exceed `bounds.text` by gigabytes before the post-loop check runs; `bfrange` `Array` also delays `codes.len() > most` until the whole array is inserted.
**Do / why:** Reject/skip empty keys in `bfchar` (`!code.is_empty()`), guard `width > 0` in `File::show`, enforce `self.out.len() > self.bounds.text` inside both `Encoded` and `Mapped` loops in `File::show`, and enforce `codes.len() > most` inside `bfrange`'s `Array` loop. Eliminates a trivial infinite-loop/OOM DoS on untrusted PDF sources in CLI, Mac/iPad, and browser WASM generator.
**Acceptance:** Synthetic PDFs with (a) `beginbfchar <> <0041> endbfchar` + `(x) Tj`, (b) a 1-byte CMap mapping expanding past `bounds.text` in one `Tj`, and (c) a `bfrange` array exceeding `bounds.codes` all terminate promptly within bounds. Verification: `cargo test -p scaena-sources --features pdf --locked` + `wasm32` clippy. Negative control: baseline hangs indefinitely in `File::show` (`at += 0`) on case (a).
**Preserve / non-goals:** Existing PDF extraction tests (`chrome.pdf`, `latex.pdf`, `objstm.pdf`) and valid 1..4-byte CMap mappings produce identical output. Non-goals: new PDF filters or changing `BOUNDS`.
**Write scope / dependencies / priority:** `crates/scaena-sources/src/pdf.rs`; none; 1.
**Suggested implementation tier / reason:** strong; untrusted PDF parser DoS/OOM bounds across native and `wasm32`.
**Effort / impact:** S / L

### STAB-2. `outline::counted` overflows `usize` when user or agent outline JSON supplies huge beat slide counts
**Kind / readiness:** defect / ready
**Location:** `crates/scaena-narrato/src/outline.rs:305-340`, `outline::counted`
**Evidence:** Line 313 runs `let sum: usize = counts.iter().sum();` and line 327 runs `order.iter().cycle().take(n * goal)` without saturating/checked arithmetic. Outline JSON from `--from-outline` or MCP `deck_generate` with `[usize::MAX, 1]` panics immediately in debug builds (and wraps in release).
**Do / why:** Sum `counts` with `saturating_add` (computing exact `f64` weights safely from `counts` directly) and cap the remainder loop by `goal.saturating_sub(total)` instead of `n * goal`.
**Acceptance:** `counted(&[usize::MAX, 1], 8, (5, Some(10)))` and `counted(&[usize::MAX, usize::MAX], 8, (5, Some(10)))` return valid positive allocations summing to 10 without panicking, while all existing `outline` tests stay identical. Verification: `cargo test -p scaena-narrato --locked` + `wasm32` clippy. Negative control: baseline panics with `attempt to add with overflow`.
**Preserve / non-goals:** Exact existing beat slide allocations for all normal inputs. Non-goals: changing `Beat` schema or Narrato prompts.
**Write scope / dependencies / priority:** `crates/scaena-narrato/src/outline.rs`; none; 3.
**Suggested implementation tier / reason:** fast; small integer overflow fix with direct unit tests.
**Effort / impact:** S / M

### STAB-3. `github::unpack` uses unchecked `u64`-to-`usize` tar size casts and arithmetic that truncate or overflow on 32-bit `wasm32`
**Kind / readiness:** defect / ready
**Location:** `crates/scaena-sources/src/github.rs:250-280`, `github::unpack`
**Evidence:** Lines 257, 261, and 274 cast `size as usize` and compute `body + (size as usize).div_ceil(512) * 512` and `kept + size as usize` without checked conversion/arithmetic; on 32-bit `wasm32`, `0o40000000000` truncates to 0 and `0o37777777777` overflows.
**Do / why:** Use `usize::try_from(size)`, `checked_next_multiple_of(512)`, `checked_add`, and `saturating_add`, returning `ArchiveError` on overflow.
**Acceptance:** Oversized tar entry headers return `Err(ArchiveError)` cleanly without truncation or overflow. Verification: `cargo test -p scaena-sources --locked` + `wasm32` clippy.
**Preserve / non-goals:** All existing `github::unpack` behavior and constants unchanged.
**Write scope / dependencies / priority:** `crates/scaena-sources/src/github.rs`; none; 4.
**Suggested implementation tier / reason:** fast; small checked arithmetic hardening.
**Effort / impact:** S / M

## Reliability

No new item selected outside prior plans.

## Security

### SEC-1. Web source URL validator allows bracketed IPv6 zone-ID bypass, omits reserved IPv6 ranges, and breaks relative redirects containing `://`
**Kind / readiness:** defect / ready
**Location:** `crates/scaena-sources/src/fetch.rs:136-226`, `fetch::public`, `fetch::reached`, `fetch::redirected`
**Evidence:** `public()` strips `[` and splits on `]`, then if `host.parse::<IpAddr>()` fails, falls through to the domain check — allowing `https://[fe80::1%25en0.local]/` (`host.contains('.')` is true). `reached(IpAddr::V6)` omits RFC 2765 IPv4-translated (`::ffff:0:0/96`), RFC 6666 discard (`100::/64`), Teredo (`2001::/32`), benchmarking (`2001:2::/48`), ORCHID (`2001:10::/28`, `2001:20::/28`), and RFC 9637 documentation (`3fff::/20`). `redirected()` checks `location.contains("://")`, breaking valid relative redirects like `/login?next=https://example.com/doc`, mishandles `?query`/`#frag` relative redirects, and does not reject backslash-prefixed locations (`\\127.0.0.1`, `/\127.0.0.1`).
**Do / why:** Require bracketed `[...]` authorities in `public()` to close cleanly (optional `:port` only) and parse strictly as `Ipv6Addr` passing `reached()`; expand `reached(IpAddr::V6)` to block those reserved/tunnelled IPv6 ranges; and in `redirected()`, detect absolute URLs strictly by valid RFC 3986 scheme prefix before `://`, resolve `?query`/`#frag` against the current path, and reject backslash-prefixed locations.
**Acceptance:** Bracketed zone-ID/malformed IPv6 URLs and reserved IPv6 addresses are rejected; relative redirects containing `://` in query parameters resolve cleanly against the origin; backslash-prefixed redirects are rejected. Verification: `cargo test -p scaena-sources --locked` + native/`wasm32` clippy. Negative control: baseline returns `Ok(())` for `https://[fe80::1%25en0.local]/`, `true` for `::ffff:0:127.0.0.1`, and `Err` for `/login?next=https://example.com/b`.
**Preserve / non-goals:** All existing `fetch` tests and valid public URLs/redirects pass unchanged. Non-goal: Swift `GeneratorReply.reached` (audited in a later round).
**Write scope / dependencies / priority:** `crates/scaena-sources/src/fetch.rs`; none; 2.
**Suggested implementation tier / reason:** strong; SSRF URL/IP boundary logic.
**Effort / impact:** S / L

## Usability

No new item selected outside prior plans.

## Attractiveness / Sexiness

No new item selected outside prior plans.

## Coverage

Surveyed inline (~3 min of a 20-min budget): `scaena-sources/src/{pdf,fetch,github,sec}.rs` and `scaena-narrato/src/{outline,containment,notes,research,look,fit,beats,providers}.rs`. Remaining unaudited domains are scheduled across Rounds 2–10.

## Dropped during verification

- **`scaena-narrato/src/containment.rs:87` `Marker::Heading` `from = at + 1`**: scans forward linearly on each `"###"` occurrence; does not re-scan earlier bytes.
- **`scaena-narrato/src/research.rs:456` `links()`**: advances `rest = &target[end..]` strictly past each `[`, linear in input length.

## Needs design / Deferred

None selected.

## First move

**STAB-1.** A 30-byte crafted PDF CMap (`beginbfchar <> <0041> endbfchar`) puts `File::show` into an infinite loop (`at += 0`) until OOM before any text bound runs, and a single `Tj` string can expand unboundedly past `bounds.text`. Zero prerequisites and fast local Rust + `wasm32` tests.

## Burn-Down Checkpoints & Final Manifest (Round 1 Batch 1, 2026-12-01)

- **Run ledger:** `~/.copilot/session-state/66c9c28e-da9c-4f3b-a2c7-f3a81d1c98ad/files/run-20261201.json` (`run_id`: `ca71d2c4-1c38-40af-bfdd-90de8b38df74`)
- **Mode & grant:** `bounded` (60 min total, 30 min/item, 3 items/batch, 2 reworks/item, 800 changed source lines/item, 10 min checkpoints); owner/executor `gemini-4-neon`; independent reviewer `gpt-6.2-astra`. Edit, publish, and merge authorized; deploy not requested.
- **Outcome (incomplete — 0 code items merged, 3 blocked at 2/2 reworks, 1 planned):** All three Batch 1 items were verified with negative controls and passed local Rust + `wasm32` checks, but each hit the 2-rework ceiling under independent review (`gpt-6.2-astra`); WIP commits are preserved under `refs/wip/lift-up-20261201-*` and excluded from `main`. Only the audit plan and manifest land in this PR.

| Item | Status | Executor | Reviewer | Reworks | WIP Ref | Notes |
| --- | --- | --- | --- | --- | --- | --- |
| `STAB-1` | blocked | `gemini-4-neon` | `gpt-6.2-astra` (changes requested r1, r2) | 2 / 2 | `refs/wip/lift-up-20261201-STAB-1` (`8a4859a88`) | Negative control confirmed empty CMap key stored; rework 1 addressed separator bounds + incremental array consumption; rework 2 fixed pre-loop scalar check + nested array position skipping (passes 52+7 tests), blocked on 2nd rejection. |
| `SEC-1` | blocked | `gemini-4-neon` | `gpt-6.2-astra` (changes requested r1, r2) | 2 / 2 | `refs/wip/lift-up-20261201-SEC-1` (`d3dcac9ca`) | Negative control confirmed `https://[fe80::1%25en0.local]/a` bypassed `public()`; review 2 flagged `normalize_ref_path` dropping empty segments in `/files//../part`. |
| `STAB-2` | blocked | `gemini-4-neon` | `gpt-6.2-astra` (changes requested r1, r2) | 2 / 2 | `refs/wip/lift-up-20261201-STAB-2` (`808382183`) | Negative control confirmed overflow panic on `[usize::MAX, 1]`; review 2 noted pure `u128` tie-break shifted ordinary `[2, 2, 8]` from `[2, 1, 7]` to `[2, 2, 6]` vs `f64` baseline. |
| `STAB-3` | planned | — | — | 0 | — | Outside Batch 1's 3-item cap. |

