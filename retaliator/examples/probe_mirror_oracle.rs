//! MIRROR-ORACLE kill-0 probe (v9 roadmap lane 5).
//!
//! Question (roadmap): can an OFFLINE beam-64 Blue search reach
//! **Blue @30 >= 35.0 in >= 8/9 site-forced openers** against the recorded
//! Red mirror line? Else KILL the idea.
//!
//! Lines solved (all byte-identical across their cited site games):
//! - `mirror16`  — the 5/5-mirror Red line (PRIMARY kill-0 gate)
//! - `vladnet13` — VladNet's memorized red book (robustness row)
//! - `gb13`      — Great Barrier's mirrored red book (robustness row)
//!
//! Blue's action 1 is the site-forced opener (not chosen); the solver plans
//! Blue from own action 2 to total 30. Red replays the recording while it
//! stays legal, then falls back to our reply model (`ranked` top) — fallback
//! counts are reported per line.
//!
//! Output also prints the prospective `MESH_B_ORACLE` table (per opener:
//! Blue's own-slot moves in text + ids) for the dose bake.
//!
//! Usage: cargo run --release --example probe_mirror_oracle
//! Env:   ORACLE_LINES=mirror16,vladnet13,gb13   (subset)
//!        ORACLE_OPENERS=0,1,2,…                (indices into OPENERS)
//!        ORACLE_BASELINE=1                     (harness check: replay the
//!        five recorded mirrors to action 30 and print their areas — must
//!        reproduce the idea's Blue 24-29 vs Red 37.3)
//!        ORACLE_PLAN_ONLY=1                    (skip solving; replay BAKED)

#[path = "../src/mirror_oracle.rs"]
mod mirror_oracle;

use mirror_oracle::{BLUE30_BAR, BLUE30_MIN_OPENERS, OPENERS, RED_LINES};

/// Harness validation: replay the five recorded mirror games to action 30
/// and print Blue/Red areas. Expect Blue 24-29 vs Red ~37.3 (v9-ideas #4 [R]).
fn baseline() {
    let mut paths: Vec<String> = std::env::args().skip(1).collect();
    if paths.is_empty() {
        for base in ["scratch/games", "../scratch/games", "../../scratch/games"] {
            if std::fs::read_dir(base).is_ok() {
                for entry in std::fs::read_dir(base).expect("scratch/games present") {
                    let p = entry.expect("dir entry").path();
                    let name = p.file_name().unwrap().to_string_lossy().to_string();
                    if name.starts_with("16840108")
                        || name.starts_with("21fc2945")
                        || name.starts_with("b4462808")
                        || name.starts_with("c20c750b")
                        || name.starts_with("c3c8cf5b")
                    {
                        paths.push(p.to_string_lossy().to_string());
                    }
                }
                paths.sort();
                break;
            }
        }
    }
    println!("BASELINE: five recorded mirrors, Blue/Red areas at action 30 (and final scores)");
    for path in &paths {
        let raw = std::fs::read_to_string(path).expect("game json");
        let v: serde_json::Value = serde_json::from_str(&raw).expect("game json parses");
        let ids: Vec<usize> = v["moves"]
            .as_array()
            .expect("moves array")
            .iter()
            .filter_map(|x| x.as_u64().map(|n| n as usize))
            .collect();
        let mut game = meridian_engine::Game::new();
        for &id in ids.iter().take(30) {
            let mv = meridian_engine::Move::from_index(id).expect("recorded id decodes");
            game.play(mv).expect("recorded move legal");
        }
        let pos = game.position();
        let b30 = pos.area(meridian_engine::Player::Blue).to_f64();
        let r30 = pos.area(meridian_engine::Player::Red).to_f64();
        // Final scores for provenance.
        let mut full = meridian_engine::Game::new();
        let mut final_scores = (0.0f64, 0.0f64);
        for &id in &ids {
            let mv = meridian_engine::Move::from_index(id).expect("recorded id decodes");
            full.play(mv).expect("recorded move legal");
        }
        let fp = full.position();
        final_scores = (
            fp.score(meridian_engine::Player::Blue).to_f64(),
            fp.score(meridian_engine::Player::Red).to_f64(),
        );
        println!(
            "  {} opener={}: blue@30={b30:.1} red@30={r30:.1} | final {final_scores:?}",
            &path.split('/').next_back().unwrap_or(path)[..8],
            ids[0],
        );
    }
}

