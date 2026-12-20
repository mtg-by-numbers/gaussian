//! `gx-scenario::run::engine::program::row`: one `def` line compiled into the
//! row the scenario program serves (the fields a lane's words fill), beside
//! the `Program` answers `program.rs` derives from it.

use super::ability::{AbilityRow, TriggerRow};
use gx_prog::casting::Casting;
use gx_prog::combat::Check as CombatCheck;
use gx_prog::costmod::CostMod;
use gx_prog::enter::{Entry, Grant};
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Pips, Target, Timing};
use gx_view::ce::part::{Face, Static};
use gx_view::repl_index::ReplDef;

use super::super::mutant::Mutation;

/// One `def` line's compiled row (`program::row` builds it).
#[derive(Default)]
pub(super) struct Row {
    pub(super) face: Face,
    pub(super) timing: Timing,
    pub(super) cost: Pips,
    /// Its hybrid and Phyrexian symbols in printed order (CR 107.4e, 107.4f;
    /// `Program::flex_pips`).
    pub(super) flex: Vec<gx_prog::spell::FlexPip>,
    pub(super) targets: Vec<Target>,
    pub(super) ops: Vec<Op>,
    pub(super) spell: bool,
    pub(super) x: bool,
    pub(super) modes: u8,
    pub(super) divide: u16,
    /// Its up-to target mask (`Program::up_to_targets`).
    pub(super) up_to: u16,
    /// Its target-count mask (`Program::target_counts`).
    pub(super) counts: u16,
    /// The spell has gift (CR 702.174a); a lane's `row` sets it.
    pub(super) gift: bool,
    pub(super) abilities: Vec<AbilityRow>,
    /// The routine's `regs` byte (02 "Set registers").
    pub(super) regs: u8,
    /// Its other faces' rows, face 1 first (`back`, `half`).
    pub(super) faces: Vec<usize>,
    /// Its layout (gx-view `ce::part::layout`).
    pub(super) layout: u8,
    /// The `split` bits of a split card (`aftermath`; `Program::split_flags`).
    pub(super) split: u8,
    /// Triggered abilities (CR 603.1).
    pub(super) triggers: Vec<TriggerRow>,
    /// The triggered abilities the row grants to another object in layer 6,
    /// served only by routine, after its own (CR 113.10, 613.1f).
    pub(super) granted: Vec<TriggerRow>,
    /// The spell routine's constant pool (`filter` words).
    pub(super) consts: Vec<u32>,
    /// Face subtype ids (CR 205.3a).
    pub(super) subtypes: gx_prog::filter::Subtypes,
    /// Static abilities (CR 604): `control-enchanted`'s first (layer 2),
    /// then the layer-4 subtype statics (CR 613.1d).
    pub(super) statics: Vec<Static>,
    /// Its additional mana cost (CR 118.8; `Spell::additional`). The base
    /// row has none; a lane's `row` fills it (cr2-seams2).
    pub(super) additional: Pips,
    /// Its cost modifiers (CR 601.2f; `Program::cost_mods`). A lane's `row` fills them.
    pub(super) cost_mods: Vec<CostMod>,
    /// Its ways to be cast besides the printed one (CR 601.2b, 118.9;
    /// `Program::casting`). A lane's `row` fills them.
    pub(super) casting: Vec<Casting>,
    /// How it enters (CR 614.1c; `Program::entry`): loyalty or defense
    /// counters (CR 306.5b, 310.4b). A lane's `row` fills it.
    pub(super) entry: Entry,
    /// "As this transforms" modifiers (CR 701.27i; `Program::turn_entry`).
    pub(super) turn_entry: Entry,
    /// Entering-counter grants for other permanents its controller puts onto
    /// the battlefield (CR 614.1c, 614.12; `Program::entry_grants`).
    pub(super) grants: Vec<Grant>,
    /// Whether its abilities change a rule of the game (CR 613.11;
    /// `Program::has_rules`). A lane's `row` sets it beside its rule parts.
    pub(super) rules: bool,
    /// Its combat requirement and cost checks (`Program::combat_checks`).
    pub(super) combat_checks: Vec<CombatCheck>,
    /// Its rules whose subject is a seat (`Program::player_rules`).
    pub(super) player_rules: Vec<gx_prog::player_rule::PlayerRule>,
    /// Its extra-trigger abilities (`Program::trigger_again`, CR 603.2d).
    pub(super) again: Vec<gx_prog::again::Again>,
    /// The spell can't be countered (`Program::cant_be_countered`, CR 101.2).
    pub(super) cant_be_countered: bool,
    /// Printed ward mana cost (CR 702.21a).
    pub(super) ward: Pips,
    /// Printed "ward - pay N life" (CR 702.21a, 119.4), 0 for none.
    pub(super) ward_life: u8,
    /// Printed "hexproof from" `(colours, types)` masks (CR 702.11d).
    pub(super) hexproof_from: (u8, u16),
    /// Class level gates on statics, triggers and abilities (CR 717.2a).
    pub(super) class_levels: super::cr2_layouts::ClassLevels,
    /// Static condition codes (`gx_view::ce::part::static_cond`, CR 726.5).
    pub(super) static_conds: Vec<u8>,
    /// Static condition arguments `(type_mask, n)` (`Program::static_cond_arg`, CR 611.3a).
    pub(super) static_args: Vec<(u16, u8)>,
    /// Static condition filters (`Program::static_cond_filter`, CR 611.3a):
    /// the colour test of a `while-host-colour` static.
    pub(super) static_filters: Vec<Option<gx_prog::filter::Filter>>,
    /// May be cast face down for {3} (CR 708.4; `morph`).
    pub(super) face_down_cast: bool,
    /// The `morph COST` or `megamorph COST` turn-up cost (CR 702.37e, 702.37b).
    pub(super) morph_cost: Option<Pips>,
    /// Whether the morph ability is megamorph (CR 702.37b).
    pub(super) megamorph: bool,
    /// Whether the face-down cast is disguise (ward {2} while face down, CR 702.168b).
    pub(super) disguise: bool,
    /// The turn-up cost's hybrid symbols as `FLEX_PIP` legs (CR 107.4e).
    pub(super) morph_legs: Vec<gx_prog::spell::Leg>,
    /// Def carries `ascend` (CR 702.131b; kept even when a mutant suppresses
    /// `TEN_PERMANENTS` so mutation fixtures can identify Ascend permanents).
    pub(super) ascend: bool,
    /// Hand-zone activated abilities mask (bit per index; CR 702.29a).
    pub(super) hand_abilities: u8,
    /// Its suspend: time counters and cost (CR 702.62a; `Program::suspend`).
    pub(super) suspend: Option<(u8, Pips)>,
    /// How many modes it chooses (`Program::mode_pick`); `cr2_costs` fills it.
    pub(super) mode_pick: gx_prog::spell::ModePick,
    /// Who chooses its modes (`Program::mode_chooser`); `cr2_costs` fills it.
    pub(super) mode_chooser: u8,
    /// Its modes' weights, own costs and repeat marks (`Program::mode_weights`,
    /// `mode_costs`, `mode_same`); `cr2_costs` fills them.
    pub(super) mode_extra: (Vec<u8>, Vec<Pips>, u32),
    /// Its replacement definitions (`Program::repl_defs`, 07 "Data").
    pub(super) repl_defs: Vec<ReplDef>,
    /// The token card id of each exile rider (`Program::repl_token`).
    pub(super) rider_tokens: Vec<u16>,
    /// Its counter limit (`program::counter_limit`).
    pub(super) counter_limit: Option<(u8, u16)>,
    /// Its Saga facts (`program::saga`).
    pub(super) saga: super::saga::SagaRow,
    /// Its meld pair: `(partner_row, melded_card_id)` (`meld-with`; CR 713).
    pub(super) meld: Option<(usize, u16)>,
}

