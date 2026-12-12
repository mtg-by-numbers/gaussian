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

/// Shared metadata about a card face, available on both DSL defs
/// (`ScenarioProgram`) and real cards (`OracleBook`).
#[derive(Clone, Copy, Default)]
pub(in crate::run::engine) struct FaceCtx<'a> {
    /// Scenario def name (e.g. `"Sorcery Side"`), empty for unnamed or token faces.
    pub(in crate::run::engine) name: &'a str,
    /// Whether the face has a printed power/toughness (CR 208.3, 208.5).
    pub(in crate::run::engine) has_pt: bool,
    /// Whether the face carries the `Vehicle` subtype (CR 301.7b).
    pub(in crate::run::engine) is_vehicle: bool,
    /// Colour mask from coloured mana symbols in the face's mana cost (CR 202.2).
    pub(in crate::run::engine) cost_colours: u8,
    /// Colour mask before `devoid` zeroes it (cost colours | colour indicator).
    pub(in crate::run::engine) unmasked_colours: u8,
}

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

    /// Whether the legal listing holds `want`, as the wrong engine reads it
    /// (`found` is what the legal listing says).
    fn listed<G: Layout>(self, _g: &mut Game<G>, _want: u32, found: bool) -> bool {
        found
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
    /// Runs on both DSL defs (`ScenarioProgram`) and real cards (`OracleBook`).
    fn row(self, _ctx: &FaceCtx<'_>, _face: &mut Face, _timing: &mut Timing) {}

    /// A routine's assembly text, as the wrong engine reads it.
    fn text(self, _t: &str) -> Option<String> {
        None
    }
}
