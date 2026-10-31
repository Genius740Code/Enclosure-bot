//! MIRROR-ORACLE (v9 roadmap lane 5, v9-ideas #4): an offline-solved Blue
//! counter table against recorded Red opener lines.
//!
//! Evidence (v9-ideas #4, [R] replay): Red plays an identical first-16-action
//! line in 5/5 finished v7-era mirrors (`scratch/games/16840108…`), Blue @30
//! is 24-29 vs Red 37.3, and Red never reacts inside the window — so the Blue
//! side of the mirror is a single-agent problem that can be solved offline and
//! replayed for free at runtime (0 ms).
//!
//! Kill-0 (roadmap): offline beam-64 Blue vs the recorded line, over the 9
//! site-forced action-1 openers observed in rated games, must reach
//! **Blue @30 >= 35.0 in >= 8/9 openers**. The probe is
//! `examples/probe_mirror_oracle.rs`.
//!
//! Recorded Red lines (byte-identical across the cited games):
//! - [`MIRROR16`]: Riposte v6 as Red vs v7, 16 own actions, identical in the
//!   five mirrors `16840108 21fc2945 b4462808 c20c750b c3c8cf5b` (2026-10).
//!   Starts with the engine's MESH_R prefix, then 8 further actions.
//! - [`VLADNET13`]: VladNet's memorized red opening, 13 own actions,
//!   identical in `51e28dbb` and `f61a06ec` (rival-analysis §4).
//! - [`GB13`]: Great Barrier's mirrored red book, 13 own actions, identical
//!   in `cbc2c196` and `65095072` (rival-analysis §4).
//!
//! [`OPENERS`] holds the 9 distinct site-forced Blue action-1 ids observed
//! across the v7-era rated corpus, including all five mirror openers.
//!
//! Provenance of the search internals: `search.rs` keeps its ranking and
//! selection machinery private, and this lane must not touch it. The solver
//! therefore carries **frozen copies** of `search.rs` @`7663361` (identical
//! to `7fa567e`): `evaluate`, `ranked`, `selection_adjusted` semantics, and
//! their helpers. Any engine-side change to those must be re-ported here
//! before re-solving. The module references nothing from `crate::search`, so
//! it compiles both as a lib module and via `#[path]` includes.
//!
//! Runtime lookup ([`blue_counter`]) is a pure table read keyed by
//! (recorded-line match, opener id, our own played prefix). Until the solved
//! table is baked into [`BAKED`] it returns `None` everywhere, so wiring it is
//! inert by construction.

use std::cmp::Reverse;
use std::sync::LazyLock;

use meridian_engine::{
    notation, Game, Move, MoveKind, Outcome, Player, Point, Position,
};

// ---------------------------------------------------------------------------
// Recorded lines and openers (site move ids)
// ---------------------------------------------------------------------------

/// Red's recorded 16 own actions in the five v7-era mirrors. Own Red slots are
/// the engine pair turns (totals 1,2,5,6,…,29,30); `Blue @30` lands right
/// after Red's 16th. Verified byte-identical across all five mirrors.
pub const MIRROR16: [usize; 16] = [
    2713, 12419, 17147, 14946, 2767, 4933, 2406, 205, 189, 9876, 16073, 14645, 1228, 14528, 1212,
    9819,
];
/// MESH_R (8 actions), then S10-P7 P7-M8 S10-S13 P11-S13 M8-M5 M5-P7 P7-P4 P4-M5.
pub const MIRROR16_TXT: [&str; 16] = [
    "P10-M8", "M8-J10", "J10-M13", "M8-J11", "M13-J11", "M13-P11", "M13-P10", "P11-M8",
    "S10-P7", "P7-M8", "S10-S13", "P11-S13", "M8-M5", "M5-P7", "P7-P4", "P4-M5",
];

/// VladNet's memorized red opening (13 own actions, `51e28dbb` = `f61a06ec`).
pub const VLADNET13: [usize; 13] =
    [17153, 1329, 2773, 2352, 1272, 12406, 14987, 4933, 186, 2694, 2045, 546, 2292];
pub const VLADNET13_TXT: [&str; 13] = [
    "P10-S13", "S13-S10", "S13-P11", "P10-S7", "S10-S7", "S7-P9", "P10-M13", "M13-P11",
    "P10-M7", "P9-M7", "M13-O10", "O10-M7", "M7-P4",
];

