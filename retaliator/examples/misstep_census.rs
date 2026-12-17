//! misstep_census — v9 MISSTEP lane: Elo-positive miss hunt (kill-0 census).
//!
//! Question: where does the shipped v8 search pick a move that a better legal
//! move beats, and can that be turned into ONE dosable term? Doctrine base:
//! research/c-autopsy.md §2 #6(a) — "cut improvised enemy closes within 1
//! turn" (the a60 `2ae426c3` cut stuck and v8 plays it when it sees it) —
//! never dosed, not on any KILLed list.
//!
//! Pattern (FRESH-CUT-MISS): at one of our turn starts, the enemy's previous
//! turn banked a close (their area rose >= FRESH_CLOSE_DELTA), a legal break
//! destroying >= FRESH_CUT_MIN of their area exists right now, and the v8
//! pick destroys < FRESH_CUT_MIN. Counterfactual replay: play the best legal
//! doctrine cut instead, then continue the recorded moves; measure the enemy
//! swing inside the 4-our-action window and the final margin.
//!
//! Dose-flip census: the candidate dose (FRESH_CLOSE_CUT bonus, one term,
//! frozen fork of search.rs @ master 80ee2e2) — at every our turn start,
//! does the dosed search pick a qualifying cut where v8 did not?
//!
//! Second MISTAKE flag (SWING-EXPOSED, rival v8 games only — there the
//! recorded pick IS the shipped bot's): a big enemy swing lands within the
//! 4-our-action window of our pick; does any of v8's own top-K alternatives
//! avoid it (and flip the outcome)?
//!
//! Method: replays the 46-game local corpus + the 12 v8 validation rival
//! JSONs (site format) through fixed node budgets (4096, WIDTH=8) — never
//! analyze_timed. Deterministic tiebreaks by move index everywhere.
//! Read-only: no src edits.
//!
//! Usage: cargo run --release --example misstep_census -- [corpus dir] [rival dir]

use meridian_engine::{Game, Move, MoveKind, Outcome, Player, Point, Position};
use retaliator::search::{analyze_with_avoid, evaluate};
use std::cmp::Reverse;

// ==== Frozen constants (values verbatim from retaliator/src/search.rs @ master 80ee2e2) ====
const MOVE_BUDGET: usize = 4096;
const SMALLEST_BUDGET: usize = 16;
const WIDTH: usize = 8;
const HORIZON: f64 = 12.0;
const HORIZON_WEIGHT: f64 = 0.5;
const CONTACT_PENALTY: f64 = 1.0;
const DEADWOOD_PENALTY: f64 = 2.0;
const DEADWOOD_ENEMY_DIST: i8 = 3;
const CUT_RADIUS: i8 = 3;
const REBUILD_PENALTY: f64 = 3.0;
const FRESH_RADIUS: i8 = 2;
const FRESH_PENALTY: f64 = 1.5;
const IDLE_ROOM: f64 = 0.5;
const IDLE_ENEMY_DIST: i8 = 3;
const IDLE_PENALTY: f64 = 2.0;
const FIGHT_DIST: i8 = 4;
const FIGHT_HEAT: usize = 10;
const REMOTE_DIST: i8 = 5;
const REMOTE_BONUS: f64 = 1.0;
const DENSE_DIST: i8 = 1;
const DENSE_COUNT: u32 = 2;
const DENSE_BONUS: f64 = 1.0;
const DOOM_W: f64 = 1.0;
const DOOM_TAIL_W: f64 = 0.5;
const PATIENCE_MAX_GAIN: f64 = 2.0;
const PATIENCE_WINDOW: u8 = 12;
const PATIENCE_PENALTY: f64 = 2.0;

// ==== The dose (candidate, eventual toggle default-OFF): FRESH-CLOSE-CUT ====
/// A cut only qualifies when it destroys at least this much enemy area
/// (c-autopsy doctrine #6(a): "legal >=5 cut").
const FRESH_CUT_MIN: f64 = 5.0;
/// The close must have been banked by the enemy's PREVIOUS turn ("within 1 turn").
const FRESH_CLOSE_DELTA: f64 = 5.0;
/// The one dose term: bonus for a qualifying cut while a fresh enemy close
/// stands. Flat x hz, same shape as every other first-action term.
const FRESH_CLOSE_CUT_W: f64 = 1.0;

// ==== SWING-EXPOSED sweep (second MISTAKE flag, rival games only) ====
/// Big enemy swing against us inside the 4-our-action window.
const SWING_BIG: f64 = 8.0;
/// An alternative "avoids" the swing when it cuts it by at least this much.
const SWING_AVOIDED: f64 = 5.0;
/// Alternatives tested per swing-exposed pick (v8's own ranked shortlist).
const SWING_TOPK: usize = 8;

// ==== Frozen verbatim search.rs @ master 80ee2e2 (ranked and friends are private) ====

