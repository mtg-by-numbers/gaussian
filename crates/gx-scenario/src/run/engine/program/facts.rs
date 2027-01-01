//! `gx-scenario::run::engine::program::facts`: the `Program::has_*` facts of
//! a built card table ([`ScenarioProgram::facts`]), set once after the rows
//! and every lane's links are built so the engine reads nothing a table does
//! not serve.

use super::ScenarioProgram;
use gx_prog::enter::{Entry, counted};
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::On;
use gx_view::ce::part::features::static_reads_hand_or_stack as reads;
use gx_view::ce::part::static_cond::{TEN_PERMANENTS, UNLESS_OTHER_POWER, gate};
use gx_view::ce::part::{layer, zone_bit};

/// The facts of the rows' lane-filled fields: with none set the engine
/// reads nothing (`ScenarioProgram::has_*`).
#[derive(Clone, Copy, Default)]
pub(super) struct Has {
    pub(super) rules: bool,
    pub(super) unless_rules: bool,
    pub(super) combat_checks: bool,
    pub(super) player_rules: bool,
    /// Any def's extra-trigger ability (`Program::has_trigger_again`, CR 603.2d).
    pub(super) again: bool,
    /// Any effect is a made trigger rule (`Program::has_made_trigger_rule`, CR 603.2d, 611.2b).
    pub(super) made_again: bool,
    /// Any def's play permission (`Program::has_play_permits`, CR 601.3).
    pub(super) play_permits: bool,
    /// Any def's freedom with loyalty abilities (`Program::has_loyalty_grants`, CR 606.3).
    pub(super) loyalty_grants: bool,
    /// Any def's retained-mana rule (`Program::has_retain_mana`, CR 500.5).
    pub(super) retain_mana: bool,
    /// Any def reads mana spent to cast a spell (`Program::has_mana_spent`, CR 601.2h).
    pub(super) mana_spent: bool,
    /// Any def has a `COPY_STACK_OBJECT` (`Program::has_spell_copy`, CR 707.10).
    pub(super) spell_copy: bool,
    /// Any def links exiled cards to their source (`Program::links_cards`, CR 607.2a).
    pub(super) links_cards: bool,
    /// Any def has a player choose a source of damage (`Program::has_source_pick`, CR 609.7a).
    pub(super) source_pick: bool,
    pub(super) cost_mods: bool,
    pub(super) casting: bool,
    pub(super) entries: bool,
    pub(super) turn_entries: bool,
    pub(super) entry_grants: bool,
    /// Any def has an entry grant that works from its owner's graveyard (CR 113.6b, 614.1c).
    pub(super) yard_entry_grants: bool,
    pub(super) class_levels: bool,
    pub(super) static_conds: bool,
    pub(super) dynamic_static_conds: bool,
    /// Any static's count or condition may read a hand or the stack
    /// (`Program::has_hand_stack_reads`, CR 604.3, 611.3a).
    pub(super) hand_stack: bool,
    pub(super) ascend: bool,
    pub(super) hand_abilities: bool,
    /// Any def's ability any player may activate (`Program::has_any_player_abilities`).
    pub(super) any_player: bool,
    /// Any def's cost has a hybrid or Phyrexian symbol (`Program::has_flex_pips`).
    pub(super) flex_pips: bool,
    /// Any def's "tapped for mana" trigger (`Program::has_mana_trigger`, CR
    /// 106.12a), set by `manatrig::flag` once the table is built.
    pub(super) mana_trigger: bool,
    /// Any def's "when you cycle this card" (`Program::has_graveyard_triggers`, CR 702.29c).
    pub(super) yard_triggers: bool,
    /// Any def's "whenever you commit a crime" (`Program::has_crimes`, CR 700.13).
    pub(super) crimes: bool,
    /// Any def's "damage is prevented" (`Program::has_prevented_trigger`, CR 615.13).
    pub(super) prevented: bool,
    /// Any def's "a player activates an ability" (`Program::has_activated_trigger`, CR 602.2).
    pub(super) activated: bool,
    /// Any def's ops give a seat a rule for the turn (`Program::has_turn_rules`, CR 611.2a).
    pub(super) turn_rules: bool,
    /// Any def's condition or count reads the crime tally (CR 700.13, 500.4).
    pub(super) crime_reads: bool,
}