/// Great Barrier's mirrored red book (13 own actions, `cbc2c196` = `65095072`).
pub const GB13: [usize; 13] =
    [13182, 15348, 15385, 15403, 15440, 15458, 10802, 547, 3435, 508, 488, 449, 429];
pub const GB13_TXT: [&str; 13] = [
    "P10-O12", "P10-N13", "O12-M15", "N13-L16", "M15-K18", "L16-J19", "K18-J19", "P10-N7",
    "P10-O8", "O8-M5", "N7-L4", "M5-K2", "L4-J1",
];

/// A recorded Red line: name, recorded own-action ids, and their text.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct RedLine {
    pub name: &'static str,
    pub ids: &'static [usize],
    pub txt: &'static [&'static str],
}

/// The three recorded lines, in table priority order.
pub const RED_LINES: [RedLine; 3] = [
    RedLine { name: "mirror16", ids: &MIRROR16, txt: &MIRROR16_TXT },
    RedLine { name: "vladnet13", ids: &VLADNET13, txt: &VLADNET13_TXT },
    RedLine { name: "gb13", ids: &GB13, txt: &GB13_TXT },
];

/// The 9 distinct site-forced Blue action-1 ids across the v7-era rated
/// corpus (includes all five mirror openers 5589/1976/16419/4864/3784).
pub const OPENERS: [usize; 9] = [5589, 1976, 16419, 4864, 3784, 13528, 896, 1615, 14253];

// ---------------------------------------------------------------------------
// Kill-0 bar
// ---------------------------------------------------------------------------

/// Kill-0 bar: Blue's enclosed area at exactly [`MEASURE_AT`] total actions.
pub const BLUE30_BAR: f64 = 35.0;
/// …reached on at least this many of the 9 openers.
pub const BLUE30_MIN_OPENERS: usize = 8;
/// Offline beam width (the "beam-64" of the roadmap kill-0).
pub const BEAM: usize = 64;
/// Branching candidates per Blue slot.
pub const BRANCH: usize = 64;
/// The measured moment: exactly this many total actions.
pub const MEASURE_AT: usize = 30;

// ---------------------------------------------------------------------------
// Frozen copies of private search.rs internals @7663361 (see module docs)
// ---------------------------------------------------------------------------

const HORIZON: f64 = 12.0;
const HORIZON_WEIGHT: f64 = 0.5;
const ROOM_WEIGHT: f64 = 0.4;
const CAPTURE_W: f64 = 3.0;
const CONTACT_PENALTY: f64 = 1.0;
const DEADWOOD_PENALTY: f64 = 2.0;
const DEADWOOD_ENEMY_DIST: i8 = 3;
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
const FRESH_RADIUS: i8 = 2;
const FRESH_PENALTY: f64 = 1.5;
const PATIENCE_MAX_GAIN: f64 = 2.0;
const PATIENCE_WINDOW: u8 = 12;
const PATIENCE_PENALTY: f64 = 2.0;
const DOOM_W: f64 = 1.0;
const DOOM_TAIL_W: f64 = 0.5;

fn sign(player: Player) -> f64 {
    if player == Player::Blue { 1.0 } else { -1.0 }
}

/// Frozen copy of `search.rs::evaluate` (Blue's lead as Scout sees it).
fn evaluate(position: &Position) -> f64 {
    let events_left = f64::from(position.scoring_events_left());
    let worth = |player| {
        position.score(player).to_f64()
            + position.area(player).to_f64() * events_left.min(HORIZON)
            + room(position, player) * ROOM_WEIGHT * events_left.min(1.0)
    };
    worth(Player::Blue) - worth(Player::Red)
        + CAPTURE_W
            * (one_edge_nodes(position, Player::Red) as f64
                - one_edge_nodes(position, Player::Blue) as f64)
}

/// Frozen copy of `search.rs::value`: [`evaluate`], except a draw is worth 0.
fn value(position: &Position) -> f64 {
    let drawn =
        matches!(position.outcome_given(&position.legal_moves()), Some(Outcome::Draw(_)));
    if drawn { 0.0 } else { evaluate(position) }
}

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

fn near_points(mut points: impl Iterator<Item = Point>, target: Point, dist: i8) -> bool {
    points.any(|p| (p.x() - target.x()).abs() <= dist && (p.y() - target.y()).abs() <= dist)
}

