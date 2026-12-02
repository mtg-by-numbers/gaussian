//! `gx-scenario::run::engine::mutant::hooks`: the extension points a wave-2
//! lane's mutant group can override (cr2-seams). Every method has a default
//! that changes nothing, so a group overrides only the points it needs; the
//! `ext` tables ([`super::ext`]) call a method only on the group whose
//! mutation is active, so lanes cannot disturb each other's scenarios.
//!
//! Wave 1's `cr_*` groups keep their own hooks (`before`, `after`,
//! `cr_1b_regs`, ...); moving them onto this trait is a follow-up.

use super::Before;
use crate::dsl::Action;
use crate::run::Refusal;
use crate::run::engine::verbs::Kind;
use crate::run::engine::{Game, Layout};
use gx_prog::card::DeckFacts;
use gx_prog::format::Format;
use gx_prog::op::Opcode;
use gx_prog::spell::Timing;
use gx_view::ce::part::Face;
use std::any::Any;

/// The points a mutation group may override, called through
/// `Game::ext_*` and `Mutation::ext_*` ([`super::ext`]).
pub(in crate::run::engine) trait Hooks: Copy {
    /// An `op`'s registers as the wrong engine reads them (before encode).
    fn regs<G: Layout>(self, _g: &mut Game<G>, _code: Opcode, regs: [u32; 8]) -> [u32; 8] {
        regs
    }

    /// An `op` the wrong engine answers itself: `Some(n)` skips `exec`.
    fn op<G: Layout>(self, _g: &mut Game<G>, _code: Opcode, _regs: &[u32; 8]) -> Option<u32> {
        None
    }

    /// A decision verb the wrong engine answers itself, first in `decide`.
    fn decide<G: Layout>(self, _g: &mut Game<G>, _a: &Action) -> Option<u32> {
        None
    }

    /// A concession the wrong engine answers itself (`concede` is otherwise
    /// blind to mutants).
    fn concede<G: Layout>(self, _g: &mut Game<G>, _seat: u8) -> Option<u32> {
        None
    }

    /// The legal index answered for the chosen `index` of `count`.
    fn choice(self, _index: u32, _count: u32, _kind: Kind) -> Option<u32> {
        None
    }

    /// What the group needs saved before an action (`Before::ext`).
    fn before<G: Layout>(
        self,
        _g: &mut Game<G>,
        _code: Option<Opcode>,
        _regs: &[u32; 8],
    ) -> Option<Box<dyn Any>> {
        None
    }

    /// Breaks the store after an action, once; `saved` is what `before` returned.
    fn after<G: Layout>(
        self,
        _g: &mut Game<G>,
        _b: &Before,
        _saved: Option<&dyn Any>,
    ) -> Result<(), Refusal> {
        Ok(())
    }

    /// The format row as the deck check reads it (CR 100.2, 903.5).
    fn deck_format(self, _format: &mut Format) {}

    /// A card's facts as the deck check reads them (CR 305.8, 903.5).
    fn deck_facts(self, _facts: &mut DeckFacts) {}

    /// A seat's starting life as the wrong engine reads it, given format
    /// row `row`, the seat count and the life the row gives (CR 103.4).
    fn start_life(self, _row: u8, _seats: u8, life: i32) -> i32 {
        life
    }

    /// The store after `control::game` dealt (CR 103.x, 800.6, 800.7).
    fn dealt<G: Layout>(self, _g: &mut Game<G>) -> Result<(), Refusal> {
        Ok(())
    }

    /// An attack by `seat` of the creature in `slot` at target `t`, as the
    /// wrong engine reads it: the `(slot, target)` that is declared.
    fn attack<G: Layout>(self, _g: &Game<G>, _seat: u8, slot: u16, t: u32) -> (u16, u32) {
        (slot, t)
    }

    /// A card-table row's face and timing, as the wrong engine reads them.
    fn row(self, _d: &crate::dsl::Def, _face: &mut Face, _timing: &mut Timing) {}

    /// A routine's assembly text, as the wrong engine reads it.
    fn text(self, _t: &str) -> Option<String> {
        None
    }
}