fn horizon_extension(before: &Position, end: &Position, mover: Player) -> f64 {
    let gained = (end.area(mover).to_f64() - before.area(mover).to_f64()).max(0.0);
    let destroyed =
        (before.area(mover.opponent()).to_f64() - end.area(mover.opponent()).to_f64()).max(0.0);
    let events = f64::from(end.scoring_events_left());
    (gained + destroyed) * (events - events.min(HORIZON)) * HORIZON_WEIGHT
}

fn max_pop(pos: &Position, victim: Player) -> f64 {
    let held = pos.area(victim).to_f64();
    let mut worst: f64 = 0.0;
    for mv in pos.legal_moves().iter() {
        let mut next = pos.clone();
        next.apply_unchecked(mv);
        worst = worst.max(held - next.area(victim).to_f64());
    }
    worst.max(0.0)
}

fn value(position: &Position) -> f64 {
    let drawn = matches!(position.outcome_given(&position.legal_moves()), Some(Outcome::Draw(_)));
    if drawn { 0.0 } else { evaluate(position) }
}

struct Ranked {
    mv: Move,
    after: Position,
    value: f64,
    priority: f64,
    destroyed: f64,
}

/// FROZEN `ranked` @ master with two additions: the `destroyed` enemy-area
/// column, and — only when `dose` is true and the position had a fresh enemy
/// close (`fresh`) — the FRESH_CLOSE_CUT bonus on qualifying cuts.
fn ranked_ex(
    position: &Position,
    budget: usize,
    first: bool,
    avoid: &[Point],
    fresh: bool,
    dose: bool,
) -> Vec<(Move, Position, f64, f64, f64)> {
    let mover = position.to_move();
    let opp = mover.opponent();
    let room_before = room(position, mover);
    let heat = fight_heat(position, mover, opp);
    let mut moves: Vec<Move> =
        position.legal_moves().iter().filter(|&mv| !repeats_a_connection(position, mv)).collect();
    moves.sort_by_key(|mv| (Reverse(length(*mv)), mv.index()));

    let mut tried: Vec<Ranked> = moves
        .into_iter()
        .take(budget)
        .map(|mv| {
            let mut after = position.clone();
            let outcome = after.apply_unchecked(mv);
            let value = value(&after);
            let mut priority = sign(mover) * value;
            if first && after.to_move() == mover && !after.is_finished() {
                priority += loop_bonus(position, mv, &after, room_before);
            }
            priority += horizon_extension(position, &after, mover);
            let target = mv.target().expect("legal moves end on the board");
            let own_gain = after.area(mover).to_f64() - position.area(mover).to_f64();
            let destroyed = position.area(opp).to_f64() - after.area(opp).to_f64();
            let hz = f64::from(position.scoring_events_left()).min(HORIZON);
            if first {
                if dose && fresh && outcome.broken.is_some() && destroyed >= FRESH_CUT_MIN {
                    priority += FRESH_CLOSE_CUT_W * hz;
                }
                if heat >= FIGHT_HEAT
                    && outcome.broken.is_none()
                    && !near_enemy_node(position, opp, target, REMOTE_DIST)
                {
                    priority += REMOTE_BONUS * hz;
                }
                if outcome.broken.is_none() && near_fresh_enemy(position, target) {
                    priority -= FRESH_PENALTY * hz;
                }
                if near_own_count(position, mover, target) >= DENSE_COUNT {
                    priority += DENSE_BONUS * hz;
                }
                if outcome.broken.is_none()
                    && own_gain <= 0.0
                    && room(&after, mover) - room_before < IDLE_ROOM
                    && !near_enemy_node(position, opp, target, IDLE_ENEMY_DIST)
                {
                    priority -= IDLE_PENALTY * hz;
                }
                if outcome.broken.is_none() && near_points(avoid.iter().copied(), target, CUT_RADIUS) {
                    priority -= REBUILD_PENALTY * hz;
                }
                if outcome.kind == MoveKind::Connect
                    && own_gain < PATIENCE_MAX_GAIN
                    && position.actions_played() < PATIENCE_WINDOW
                {
                    priority -= PATIENCE_PENALTY * hz;
                }
                if outcome.broken.is_none() && near_enemy_node(position, opp, target, 1) {
                    priority -= CONTACT_PENALTY * hz;
                }
                if outcome.kind == MoveKind::Connect
                    && own_gain <= 0.0
                    && !near_enemy_node(position, opp, target, DEADWOOD_ENEMY_DIST)
                {
                    priority -= DEADWOOD_PENALTY * hz;
                }
            }
            Ranked { mv, after, value, priority, destroyed }
        })
        .collect();
    tried.sort_by(|a, b| b.priority.total_cmp(&a.priority).then(a.mv.index().cmp(&b.mv.index())));
    tried.into_iter().map(|r| (r.mv, r.after, r.value, r.priority, r.destroyed)).collect()
}

