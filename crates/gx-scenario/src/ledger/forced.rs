//! `gx-scenario::ledger::forced`: `gx-ledger --forced-picks` (#6626): every
//! posed decision whose answers cannot differ ([`crate::run::engine::forced`])
//! in the tracked scenarios and in whole offers games (the Commander policy,
//! seed `cmdr_set::seed_of(n)`, as `gx-bench`'s `offers` plays them). A report;
//! each routine is judged apart. Design:
//! [16-scenarios.md](../../../../docs/hld/16-scenarios.md) ("Forced picks").

use crate::dsl;
use crate::ledger::Pin;
use crate::run::engine::forced::{self, Forced, Shape};
use crate::run::{self, CoreEngine};
use gx_bench::transition::n4::RealWorld;
use gx_core::control::{Outcome, game::Options};
use gx_state::event::EmitStore;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

/// One hit: where (a scenario path, or `offers seed N decision D`), the source
/// card's Oracle id when it is real, and what.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hit {
    pub at: String,
    pub oracle: Option<String>,
    pub forced: Forced,
}

impl Hit {
    /// `f` posed at `at`; `oracle(k)` is the Oracle id of card id `k + 1`.
    fn new(at: String, f: Forced, oracle: impl Fn(usize) -> Option<String>) -> Self {
        let oracle = f.card.and_then(|c| oracle(usize::from(c).checked_sub(1)?));
        Hit {
            at,
            oracle,
            forced: f,
        }
    }
}

/// Runs every tracked scenario once on the real engine: its forced decisions and how
/// many ran (in a scenario of real cards, card id `k` is its `k`th `def`).
pub fn corpus(root: &Path, pin: &Pin) -> (Vec<Hit>, usize) {
    let files = run::files(root);
    let per = run::par_map(&files, run::threads(), |p| {
        let (_, hits) = forced::collect(|| {
            let mut e = CoreEngine::new();
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                run::run_file(root, p, pin, &mut e);
                e.note_open_forced();
            }));
        });
        let at = p.strip_prefix(root).unwrap_or(p).display().to_string();
        let text = std::fs::read_to_string(p).unwrap_or_default();
        let defs = dsl::parse(&text).map_or_else(|_| Vec::new(), |s| s.defs);
        let oracle = |k: usize| defs.get(k)?.item.oracle.clone();
        let hits = hits.into_iter().map(|f| Hit::new(at.clone(), f, oracle));
        hits.collect::<Vec<_>>()
    });
    (per.into_iter().flatten().collect(), files.len())
}

/// Plays offers games `first..first + seeds` to their end or past turn `turns`,
/// gathering every forced decision; `Ok(None)` when the card-data release is absent.
pub fn offers(first: u64, seeds: u64, turns: u32) -> Result<Option<Vec<Hit>>, String> {
    let ids = match gx_bench::real_cmdr::load() {
        Ok(c) => c.oracle_ids,
        Err(gx_bench::real::Missing::Absent) => return Ok(None),
        Err(e) => return Err(format!("{e:?}")),
    };
    let (mut out, mut buf) = (Vec::new(), [0u32; 512]);
    for n in first..first + seeds {
        let start = RealWorld::commander_game(gx_bench::cmdr_set::seed_of(n), Options::DEFAULT);
        let Some((mut w, mut d, _)) = start.map_err(|e| format!("{e:?}"))? else {
            return Ok(None);
        };
        while w.stats.turns <= turns {
            let len = w.posed(&d, &mut buf).3;
            let g = w.position().0;
            if let Some(f) = forced::describe(&g.regions_ref(), &w.real.book, &d, &buf[..len]) {
                let at = format!("offers seed {n} decision {}", w.stats.decisions);
                out.push(Hit::new(at, f, |k| ids.get(k).cloned()));
            }
            match w.play(&d).map_err(|e| format!("seed {n}: {e:?}"))? {
                Outcome::Decision(next) => d = next,
                _ => break,
            }
        }
    }
    Ok(Some(out))
}

