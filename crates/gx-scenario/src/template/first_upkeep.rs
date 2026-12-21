//! Template `first-upkeep`: a trigger at its owner's first upkeep of the game, from the
//! command zone (#6647).
//!
//! Design: [16-scenarios.md](../../../../docs/hld/16-scenarios.md), "Interaction templates".
//! The subject is a legendary creature with an ability that works only in the command zone:
//! at the beginning of its owner's first upkeep that player mills a fixed number of cards.
//! It is a stand-in ([`SUBJECTS`]): the one printed card of this shape in the card-data
//! release is outside the census pool until its set is released, and a scenario cannot name
//! a card outside the pool. The rules, paraphrased: the ability works only while its
//! card is in the command zone (CR 113.6b, 903.6); the upkeep is the first of the game for
//! the player whose turn it is when that turn is the first one that player begins (CR 500.1,
//! 503.1); it triggers once (CR 603.2). Each case names the owner's seat, the seat whose turn
//! is ending as the case starts, the turns the owner has begun before that, and where the
//! card is; it plays to the owner's next upkeep and to the one after it. Every expected fact
//! comes from the subject's text and these rules, never from the engine.

use super::expand::Bindings;
use super::face::Corpus;
use super::{Case, Expansion, expand};

const TPL: &str = include_str!("../../templates/first-upkeep.tpl");
const NAME: &str = "first-upkeep";

/// The stand-in subjects: a label for the case name and the cards the owner mills.
pub const SUBJECTS: [(&str, u32); 2] = [("mill4", 4), ("mill1", 1)];

/// A subject's `def` words. It has defender, so a copy on the battlefield asks its
/// controller for no attack while the turns pass.
fn def(n: u32) -> String {
    format!(
        "legendary creature 0/5 cost {{4}}{{U}}{{B}} keywords defender triggered first-upkeep \"MILL ctx.controller, #{n}; RET\" works-in-command"
    )
}

/// Where a case puts the card.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Place {
    /// In the command zone, as its owner's commander.
    Command,
    /// On the battlefield under its owner's control: the ability does not work there.
    Field,
}

/// One case: the owner's seat, the seat whose turn is ending at the start, the turns the
/// owner has begun before the start (the turn that is ending is one of them when it is the
/// owner's), and where the card is (seats are 1 to 4).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Play {
    pub owner: usize,
    pub start: usize,
    pub begun: u32,
    pub place: Place,
}

impl Play {
    /// The turns that begin from the start to the owner's next upkeep, that one included.
    pub fn turns_away(self) -> u32 {
        ((self.owner + 3 - self.start) % 4 + 1) as u32
    }

    /// Whether the ability triggers at the owner's next upkeep (CR 503.1, 500.1, 113.6b):
    /// the card is in the command zone and the turn is the first its owner begins.
    pub fn fires(self) -> bool {
        self.place == Place::Command && self.begun == 0
    }

    /// The same question with the turns of every seat read together (a wrong rule): the
    /// seat whose turn is ending has begun one already, so by then no upkeep is the first.
    pub fn fires_by_game_turn(self) -> bool {
        false
    }

    pub fn form(self) -> String {
        let place = match self.place {
            Place::Command => "command",
            Place::Field => "field",
        };
        format!("c{}-s{}-b{}-{place}", self.owner, self.start, self.begun)
    }
}

/// Every play of one subject, in a fixed order: each owner, each start, three counts of
/// turns begun and both places. The owner of the turn that is ending has begun one at least.
pub fn plays() -> impl Iterator<Item = Play> {
    let all = (1..=4usize).flat_map(|owner| {
        (1..=4usize).flat_map(move |start| {
            [0u32, 1, 3].into_iter().flat_map(move |begun| {
                [Place::Command, Place::Field].map(|place| Play {
                    owner,
                    start,
                    begun,
                    place,
                })
            })
        })
    });
    all.filter(|p| p.owner != p.start || p.begun > 0)
}

/// One case's holes. The libraries are deep enough for the draws of nine turns and the mill;
/// `flip` puts the card after the libraries, so its slot changes from case to case.
fn holes(p: Play, n: u32, flip: bool) -> Bindings {
    let c = p.owner;
    let card = match p.place {
        Place::Command => format!("commander p{c} \"Subject\" as @a"),
        Place::Field => format!("card p{c} battlefield \"Subject\" as @a"),
    };
    let mut setup: Vec<String> = (1..=4)
        .map(|s| format!("card p{s} library \"Filler Card\" x 12"))
        .collect();
    if flip {
        setup.push(card);
    } else {
        setup.insert(0, card);
    }
    // The seat whose turn is ending has begun that turn.
    if p.start != c {
        setup.push(format!("turns-begun p{} 1", p.start));
    }
    if p.begun > 0 {
        setup.push(format!("turns-begun p{c} {}", p.begun));
    }
    let fires = p.fires();
    let resolve = if fires {
        super::pass_round(c)
    } else {
        format!("p{c} pass-to p{c} draw")
    };
    Bindings::from([
        ("setup", setup.join("\n")),
        ("c", c.to_string()),
        ("s", p.start.to_string()),
        ("next", (c % 4 + 1).to_string()),
        ("fires", u32::from(fires).to_string()),
        ("milled", if fires { n } else { 0 }.to_string()),
        ("resolve", resolve),
    ])
}

/// The template's cases: every subject in every play. The card data is not read.
pub fn expand_first_upkeep(_: &Corpus) -> Expansion {
    let mut cases = Vec::new();
    for (label, n) in SUBJECTS {
        for (i, play) in plays().enumerate() {
            let mut b = holes(play, n, i % 2 == 1);
            b.extend([
                ("name", format!("tpl-{NAME}-{label}-{}", play.form())),
                ("def", def(n)),
            ]);
            cases.push(Case::new(NAME, &b, TPL));
        }
    }
    cases.truncate(expand::CAP);
    Expansion {
        cases,
        unsupported: 0,
    }
}