impl ScenarioProgram {
    /// Sets the `Program::has_*` facts from the rows, once the rows and
    /// every lane's links are built: a rule part on any static or effect
    /// (layer [`layer::RULES`]) also sets `has_rules`.
    pub(super) fn facts(&mut self) {
        self.set_facts();
        self.has.hand_stack = self.reads_hand_stack();
    }

    /// The facts that read the rows one by one ([`Self::facts`]).
    fn set_facts(&mut self) {
        let rows = &self.rows;
        let any = |f: fn(&super::Row) -> bool| rows.iter().any(f);
        let rule_part = self
            .parts
            .values()
            .chain(self.effects.values())
            .any(|p| p.layer == layer::RULES);
        self.has = Has {
            rules: rule_part || any(|r| r.rules),
            combat_checks: any(|r| !r.combat_checks.is_empty()),
            // A turn rule (CR 611.2a) holds the flag too: see `Program::has_player_rules`.
            player_rules: any(|r| !r.player_rules.is_empty()) || turn_rules(rows),
            again: any(|r| !r.again.is_empty()),
            made_again: self
                .parts
                .values()
                .chain(self.effects.values())
                .any(made_again),
            play_permits: any(play_permits),
            loyalty_grants: any(|r| says(r, gx_prog::player_rule::kind::LOYALTY_GRANT)),
            retain_mana: any(|r| says(r, gx_prog::player_rule::kind::RETAIN_MANA)),
            mana_spent: {
                fn cond_ms(c: &gx_prog::spell::Cond) -> bool {
                    c.kind == gx_prog::spell::cond::MANA_SPENT
                }
                fn has_get(ops: &[gx_prog::op::d02_ir_program_filters::Op]) -> bool {
                    ops.iter().any(|op| {
                        op.opcode == gx_prog::op::Opcode::Get as u8
                            && (op.c as u8) == gx_prog::filter::prop::MANA_SPENT
                    })
                }
                self.conds.values().any(cond_ms)
                    || rows.iter().any(|r| {
                        has_get(&r.ops)
                            || r.abilities.iter().any(|a| has_get(&a.ops))
                            || r.triggers.iter().any(|t| has_get(&t.ops))
                            || r.entry
                                .counted()
                                .is_some_and(|c| counted::parts(c.cmp).0 == counted::MANA_SPENT)
                            || cond_ms(&r.entry.pair1_if)
                            || r.entry.conds.iter().any(cond_ms)
                    })
            },
            spell_copy: any(copies_spell),
            source_pick: any(|r| any_ops(r, gx_prog::op::picks_source)),
            links_cards: any(|r| any_ops(r, gx_prog::op::links_cards)),
            cost_mods: any(|r| !r.cost_mods.is_empty()),
            casting: any(|r| !r.casting.is_empty()),
            entries: any(enters),
            turn_entries: any(|r| r.turn_entry != Entry::NONE),
            entry_grants: any(|r| !r.grants.is_empty()),
            yard_entry_grants: any(yard_entry_grants),
            class_levels: any(|r| r.layout == gx_view::ce::part::layout::CLASS),
            static_conds: any(|r| r.static_conds.iter().any(|&c| c != 0)),
            unless_rules: any(|r| r.static_conds.contains(&UNLESS_OTHER_POWER)),
            dynamic_static_conds: any(|r| r.static_conds.iter().any(|&c| gate(c).wake != 0)),
            ascend: any(|r| r.static_conds.contains(&TEN_PERMANENTS)),
            hand_stack: false,
            hand_abilities: any(|r| r.hand_abilities != 0),
            any_player: any(|r| r.abilities.iter().any(|a| a.any_player)),
            flex_pips: any(|r| !r.flex.is_empty()),
            mana_trigger: false,
            yard_triggers: any(|r| r.triggers.iter().any(super::serve::from_yard)),
            activated: any(|r| r.triggers.iter().any(|t| matches!(t.on, On::Activated(_)))),
            prevented: any(|r| r.triggers.iter().any(|t| t.on == On::DamagePrevented)),
            crimes: any(|r| r.triggers.iter().any(|t| t.on == On::CommitsCrime)),
            crime_reads: false,
            turn_rules: turn_rules(rows),
        };
        self.faced |= any(|r| r.face_down_cast);
        self.triggers = any(|r| !r.triggers.is_empty() || !r.granted.is_empty());
        self.landwalk = any(|r| r.face.landwalk != 0);
        self.repl_defs = any(|r| !r.repl_defs.is_empty());
        self.basic_lands = ["Plains", "Island", "Swamp", "Mountain", "Forest"]
            .map(|n| self.ids.get(n).unwrap_or(0));
    }
}