fn near_fresh_enemy(position: &Position, target: Point) -> bool {
    position.shielded_edges().any(|edge| {
        near_points([edge.origin(), edge.far()].into_iter(), target, FRESH_RADIUS)
    })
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
        while chain.len() >= 2 && cross(chain[chain.len() - 2], chain[chain.len() - 1], point) <= 0
        {
            chain.pop();
        }
        chain.push(point);
    }
    chain.pop();
    chain
}

fn cross(a: Point, b: Point, c: Point) -> i32 {
    i32::from(b.x() - a.x()) * i32::from(c.y() - a.y())
        - i32::from(b.y() - a.y()) * i32::from(c.x() - a.x())
}

fn one_edge_nodes(position: &Position, player: Player) -> u32 {
    use std::collections::HashMap;
    let mut degree: HashMap<usize, u32> = HashMap::new();
    for edge in position.edges(player).iter() {
        for end in [edge.origin(), edge.far()] {
            *degree.entry(end.index()).or_insert(0) += 1;
        }
    }
    position.nodes(player).iter().filter(|n| degree.get(&n.index()) == Some(&1)).count() as u32
}

fn repeats_a_connection(position: &Position, mv: Move) -> bool {
    let target = mv.target().expect("legal moves end on the board");
    position.nodes(position.to_move()).contains(target) && target < mv.source
}

fn length(mv: Move) -> i8 {
    mv.direction.dx().abs().max(mv.direction.dy().abs())
}

fn near_enemy_node(position: &Position, player: Player, target: Point, dist: i8) -> bool {
    near_points(position.nodes(player).iter(), target, dist)
}

fn near_own_count(position: &Position, player: Player, target: Point) -> u32 {
    position
        .nodes(player)
        .iter()
        .filter(|node| {
            (node.x() - target.x()).abs() <= DENSE_DIST
                && (node.y() - target.y()).abs() <= DENSE_DIST
        })
        .count() as u32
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

fn loop_bonus(position: &Position, mv: Move, after: &Position, room_before: f64) -> f64 {
    let mover = position.to_move();
    let target = mv.target().expect("legal moves end on the board");
    let mut triangle: f64 = 0.0;
    for edge in position.edges(mover).iter().filter(|edge| edge.has_endpoint(mv.source)) {
        let (origin, far) = edge.endpoints();
        let third = if origin == mv.source { far } else { origin };
        let closes =
            Move::between(target, third).is_some_and(|closing| after.check_move(closing).is_ok());
        if closes {
            triangle = triangle.max(f64::from(cross(mv.source, target, third).abs()) * 0.5);
        }
    }
    let added_room = (room(after, mover) - room_before).max(0.0).min(triangle);
    added_room * f64::from(after.scoring_events_left().min(HORIZON as u8))
}

/// D1 tie-break (frozen copy): Chebyshev distance from target to center (9,9).
fn distance_to_center(mv: &Move) -> f64 {
    let target = match mv.target() {
        Some(t) => t,
        None => return f64::MAX,
    };
    let dx = (target.x() as f64 - 9.0).abs();
    let dy = (target.y() as f64 - 9.0).abs();
    dx.max(dy)
}

struct Ranked {
    mv: Move,
    after: Position,
    broke: bool,
    priority: f64,
}

/// Frozen copy of `search.rs::ranked` (private there), plus the outcome's
/// broken flag surfaced (the deployed code re-derives it at selection time).
/// `avoid` is always empty in this module — the offline solver has no
/// cut-memory avoid list and the dose table replays solved ids without
/// re-ranking — so the rebuild term cannot fire and is omitted.
fn ranked(position: &Position, budget: usize, first: bool) -> Vec<(Move, Position, bool)> {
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
            let v = value(&after);
            let mut priority = sign(mover) * v;
            if first && after.to_move() == mover && !after.is_finished() {
                priority += loop_bonus(position, mv, &after, room_before);
            }
            priority += horizon_extension(position, &after, mover);
            let target = mv.target().expect("legal moves end on the board");
            let own_gain = after.area(mover).to_f64() - position.area(mover).to_f64();
            let hz = f64::from(position.scoring_events_left()).min(HORIZON);
            if first {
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
            Ranked { mv, after, broke: outcome.broken.is_some(), priority }
        })
        .collect();
    tried.sort_by(|a, b| b.priority.total_cmp(&a.priority).then(a.mv.index().cmp(&b.mv.index())));
    tried.into_iter().map(|r| (r.mv, r.after, r.broke)).collect()
}

