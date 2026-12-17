# MIRROR-ORACLE kill-0 — KILL

Dose (idea #4, v9-ideas; roadmap lane 5): `MESH_B_ORACLE` — an offline-solved
Blue counter table against the recorded Red opener lines, replayed for free
(0 ms) whenever Red is byte-exact on script. Kill-0 bar (roadmap, verbatim):
**offline beam-64 vs recorded Red line, 9 site-forced openers — Blue @30 ≥ 35.0
in ≥ 8/9, else kill.** Live because PROT-BLOCK (lane 2) died first
(`lane-v9-protblock-KILL.md`, red@16 17.5 = control, zero delta).

Harness (NEW files only; `search.rs`/`lib.rs` untouched):
- `retaliator/src/mirror_oracle.rs` — recorded lines (move ids + text), the 9
  openers, the beam solver, and the runtime lookup `blue_counter()` (inert
  until a table is baked; with nothing baked it returns `None` everywhere).
  Carries frozen copies of the private `search.rs` @7663361 ranking/selection
  internals (`evaluate`, `ranked`, `selection_adjusted` semantics, helpers) —
  module documented, re-port on any engine-side change.
- `retaliator/examples/probe_mirror_oracle.rs` — the kill-0 probe (this run)
  + `ORACLE_BASELINE=1` harness check + `ORACLE_BEAM/ORACLE_BRANCH` width
  knobs for the robustness sweep.
- `retaliator/gate-logs/mirror-oracle-k0-*.log` — canonical logs (all reruns
  byte-identical modulo the wall-clock line).
- `scratch/games/` — the five recorded mirror game JSONs (evidence base),
  plus the wider v7/v8-era corpus used to survey the 9 site-forced openers
  (second commit, `cae45d6`).

Run: `cd retaliator && cargo run --release --example probe_mirror_oracle`
(~55 s, 2 cores; deterministic — identical output on rerun).

## Harness validation (baseline)

`ORACLE_BASELINE=1` replays the five recorded v7-era mirrors
(`16840108 21fc2945 b4462808 c20c750b c3c8cf5b`) to action 30 — reproduces the
idea's recorded "Blue @30 = 24–29 vs Red 37.3" **byte-exact**:

| game | opener | blue@30 | red@30 |
|---|---|---|---|
| 16840108 | 5589 | 24.0 | 37.2 |
| 21fc2945 | 1976 | 26.5 | 37.2 |
| b4462808 | 16419 | 28.9 | 37.2 |
| c20c750b | 4864 | 27.4 | 37.2 |
| c3c8cf5b | 3784 | 29.0 | 37.2 |

So the measurement point, Red's scripted line, and the engine replay are
exactly the recorded games. The solver models Blue with the deployed
valuation (frozen `ranked`/`selection_adjusted` semantics, `first=true` root
decisions, doom + fresh + patience terms), Red replays the recording while
legal, else the reply model's top pick (fallbacks counted).

## Results — primary line `mirror16` (16 recorded Red actions, 5/5 mirrors)

Recorded line: `P10-M8 M8-J10 J10-M13 M8-J11 M13-J11 M13-P11 M13-P10 P11-M8`
(= MESH_R) `S10-P7 P7-M8 S10-S13 P11-S13 M8-M5 M5-P7 P7-P4 P4-M5`.

Kill-0 at the spec'd beam-64 (all 9 openers, Red stayed on script in every
line, fb=0): **1/9 pass.** Only opener 1976 (`A10-C7`) reaches the bar
(blue@30 38.2; its beam also holds 42.9). All other openers cap at 19.5–34.9.

Width-robustness sweep (mirror16, same bar):

| beam | branch | pass | failing openers (best blue@30) |
|---|---|---|---|
| **64 (spec)** | 64 | **1/9** | 5589 24.2 · 16419 31.1 · 4864 28.7 · 3784 19.5 · 13528 28.0 · 896 24.0 · 1615 29.8 · 14253 34.9 |
| 128 | 128 | 6/9 | 5589 30.2 · 3784 34.5 · 1615 32.2 |
| 256 | 256 | 6/9 (different mix) | 5589 34.5 · 3784 27.2 · 14253 32.0 |

Pooled best across widths: **7/9** (5589 and 3784 never clear 35). Under no
measured configuration — spec'd or widened, per-width or pooled — does any
reach **8/9**. Red's script holds 37.2 @30 regardless.

## Robustness lines (same bar, beam-64)

| line | recorded (own actions) | pass | note |
|---|---|---|---|
| `vladnet13` | P10-S13 S13-S10 S13-P11 P10-S7 S10-S7 S7-P9 P10-M13 M13-P11 P10-M7 P9-M7 M13-O10 O10-M7 M7-P4 | 1/9 | only 1976 (43.2); Red fb=2 @ totals 29-30 (recording ends at 13) |
| `gb13` | P10-O12 P10-N13 O12-M15 N13-L16 M15-K18 L16-J19 K18-J19 P10-N7 P10-O8 O8-M5 N7-L4 M5-K2 L4-J1 | 1/9 | only 1976 (43.2); red@30 = 6.0 — GB's own book banks nothing by 30 |

Blue's plan is effectively opener-keyed and line-insensitive: Red's scripted
corner never touches Blue's, so the same opener solves to near-identical plans
across all three lines.

## Verdict: KILL

1. The spec'd kill-0 fails decisively: **1/9 vs the 8/9 bar** at beam-64.
2. Not a width artifact in the forgiving direction: beam-128 and beam-256
   reach only 6/9 (pooled ceiling 7/9), still below the bar. The idea's bar
   is unreachable by this solver family at any measured width.
3. The reachable ceiling is opener-bound: the site-forced action-1 constrains
   Blue's wall backbone. `A10-C7` (1976) unlocks 38–45 area; `D10-B9` (5589)
   and `D10-G8` (3784) cap at ~34.5 no matter how wide the search. A dose
   table would deliver +9..+16 area @30 on at most 7/9 of openers — and the
   recorded mirrors show 5/5 openers landing 24–29 today.

## What survives (for the next lane, not this dose)

- **Breaking beats building vs the script.** At wider beams the best
  adjusted lines against the recorded Red are often CUT lines: opener 3784
  reaches red@30 = 19.0 (fb=3 — the script falls apart), 16419/14253 pop Red
  to 24.0. The @30-area bar scores only Blue's own area, so these lines
  "fail" while plausibly winning the game. A Blue-vs-mirror dose priced on
  script destruction (destroyed-area credit, not Blue@30) is unmeasured
  territory; nobody has built it.
- The frozen solver + recorded lines in `mirror_oracle.rs` are reusable for
  any mirror-scope census; `blue_counter()` stays inert (nothing baked).

Do not build `MESH_B_ORACLE`. Per the v9 queue, the Blue chair now has no
live dose from items 2 (PROT-BLOCK, killed) and 5 (this, killed);
REINFORCE-LINES (item 4, needs its own kill-0 first) is the remaining
unbuilded Blue-side item.