/// One `triggered` event word a lane adds: its name and what it maps onto.
pub(super) struct TriggerWord {
    pub(super) name: &'static str,
    pub(super) on: fn(Mutation) -> (gx_prog::spell::On, u8),
}

/// A def's routine, with the routine-text mutations applied.
pub(super) fn row_ops(d: &crate::dsl::Def, mutation: Mutation) -> Result<Vec<Op>, String> {
    Ok(match (mutation, d.does.as_deref()) {
        // CR 707.2 broken: the copy is a blank token of no card.
        (Mutation::CopyValuesLost, Some(t)) => super::routine(Some(
            &t.replace("CREATE_TOKEN_COPY r1, r0,", "CREATE_TOKEN r1, #0,"),
        ))?,
        // CR 707.10 broken: the copy op does nothing.
        (Mutation::SpellCopyLost, Some(t)) => super::routine(Some(
            &t.replace("COPY_STACK_OBJECT_SAME r1, r0, ctx.controller", "RET")
                .replace("COPY_STACK_OBJECT r1, r0, ctx.controller", "RET"),
        ))?,
        (Mutation::ChooseOneAlwaysFirst, Some(t)) => {
            super::routine(Some(&super::super::mutant::rules::choose_first(t)))?
        }
        (_, text) => super::routine(text.map(|t| super::words::text(t, mutation)).as_deref())?,
    })
}

impl super::ScenarioProgram {
    /// Notes that card id `card` is in the game: a coin or die stub sets
    /// `Program::has_chance_rows`, which a stub with no `def` row never reaches `bind` to do.
    pub fn note_card(&mut self, card: u16) {
        self.chance |= gx_view::repl_index::chance::is_chance_card(card);
    }

    /// Binds card id `card` to row `row`; a second binding to another row
    /// is refused (two defs sharing one stub ability's id).
    pub fn bind(&mut self, card: u16, row: usize) -> Result<(), String> {
        match self.bound.insert(card, row) {
            Some(old) if old != row => Err(format!(
                "card id {card:#x} is two defs: one stub ability per def"
            )),
            _ => Ok(()),
        }
    }
}
