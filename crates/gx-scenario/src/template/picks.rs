//! Interaction template `pick-bounds`: a pick list of permanents at its bounds.
//!
//! Design: [16-scenarios.md](../../../../docs/hld/16-scenarios.md), "Interaction templates".
//! The family reads no card. An expected fact comes from [`step`], written from the rule over
//! the family's own parameters and never from the engine: a pick list takes as many as it can up
//! to its maximum (CR 609.3, 101.3), so both bounds clamp to the candidates; a pick is asked while
//! fewer than the clamped maximum are made, `done` is offered once the clamped minimum is
//! (608.2d), and a picked permanent is no candidate again. Two ways to pick: a resolving spell's
//! pick list, chosen by its controller or by its target opponent, and a spell's target word as it
//! is cast (601.2c): up to one, up to two (one word, so the second differs from the first) or
//! exactly the announced X (107.3a). Deterministic: fixed axes, no sample, no clock, no random
//! source.

use super::expand::Bindings;
use super::face::Corpus;
use super::{Case, Expansion};

const TPL: &str = include_str!("../../templates/pick-bounds.tpl");
/// The count word's "any number" (CR 609.3).
pub const ANY: u8 = 255;

/// The bounds `(min, max)` with `n` candidates: never more picks than candidates, and so the
/// minimum is never above them either (CR 609.3, 101.3).
pub fn clamp(min: u8, max: u8, n: u8) -> (u8, u8) {
    let hi = max.min(n);
    (min.min(hi), hi)
}

/// What is asked once `picked` picks are made: `None` when no pick is asked (the choice is over),
/// else whether `done` is offered (CR 608.2d, 609.3).
pub fn step(min: u8, max: u8, n: u8, picked: u8) -> Option<bool> {
    let (lo, hi) = clamp(min, max, n);
    (picked < hi).then_some(picked >= lo)
}

/// Who picks, and when.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Route {
    /// A resolving spell's pick list, chosen by its controller (CR 608.2d).
    Controller,
    /// A resolving spell's pick list, chosen by its target opponent.
    Opponent,
    /// The spell's target word, chosen by its caster as it is cast (CR 601.2c).
    Target,
}

impl Route {
    const ALL: [Route; 3] = [Route::Controller, Route::Opponent, Route::Target];

    fn word(self) -> &'static str {
        match self {
            Route::Controller => "you",
            Route::Opponent => "opp",
            Route::Target => "target",
        }
    }

    /// The `(min, max)` pairs crossed. A target word is up to one, up to two, or exactly X = 2.
    fn bounds(self) -> &'static [(u8, u8)] {
        match self {
            Route::Target => &[(0, 1), (0, 2), (2, 2)],
            _ => &[(0, 1), (1, 1), (0, 2), (1, 2), (2, 2), (0, ANY)],
        }
    }
}

fn tag(route: Route, (min, max): (u8, u8)) -> String {
    match (route, max) {
        (Route::Target, _) if min > 0 => format!("x{max}"),
        (Route::Target, _) => format!("up{max}"),
        (_, ANY) => format!("{min}-any"),
        _ => format!("{min}-{max}"),
    }
}

/// The candidate counts crossed: none, one, one under the minimum, the minimum, the maximum and
/// one over it (three for "any number"). A word of exactly X with fewer than X candidates cannot
/// be cast at all (CR 601.2c), so it has X and X + 1.
fn counts(route: Route, (min, max): (u8, u8)) -> Vec<u8> {
    if route == Route::Target && min > 0 {
        vec![min, min + 1]
    } else {
        spread((min, max))
    }
}

/// The candidate counts of a pick list of bounds `(min, max)`: none, one, one under the minimum,
/// the minimum, the maximum and one over it, or none, one and three for "any number".
pub(super) fn spread((min, max): (u8, u8)) -> Vec<u8> {
    let mut v = if max == ANY {
        vec![0, 1, 3]
    } else {
        let mut v = vec![0, 1, min, max, max + 1];
        v.extend(min.checked_sub(1));
        v
    };
    v.sort_unstable();
    v.dedup();
    v
}

/// One case: the route, its bounds, the table, the candidates and how many are picked.
struct Pick {
    /// Cards of the chooser's hand (a discard, CR 701.9a) rather than permanents.
    hand: bool,
    route: Route,
    bounds: (u8, u8),
    seats: u8,
    n: u8,
    k: u8,
}

