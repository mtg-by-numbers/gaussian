//! The common match vocabulary of `[run]`: `pairs`, `first_seed`, `seat_swap`,
//! `a`, `b`, `max_turns`, `max_decisions`, and the policy spec grammar
//! (see "Match keys" in `runs/README.md`).

use super::runfile::{Orders, SeatSpec};
use super::search::read_search;

/// The decisions per game when neither `cap` nor `max_decisions` is given.
pub const DEFAULT_CAP: u64 = 20_000;

/// A refused key: the key (to find its line) and the message.
pub type Refusal = (&'static str, String);

/// The match keys of `[run]`, as written.
#[derive(Clone, Debug, Default)]
pub struct Keys {
    pub pairs: Option<u64>,
    pub first_seed: Option<u64>,
    pub seat_swap: Option<bool>,
    pub a: Option<String>,
    pub b: Option<String>,
    pub max_turns: Option<u32>,
    pub max_decisions: Option<u64>,
}

impl Keys {
    /// Whether any key is given.
    pub fn any(&self) -> bool {
        self.pairs.is_some()
            || self.first_seed.is_some()
            || self.seat_swap.is_some()
            || self.a.is_some()
            || self.b.is_some()
            || self.max_turns.is_some()
            || self.max_decisions.is_some()
    }
}

/// What the keys the file also wrote say, for the conflict checks.
pub struct Given {
    pub seeds: bool,
    pub orders: bool,
    pub cap: Option<u64>,
    /// `[[seat]]` entries.
    pub seat_tables: usize,
    /// `[game] seats`.
    pub game_seats: u8,
}

/// What the match keys decide; `None` leaves the run file's own key standing.
#[derive(Debug, Default)]
pub struct Resolved {
    pub seeds: Option<(u64, u64)>,
    pub orders: Option<Orders>,
    /// Always four entries.
    pub seats: Option<Vec<SeatSpec>>,
    pub cap: Option<u64>,
    /// `seat_swap = true`: each deal is played twice, the policies of seat
    /// positions 0 and 1 swapped in the second game.
    pub swap: bool,
    /// `max_turns`.
    pub max_turns: Option<u32>,
}

/// The mark a swapped game's order name carries (`0123s`): the same deal as
/// `0123`, the policies of seat positions 0 and 1 exchanged.
pub const SWAP_MARK: char = 's';

/// Whether `order` names a game with the two policies swapped.
pub fn is_swapped(order: &str) -> bool {
    order.ends_with(SWAP_MARK)
}

/// One policy spec: `random`, or `pimc:sims=N:depth=D:<world>` with the
/// parts in any order. `random` is the `uniform` policy. `pimc` is the flat
/// search (`strategy = "flat"`): `sims` its simulations, `depth` its walk cap
/// (`max_steps`), `closedlist` the masked determinisation every search seat
/// deals (`gx_search::determinise`). Worlds that reveal hidden cards
/// (`truelist`, `peek`) have no mode in `gx-search` and are refused.
pub fn policy_spec(spec: &str) -> Result<SeatSpec, String> {
    if spec == "random" {
        return Ok(SeatSpec::of("uniform".into()));
    }
    let Some(rest) = spec
        .strip_prefix("pimc:")
        .or((spec == "pimc").then_some(""))
    else {
        return Err(format!(
            "unknown policy spec `{spec}`; valid: `random`, `pimc:sims=N:depth=D:closedlist`"
        ));
    };
    let (mut sims, mut depth, mut world) = (None, None, None);
    for part in rest.split(':').filter(|p| !p.is_empty()) {
        match part.split_once('=') {
            Some((k @ ("sims" | "depth"), v)) => {
                let slot = if k == "sims" { &mut sims } else { &mut depth };
                if slot.is_some() {
                    return Err(format!("`{k}` twice in `{spec}`"));
                }
                let n: u32 = v
                    .parse()
                    .map_err(|_| format!("`{part}` is not a number in `{spec}`"))?;
                if n == 0 {
                    return Err(format!("`{k}` is at least 1 in `{spec}`"));
                }
                *slot = Some(n);
            }
            Some((k, _)) => return Err(format!("unknown pimc key `{k}` in `{spec}`")),
            None => {
                if world.replace(part).is_some() {
                    return Err(format!("one world only in `{spec}`"));
                }
            }
        }
    }
    let sims = sims.ok_or_else(|| format!("`{spec}` needs `sims=N`"))?;
    let depth = depth.ok_or_else(|| format!("`{spec}` needs `depth=D`"))?;
    match world.ok_or_else(|| format!("`{spec}` needs a world: `closedlist`"))? {
        "closedlist" => {}
        w @ ("truelist" | "peek") => {
            return Err(format!(
                "pimc world `{w}` is not supported: gx-search deals every world from what the searching seat may know (gx_search::determinise) and has no mode that reveals hidden cards"
            ));
        }
        w => {
            return Err(format!("unknown pimc world `{w}`; valid: `closedlist`"));
        }
    }
    let table: toml::Table = toml::from_str(&format!(
        "strategy = \"flat\"\nsims = {sims}\nmax_steps = {depth}\n"
    ))
    .map_err(|e| e.to_string())?;
    let search = read_search(&table).map_err(|(_, m)| m)?;
    Ok(SeatSpec {
        policy: super::runfile::SEARCH.to_owned(),
        search: Some(search),
    })
}

/// Checks the match keys against each other and against what else the file
/// wrote, and maps them onto the run's own settings.
pub fn resolve(k: &Keys, g: &Given) -> Result<Resolved, Refusal> {
    let mut out = Resolved::default();
    if let Some(n) = k.pairs {
        if g.seeds {
            return Err((
                "pairs",
                "`pairs` and `seeds` both name the seeds; give one".into(),
            ));
        }
        if n == 0 {
            return Err(("pairs", "`pairs` is at least 1".into()));
        }
        let first = k.first_seed.unwrap_or(0);
        let Some(last) = first.checked_add(n - 1) else {
            return Err(("pairs", "`first_seed` + `pairs` overflows".into()));
        };
        out.seeds = Some((first, last));
    } else if k.first_seed.is_some() {
        return Err(("first_seed", "`first_seed` is for `pairs`".into()));
    }
    if let Some(swap) = k.seat_swap {
        if g.orders {
            return Err((
                "seat_swap",
                "`seat_swap` and `orders` both name the seat orders; give one".into(),
            ));
        }
        if g.game_seats != 2 {
            return Err((
                "seat_swap",
                "`seat_swap` is for a two-seat run: set `[game] seats = 2`".into(),
            ));
        }
        // One deal per seed; with `swap` it is played a second time with the
        // policies of seat positions 0 and 1 exchanged.
        out.orders = Some(Orders::List(vec![[0, 1, 2, 3]]));
        out.swap = swap;
    }
    match (&k.a, &k.b) {
        (None, None) => {}
        (Some(a), Some(b)) => {
            if g.seat_tables > 0 {
                return Err((
                    "a",
                    "`a` and `b` replace `[[seat]]`: give one or the other".into(),
                ));
            }
            if g.game_seats != 2 {
                return Err((
                    "a",
                    "`a` and `b` are for a two-seat run: set `[game] seats = 2`".into(),
                ));
            }
            let a = policy_spec(a).map_err(|m| ("a", m))?;
            let b = policy_spec(b).map_err(|m| ("b", m))?;
            // Seat 0 plays `a`, seat 1 `b`; the two seats a two-seat game
            // never deals to take `b`'s policy.
            out.seats = Some(vec![a, b.clone(), b.clone(), b]);
        }
        _ => return Err(("a", "`a` and `b` go together".into())),
    }
    match k.max_turns {
        Some(0) => return Err(("max_turns", "`max_turns` is at least 1".into())),
        t => out.max_turns = t,
    }
    match (k.max_decisions, g.cap) {
        (Some(_), Some(_)) => {
            return Err((
                "max_decisions",
                "`max_decisions` and `cap` are the same limit; give one".into(),
            ));
        }
        (Some(0), None) => {
            return Err(("max_decisions", "`max_decisions` is at least 1".into()));
        }
        (Some(n), None) => out.cap = Some(n),
        _ => {}
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::super::runfile::RunFile;
    use super::super::search::Strategy;

    fn file(run: &str, tail: &str) -> String {
        let seat = if run.contains("a = ") || tail.contains("[[seat]]") {
            ""
        } else {
            "\n[[seat]]\npolicy = \"commander\"\n"
        };
        format!(
            "[run]\nname = \"t\"\ndecks = [\"a\", \"b\", \"c\", \"d\"]\nout = \"o\"\n{run}\n[game]\nseats = 2\n{tail}{seat}"
        )
    }

    fn parse(text: &str) -> Result<RunFile, String> {
        RunFile::parse(Path::new("f.toml"), text, super::super::policies())
    }

    fn err(text: &str) -> String {
        parse(text).expect_err("accepted")
    }

    #[test]
    fn pairs_are_seeds_from_zero() {
        let rf = parse(&file("pairs = 3\n", "")).unwrap_err_or_ok();
        assert_eq!(rf.run.seeds, (0, 2));
    }

    trait Ok2 {
        fn unwrap_err_or_ok(self) -> RunFile;
    }
    impl Ok2 for Result<RunFile, String> {
        fn unwrap_err_or_ok(self) -> RunFile {
            self.unwrap_or_else(|e| panic!("{e}"))
        }
    }

    #[test]
    fn pairs_start_at_first_seed() {
        let rf = parse(&file("pairs = 4\nfirst_seed = 10\n", "")).unwrap_err_or_ok();
        assert_eq!(rf.run.seeds, (10, 13));
    }

    #[test]
    fn seat_swap_keeps_the_deal_and_swaps_the_policies() {
        let on = parse(&file("pairs = 1\nseat_swap = true\n", "")).unwrap_err_or_ok();
        assert_eq!(on.run.orders.list(), vec![[0, 1, 2, 3]]);
        assert!(on.run.swap);
        let off = parse(&file("pairs = 1\nseat_swap = false\n", "")).unwrap_err_or_ok();
        assert_eq!(off.run.orders.list(), vec![[0, 1, 2, 3]]);
        assert!(!off.run.swap);
    }

    #[test]
    fn a_and_b_seat_a_two_seat_run() {
        let rf = parse(&file(
            "pairs = 1\na = \"pimc:sims=8:depth=16:closedlist\"\nb = \"random\"\n",
            "",
        ))
        .unwrap_err_or_ok();
        assert_eq!(rf.seats.len(), 4);
        let s = rf.seats[0].search.expect("a searches");
        assert_eq!(s.strategy, Strategy::Flat);
        assert_eq!(s.config.sims, 8);
        assert_eq!(s.config.walk_cap, 16);
        assert!(rf.seats[1..].iter().all(|x| x.policy == "uniform"));
        assert_eq!(rf.seats[1].search, None);
        // b may search too, and a may be random.
        let rf = parse(&file(
            "pairs = 1\na = \"random\"\nb = \"pimc:sims=4:depth=8:closedlist\"\n",
            "",
        ))
        .unwrap_err_or_ok();
        assert_eq!(rf.seats[0].policy, "uniform");
        assert!(rf.seats[1].search.is_some());
    }

    #[test]
    fn spec_grammar_accepts_each_form() {
        for spec in [
            "random",
            "pimc:sims=1:depth=1:closedlist",
            "pimc:depth=5:closedlist:sims=9",
        ] {
            let t = file(&format!("pairs = 1\na = \"{spec}\"\nb = \"random\"\n"), "");
            parse(&t).unwrap_or_else(|e| panic!("{spec}: {e}"));
        }
    }

    #[test]
    fn spec_grammar_refuses_by_name() {
        let cases = [
            ("peek", "unknown policy spec `peek`"),
            ("", "unknown policy spec ``"),
            ("pimc", "needs `sims=N`"),
            ("pimc:sims=8:depth=16", "needs a world"),
            ("pimc:sims=8:closedlist", "needs `depth=D`"),
            ("pimc:depth=8:closedlist", "needs `sims=N`"),
            ("pimc:sims=0:depth=8:closedlist", "`sims` is at least 1"),
            ("pimc:sims=8:depth=0:closedlist", "`depth` is at least 1"),
            ("pimc:sims=x:depth=8:closedlist", "`sims=x` is not a number"),
            ("pimc:sims=8:sims=9:depth=8:closedlist", "`sims` twice"),
            ("pimc:sims=8:depth=8:closedlist:truelist", "one world"),
            (
                "pimc:sims=8:depth=8:wat=1:closedlist",
                "unknown pimc key `wat`",
            ),
            (
                "pimc:sims=8:depth=8:peek",
                "pimc world `peek` is not supported",
            ),
            (
                "pimc:sims=8:depth=8:truelist",
                "pimc world `truelist` is not supported",
            ),
            ("pimc:sims=8:depth=8:zzz", "unknown pimc world `zzz`"),
        ];
        for (spec, want) in cases {
            let e = err(&file(
                &format!("pairs = 1\na = \"{spec}\"\nb = \"random\"\n"),
                "",
            ));
            assert!(e.starts_with("f.toml:"), "{e}");
            assert!(e.contains(want), "{spec}: {e}");
        }
    }

    #[test]
    fn max_decisions_is_the_decision_cap() {
        let rf = parse(&file("pairs = 1\nmax_decisions = 777\n", "")).unwrap_err_or_ok();
        assert_eq!(rf.run.cap, 777);
        let rf = parse(&file("pairs = 1\n", "")).unwrap_err_or_ok();
        assert_eq!(rf.run.cap, 20_000);
        let e = err(&file("pairs = 1\nmax_decisions = 5\ncap = 6\n", ""));
        assert!(e.contains("`max_decisions` and `cap`"), "{e}");
        let e = err(&file("pairs = 1\nmax_decisions = 0\n", ""));
        assert!(e.contains("`max_decisions` is at least 1"), "{e}");
    }

    #[test]
    fn max_turns_is_the_runs_turn_cap_and_defaults_to_the_old_one() {
        let rf = parse(&file("pairs = 1\n", "")).unwrap_err_or_ok();
        assert_eq!(rf.run.max_turns, super::super::game::TURNS);
        let rf = parse(&file("pairs = 1\nmax_turns = 5\n", "")).unwrap_err_or_ok();
        assert_eq!(rf.run.max_turns, 5);
        let e = err(&file("pairs = 1\nmax_turns = 0\n", ""));
        assert!(e.contains("`max_turns` is at least 1"), "{e}");
    }

    #[test]
    fn conflicts_are_refused_by_name() {
        let cases = [
            ("pairs = 2\nseeds = [1, 2]\n", "`pairs` and `seeds`"),
            (
                "first_seed = 3\nseeds = [1, 2]\n",
                "`first_seed` is for `pairs`",
            ),
            ("first_seed = 3\n", "`first_seed` is for `pairs`"),
            ("pairs = 0\n", "`pairs` is at least 1"),
            (
                "pairs = 1\nseat_swap = true\norders = \"cyclic\"\n",
                "`seat_swap` and `orders`",
            ),
            ("pairs = 1\na = \"random\"\n", "`a` and `b` go together"),
            ("pairs = 1\nb = \"random\"\n", "`a` and `b` go together"),
        ];
        for (run, want) in cases {
            let e = err(&file(run, ""));
            assert!(e.contains(want), "{run}: {e}");
        }
        // a and b with [[seat]], or in a four-seat run.
        let seat = "\n[[seat]]\npolicy = \"commander\"\n";
        let e = err(&file("pairs = 1\na = \"random\"\nb = \"random\"\n", seat));
        assert!(e.contains("`a` and `b` replace `[[seat]]`"), "{e}");
        let four = file("pairs = 1\na = \"random\"\nb = \"random\"\n", "")
            .replace("seats = 2", "seats = 4");
        assert!(err(&four).contains("two-seat run"), "{}", err(&four));
        let swap4 = file("pairs = 1\nseat_swap = true\n", seat).replace("seats = 2", "seats = 4");
        assert!(err(&swap4).contains("`seat_swap` is for a two-seat run"));
    }

    #[test]
    fn continuous_mode_reads_none_of_them() {
        let t = "[run]\nname = \"c\"\nmode = \"continuous\"\nbatch = 2\ncursor = \"c\"\nout = \"o\"\npairs = 2\n\n[[table]]\nname = \"t\"\ndecks = [\"a\", \"b\", \"c\", \"d\"]\n";
        let e = err(t);
        assert!(e.contains("continuous mode"), "{e}");
    }

    #[test]
    fn existing_files_keep_their_meaning() {
        let t = "[run]\nname = \"t\"\ndecks = [\"a\", \"b\", \"c\", \"d\"]\nseeds = [1, 3]\ncap = 99\nout = \"o\"\n\n[[seat]]\npolicy = \"commander\"\n";
        let rf = parse(t).unwrap_err_or_ok();
        assert_eq!((rf.run.seeds, rf.run.cap), ((1, 3), 99));
        assert_eq!(rf.run.orders.list().len(), 4);
    }
}
