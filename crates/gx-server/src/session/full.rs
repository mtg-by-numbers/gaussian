//! `gx-server::session::full`: an answer that makes more happen at once than the engine has room for.
//!
//! The engine stops such a transition by name ([`StepError::Stall`]), and the snapshot takes the answer back whole
//! ([`super::snap`]): the same question stands, and its seat is told that this choice can't be played. A person takes
//! another option, or concedes. A bot would give the same answer again for ever, or wait for a question that isn't asked
//! again, so it is given the next option ([`Session::answer_bot`]). The game ends, `over` with `halt`, once a bot has no
//! option of the question left, or a table's bots were refused [`BOT_REFUSALS`] times. The record then has no result
//! line: nothing in it says why the game ended, and a resumed game stands at the same question.
//!
//! Design: [17-wire-protocol.md](../../../../docs/hld/17-wire-protocol.md), "Failure modes"; module map row in
//! [00-overview](../../../../docs/hld/00-overview.md#module-map).

use gx_core::control::StepError;
use gx_view::ce::part::Program;

use super::{Answer, Refusal, Session, State};

/// How often the bots of one game may choose something there is no room for: a bot that then does something else and
/// comes back to the same question would do so for ever.
const BOT_REFUSALS: u32 = 64;

/// The refusal of a transition that the engine stopped with `e`.
pub(super) fn refused(e: StepError) -> Refusal {
    match e {
        StepError::Stall(full) => Refusal::Full(format!("{full:?}")),
        e => Refusal::Engine(format!("{e:?}")),
    }
}

impl<P: Program> Session<P> {
    /// Ends the game where it stands and tells every seat why.
    fn give_up(&mut self) {
        self.state = State::Halt("a bot has no choice left that the game has room for".into());
        self.publish(None);
    }

    /// The answer `a` of a bot, its ids those it was sent when `told`, else the engine's codes. Where the game has no
    /// room for it the bot takes the first option that was not refused so.
    pub fn answer_bot(&mut self, seat: u8, a: &Answer, told: bool) -> Result<(), Refusal> {
        // Of several ids none is known to be the one there is no room for.
        let mut tried: Vec<u32> = match a.ids.as_slice() {
            &[id] => self.code(seat, id, told).into_iter().collect(),
            _ => Vec::new(),
        };
        let mut done = match told {
            true => self.answer(seat, a),
            false => self.answer_codes(seat, a),
        };
        while matches!(done, Err(Refusal::Full(_))) {
            self.bot_refusals += 1;
            let codes = self.posed().map_or(&[][..], |p| &p.codes);
            let next = codes.iter().copied().find(|c| !tried.contains(c));
            let Some(id) = next.filter(|_| self.bot_refusals <= BOT_REFUSALS) else {
                self.give_up();
                break;
            };
            tried.push(id);
            let tag = self.tag().unwrap_or(0);
            done = self.answer_codes(seat, &Answer { tag, ids: vec![id] });
        }
        done
    }
}