/// FROZEN verbatim `analyze_with_avoid` @ master, over `ranked_ex`.
/// `fresh` = the enemy banked a close in their previous turn (a context param
/// computed from history exactly like the existing `avoid` param).
/// Returns (move, adjusted, destroyed) sorted best-first (D1 tiebreak).
fn analyze_ex(
    position: &Position,
    budget: usize,
    avoid: &[Point],
    fresh: bool,
    dose: bool,
) -> Vec<(Move, f64, f64)> {
    let mover = position.to_move();
    let opp = mover.opponent();
    let budget = budget.clamp(SMALLEST_BUDGET, MOVE_BUDGET);
    let first_actions = ranked_ex(position, budget / 2, true, avoid, fresh, dose);
    let width = first_actions.len().min(WIDTH);
    let reply_budget = budget
        .checked_sub(first_actions.len())
        .map(|r| r / width.max(1))
        .unwrap_or(usize::MAX);
    let mut scored: Vec<(f64, Move, f64)> = Vec::new();
    for (mv, after, _, _, destroyed) in first_actions.into_iter().take(width) {
        let replies = ranked_ex(&after, reply_budget, false, &[], false, false);
        let mut evaluation = value(&after);
        let mut pv = vec![mv];
        if let Some((reply, _, reply_value, _, _)) = replies.first() {
            evaluation = *reply_value;
            pv.push(*reply);
        }
        let end = position_after_pv(position, &pv);
        let mut adjusted = sign(mover) * evaluation + horizon_extension(position, &end, mover);
        {
            let hz_sel = f64::from(position.scoring_events_left()).min(HORIZON);
            let mut probe = position.clone();
            let oc = probe.apply_unchecked(mv);
            if oc.broken.is_none() {
                let tgt = mv.target().expect("legal moves end on the board");
                if near_points(avoid.iter().copied(), tgt, CUT_RADIUS) {
                    adjusted -= REBUILD_PENALTY * hz_sel;
                }
                if near_fresh_enemy(position, tgt) {
                    adjusted -= FRESH_PENALTY * hz_sel;
                }
            }
            if dose && fresh && oc.broken.is_some() && destroyed >= FRESH_CUT_MIN {
                adjusted += FRESH_CLOSE_CUT_W * hz_sel;
            }
        }
        {
            let doom_at = if end.to_move() == opp {
                Some(&end)
            } else if after.to_move() == opp {
                Some(&after)
            } else {
                None
            };
            if let Some(pos) = doom_at {
                let events_left = f64::from(pos.scoring_events_left());
                let hz_doom = events_left.min(HORIZON);
                let tail = (events_left - hz_doom) * DOOM_TAIL_W;
                adjusted -= DOOM_W * max_pop(pos, mover) * (hz_doom + tail);
            }
        }
        scored.push((adjusted, mv, destroyed));
    }
    scored.sort_by(|a, b| {
        let gap = (b.0 - a.0).abs();
        if gap < 1e-9 {
            let da = distance_to_center(&a.1);
            let db = distance_to_center(&b.1);
            da.total_cmp(&db).then(a.1.index().cmp(&b.1.index()))
        } else {
            b.0.total_cmp(&a.0).then(a.1.index().cmp(&b.1.index()))
        }
    });
    scored.into_iter().map(|(adj, mv, dest)| (mv, adj, dest)).collect()
}

fn position_after_pv(position: &Position, pv: &[Move]) -> Position {
    let mut pos = position.clone();
    for &mv in pv {
        pos.apply_unchecked(mv);
    }
    pos
}

fn near_points(mut points: impl Iterator<Item = Point>, target: Point, dist: i8) -> bool {
    points.any(|p| (p.x() - target.x()).abs() <= dist && (p.y() - target.y()).abs() <= dist)
}

fn fight_heat(position: &Position, mover: Player, opp: Player) -> usize {
    let own: Vec<Point> = position.nodes(mover).iter().collect();
    let foe: Vec<Point> = position.nodes(opp).iter().collect();
    let mut heat = 0;
    for a in &own {
        for b in &foe {
            if (a.x() - b.x()).abs() <= FIGHT_DIST && (a.y() - b.y()).abs() <= FIGHT_DIST {
                heat += 1;
            }
        }
    }
    heat
}

fn near_fresh_enemy(position: &Position, target: Point) -> bool {
    position.shielded_edges().any(|edge| {
        near_points([edge.origin(), edge.far()].into_iter(), target, FRESH_RADIUS)
    })
}

fn near_own_count(position: &Position, player: Player, target: Point) -> u32 {
    position
        .nodes(player)
        .iter()
        .filter(|node| {
            (node.x() - target.x()).abs() <= DENSE_DIST && (node.y() - target.y()).abs() <= DENSE_DIST
        })
        .count() as u32
}

