//! Interaction template `pick-bounds`, the library families: a search of a library (CR 701.23)
//! and a pick from a set of looked-at top cards (701.20e).
//!
//! Design: [16-scenarios.md](../../../../docs/hld/16-scenarios.md), "Interaction templates".
//! Same rule-first stance as [`super::picks`]: [`bounds`] is written from the rule over the
//! family's own parameters, never from the engine. A search's candidates are the cards of its
//! stated quality in the searched library; with a stated quality the searcher may find fewer
//! than asked, none included, even when matching cards are there (701.23b); with no stated
//! quality it must find as many as it can (701.23c, 701.23d, 609.3). A look's candidates are the
//! matching cards among the looked-at cards, and its bounds are the stated ones, clamped as every
//! pick list's (609.3, 101.3). A matching card in another zone, another library or below the
//! looked-at cards is never offered. Deterministic: fixed axes, no sample.

use super::Case;
use super::expand::Bindings;
use super::picks::{ANY, clamp, spread, step};

const TPL: &str = include_str!("../../templates/pick-bounds.tpl");
/// The count word's flag of a pick among the looked-at cards (`exec::library::SEARCH_LOOK`).
const LOOK: u32 = 0x8000;

/// The bounds `(min, max)` a search for `q` cards poses (`q` is [`ANY`] for any number): with a
/// stated quality none need be found (CR 701.23b); with none all `q` must be (701.23c, 701.23d).
/// "Any number" admits none either way. The candidates clamp them later ([`clamp`]).
pub fn bounds(quality: bool, q: u8) -> (u8, u8) {
    if quality || q == ANY { (0, q) } else { (q, q) }
}

/// What is picked from.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Pool {
    /// A search of the searcher's own library, for cards of a stated quality or for any cards.
    Search { quality: bool },
    /// A look at the top cards of the caster's library, then a pick of creature cards among them.
    Look,
}

/// One case: what is picked from, who picks, the bounds, the table, the candidates and the picks.
struct Find {
    from: Pool,
    /// The target opponent searches, not the caster.
    opp: bool,
    bounds: (u8, u8),
    seats: u8,
    n: u8,
    k: u8,
}

impl Find {
    fn name(&self) -> String {
        let (min, max) = self.bounds;
        let max = if max == ANY {
            "any".into()
        } else {
            max.to_string()
        };
        let what = match self.from {
            Pool::Search { quality: true } => "search-quality-",
            Pool::Search { quality: false } => "search-plain-",
            Pool::Look => "look-",
        };
        let who = match (self.from, self.opp) {
            (Pool::Look, _) => "",
            (_, true) => "opp-",
            (_, false) => "you-",
        };
        let (n, k, s) = (self.n, self.k, self.seats);
        format!("tpl-pick-bounds-{what}{who}{min}-{max}-n{n}-k{k}-s{s}")
    }

    /// The seat that picks, whose library is searched: the caster or its target opponent.
    fn chooser(&self) -> u8 {
        if self.opp { self.seats / 2 + 1 } else { 1 }
    }

    /// A seat other than the chooser, whose library holds a matching decoy.
    fn away(&self) -> u8 {
        if self.chooser() == 1 { 2 } else { 1 }
    }

    fn quality(&self) -> bool {
        self.from != Pool::Search { quality: false }
    }

    fn def(&self) -> String {
        let (min, max) = self.bounds;
        let counts = u32::from(min) << 8 | u32::from(max);
        let filter = if self.quality() {
            "creature in-library"
        } else {
            "in-library"
        };
        let (pre, does) = match (self.from, self.opp) {
            (Pool::Look, _) => (
                "",
                format!(
                    "TAKE_TOP s1, ctx.controller, #{}; BATCH_OPEN; FOR_EACH_IN r0, s1, #5; \
                     LOOK_AT r0, ctx.controller; NEXT #2; BATCH_CLOSE; LOAD r1, #{}; \
                     SEARCH r1, #0, ctx.controller; SET_OP s1, s0, #3; MOVE_SET s0, #1, #0; \
                     MOVE_SET s1, #3, #0; RET",
                    self.n + 1,
                    counts | LOOK
                ),
            ),
            (_, opp) => (
                if opp { "target opponent " } else { "" },
                format!(
                    "LOAD r1, #{counts}; SEARCH r1, #0, {}; MOVE_SET s0, #1, #0; RET",
                    if opp { "r0" } else { "ctx.controller" }
                ),
            ),
        };
        format!("def \"Gen Pick\" sorcery cost {{0}} {pre}does \"{does}\" filter \"{filter}\"")
    }