/// The report: a line per hit, a line per routine (decisions, places, Oracle
/// ids), then the count line. A place is a scenario or an offers seed.
pub fn lines<'a>(hits: &'a [Hit]) -> Vec<String> {
    let mut out = Vec::new();
    let mut groups: BTreeMap<&str, (usize, BTreeSet<&str>, BTreeSet<&str>)> = BTreeMap::new();
    let place = |h: &'a Hit| h.at.split(" decision ").next().unwrap_or_default();
    for h in hits {
        let f = &h.forced;
        let shape = if f.shape == Shape::All { "all" } else { "one" };
        let id = h.oracle.as_deref().unwrap_or("-");
        out.push(format!(
            "hit\t{}\tp{}\t{shape}\t{}\t{}\t{id}",
            h.at,
            f.seat + 1,
            f.options,
            f.routine
        ));
        let g = groups.entry(f.routine.as_str()).or_default();
        g.0 += 1;
        g.1.insert(place(h));
        g.2.extend(h.oracle.as_deref());
    }
    for (routine, (n, at, ids)) in &groups {
        let ids = ids.iter().copied().collect::<Vec<_>>().join(" ");
        out.push(format!(
            "routine\t{routine}\t{n} decisions\t{} places\t{ids}",
            at.len()
        ));
    }
    let places: BTreeSet<&str> = hits.iter().map(place).collect();
    out.push(format!(
        "forced-picks: {} decisions over {} scenarios, {} distinct routines",
        hits.len(),
        places.len(),
        groups.len()
    ));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hit(at: &str, routine: &str) -> Hit {
        Hit {
            at: at.into(),
            oracle: None,
            forced: Forced {
                seat: 0,
                shape: Shape::All,
                options: 3,
                routine: routine.into(),
                card: None,
            },
        }
    }

    /// Two seats; "each player sacrifices two creatures" (CR 701.21a, 608.2d), invented cards.
    /// p1 has three creatures (two of three: a choice), p2 exactly two (both owed: forced).
    const SAC_TWO: &str = "scenario sac-two\ncites 701.21a\nsource cr-rule 701.21a\nseats 2\n\
        format duel\n\
        def \"Grim Tithe\" sorcery cost {0} does \"LOAD r1, #767; CHOOSE_OBJ r0, #0, r1; MOVE_SET s0, #3, #2; RET\" filter \"creature\"\n\
        def \"Bramble Cub\" creature 1/1\n\n[setup]\n\
        card p1 battlefield \"Bramble Cub\" as @a1\ncard p1 battlefield \"Bramble Cub\" as @a2\n\
        card p1 battlefield \"Bramble Cub\" as @a3\ncard p2 battlefield \"Bramble Cub\" as @b1\n\
        card p2 battlefield \"Bramble Cub\" as @b2\ncard p1 library \"Filler Card\" x 5\n\
        card p2 library \"Filler Card\" x 5\ncard p1 hand \"Grim Tithe\" as @spell\n\
        turn p1 main1 number 3\npriority p1\n\n[actions]\np1 cast @spell\np1 pass\np2 pass\n\
        p1 choose @a1\np1 choose @a2\np2 choose @b1\np2 choose @b2\n\n[expect]\n\
        zone @a1 graveyard\nzone @a3 battlefield\nzone @b2 graveyard\n";

    #[test]
    fn a_forced_sacrifice_is_flagged_and_a_real_one_is_not() {
        let sc = dsl::parse(SAC_TWO).expect("parses");
        let pin = Pin::parse("701.21a\n");
        let (outcome, hits) = forced::collect(|| {
            let mut e = CoreEngine::new();
            let o = run::run(&sc, &pin, &mut e);
            e.note_open_forced();
            o
        });
        assert_eq!(outcome, run::Outcome::Pass);
        let got: Vec<(u8, Shape, usize)> =
            hits.iter().map(|f| (f.seat, f.shape, f.options)).collect();
        assert_eq!(got, [(1, Shape::All, 2)], "{hits:?}");
        assert!(
            hits[0]
                .routine
                .starts_with("Choose/Permanent/k8 CHOOSE_OBJ"),
            "{}",
            hits[0].routine
        );
    }

    #[test]
    fn the_count_line_counts_decisions_places_and_routines() {
        let mut h = vec![hit("a.scn", "R1"), hit("a.scn", "R2"), hit("b.scn", "R1")];
        // Two decisions of one offers game are one place.
        h.push(hit("offers seed 1 decision 5", "R1"));
        h.push(hit("offers seed 1 decision 9", "R1"));
        let l = lines(&h);
        assert_eq!(
            l.last().map(String::as_str),
            Some("forced-picks: 5 decisions over 3 scenarios, 2 distinct routines")
        );
        assert!(
            l.contains(&"routine\tR1\t4 decisions\t3 places\t".to_string()),
            "{l:?}"
        );
        assert_eq!(l[0], "hit\ta.scn\tp1\tall\t3\tR1\t-");
    }
}