impl Pick {
    fn name(&self) -> String {
        let (r, h) = (self.route.word(), if self.hand { "hand-" } else { "" });
        let (t, n, k, s) = (tag(self.route, self.bounds), self.n, self.k, self.seats);
        format!("tpl-pick-bounds-{h}{r}-{t}-n{n}-k{k}-s{s}")
    }

    /// The seat that picks: the caster, or its target opponent (the seat across the table).
    fn chooser(&self) -> u8 {
        match self.route {
            Route::Opponent => self.seats / 2 + 1,
            _ => 1,
        }
    }

    /// The candidates' controller, the decoy's controller and the decoy's card: a creature the
    /// filter's controller does not have, or a target word's noncreature.
    fn places(&self) -> (u8, u8, &'static str) {
        match self.route {
            // A hand's candidates and its artifact decoy are the chooser's own cards.
            _ if self.hand => (self.chooser(), self.chooser(), "Gen Relic"),
            Route::Controller => (1, 2, "Gen Cub"),
            Route::Opponent => (self.chooser(), 1, "Gen Cub"),
            Route::Target => (2, 2, "Gen Relic"),
        }
    }

    fn def(&self) -> String {
        let (min, max) = self.bounds;
        let (op, then, filter) = if self.hand {
            ("CHOOSE_HAND r2", "MOVE_SET s2, #3, #4", "creature in-hand")
        } else {
            (
                "CHOOSE_OBJS r6",
                "BATCH_OPEN; FOR_EACH_IN r1, s0, #10; TAP r1; NEXT #7; BATCH_CLOSE",
                "",
            )
        };
        let pick = |seat: &str| {
            format!(
                "LOAD r5, #{max}; MUL r5, r5, #256; ADD r5, r5, #{min}; MUL r5, r5, #256; \
                 ADD r5, r5, {seat}; {op}, #0, r5; {then}; RET"
            )
        };
        let words = match self.route {
            Route::Controller => {
                let f = if self.hand {
                    filter
                } else {
                    "creature you-control"
                };
                format!("does \"{}\" filter \"{f}\"", pick("ctx.controller"))
            }
            Route::Opponent => {
                let f = if self.hand {
                    filter
                } else {
                    "creature opponent-controls"
                };
                format!("target opponent does \"{}\" filter \"{f}\"", pick("r0"))
            }
            Route::Target => {
                let x = if min > 0 { " x-count" } else { "" };
                let mut w = format!("target creature up-to{x}");
                if max == 2 {
                    w += &format!(" target creature up-to word{x}");
                }
                let taps = (0..max).map(|i| format!("TAP r{i}; ")).collect::<String>();
                let x = if min > 0 { "x " } else { "" };
                format!("{x}{w} does \"{taps}RET\"")
            }
        };
        format!("def \"Gen Pick\" sorcery cost {{0}} {words}")
    }

    /// What one pick shows, `picked` made: each candidate offered unless picked, the decoy never,
    /// and `done` as [`step`] says.
    fn listing(&self, picked: u8, done: bool) -> String {
        let w = if self.route == Route::Target {
            "target"
        } else {
            "choose"
        };
        let off = |yes: bool| if yes { "offered" } else { "not-offered" };
        let mut out = vec![format!("decision p{} choose", self.chooser())];
        out.extend((0..self.n).map(|i| format!("{} {w} @c{}", off(i >= picked), i + 1)));
        out.push(format!("not-offered {w} @other"));
        if self.hand {
            out.push(format!("not-offered {w} @elsewhere"));
        }
        out.push(format!("{} choose done", off(done)));
        out.join("\n")
    }

    /// The setup lines: the candidates, the decoys, the mana of an X word and the libraries.
    fn setup(&self) -> Vec<String> {
        let min = self.bounds.0;
        let (own, other, card) = self.places();
        let zone = if self.hand { "hand" } else { "battlefield" };
        let mut setup: Vec<String> = (1..=self.n)
            .map(|i| format!("card p{own} {zone} \"Gen Cub\" as @c{i}"))
            .collect();
        setup.push(format!("card p{other} {zone} \"{card}\" as @other"));
        if self.hand {
            // A matching card in another seat's hand is never a candidate.
            let away = if own == 1 { 2 } else { 1 };
            setup.push(format!("card p{away} hand \"Gen Cub\" as @elsewhere"));
        }
        if self.route == Route::Target && min > 0 {
            setup.push(format!("mana p1 {}", "{C}".repeat(usize::from(min))));
        }
        setup.extend((1..=self.seats).map(|s| format!("card p{s} library \"Filler Card\" x 5")));
        setup
    }