fn near_enemy_node(position: &Position, player: Player, target: Point, dist: i8) -> bool {
    near_points(position.nodes(player).iter(), target, dist)
}

fn repeats_a_connection(position: &Position, mv: Move) -> bool {
    let target = mv.target().expect("legal moves end on the board");
    position.nodes(position.to_move()).contains(target) && target < mv.source
}

fn length(mv: Move) -> i8 {
    mv.direction.dx().abs().max(mv.direction.dy().abs())
}

fn distance_to_center(mv: &Move) -> f64 {
    let target = match mv.target() {
        Some(t) => t,
        None => return f64::MAX,
    };
    let dx = (target.x() as f64 - 9.0).abs();
    let dy = (target.y() as f64 - 9.0).abs();
    dx.max(dy)
}

fn loop_bonus(position: &Position, mv: Move, after: &Position, room_before: f64) -> f64 {
    let mover = position.to_move();
    let target = mv.target().expect("legal moves end on the board");
    let mut triangle: f64 = 0.0;
    for edge in position.edges(mover).iter().filter(|edge| edge.has_endpoint(mv.source)) {
        let (origin, far) = edge.endpoints();
        let third = if origin == mv.source { far } else { origin };
        let closes = Move::between(target, third).is_some_and(|closing| after.check_move(closing).is_ok());
        if closes {
            triangle = triangle.max(f64::from(cross(mv.source, target, third).abs()) * 0.5);
        }
    }
    let added_room = (room(after, mover) - room_before).max(0.0).min(triangle);
    added_room * f64::from(after.scoring_events_left().min(HORIZON as u8))
}

fn room(position: &Position, player: Player) -> f64 {
    let mut points: Vec<Point> = position.nodes(player).iter().collect();
    points.sort_by_key(|point| (point.x(), point.y()));
    if points.len() < 3 {
        return 0.0;
    }
    let mut hull = half_hull(points.iter().copied());
    hull.extend(half_hull(points.iter().rev().copied()));
    let first = hull[0];
    hull.windows(2).map(|pair| cross(first, pair[0], pair[1]) as f64).sum::<f64>().abs() * 0.5
}

fn half_hull(points: impl Iterator<Item = Point>) -> Vec<Point> {
    let mut chain: Vec<Point> = Vec::new();
    for point in points {
        while chain.len() >= 2 && cross(chain[chain.len() - 2], chain[chain.len() - 1], point) <= 0 {
            chain.pop();
        }
        chain.push(point);
    }
    chain.pop();
    chain
}

fn cross(a: Point, b: Point, c: Point) -> i32 {
    i32::from(b.x() - a.x()) * i32::from(c.y() - a.y()) - i32::from(b.y() - a.y()) * i32::from(c.x() - a.x())
}

fn sign(player: Player) -> f64 {
    if player == Player::Blue { 1.0 } else { -1.0 }
}

// ==== Replay / census machinery ====

/// Enemy-net swing against us (their gain + our loss) from a reference
/// position, snapshotted at "our actions applied" checkpoints.
#[derive(Clone)]
struct SimTrace {
    swing_at: [f64; 4], // f64::NAN when the line died before the slot
    final_margin: Option<f64>,
    steps_ok: usize,
}

/// Play `override` (if any) then `rest` from `root`, legality-checked, from
/// the perspective of `me`. Stops at the first illegal recorded move (the
/// counterfactual cannot follow the recorded line past a board it changed).
fn simulate(root: &Position, override_mv: Option<Move>, rest: &[Move], me: Player) -> SimTrace {
    let mut pos = root.clone();
    let (our0, opp0) = (pos.area(me).to_f64(), pos.area(me.opponent()).to_f64());
    let mut swing_at = [f64::NAN; 4];
    let mut our_actions = 0usize;
    let mut steps_ok = 0usize;
    let mut final_margin = None;
    let mut queue: Vec<Move> = Vec::new();
    if let Some(mv) = override_mv {
        queue.push(mv);
    }
    queue.extend_from_slice(rest);
    for &mv in &queue {
        if pos.is_finished() {
            break;
        }
        if pos.check_move(mv).is_err() {
            break;
        }
        let mover = pos.to_move();
        pos.apply_unchecked(mv);
        steps_ok += 1;
        if mover == me {
            our_actions += 1;
            if our_actions <= 4 {
                let our = pos.area(me).to_f64();
                let opp = pos.area(me.opponent()).to_f64();
                swing_at[our_actions - 1] = (opp - opp0) + (our0 - our);
            }
        }
        if pos.is_finished() {
            final_margin = Some(pos.score(me).to_f64() - pos.score(me.opponent()).to_f64());
        }
    }
    SimTrace { swing_at, final_margin, steps_ok }
}