// ---------------------------------------------------------------------------
// Offline solver
// ---------------------------------------------------------------------------

/// One solved opener: the best Blue plan and its measured outcome.
#[derive(Clone, Debug)]
pub struct Solved {
    /// Opener move id (site action 1).
    pub opener: usize,
    /// Red line solved against.
    pub line: &'static str,
    /// Blue's plan: one move id per Blue own slot, own action 2 first
    /// (own slot 1 is the opener itself, never re-planned).
    pub plan: Vec<usize>,
    /// Blue's plan in `P10-M8`-style text.
    pub plan_txt: Vec<String>,
    /// Blue's enclosed area at exactly [`MEASURE_AT`] actions (best line).
    pub blue30: Option<f64>,
    /// Red's enclosed area at the same moment (best line).
    pub red30: Option<f64>,
    /// Selection value of the best line at the end of solving.
    pub adjusted: f64,
    /// Recorded Red actions that fell back to the reply model on the best line.
    pub red_fallbacks: u32,
    /// Max Blue@30 over the surviving beam (diagnostic).
    pub beam_max_blue30: f64,
}

struct BeamLine {
    /// Actions since the opener (opener excluded; it is shared by all lines).
    pv: Vec<Move>,
    end: Position,
    red_applied: usize,
    fallbacks: u32,
    blue30: Option<f64>,
    red30: Option<f64>,
    /// Fresh-wall penalty attached to this line's newest Blue action,
    /// computed against its parent (the only place shielded edges are visible).
    fresh_pen: f64,
}

impl Clone for BeamLine {
    fn clone(&self) -> Self {
        BeamLine {
            pv: self.pv.clone(),
            end: self.end.clone(),
            red_applied: self.red_applied,
            fallbacks: self.fallbacks,
            blue30: self.blue30,
            red30: self.red30,
            fresh_pen: self.fresh_pen,
        }
    }
}

/// Red's action at a Red slot: the recording while it lasts and stays legal,
/// else the reply model's top pick (`ranked(first=false)` — the same assumed
/// reply our search models). Returns the move and whether it is a fallback.
fn red_action(end: &Position, red_applied: usize, line: &RedLine) -> (Move, bool) {
    if red_applied < line.ids.len() {
        if let Some(mv) = Move::from_index(line.ids[red_applied]) {
            if end.check_move(mv).is_ok() {
                return (mv, false);
            }
        }
    }
    let top = ranked(end, end.legal_moves().len(), false);
    match top.first() {
        Some((mv, _, _)) => (*mv, true),
        None => (end.legal_moves().iter().next().expect("red has a legal move"), true),
    }
}

fn mv_text(mv: Move) -> String {
    notation::move_text(mv.source, mv.target().expect("on-board"))
}

fn measure(end: &Position, b: Option<f64>, r: Option<f64>) -> (Option<f64>, Option<f64>) {
    if end.actions_played() as usize >= MEASURE_AT {
        (Some(end.area(Player::Blue).to_f64()), Some(end.area(Player::Red).to_f64()))
    } else {
        (b, r)
    }
}

/// The selection value of a line (frozen `selection_adjusted` semantics
/// applied from the shared root so lines at equal depth compare consistently):
/// Blue's leaf lead + beyond-horizon area swing - the line's stored fresh-wall
/// penalty - the doom discount when Red is to move at the leaf.
fn line_adjusted(root: &Position, line: &BeamLine) -> f64 {
    let mut adjusted = value(&line.end) + horizon_extension(root, &line.end, Player::Blue);
    adjusted -= line.fresh_pen;
    if line.end.to_move() == Player::Red {
        let events_left = f64::from(line.end.scoring_events_left());
        let hz = events_left.min(HORIZON);
        let tail = (events_left - hz) * DOOM_TAIL_W;
        adjusted -= DOOM_W * max_pop(&line.end, Player::Blue) * (hz + tail);
    }
    adjusted
}

fn last_center(line: &BeamLine) -> f64 {
    line.pv.last().map_or(f64::MAX, distance_to_center)
}

fn last_index(line: &BeamLine) -> usize {
    line.pv.last().map_or(usize::MAX, |mv| mv.index())
}

