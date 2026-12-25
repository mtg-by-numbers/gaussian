//! What the packed payment search says of a board (docs/hld/05-cast-resolve.md "Packed rows"), against
//! `truth.rs`. No answer of the game depends on it yet. Of a yes the plan is made with real steps by
//! the harness, and has to end with the play paid ([`trials::asked`]). A debug build only.

use gx_scenario::dsl;
use gx_scenario::run::engine::CoreEngine;
use gx_scenario::run::{self, trials};

use super::board::{Board, How, Play};
use super::{Check, truth};

/// What came of one board.
pub struct Said {
    pub board: Board,
    /// Whether some order pays for it.
    pub payable: bool,
    /// Whether the search was asked: the game itself can refuse the play before.
    pub asked: bool,
    /// The answer; `None` where there is none.
    pub answer: Option<bool>,
    /// Whether the plan of a yes ended paid.
    pub paid: Option<bool>,
    /// Why there is no answer, and how the plan ended.
    pub why: String,
}

impl Said {
    /// Whether the answer is wrong, or its plan is.
    pub fn wrong(&self) -> bool {
        self.answer.is_some_and(|a| a != self.payable) || self.paid == Some(false) && self.payable
    }

    pub fn word(&self) -> String {
        let truth = if self.payable { "payable" } else { "not payable" };
        match self.answer {
            Some(a) => {
                let paid = match self.paid {
                    Some(true) if a => ", paid by real steps",
                    Some(false) if a => ", not paid by real steps",
                    _ => "",
                };
                format!("{truth}: {}{paid}", if a { "yes" } else { "no" })
            }
            None => format!("{truth}: {}", self.why),
        }
    }
}

impl Check {
    /// Asks about the play of `b`; `None` where there are too many orders to try.
    pub fn searched(&self, b: &Board) -> Option<Said> {
        let b = b.how(How::Offered);
        let payable = truth::payable(&self.cards, &b)?;
        // Aimed at the creature that makes it cost more, the play is asked about in its window. Where
        // the game does not let it begin, it is asked about at the price of its other target.
        let text = match b.dear {
            true => {
                let begun = b.how(How::Window).scenario(&self.cards, None);
                format!("{begun}\n[expect]\nlife p1 {}\n", b.life)
            }
            false => b.scenario(&self.cards, None),
        };
        let sc = dsl::parse(&text).unwrap_or_else(|e| panic!("{b}: {e:?}\n{text}"));
        let run = || run::run_traced(&sc, &self.pin, &mut CoreEngine::new());
        let play = match &b.play {
            Play::Use(h) => ("h", Some(self.cards.host(h).ability as u8)),
            Play::Cast(_) => ("s", None),
        };
        // The game itself can stop on the way there: a bug of the list, not an answer.
        let ask = || trials::asked_of(play, run).1;
        let asked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(ask));
        let stops = asked.is_err();
        let mut asked = asked.unwrap_or_default().into_iter();
        let (mut payable, mut q) = (payable, asked.next());
        if b.dear {
            q = asked.find(|q| q.code.is_none()).or(q);
            if q.as_ref().is_some_and(|q| q.code.is_some()) {
                let plain = Board { dear: false, ..b.clone() };
                payable = truth::payable(&self.cards, &plain)?;
            }
        }
        Some(Said {
            board: b,
            payable,
            asked: q.is_some(),
            answer: q.as_ref().and_then(|q| q.answer),
            paid: q.as_ref().and_then(|q| q.paid),
            why: q.map_or(if stops { "the game stops" } else { "not asked" }.into(), |q| match q.answer {
                Some(_) => q.ends,
                None => q.why,
            }),
        })
    }
}