/// Whether `p` is the rule of an effect that a triggered ability triggers an additional time (CR 603.2d).
fn made_again(p: &gx_view::ce::part::Part) -> bool {
    p.layer == layer::RULES
        && p.op == gx_view::ce::part::Op::Rule
        && p.arg == 0
        && p.p == gx_core::control::combat::require::TRIGGERS_AGAIN
}

/// Whether `r` has a player rule of the kind `kind` (`gx_prog::player_rule::kind`).
fn says(r: &super::Row, kind: u8) -> bool {
    r.player_rules.iter().any(|p| p.what() == kind)
}

/// Whether `r` gives a seat a permit or shows a rule (`Program::has_play_permits`, CR 601.3).
fn play_permits(r: &super::Row) -> bool {
    r.player_rules
        .iter()
        .any(|p| gx_prog::player_rule::kind::is_permit_or_shown(p.what()))
}

/// Whether `r` has an entry grant that works from its owner's graveyard
/// (`Program::has_yard_entry_grants`, CR 113.6b, 614.1c).
fn yard_entry_grants(r: &super::Row) -> bool {
    !r.grants.is_empty()
        && r.statics
            .iter()
            .any(|st| st.parts == 0 && st.zones & zone_bit::GRAVEYARD != 0)
}

/// Whether any routine of `r`, one of a trigger it grants included, answers `asks`.
fn any_ops(r: &super::Row, asks: impl Fn(&[Op]) -> bool) -> bool {
    asks(&r.ops)
        || r.abilities.iter().any(|a| asks(&a.ops))
        || r.triggers.iter().chain(&r.granted).any(|t| asks(&t.ops))
}

/// Whether any routine of `r` copies a stack object (`Program::has_spell_copy`).
fn copies_spell(r: &super::Row) -> bool {
    let has = gx_prog::op::copies_spell;
    has(&r.ops) || r.abilities.iter().any(|a| has(&a.ops)) || r.triggers.iter().any(|t| has(&t.ops))
}

/// Whether any row's ops give a seat a rule for the turn
/// (`Program::has_turn_rules`, CR 611.2a).
fn turn_rules(rows: &[super::Row]) -> bool {
    let g = gx_prog::player_rule::grants;
    rows.iter().any(|r| {
        g(&r.ops) || r.abilities.iter().any(|a| g(&a.ops)) || r.triggers.iter().any(|t| g(&t.ops))
    })
}

/// Whether row `r` changes anything as it enters: an entry, read ahead, or a
/// grant of riot or read ahead to other objects (CR 614.1c).
fn enters(r: &super::Row) -> bool {
    r.entry != Entry::NONE
        || r.saga.read_ahead
        || r.grants
            .iter()
            .any(|g| g.flags & gx_prog::enter::grant_flags::CHOICE != 0)
}

impl ScenarioProgram {
    /// Whether some static's count or condition may read a hand or the stack
    /// (`Program::has_hand_stack_reads`): the parts and the rows' conditions.
    fn reads_hand_stack(&self) -> bool {
        use gx_view::ce::part::{Op, static_cond::NONE};
        self.parts.values().any(|p| reads(p.op, p.arg, NONE))
            || self
                .rows
                .iter()
                .any(|r| r.static_conds.iter().any(|&c| reads(Op::AddTypes, 0, c)))
    }
}
