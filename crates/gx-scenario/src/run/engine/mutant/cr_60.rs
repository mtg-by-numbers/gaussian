//! `gx-scenario::run::engine::mutant::cr_60`: mutations for the casting,
//! activating and mana-ability rules (CR 601, 602, 605). Each is the card
//! table read wrongly (`program`, `program::ability`), or a spell resolved
//! without the stack (`SpellIsManaAbility`). A fixture, never a game.

use super::super::{Game, Layout};
use super::Mutation;
use crate::run::Refusal;
use gx_prog::op::{Instr, Opcode};
use gx_state::zone;
use gx_view::ce::part::Program;

group! {
    Cr60;
    /// The card table drops an activated ability's mana cost (CR 602.1a).
    ActivationCostDropped,
    /// The card table drops `{T}` from activation costs: no summoning-sickness
    /// restriction applies, and nothing taps (CR 602.5a).
    TapSymbolDropped,
    /// "Only as a sorcery" and "only if you control ..." are dropped from
    /// activated abilities (CR 602.1b, 602.5).
    RestrictionDropped,
    /// Every untargeted ability resolves at once, as a mana ability does (CR 602.2).
    ActivatedResolvesAtOnce,
    /// No ability is a mana ability: each goes on the stack (CR 405.6c, 605.1, 605.3b).
    ManaAbilityOnStack,
    /// A targeted ability that adds mana counts as a mana ability (CR 605.5a).
    TargetedManaAbility,
    /// A spell's mana cost is dropped from the card table (CR 601.2, 601.2e).
    SpellCostDropped,
    /// Every spell has instant timing: no casting restriction applies (CR 601.3).
    CastRestrictionDropped,
    /// Loyalty symbols and loyalty counter costs are dropped from abilities
    /// (CR 209.2, 606.2, 606.4).
    LoyaltyCostDropped,
    /// Loyalty timing and once-per-turn restrictions are dropped (CR 306.5d, 606.3).
    LoyaltyRestrictionsDropped,
    /// Negative loyalty costs require and remove zero loyalty counters (CR 606.6).
    LoyaltyNegativeFree,
    /// Once-per-turn activation restrictions are dropped (CR 602.5b).
    OncePerTurnDropped,
    /// "Only as an instant" activated abilities are restricted to sorcery timing
    /// (CR 602.5e).
    InstantAbilityAsSorcery,
    /// A spell whose routine adds mana resolves at once when cast, never
    /// touching the stack, like a mana ability (CR 605.5b).
    SpellIsManaAbility,
}

/// The `gx_state::mutant::on` name a variant turns on beside its table: a
/// step that a casting record names is tested by the engine, not by the timing.
pub const POINTS: &[(M, &str)] = &[(M::CastRestrictionDropped, "cast-when-attacked-any-step")];

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[
    (M::ActivationCostDropped, &["602.1", "602.1a"]),
    (M::TapSymbolDropped, &["602.5a"]),
    (M::RestrictionDropped, &["602.1b", "602.5"]),
    (M::ActivatedResolvesAtOnce, &["602.2"]),
    (M::ManaAbilityOnStack, &["605.1", "605.2", "605.3", "605.3b", "405.6c"]),
    (M::TargetedManaAbility, &["605.5", "605.5a"]),
    (M::SpellCostDropped, &["601.2", "601.2e"]),
    (M::CastRestrictionDropped, &["601.3"]),
    (M::LoyaltyCostDropped, &["209.2", "606.2", "606.4", "107.7"]),
    (M::LoyaltyRestrictionsDropped, &["306.5d", "606.3", "113.5"]),
    (M::LoyaltyNegativeFree, &["606.6"]),
    (M::OncePerTurnDropped, &["602.5b"]),
    (M::InstantAbilityAsSorcery, &["602.5e"]),
    (M::SpellIsManaAbility, &["605.5b"]),
];

impl<G: Layout> Game<G> {
    /// [`Mutation::SpellIsManaAbility`]: an untargeted spell on the stack whose
    /// routine adds mana resolves at once, never waiting for priority, like a
    /// mana ability (CR 605.5b).
    pub(super) fn cr_60_after(&mut self) -> Result<(), Refusal> {
        if self.mutation != Mutation::SpellIsManaAbility {
            return Ok(());
        }
        let has_mana_spell = {
            let r = self.g.regions();
            let stack = zone::segment(r.order, r.zones, r.index, zone::stack(r.n));
            stack.iter().any(|&slot| {
                r.slots.get(usize::from(slot)).is_some_and(|s| {
                    s.stack_source == 0
                        && self.prog.spell(s.card, s.face).is_some_and(|sp| {
                            sp.targets.is_empty()
                                && sp
                                    .ops
                                    .iter()
                                    .any(|&o| Instr::decode(o).is_ok_and(|i| i.op == Opcode::AddMana))
                        })
                })
            })
        };
        if has_mana_spell {
            self.pass_until_stack_empty()?;
        }
        Ok(())
    }
}