fn main() {
    if std::env::var("ORACLE_BASELINE").is_ok() {
        return baseline();
    }
    println!("MIRROR-ORACLE kill-0: offline beam-{} Blue vs recorded Red lines", mirror_oracle::BEAM);
    println!("bar: Blue @30 >= {BLUE30_BAR} in >= {BLUE30_MIN_OPENERS}/{} openers (primary: mirror16)", OPENERS.len());
    println!();

    let lines: Vec<&mirror_oracle::RedLine> = std::env::var("ORACLE_LINES")
        .unwrap_or_else(|_| "mirror16,vladnet13,gb13".into())
        .split(',')
        .filter_map(|name| {
            let name = name.trim();
            RED_LINES.iter().find(|l| l.name == name)
        })
        .collect();
    let opener_idx: Vec<usize> = match std::env::var("ORACLE_OPENERS") {
        Ok(spec) => spec
            .split(',')
            .filter_map(|s| s.trim().parse::<usize>().ok())
            .filter(|&i| i < OPENERS.len())
            .collect(),
        Err(_) => (0..OPENERS.len()).collect(),
    };
    let openers: Vec<usize> = opener_idx.iter().map(|&i| OPENERS[i]).collect();

    let t0 = std::time::Instant::now();
    let beam_w: usize = std::env::var("ORACLE_BEAM").ok().and_then(|v| v.parse().ok()).unwrap_or(mirror_oracle::BEAM);
    let branch_w: usize = std::env::var("ORACLE_BRANCH").ok().and_then(|v| v.parse().ok()).unwrap_or(mirror_oracle::BRANCH);
    let solved = mirror_oracle::solve_all_with(&lines, &openers, beam_w, branch_w);
    println!("solved {} lines x {} openers in {:.1}s (beam-{beam_w}, branch-{branch_w})", lines.len(), openers.len(), t0.elapsed().as_secs_f64());

    for line in &lines {
        println!("=== Red line '{}' ({} recorded actions) ===", line.name, line.ids.len());
        println!("  recorded: {}", line.txt.join(" "));
        let mut pass = 0usize;
        let rs: Vec<&mirror_oracle::Solved> =
            solved.iter().filter(|s| s.line == line.name).collect();
        for s in &rs {
            let b30 = s.blue30.unwrap_or(f64::NAN);
            let r30 = s.red30.unwrap_or(f64::NAN);
            let ok = b30 >= BLUE30_BAR;
            pass += usize::from(ok);
            println!(
                "  opener {:>5}: blue@30={b30:5.1} red@30={r30:5.1} beam-max={:5.1} fb={} adj={:+9.1} {}",
                s.opener,
                s.beam_max_blue30,
                s.red_fallbacks,
                s.adjusted,
                if ok { "PASS" } else { "FAIL" },
            );
            println!("    plan: {}", s.plan_txt.join(" "));
            println!("    ids:  {:?}", s.plan);
        }
        let gate = if line.name == "mirror16" { " [PRIMARY kill-0 gate]" } else { " [robustness row]" };
        println!(
            "  -> Blue@30 >= {BLUE30_BAR}: {pass}/{}{} — {}",
            rs.len(),
            gate,
            if pass >= BLUE30_MIN_OPENERS { "GO" } else { "KILL" },
        );
        println!();
    }

    let mirror_pass = solved
        .iter()
        .filter(|s| s.line == "mirror16" && s.blue30.unwrap_or(f64::NAN) >= BLUE30_BAR)
        .count();
    let mirror_n = solved.iter().filter(|s| s.line == "mirror16").count();
    println!("KILL-0 VERDICT (mirror16, primary): {mirror_pass}/{mirror_n} openers at Blue@30 >= {BLUE30_BAR}");
    if mirror_pass >= BLUE30_MIN_OPENERS {
        println!("GO — bar met (>= {BLUE30_MIN_OPENERS}/{}); MIRROR-ORACLE proceeds to dose", OPENERS.len());
    } else {
        println!("KILL — bar not met (< {BLUE30_MIN_OPENERS}/{}); do not build the dose", OPENERS.len());
    }
}
