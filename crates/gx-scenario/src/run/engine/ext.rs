//! `gx-scenario::run::engine::ext`: the wave-2 lanes' words on the engine
//! (cr2-seams). [`ext_lanes!`] lists the 14 lane files once and generates
//! the dispatch the engine's statements use, by the group an [`ExtFact`]
//! names: `Game::ext_observe` (an `Expect::Ext`), `Game::ext_setup` (a
//! `Setup::Ext`), `Game::ext_answers` (a verb a lane builds, tried by
//! `control::decide` before `code_for`) and `Game::ext_op_word` (an extra
//! operand word of an `op`, as `may`). Lanes never edit this file.

use super::{Game, Layout, Observed, refused};
use crate::dsl::{Action, ExtFact};
use crate::run::Refusal;
use gx_prog::op::Opcode;

use super::verbs::Answer;

#[cfg(test)]
thread_local! {
    /// How many verbs `ext_answers` was asked about (the seams tests).
    pub(super) static ASKED: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

macro_rules! ext_lanes {
    ($($file:ident),* $(,)?) => {
        $(mod $file;)*

        impl<G: Layout> Game<G> {
            /// An expectation of a lane's word, read from the game.
            pub(super) fn ext_observe(&mut self, f: &ExtFact) -> Observed {
                match f.group {
                    $(stringify!($file) => $file::observe(self, f),)*
                    _ => Observed::Unknown,
                }
            }

            /// A lane's setup word, applied to the game.
            pub(super) fn ext_setup(&mut self, f: &ExtFact) -> Result<(), Refusal> {
                match f.group {
                    $(stringify!($file) => $file::setup(self, f),)*
                    g => Err(refused(format!("no word group {g:?}"))),
                }
            }

            /// The answers a lane gives a verb: `None` when no lane takes it.
            pub(super) fn ext_answers(&mut self, a: &Action) -> Option<Result<Vec<Answer>, Refusal>> {
                #[cfg(test)]
                ASKED.with(|c| c.set(c.get() + 1));
                None$(.or_else(|| $file::answers(self, a)))*
            }

            /// An extra `op` operand word a lane accepts: `None` when none does.
            pub(super) fn ext_op_word(&mut self, code: Opcode, word: &str) -> Option<Result<(), Refusal>> {
                None$(.or_else(|| $file::op_word(self, code, word)))*
            }
        }
    };
}

ext_lanes! {
    cr2_game,
    cr2_turns,
    cr2_combat,
    cr2_pwbattle,
    cr2_status,
    cr2_choose,
    cr2_objects,
    cr2_delayed,
    cr2_layers,
    cr2_costs,
    cr2_queries,
    cr2_tokens,
    cr2_keywords,
    cr2_layouts,
}

pub(super) use cr2_tokens::{AWAITED, rebind as bind_awaited};