#[derive(Default)]
struct Bucket {
    starts: usize,      // our turn starts (contiguous-run starts)
    applicable: usize,  // fresh enemy close >= DELTA and a legal >=MIN cut exists
    miss: usize,        // v8 pick destroys < MIN at an applicable start
    dose_flip: usize,   // dosed pick != v8 pick (fresh starts)
    dose_cut: usize,    // dosed pick destroys >= MIN (fresh starts)
    miss_flip: usize,   // at MISS instances: dosed pick flipped (== dose cut by build)
    miss_dose_cut: usize, // at MISS instances: dosed pick is a qualifying cut
    cf_complete: usize, // counterfactual (dose pick) reached game end (margin comparable)
    cf_flip: usize,     // and the margin sign flipped vs the recorded game
    cf_complete_doc: usize, // counterfactual (doctrine best cut) reached game end
    cf_flip_doc: usize, // doctrine-cut margin sign flip
    swing2: usize,      // cf swing @ our-action 2 lower than recorded by >= 2.0
    swing4: usize,      // cf swing @ our-action 4 lower than recorded by >= 2.0
    off_checked: usize, // OFF-mode pick comparisons run
    off_mismatch: usize,// OFF-mode pick != library pick (must stay 0)
    drift_nonapp: usize,// dosed != v8 at fresh-but-non-applicable starts
    regress_rerank: usize, // dosed != v8 at applicable starts where v8 already cut
    // swing-exposed sweep (rival games)
    swing_starts: usize,         // our turn starts with a big enemy swing in-window
    swing_avoided: usize,        // starts where >=1 top-K alternative avoids the swing
    swing_flips: usize,          // outcome flips among those alternatives
    swing_flips_complete: usize, // cf lines that reached game end (flip denominator)
}

impl Bucket {
    const fn new() -> Self {
        Self {
            starts: 0,
            applicable: 0,
            miss: 0,
            dose_flip: 0,
            dose_cut: 0,
            miss_flip: 0,
            miss_dose_cut: 0,
            cf_complete: 0,
            cf_flip: 0,
            cf_complete_doc: 0,
            cf_flip_doc: 0,
            swing2: 0,
            swing4: 0,
            off_checked: 0,
            off_mismatch: 0,
            drift_nonapp: 0,
            regress_rerank: 0,
            swing_starts: 0,
            swing_avoided: 0,
            swing_flips: 0,
            swing_flips_complete: 0,
        }
    }
}

struct Totals {
    games: usize,
    illegal_cut: usize, // games that died before the end under replay
}

fn decode_seq(seq: &[serde_json::Value]) -> Vec<Move> {
    let mut out = Vec::new();
    for entry in seq {
        if let Some(moves) = entry.get("moves").and_then(|m| m.as_array()) {
            for m in moves {
                let (Some(fx), Some(fy), Some(tx), Some(ty)) = (
                    m.get("from").and_then(|p| p.get(0)).and_then(|v| v.as_f64()),
                    m.get("from").and_then(|p| p.get(1)).and_then(|v| v.as_f64()),
                    m.get("to").and_then(|p| p.get(0)).and_then(|v| v.as_f64()),
                    m.get("to").and_then(|p| p.get(1)).and_then(|v| v.as_f64()),
                ) else {
                    continue;
                };
                // JS/site frame (0..18) -> Rust frame: subtract 9 from both axes.
                if let (Some(a), Some(b)) = (
                    Point::new(fx as i8 - 9, fy as i8 - 9),
                    Point::new(tx as i8 - 9, ty as i8 - 9),
                ) {
                    if let Some(mv) = Move::between(a, b) {
                        out.push(mv);
                    }
                }
            }
        }
    }
    out
}

fn decode_site(ids: &[serde_json::Value]) -> Vec<Move> {
    let mut out = Vec::new();
    for id in ids {
        if let Some(idx) = id.as_u64() {
            if let Some(mv) = Move::from_index(idx as usize) {
                out.push(mv);
            }
        }
    }
    out
}