    /// The final facts: the first `k` candidates tapped or discarded, the rest and the decoy not.
    fn facts(&self) -> Vec<String> {
        let mut facts = vec!["decision p1 priority main1".to_string()];
        facts.extend((1..=self.n).map(|i| {
            let picked = i <= self.k;
            match (self.hand, picked) {
                (true, true) => format!("zone @c{i} graveyard"),
                (true, false) => format!("zone @c{i} hand"),
                (false, true) => format!("tapped @c{i}"),
                (false, false) => format!("untapped @c{i}"),
            }
        }));
        let decoy = if self.hand {
            "zone @other hand"
        } else {
            "untapped @other"
        };
        facts.push(decoy.into());
        facts
    }

    fn case(&self) -> Case {
        let (min, max) = self.bounds;
        let (c, passes) = (self.chooser(), self.passes());
        let w = if self.route == Route::Target {
            "choose target"
        } else {
            "choose"
        };
        let mut steps = String::new();
        for p in 0..=self.k {
            let Some(done) = step(min, max, self.n, p) else {
                break;
            };
            let act = if p < self.k {
                format!("p{c} {w} @c{}", p + 1)
            } else {
                format!("p{c} choose done")
            };
            steps += &format!(
                "\n\n[expect]\n{}\n\n[actions]\n{act}",
                self.listing(p, done)
            );
        }
        let mut cast = match (self.route, min) {
            (Route::Opponent, _) => format!("p1 cast @pick target p{c}"),
            (Route::Target, 1..) => format!("p1 cast @pick x {min}"),
            _ => "p1 cast @pick".into(),
        };
        if self.route == Route::Target {
            steps += &format!("\n\n[expect]\ndecision p1 priority main1\n\n[actions]\n{passes}");
        } else {
            cast = format!("{cast}\n{passes}");
        }
        let setup = self.setup();
        let facts = self.facts();
        let (cites, source) = match (self.route, min) {
            (Route::Target, 1..) => ("601.2c 107.3a", "601.2c"),
            (Route::Target, _) => ("601.2c", "601.2c"),
            _ if self.hand => ("608.2d 609.3 101.3 701.9a", "608.2d"),
            _ => ("608.2d 609.3 101.3", "608.2d"),
        };
        let b = Bindings::from([
            ("name", self.name()),
            ("cites", cites.into()),
            ("source", source.into()),
            ("active", "p1".into()),
            ("seats", self.seats.to_string()),
            ("def", self.def()),
            ("setup", setup.join("\n")),
            ("cast", cast),
            ("steps", steps),
            ("facts", facts.join("\n")),
        ]);
        Case::new("pick-bounds", &b, TPL)
    }

    /// Every seat passes once, the caster first: the spell resolves.
    fn passes(&self) -> String {
        let p: Vec<String> = (1..=self.seats).map(|s| format!("p{s} pass")).collect();
        p.join("\n")
    }
}

/// Every case of the family, in a fixed order: each route, each of its bounds, two seats and four,
/// each candidate count, and each number of picks the clamped bounds allow (CR 609.3); fewer
/// than the clamped maximum end with `done`. No sample: the family is under `expand::CAP`.
pub fn cases() -> Vec<Case> {
    let groups = [false, true]
        .into_iter()
        .flat_map(|h| Route::ALL.iter().map(move |&r| (h, r)))
        .filter(|&(h, r)| !(h && r == Route::Target))
        .flat_map(|(h, r)| r.bounds().iter().map(move |&b| (h, r, b)))
        .flat_map(|g| [2, 4].map(|s| (g, s)));
    let mut out = Vec::new();
    for ((hand, route, bounds), seats) in groups {
        for n in counts(route, bounds) {
            let (lo, hi) = clamp(bounds.0, bounds.1, n);
            out.extend((lo..=hi).map(|k| {
                let p = Pick {
                    hand,
                    route,
                    bounds,
                    seats,
                    n,
                    k,
                };
                p.case()
            }));
        }
    }
    out
}

/// Every case of the template: permanent picks and hand discards, each-player picks, then
/// library searches and looks.
pub fn all() -> Vec<Case> {
    cases()
        .into_iter()
        .chain(super::each::cases())
        .chain(super::search::cases())
        .collect()
}

/// The `pick-bounds` expander: it reads no card, so it ignores the corpus.
pub fn expand_pick_bounds(_: &Corpus) -> Expansion {
    Expansion {
        cases: all(),
        unsupported: 0,
    }
}
