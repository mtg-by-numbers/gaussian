//! Interaction template `pick-bounds`, the each-player family: every player picks one of their
//! own creatures, in turn order from the active seat (CR 101.4), a seat with none skipped (CR
//! 609.3: as many as it can). Same rule-first stance as [`super::picks`]: [`order`] is written
//! from the rule over the family's parameters (seats, active seat, each seat's creature count),
//! never from the engine. Deterministic: fixed axes, no sample.

use super::Case;
use super::expand::Bindings;

const TPL: &str = include_str!("../../templates/pick-bounds.tpl");

/// The seats that are asked, in order: from `active` round the table, each seat holding at least
/// one creature (CR 101.4, 609.3). `counts[i]` is the creatures of seat `i + 1`.
pub fn order(counts: &[u8], active: u8) -> Vec<u8> {
    let n = counts.len() as u8;
    (0..n)
        .map(|i| (active - 1 + i) % n + 1)
        .filter(|&s| counts[usize::from(s) - 1] > 0)
        .collect()
}

/// One case: how many creatures each seat has, and which seat is active.
struct Each {
    counts: Vec<u8>,
    active: u8,
}

impl Each {
    fn name(&self) -> String {
        let c: String = self.counts.iter().map(|n| n.to_string()).collect();
        format!(
            "tpl-pick-bounds-each-c{c}-a{}-s{}",
            self.active,
            self.counts.len()
        )
    }

    fn id(seat: u8, i: u8) -> String {
        format!("@s{seat}c{i}")
    }

    /// What one ask shows: the asked seat's creatures all offered, everyone else's not.
    fn listing(&self, seat: u8) -> String {
        let mut out = vec![format!("decision p{seat} choose")];
        for (s, &n) in (1..).zip(&self.counts) {
            let w = if s == seat { "offered" } else { "not-offered" };
            out.extend((1..=n).map(|i| format!("{w} choose {}", Self::id(s, i))));
        }
        out.push("not-offered choose done".into());
        out.join("\n")
    }

    fn case(&self) -> Case {
        let seats = self.counts.len() as u8;
        let asked = order(&self.counts, self.active);
        let a = self.active;
        // Each asked seat picks its last creature, so the pick is not the first offered.
        let mut steps = String::new();
        for &s in &asked {
            let pick = Self::id(s, self.counts[usize::from(s) - 1]);
            steps += &format!(
                "\n\n[expect]\n{}\n\n[actions]\np{s} choose {pick}",
                self.listing(s)
            );
        }
        let passes: Vec<String> = (0..seats)
            .map(|i| format!("p{} pass", (a - 1 + i) % seats + 1))
            .collect();
        let cast = format!("p{a} cast @pick\n{}", passes.join("\n"));
        let mut setup: Vec<String> = Vec::new();
        for (s, &n) in (1..).zip(&self.counts) {
            setup.extend(
                (1..=n).map(|i| format!("card p{s} battlefield \"Gen Cub\" as {}", Self::id(s, i))),
            );
        }
        setup.extend((1..=seats).map(|s| format!("card p{s} library \"Filler Card\" x 5")));
        let mut facts = vec![format!("decision p{a} priority main1")];
        for (s, &n) in (1..).zip(&self.counts) {
            facts.extend((1..=n).map(|i| {
                let z = if i == n { "graveyard" } else { "battlefield" };
                format!("zone {} {z}", Self::id(s, i))
            }));
        }
        let def = "def \"Gen Pick\" sorcery cost {0} does \"LOAD r1, #255; CHOOSE_OBJ r0, #0, r1; \
                   MOVE_SET s0, #3, #2; RET\" filter \"creature\"";
        let b = Bindings::from([
            ("name", self.name()),
            ("cites", "101.4 608.2d 609.3".into()),
            ("source", "101.4".into()),
            ("active", format!("p{a}")),
            ("seats", seats.to_string()),
            ("def", def.into()),
            ("setup", setup.join("\n")),
            ("cast", cast),
            ("steps", steps),
            ("facts", facts.join("\n")),
        ]);
        Case::new("pick-bounds", &b, TPL)
    }
}

/// Every case: each seat with the same 0, 1 or 2 creatures; one seat empty among seats with two;
/// one seat alone with one; the active seat the first or the last, two seats and four.
pub fn cases() -> Vec<Case> {
    let mut out = Vec::new();
    for seats in [2usize, 4] {
        let mut shapes: Vec<Vec<u8>> = (0..=2).map(|n| vec![n; seats]).collect();
        for s in 0..seats {
            let mut gap = vec![2; seats];
            gap[s] = 0;
            let mut lone = vec![0; seats];
            lone[s] = 1;
            shapes.extend([gap, lone]);
        }
        for counts in shapes {
            for active in [1, seats as u8] {
                out.push(
                    Each {
                        counts: counts.clone(),
                        active,
                    }
                    .case(),
                );
            }
        }
    }
    out
}