/// Run the census over one game's decoded action list.
/// `swing_sweep`: also flag SWING-EXPOSED picks (big enemy swing within the
/// 4-our-action window) and test top-K alternatives — meaningful only when
/// the recorded pick IS the shipped bot's (rival v8 games).
fn census_game(
    name: &str,
    actions: &[Move],
    me: Player,
    log: &mut String,
    bucket: &mut Bucket,
    totals: &mut Totals,
    swing_sweep: bool,
) {
    if actions.is_empty() {
        return;
    }
    totals.games += 1;
    let mut game = Game::new();
    let mut prev_mover: Option<Player> = None;
    let mut turn_start_area = 0.0f64;
    // The area delta of the last COMPLETED turn, by its mover.
    let mut last_done: Option<(Player, f64)> = None;
    let mut start_no = 0usize;

    for i in 0..actions.len() {
        let pos = game.position().clone();
        if pos.is_finished() {
            break;
        }
        let mover = pos.to_move();
        let run_start = prev_mover != Some(mover);
        if run_start {
            // finalize the previous run
            if let Some(prev) = prev_mover {
                let delta = pos.area(prev).to_f64() - turn_start_area;
                last_done = Some((prev, delta));
            }
            turn_start_area = pos.area(mover).to_f64();
            prev_mover = Some(mover);
        }

        if run_start && mover == me {
            // ==== OUR TURN START: the census point ====
            start_no += 1;
            let fresh = matches!(last_done, Some((p, d)) if p != me && d >= FRESH_CLOSE_DELTA);
            // best legal cut scan
            let mut best: Option<(f64, usize, Move)> = None;
            for cand in pos.legal_moves().iter() {
                let mut after = pos.clone();
                after.apply_unchecked(cand);
                let dest = pos.area(me.opponent()).to_f64() - after.area(me.opponent()).to_f64();
                if best.is_none_or(|(bd, bi, _)| dest > bd || (dest == bd && cand.index() < bi)) {
                    best = Some((dest, cand.index(), cand));
                }
            }
            let (best_dest, best_cut) = match best {
                Some((d, _, mv)) => (d, Some(mv)),
                None => (0.0, None),
            };
            let applicable = fresh && best_dest >= FRESH_CUT_MIN;
            if applicable {
                bucket.applicable += 1;
            }

            let v8 = analyze_with_avoid(&pos, MOVE_BUDGET, &[]).candidates.first().map(|c| c.mv);
            let v8_dest = v8.map_or(0.0, |mv| {
                let mut after = pos.clone();
                after.apply_unchecked(mv);
                pos.area(me.opponent()).to_f64() - after.area(me.opponent()).to_f64()
            });
            bucket.starts += 1;

            // OFF-identity census (every 5th start): frozen fork must equal library.
            if start_no % 5 == 1 {
                if let (Some(off), Some(lib)) = (
                    analyze_ex(&pos, MOVE_BUDGET, &[], false, false).first().map(|&(mv, _, _)| mv),
                    v8,
                ) {
                    bucket.off_checked += 1;
                    if off != lib {
                        bucket.off_mismatch += 1;
                    }
                }
            }
            // dose census: only meaningful where the dose context is on
            let mut dosed: Option<Move> = None;
            if fresh {
                dosed = analyze_ex(&pos, MOVE_BUDGET, &[], true, true).first().map(|&(mv, _, _)| mv);
                if let Some(dv) = dosed {
                    if Some(dv) != v8 {
                        bucket.dose_flip += 1;
                        if applicable && v8_dest >= FRESH_CUT_MIN {
                            bucket.regress_rerank += 1; // v8 already cut; dose moved off it
                        }
                        if !applicable {
                            bucket.drift_nonapp += 1;
                        }
                        let d_dest = {
                            let mut after = pos.clone();
                            after.apply_unchecked(dv);
                            pos.area(me.opponent()).to_f64() - after.area(me.opponent()).to_f64()
                        };
                        if d_dest >= FRESH_CUT_MIN {
                            bucket.dose_cut += 1;
                        }
                    }
                }
            }

            if applicable && v8_dest < FRESH_CUT_MIN {
                bucket.miss += 1;
                // Diagnostics: where does the qualifying cut sit in v8's own
                // dosed ranking (0-based; None = not in the width-8 shortlist)?
                let list = analyze_ex(&pos, MOVE_BUDGET, &[], true, true);
                let rank =
                    best_cut.and_then(|cut| list.iter().position(|(mv, _, _)| *mv == cut));
                let dosed_is_cut = dosed.map_or(0.0, |mv| {
                    let mut after = pos.clone();
                    after.apply_unchecked(mv);
                    pos.area(me.opponent()).to_f64() - after.area(me.opponent()).to_f64()
                }) >= FRESH_CUT_MIN;
                if dosed_is_cut {
                    bucket.miss_flip += 1;
                    bucket.miss_dose_cut += 1;
                }
                // Recorded continuation (action i = our recorded pick included),
                // and the two counterfactuals: the DOSE pick when it flips onto
                // a qualifying cut, and the doctrine best cut (the ceiling).
                let rec = simulate(&pos, None, &actions[i..], me);
                let cf = if dosed_is_cut {
                    simulate(&pos, dosed, &actions[i + 1..], me)
                } else {
                    rec.clone()
                };
                let cf_doc =
                    best_cut.map_or_else(|| rec.clone(), |cut| simulate(&pos, Some(cut), &actions[i + 1..], me));
                let swing = |t: &SimTrace, k: usize| t.swing_at[k.min(3)];
                let s2r = swing(&rec, 1);
                let s2c = swing(&cf, 1);
                let s4r = swing(&rec, 3);
                let s4c = swing(&cf, 3);
                if s2c.is_finite() && s2r.is_finite() && s2r - s2c >= 2.0 {
                    bucket.swing2 += 1;
                }
                if s4c.is_finite() && s4r.is_finite() && s4r - s4c >= 2.0 {
                    bucket.swing4 += 1;
                }
                if let (Some(rm), Some(cm)) = (rec.final_margin, cf.final_margin) {
                    bucket.cf_complete += 1;
                    if rm.signum() != cm.signum() {
                        bucket.cf_flip += 1;
                    }
                }
                if let (Some(rm), Some(cm)) = (rec.final_margin, cf_doc.final_margin) {
                    bucket.cf_complete_doc += 1;
                    if rm.signum() != cm.signum() {
                        bucket.cf_flip_doc += 1;
                    }
                }
                log.push_str(&format!(
                    "MISS {name} a{i} me={me:?} fresh_d={:.1} best_cut={:.1} v8_dest={v8_dest:.1} \
                     cut_rank={:?} dose_flipped={dosed_is_cut} \
                     swing2 rec={s2r:.1} cf={s2c:.1} swing4 rec={s4r:.1} cf={s4c:.1} \
                     margin rec={:?} cf={:?} cfdoc={:?} steps_cf={} dose_pick={:?}\n",
                    last_done.map(|(_, d)| d).unwrap_or(0.0),
                    best_dest,
                    rank,
                    rec.final_margin,
                    cf.final_margin,
                    cf_doc.final_margin,
                    cf.steps_ok,
                    dosed.map(|mv| mv.index()),
                ));
            }

            // ==== SWING-EXPOSED sweep (only where the recorded pick is v8's own) ====
            if swing_sweep {
                let rec = simulate(&pos, None, &actions[i..], me);
                let s4r = rec.swing_at[3];
                if s4r.is_finite() && s4r >= SWING_BIG {
                    bucket.swing_starts += 1;
                    // the alternatives: v8's own top candidates (fixed budget)
                    let cands = analyze_with_avoid(&pos, MOVE_BUDGET, &[]).candidates;
                    let mut avoided = 0usize;
                    let mut flips = 0usize;
                    let mut completes = 0usize;
                    let mut kinds: Vec<String> = Vec::new();
                    for c in cands.iter().take(SWING_TOPK) {
                        if Some(c.mv) == v8 {
                            continue;
                        }
                        let cf = simulate(&pos, Some(c.mv), &actions[i + 1..], me);
                        let s4c = cf.swing_at[3];
                        if !s4c.is_finite() {
                            continue;
                        }
                        avoided += usize::from(s4r - s4c >= SWING_AVOIDED);
                        if let (Some(rm), Some(cm)) = (rec.final_margin, cf.final_margin) {
                            completes += 1;
                            if rm.signum() != cm.signum() {
                                flips += 1;
                                let mut after = pos.clone();
                                after.apply_unchecked(c.mv);
                                let dest =
                                    pos.area(me.opponent()).to_f64() - after.area(me.opponent()).to_f64();
                                kinds.push(format!("i{} d={dest:.1}", c.mv.index()));
                            }
                        }
                    }
                    if avoided > 0 {
                        bucket.swing_avoided += 1;
                        bucket.swing_flips += flips;
                        bucket.swing_flips_complete += completes;
                        log.push_str(&format!(
                            "SWING {name} a{i} me={me:?} swing4={s4r:.1} avoided_by={} flips={flips}/{completes} {}\n",
                            avoided,
                            kinds.join(","),
                        ));
                    }
                }
            }
        }

        // apply the recorded action
        if game.position().check_move(actions[i]).is_err() {
            totals.illegal_cut += 1;
            break;
        }
        let _ = game.play(actions[i]);
    }
}