    /// The decoys never offered: a noncreature among the candidates' cards (a stated quality),
    /// and a creature card in the searcher's graveyard and in another library, or below the
    /// looked-at cards.
    fn decoys(&self) -> Vec<&'static str> {
        let mut v = Vec::new();
        if self.quality() {
            v.push("@other");
        }
        match self.from {
            Pool::Look => v.push("@below"),
            Pool::Search { .. } => v.extend(["@near", "@elsewhere"]),
        }
        v
    }

    /// What one pick shows, `picked` made: each candidate offered unless picked, no decoy, and
    /// `done` as [`step`] says.
    fn listing(&self, picked: u8, done: bool) -> String {
        let off = |yes: bool| if yes { "offered" } else { "not-offered" };
        let mut out = vec![format!("decision p{} choose", self.chooser())];
        out.extend((0..self.n).map(|i| format!("{} choose @c{}", off(i >= picked), i + 1)));
        out.extend(
            self.decoys()
                .iter()
                .map(|d| format!("not-offered choose {d}")),
        );
        out.push(format!("{} choose done", off(done)));
        out.join("\n")
    }

    /// The setup lines: the searched library holds the candidates first, on top, then a
    /// noncreature (a stated quality) and, for a look, a creature under the looked-at cards.
    fn setup(&self) -> Vec<String> {
        let c = self.chooser();
        let mut setup: Vec<String> = (1..=self.n)
            .map(|i| format!("card p{c} library \"Gen Cub\" as @c{i}"))
            .collect();
        if self.quality() {
            setup.push(format!("card p{c} library \"Gen Relic\" as @other"));
        }
        if self.from == Pool::Look {
            setup.push(format!("card p{c} library \"Gen Cub\" as @below"));
        } else {
            setup.push(format!("card p{c} graveyard \"Gen Cub\" as @near"));
            let a = self.away();
            setup.push(format!("card p{a} library \"Gen Cub\" as @elsewhere"));
        }
        let others = (1..=self.seats).filter(|&s| s != c);
        setup.extend(others.map(|s| format!("card p{s} library \"Filler Card\" x 5")));
        setup
    }

    /// The final facts: the first `k` candidates in the hand; the rest stay in the library from
    /// a search, or go to the graveyard with the noncreature from a look; no decoy moves.
    fn facts(&self) -> Vec<String> {
        let look = self.from == Pool::Look;
        let rest = if look { "graveyard" } else { "library" };
        let mut facts = vec!["decision p1 priority main1".to_string()];
        facts.extend((1..=self.n).map(|i| {
            let z = if i <= self.k { "hand" } else { rest };
            format!("zone @c{i} {z}")
        }));
        if self.quality() {
            facts.push(format!("zone @other {rest}"));
        }
        if look {
            facts.push("zone @below library".into());
        } else {
            facts.extend([
                "zone @near graveyard".into(),
                "zone @elsewhere library".into(),
            ]);
        }
        facts
    }

    fn case(&self) -> Case {
        let (min, max) = self.bounds;
        let c = self.chooser();
        let mut steps = String::new();
        for p in 0..=self.k {
            let Some(done) = step(min, max, self.n, p) else {
                break;
            };
            let act = if p < self.k {
                format!("p{c} choose @c{}", p + 1)
            } else {
                format!("p{c} choose done")
            };
            steps += &format!(
                "\n\n[expect]\n{}\n\n[actions]\n{act}",
                self.listing(p, done)
            );
        }
        let target = if self.opp {
            format!(" target p{c}")
        } else {
            String::new()
        };
        let passes: Vec<String> = (1..=self.seats).map(|s| format!("p{s} pass")).collect();
        let cast = format!("p1 cast @pick{target}\n{}", passes.join("\n"));
        let (cites, source) = match self.from {
            Pool::Search { quality: true } => ("701.23 701.23a 701.23b 609.3", "701.23b"),
            Pool::Search { quality: false } => ("701.23 701.23c 701.23d 609.3", "701.23c"),
            Pool::Look => ("701.20e 608.2d 609.3 101.3", "701.20e"),
        };
        let b = Bindings::from([
            ("name", self.name()),
            ("cites", cites.into()),
            ("source", source.into()),
            ("active", "p1".into()),
            ("seats", self.seats.to_string()),
            ("def", self.def()),
            ("setup", self.setup().join("\n")),
            ("cast", cast),
            ("steps", steps),
            ("facts", self.facts().join("\n")),
        ]);
        Case::new("pick-bounds", &b, TPL)
    }
}

/// Every case, in a fixed order: a search with a stated quality for one, two or any number, and
/// with none for one or two (any number admits none, so it is the first kind), by the caster or
/// its target opponent, two seats and four; then a look at four seats with each bound of the
/// permanent family. Each candidate count, and each number of picks the clamped bounds allow.
pub fn cases() -> Vec<Case> {
    let searches = [(true, 1), (true, 2), (true, ANY), (false, 1), (false, 2)]
        .into_iter()
        .flat_map(|(quality, q)| {
            [false, true].into_iter().flat_map(move |opp| {
                [2, 4].map(|seats| (Pool::Search { quality }, opp, bounds(quality, q), seats))
            })
        });
    let looks =
        [(0, 1), (1, 1), (0, 2), (1, 2), (2, 2), (0, ANY)].map(|b| (Pool::Look, false, b, 4));
    let mut out = Vec::new();
    for (from, opp, bounds, seats) in searches.chain(looks) {
        for n in spread(bounds) {
            let (lo, hi) = clamp(bounds.0, bounds.1, n);
            out.extend((lo..=hi).map(|k| {
                Find {
                    from,
                    opp,
                    bounds,
                    seats,
                    n,
                    k,
                }
                .case()
            }));
        }
    }
    out
}