/// Offline beam solver: Blue plans from just after the forced opener (the
/// shared root), Red replays `line` while it lasts. One round = one action
/// per unsolved line; Blue slots branch the top-`BRANCH` ranked first-actions
/// (deployed root semantics, `first=true`), Red slots are forced. Children
/// are pruned to the top-`BEAM` by [`line_adjusted`] with deterministic ties
/// (newest-move center distance, then move index, then parent order via a
/// stable sort).
#[allow(dead_code)]
pub fn solve(opener: usize, line: &RedLine) -> Solved {
    solve_with(opener, line, BEAM, BRANCH)
}

/// [`solve`] with explicit beam width / branching (width-robustness probes).
pub fn solve_with(opener: usize, line: &RedLine, beam: usize, branch: usize) -> Solved {
    let opener_mv = Move::from_index(opener).expect("opener id decodes");
    let mut game = Game::new();
    game.play(opener_mv).expect("site opener is legal");
    let root = game.position().clone();

    let mut beam_lines = vec![BeamLine {
        pv: vec![],
        end: root.clone(),
        red_applied: 0,
        fallbacks: 0,
        blue30: None,
        red30: None,
        fresh_pen: 0.0,
    }];

    while beam_lines
        .iter()
        .any(|l| (l.end.actions_played() as usize) < MEASURE_AT && !l.end.is_finished())
    {
        let mut children: Vec<BeamLine> = Vec::new();
        for item in &beam_lines {
            if item.end.actions_played() as usize >= MEASURE_AT || item.end.is_finished() {
                children.push(item.clone());
                continue;
            }
            if item.end.to_move() == Player::Red {
                let (mv, fb) = red_action(&item.end, item.red_applied, line);
                let mut end = item.end.clone();
                end.apply_unchecked(mv);
                let (b30, r30) = measure(&end, item.blue30, item.red30);
                children.push(BeamLine {
                    pv: push(&item.pv, mv),
                    end,
                    red_applied: item.red_applied + 1,
                    fallbacks: item.fallbacks + u32::from(fb),
                    blue30: b30,
                    red30: r30,
                    fresh_pen: item.fresh_pen,
                });
            } else {
                for (mv, after, broke) in ranked(&item.end, branch, true) {
                    // Fresh-wall penalty priced at expansion (parent visible).
                    let fresh_pen = if broke {
                        item.fresh_pen
                    } else {
                        let tgt = mv.target().expect("legal moves end on the board");
                        if near_fresh_enemy(&item.end, tgt) {
                            let hz = f64::from(item.end.scoring_events_left()).min(HORIZON);
                            item.fresh_pen + FRESH_PENALTY * hz
                        } else {
                            item.fresh_pen
                        }
                    };
                    let (b30, r30) = measure(&after, item.blue30, item.red30);
                    children.push(BeamLine {
                        pv: push(&item.pv, mv),
                        end: after,
                        red_applied: item.red_applied,
                        fallbacks: item.fallbacks,
                        blue30: b30,
                        red30: r30,
                        fresh_pen,
                    });
                }
            }
        }
        let mut scored: Vec<(f64, BeamLine)> = children
            .into_iter()
            .map(|c| (line_adjusted(&root, &c), c))
            .collect();
        scored.sort_by(|(aa, a), (bb, b)| {
            let gap = (bb - aa).abs();
            if gap < 1e-9 {
                let da = last_center(a);
                let db = last_center(b);
                da.total_cmp(&db).then(last_index(a).cmp(&last_index(b)))
            } else {
                bb.total_cmp(&aa)
            }
        });
        beam_lines = scored.into_iter().map(|(_, c)| c).take(beam).collect();
    }

    let mut final_ranked: Vec<(f64, &BeamLine)> =
        beam_lines.iter().map(|c| (line_adjusted(&root, c), c)).collect();
    final_ranked.sort_by(|(aa, a), (bb, b)| {
        bb.total_cmp(aa).then(last_center(a).total_cmp(&last_center(b))).then(last_index(a).cmp(&last_index(b)))
    });
    let best = final_ranked[0].1;
    Solved {
        opener,
        line: line.name,
        plan: best.pv.iter().map(|mv| mv.index()).collect(),
        plan_txt: best.pv.iter().map(|&mv| mv_text(mv)).collect(),
        blue30: best.blue30,
        red30: best.red30,
        adjusted: final_ranked[0].0,
        red_fallbacks: best.fallbacks,
        beam_max_blue30: beam_lines
            .iter()
            .filter_map(|l| l.blue30)
            .fold(f64::NEG_INFINITY, f64::max),
    }
}

fn push(pv: &[Move], mv: Move) -> Vec<Move> {
    let mut pv = pv.to_vec();
    pv.push(mv);
    pv
}