fn pct(n: usize, d: usize) -> f64 {
    if d == 0 { 0.0 } else { n as f64 / d as f64 * 100.0 }
}

fn report(label: &str, b: &Bucket) {
    println!(
        "{label}: starts {} | applicable {} ({:.1}% of starts) | MISS {} ({:.1}% of applicable) \
         | miss_flip {} (dose_cut {}) | cf_flip {}/{} doc {}/{} | swing2 {} swing4 {} \
         | off {}/{} | drift_nonapp {} regress_rerank {} | dose_flip {} (onto cut {}) \
         | SWING starts {} avoided {} flips {}/{}",
        b.starts,
        b.applicable,
        pct(b.applicable, b.starts),
        b.miss,
        pct(b.miss, b.applicable),
        b.miss_flip,
        b.miss_dose_cut,
        b.cf_flip,
        b.cf_complete,
        b.cf_flip_doc,
        b.cf_complete_doc,
        b.swing2,
        b.swing4,
        b.off_mismatch,
        b.off_checked,
        b.drift_nonapp,
        b.regress_rerank,
        b.dose_flip,
        b.dose_cut,
        b.swing_starts,
        b.swing_avoided,
        b.swing_flips,
        b.swing_flips_complete,
    );
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let corpus_dir = args.first().map(String::as_str).unwrap_or("/home/genius74o/game");
    let rival_dir = args.get(1).map(String::as_str).unwrap_or("../research/games-ref");
    let mut log = String::new();
    let mut corpus = [Bucket::new(), Bucket::new()]; // [Blue, Red]
    let mut rival = [Bucket::new(), Bucket::new()];
    let mut totals = Totals { games: 0, illegal_cut: 0 };
    let mut skipped = 0usize;

    // corpus files
    let mut files: Vec<std::path::PathBuf> = std::fs::read_dir(corpus_dir)
        .expect("corpus dir")
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| {
            let n = p.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            (n.starts_with("chall-") || n.starts_with("R-chall-")) && n.ends_with(".moves.json")
        })
        .collect();
    files.sort();
    for file in &files {
        let fname = file.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let me = if fname.contains("botIsblue") {
            Player::Blue
        } else if fname.contains("botIsred") {
            Player::Red
        } else {
            skipped += 1;
            continue;
        };
        let raw = std::fs::read_to_string(file).unwrap_or_default();
        let Ok(d) = serde_json::from_str::<serde_json::Value>(&raw) else {
            skipped += 1;
            continue;
        };
        let actions = if let Some(seq) = d.get("seq").and_then(|s| s.as_array()) {
            decode_seq(seq)
        } else {
            skipped += 1;
            continue;
        };
        let chair = usize::from(me == Player::Red);
        census_game(&fname, &actions, me, &mut log, &mut corpus[chair], &mut totals, false);
    }

    // rival files (site JSONs): us = the side whose botId is Riposte v8
    let mut rfiles: Vec<std::path::PathBuf> = std::fs::read_dir(rival_dir)
        .map(|rd| rd.filter_map(|e| e.ok().map(|e| e.path())).collect())
        .unwrap_or_default();
    rfiles.sort();
    for file in &rfiles {
        let fname = file.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let Ok(d) = serde_json::from_str::<serde_json::Value>(&std::fs::read_to_string(file).unwrap_or_default())
        else {
            continue;
        };
        let Some(ids) = d["moves"].as_array() else { continue };
        let blue = d["blueBotId"].as_str().unwrap_or("");
        let red = d["redBotId"].as_str().unwrap_or("");
        const RIPOSTE_V8: &str = "820a7b3d-e24c-47f7-af49-eb0b83e5bbc5";
        let me = if blue == RIPOSTE_V8 {
            Player::Blue
        } else if red == RIPOSTE_V8 {
            Player::Red
        } else {
            continue; // v7-era games and anything else: not a v8-vs-rival game
        };
        let actions = decode_site(ids);
        let chair = usize::from(me == Player::Red);
        census_game(&fname, &actions, me, &mut log, &mut rival[chair], &mut totals, true);
    }

    println!("== FRESH-CUT-MISS + SWING-EXPOSED census (v8 picks, fixed 4096 budget) ==");
    println!("games replayed: {} (skipped/unparsed: {}, replay died early: {})", totals.games, skipped, totals.illegal_cut);
    report("corpus us=Blue", &corpus[0]);
    report("corpus us=Red ", &corpus[1]);
    report("rival  us=Blue", &rival[0]);
    report("rival  us=Red ", &rival[1]);
    let sum = |c: &[Bucket; 2], f: fn(&Bucket) -> usize| f(&c[0]) + f(&c[1]);
    for (label, c) in [("corpus", &corpus), ("rival ", &rival)] {
        println!(
            "{label} TOTAL: starts {} applicable {} miss {} | miss_flip {} miss_dose_cut {} \
             | cf_flip {}/{} doc {}/{} | swing4 {} | off {}/{} | dose_flip {} onto_cut {} \
             | SWING starts {} avoided {} flips {}/{}",
            sum(c, |b| b.starts),
            sum(c, |b| b.applicable),
            sum(c, |b| b.miss),
            sum(c, |b| b.miss_flip),
            sum(c, |b| b.miss_dose_cut),
            sum(c, |b| b.cf_flip),
            sum(c, |b| b.cf_complete),
            sum(c, |b| b.cf_flip_doc),
            sum(c, |b| b.cf_complete_doc),
            sum(c, |b| b.swing4),
            sum(c, |b| b.off_mismatch),
            sum(c, |b| b.off_checked),
            sum(c, |b| b.dose_flip),
            sum(c, |b| b.dose_cut),
            sum(c, |b| b.swing_starts),
            sum(c, |b| b.swing_avoided),
            sum(c, |b| b.swing_flips),
            sum(c, |b| b.swing_flips_complete),
        );
    }
    std::fs::write("gate-logs/misstep-census.log", &log).ok();
    println!("log: retaliator/gate-logs/misstep-census.log ({} instances)", log.lines().count());
}
