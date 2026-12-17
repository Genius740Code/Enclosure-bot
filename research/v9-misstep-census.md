# v9 MISSTEP lane: Elo-positive miss census — KILL (2026-12-17)

**Lane:** MISSTEP (v9 Elo hunt, retry after the glm-5.3 lane died at the gateway with
zero work). **Base:** master `80ee2e2`, branch `lane-v9-misstep`. **Question:** find
positions where the shipped v8 pick was a mistake a better legal move avoids —
c-autopsy style, extended with counterfactual replay — and dose one pattern.

**Corpus:** 46 local games (`chall-*`/`R-chall-*.moves.json`, old JS bot) + the 12 v8
validation rival JSONs (GB/VladNet/AngelWASM 0-12, `lane-v8-autopsy` `12073d2`, copied
to `research/games-ref/` — the games-ref on `lane-v9-angel` held only 4 of 12; fixed
here). 58 games replayed, 0 replay deaths, 0 skipped. us=Blue 713+186, us=Red 690+180
turn starts (n>=8 both colors ✓).

**Method** (probe `retaliator/examples/misstep_census.rs`, read-only, new file; frozen
fork of `search.rs` @ master verbatim — OFF-identity 0 mismatches / 377 checked):

- Per our turn start: fresh-enemy-close context (their previous turn banked
  >= 5.0 area), best legal cut scan, v8 pick at fixed 4096 budget (never
  `analyze_timed`), dose pick (fork + FRESH_CLOSE_CUT bonus W=1.0 × hz).
- Counterfactual replay at every MISS: recorded continuation vs the doctrine cut
  (max destroyed, tiebreak move index) and vs the dosed pick; enemy-net swing in the
  4-our-action window + final margin (flips counted only when both lines finish).
- SWING-EXPOSED sweep (rival games only — there the recorded pick IS v8's site
  pick): swing >= 8.0 in-window; test all of v8's own top-8 alternatives.

## 1. FRESH-CUT-MISS (c-autopsy §2 #6(a): "cut improvised enemy closes within 1 turn")

| bucket | starts | applicable | MISS | miss % of applicable | dose flipped onto cut | cf outcome flips | doctrine-ceiling flips | swing avoided |
|---|---|---|---|---|---|---|---|---|
| corpus us=Blue | 713 | 7 | 3 | 42.9% | 2 | 0/1 | 0/0 | 0 |
| corpus us=Red | 690 | 10 | 0 | 0.0% | 0 | — | — | — |
| rival us=Blue | 186 | 29 | 5 | 17.2% | 2 | 0/3 | 0/1 | 0 |
| rival us=Red | 180 | 32 | 4 | 12.5% | 2 | 0/3 | 0/1 | 0 |
| **total** | **1769** | **78** | **12** | **15.4%** | **6/12** | **0/7** | **0/2** | **0** |

Frequency bar: PASSES (12.5–42.9% of applicable; v8 already takes the qualifying cut
at 66/78 = 85% of applicable starts). Flip bar: **FAILS 0-for-12** — and the
direction is negative. Log (`retaliator/gate-logs/misstep-census.log`), the
measurable windows:

- `v8_d8dbb0e5` a99 (Blue vs GB): recorded swing2 **−32.0** (we net-banked 32) vs
  cut line **−7.1** — the doctrine cut forfeits **24.9 area** of our own banking.
- `v8_82aa8c12` a65 (Red vs Angel): rec −12.6 vs cut −7.2 (cut costs 5.4).
- `R-chall-neck` a55: rec −7.0 vs cut −5.2 (costs 1.8).
- Where the cut did nothing (e.g. `v8_2487d95a` a109: rec = cf = −18.9, `v8_abe514b7`
  a59: −17.9 = −17.9) the swing came from elsewhere; 4 cf lines died early (the
  enemy's recorded reply turns illegal once the close is cut) — none profitable.
- Outcome flips: **0/7** dose-cut cf lines, **0/2** doctrine-ceiling lines.

**The 12 misses are correct refusals, not mistakes.** The enemy's follow-up damage
does not depend on the fresh close; cutting it spends our banking tempo. The corpus's
positive example (a60 `2ae426c3`, one instance, where v8 also cuts) does not
generalize — the doctrine fails its own flip bar at 58-game scale. This is the
CUT-YIELD lesson a second time: pick-level flips (6/12 = 50%) with zero
outcome-level support.

**KILL.** No dose. (The inverse — a fresh-close-cut *penalty* — is CUT-YIELD
territory, KILLed; not relitigated.)

## 2. SWING-EXPOSED picks (the brief's primary MISTAKE flag)

| bucket | starts | swing >= 8.0 in-window | >=1 top-8 alternative avoids (>=5.0) | outcome flips |
|---|---|---|---|---|
| rival us=Blue | 186 | 11 | **0** | 0 |
| rival us=Red | 180 | 10 | **0** | 0 |

21/366 = 5.7% of rival turn starts take a big swing within 4 of our actions, and
**not one of v8's own top-8 alternatives** (576 counterfactual lines tested) reduces
any of them by >= 5.0 — the swings are structural (rival cuts/banks land regardless
of our single pick). Frequency < 10% AND avoidance 0%: both bars fail. There is no
pick-level mistake here to dose; fixing this class would require shape/eval work
(REINFORCE/eval territory — its own lane, not a misstep dose).

**KILL.**

## 3. What the census adds to the record

1. **FRESH-CUT doctrine measured dead** at 58-game scale (was: one annotated
   example in c-autopsy §2 #6(a)). Add to the do-not-hunt list alongside
   small-loop addiction / dead moves / wall-ignore.
2. **v8's fresh-close-cut compliance is already 85%** (66/78 applicable starts) —
   the reply model + full-horizon selection pricing leaves nothing here.
3. **Swing exposure is not a selection problem**: 0/576 single-action alternatives
   avoid the big windows. Any future attack must be structural (shape), not
   pick-level.
4. Infra: `misstep_census.rs` (frozen-fork OFF-identity harness + counterfactual
   replay + swing sweep) is reusable for the next candidate pattern without new
   machinery. OFF-identity evidence: 0/377 picks differ from the library search.

## 4. Reproduce

```bash
cd retaliator
cargo run --release --example misstep_census -- /home/genius74o/game
# logs: gate-logs/misstep-census.log (12 MISS lines), gate-logs/misstep-census-stdout.log
```

Rival JSONs: `research/games-ref/v8_*.json` (12, full set from `lane-v8-autopsy`).
Corpus: the 46 gitignored local games at the main checkout (unchanged).

— Lane MISSTEP (v9), 2026-12-17. No `src/` changes; no dose; kill-0 rows above.