/// Solve every (opener, line) pair in parallel threads; results keep input
/// order, so determinism is unaffected.
#[allow(dead_code)]
pub fn solve_all(lines: &[&RedLine], openers: &[usize]) -> Vec<Solved> {
    solve_all_with(lines, openers, BEAM, BRANCH)
}

/// [`solve_all`] with explicit beam width / branching.
pub fn solve_all_with(lines: &[&RedLine], openers: &[usize], beam: usize, branch: usize) -> Vec<Solved> {
    let mut out: Vec<Solved> = Vec::new();
    std::thread::scope(|scope| {
        let mut handles = Vec::new();
        for line in lines {
            for &opener in openers {
                handles.push(scope.spawn(move || solve_with(opener, line, beam, branch)));
            }
        }
        for h in handles {
            out.push(h.join().expect("solver thread"));
        }
    });
    out
}

// ---------------------------------------------------------------------------
// Runtime lookup (dose). Inert until the solved table is baked: KILL-0
// verified nothing, so `BAKED` is empty and every function below is
// intentionally dormant (dead-code silence is scoped to this section only).
// ---------------------------------------------------------------------------

/// One baked table entry: opener id + Blue's own-slot moves (own action 2
/// first) while the paired Red line stays on script.
#[allow(dead_code)]
#[derive(Clone, Copy, Debug)]
pub struct TableEntry {
    pub line: &'static str,
    pub opener: usize,
    /// Blue own-slot move ids, own action 2 first.
    pub plan: &'static [usize],
}

/// The baked dose table. Empty at kill-0 (nothing solved-and-reviewed yet);
/// the dose commit fills it from `probe_mirror_oracle` output.
#[allow(dead_code)]
pub static BAKED: LazyLock<Vec<TableEntry>> = LazyLock::new(Vec::new);

/// Our own (Blue) slots as history indices: totals 0,3,4,7,8,…
#[allow(dead_code)]
fn own_slots(total: usize) -> Vec<usize> {
    let mut slots = vec![0usize];
    let mut t = 3usize;
    while t < total {
        slots.push(t);
        if t + 1 < total {
            slots.push(t + 1);
        }
        t += 4;
    }
    slots
}

/// Red's slots as history indices: totals 1,2,5,6,…
#[allow(dead_code)]
fn red_slots(total: usize) -> Vec<usize> {
    let mut slots = Vec::new();
    let mut t = 1usize;
    while t < total {
        slots.push(t);
        if t + 1 < total {
            slots.push(t + 1);
        }
        t += 4;
    }
    slots
}

#[allow(dead_code)]
fn entry_line(entry: &TableEntry) -> Option<&'static RedLine> {
    RED_LINES.iter().find(|l| l.name == entry.line)
}

/// The runtime lookup: when Red is exactly on a recorded line, our opener
/// matches a baked entry for that line, and our own played moves match the
/// entry's plan prefix, return the next table move (if legal). Any Red
/// deviation kills the entry for the rest of the game (history never
/// un-deviates).
#[allow(dead_code)]
pub fn blue_counter(position: &Position, history: &[Move]) -> Option<Move> {
    let total = position.actions_played() as usize;
    if history.len() != total || position.to_move() != Player::Blue || total == 0 {
        return None;
    }
    for entry in BAKED.iter() {
        if history[0].index() != entry.opener {
            continue;
        }
        let Some(line) = entry_line(entry) else { continue };
        let rs = red_slots(total);
        if rs.len() > line.ids.len() {
            continue; // Red played past the recording: entry dead.
        }
        let mut on_script = true;
        for (k, &slot) in rs.iter().enumerate() {
            match Move::from_index(line.ids[k]) {
                Some(mv) if history[slot] == mv => {}
                _ => {
                    on_script = false;
                    break;
                }
            }
        }
        if !on_script {
            continue;
        }
        let os = own_slots(total);
        for (k, &slot) in os.iter().enumerate() {
            let want = if k == 0 { Some(entry.opener) } else { entry.plan.get(k - 1).copied() };
            match want {
                Some(id) if history[slot].index() == id => {}
                _ => return None, // we deviated from the plan: never resumes
            }
        }
        let next = entry.plan.get(os.len() - 1).copied()?;
        if let Some(mv) = Move::from_index(next) {
            if position.check_move(mv).is_ok() {
                return Some(mv);
            }
        }
        return None;
    }
    None
}
