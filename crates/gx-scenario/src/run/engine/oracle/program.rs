//! `gx-scenario::run::engine::oracle::program`: [`Program`] for [`OracleBook`],
//! forwarding to `RealBook` while applying shared face-and-timing mutations
//! (`program::face::mutate`) so face mutants reach real-card scenarios too.

use super::OracleBook;
use crate::run::engine::mutant::{self, FaceCtx, Mutation};
use crate::run::engine::program;
use gx_prog::casting::Casting;
use gx_prog::cda::Cda;
use gx_prog::combat::Check as CombatCheck;
use gx_prog::costmod::CostMod;
use gx_prog::enter::{Entry, Grant};
use gx_prog::filter::{Filter, Subtypes};
use gx_prog::player_rule::PlayerRule;
use gx_prog::side::{CastExtra, Permit, PickRules};
use gx_prog::spell::{
    Ability, Cond, FlexPip, ModePick, Pips, Spell, Timing, Trigger, tally::Clamp,
};
use gx_view::ce::part::features::Features;
use gx_view::ce::part::{Face, Part, Program, Static, attach};
use gx_view::chars::ch_flag;
use gx_view::repl_index::ReplDef;

macro_rules! fwd {
    ($(fn $name:ident(&self $(, $arg:ident : $ty:ty)*) -> $ret:ty;)*) => {
        $(
            fn $name(&self $(, $arg: $ty)*) -> $ret {
                self.book.$name($($arg),*)
            }
        )*
    };
}

impl OracleBook {
    fn face_ctx(&self, card: u16, face: u8, f: &Face, cost: Option<&Pips>) -> FaceCtx {
        let idx = usize::from(card).checked_sub(1);
        let has_pt = idx
            .and_then(|i| self.face_has_pt.get(i))
            .and_then(|fs| fs.get(usize::from(face)))
            .copied()
            .unwrap_or(
                f.types & gx_compile::layout::types::CREATURE != 0
                    || f.power != 0
                    || f.toughness != 0,
            );
        let cost_colours = cost.map_or(0, program::face::pips_colours);
        FaceCtx {
            has_pt,
            cost_colours,
            unmasked_colours: f.colours | cost_colours,
        }
    }

    fn mutate_spell<'a>(&self, card: u16, face: u8, mut s: Spell<'a>) -> Spell<'a> {
        if self.mutation == Mutation::None {
            return s;
        }
        let mut f = self.book.face(card, face);
        let ctx = self.face_ctx(card, face, &f, Some(&s.cost));
        program::face::mutate(self.mutation, &ctx, &mut f, &mut s.timing);
        if self.mutation == Mutation::SpellCostDropped {
            s.cost = [0; 8];
        }
        if self.mutation == Mutation::SpellTargetsDropped {
            s.targets = &[];
        }
        // CR 303.4a: a real Aura spell has no target either.
        if self.mutation == Mutation::AuraUntargeted && f.attach == attach::AURA {
            s.targets = &[];
        }
        s
    }
    /// `CostLegsDropped` (CR 602.2b): the ability's cost parts besides its mana
    /// are not paid, so a real card's tap or sacrifice leg is no cost.
    fn mutate_ability<'a>(&self, mut a: Ability<'a>) -> Ability<'a> {
        if self.mutation == Mutation::CostLegsDropped {
            a.costs = &[];
        }
        a
    }
    fn mutate_trigger<'a>(&self, mut t: Trigger<'a>) -> Trigger<'a> {
        // CR 603.1: a real triggered ability never matches an event.
        if self.mutation == Mutation::TriggersNeverMatch {
            t.on = gx_prog::spell::On::Step(0xFF);
            return t;
        }
        // CR 511.2: a real "at end of combat" row is heard in the end step, or
        // (as the hand-built word is) in the second main phase.
        if t.on == gx_prog::spell::On::Step(8) {
            match self.mutation {
                Mutation::EndCombatHeardInEndStep => t.on = gx_prog::spell::On::Step(10),
                Mutation::EndCombatTriggerLate => t.on = gx_prog::spell::On::Step(9),
                _ => {}
            }
        }
        if self.mutation == Mutation::AttacksReadAsBlocks && t.on == gx_prog::spell::On::Attacks {
            t.on = gx_prog::spell::On::Blocks;
        }
        // CR 603.2: a real "becomes untapped" row hears the tap, a becomes-a-target row the attack.
        if self.mutation == Mutation::TriggerEventMisread {
            t.on = match t.on {
                gx_prog::spell::On::Untapped => gx_prog::spell::On::Tapped,
                gx_prog::spell::On::BecomesTarget => gx_prog::spell::On::Attacks,
                // A shuffle and a countered spell are read as each other, as a gain of life and a
                // cycled card are.
                gx_prog::spell::On::Shuffles => gx_prog::spell::On::Countered,
                gx_prog::spell::On::Countered => gx_prog::spell::On::Shuffles,
                gx_prog::spell::On::GainLife => gx_prog::spell::On::Discard,
                gx_prog::spell::On::Discard => gx_prog::spell::On::GainLife,
                // A card that leaves a graveyard is read as a permanent that enters.
                gx_prog::spell::On::LeaveGraveyard => gx_prog::spell::On::Enter,
                on => on,
            };
        }
        // CR 603.2: a real "becomes the target" row, and "activates an ability", hears a permanent become crewed.
        if self.mutation == Mutation::TriggerEventMisread
            && matches!(
                t.on,
                gx_prog::spell::On::BecomesTarget
                    | gx_prog::spell::On::PlayerBecomesTarget
                    | gx_prog::spell::On::Activated(_)
            )
        {
            t.on = gx_prog::spell::On::Crewed;
        }
        // CR 605.4a: a real "tapped for mana" row loses its marker, so its tap is a
        // plain tap trigger that waits on the stack.
        if self.mutation == Mutation::ForManaTriggerUsesStack && t.on == gx_prog::spell::On::Tapped
        {
            t.this &= !(gx_prog::spell::this::FOR_MANA | gx_prog::spell::this::FOR_MANA_TAPPER);
        }
        if self.mutation == Mutation::BatchTriggerPerObject && t.on == gx_prog::spell::On::Damage {
            t.this &= !gx_prog::spell::this::PER_SOURCE;
        }
        if self.mutation == Mutation::TriggerTargetsDropped {
            t.effect.targets = &[];
        }
        // CR 603.3: a real card's trigger never triggers either.
        if self.mutation == Mutation::NothingTriggers {
            t.on = gx_prog::spell::On::Step(0xFF);
        }
        t
    }

    /// The replacement definitions `defs` a wrong engine leaves of a card's own or given ones.
    fn replacements<'d>(&self, defs: &'d [ReplDef]) -> &'d [ReplDef] {
        let prevents = |d: &ReplDef| d.flags & gx_view::repl_index::flags::PREVENTION != 0;
        match self.mutation {
            Mutation::NoReplacements | Mutation::ProgramReplDefsIgnored => &[],
            Mutation::PreventionIgnored if defs.iter().all(prevents) => &[],
            _ => defs,
        }
    }
}

impl Program for OracleBook {
    fn hexproof_from(&self, card: u16, face: u8) -> (u8, u16) {
        self.book.hexproof_from(card, face)
    }

    fn face(&self, card: u16, face: u8) -> Face {
        let mut f = self.book.face(card, face);
        if self.mutation != Mutation::None {
            let spell = self.book.spell(card, face);
            let cost = spell.as_ref().map(|s| &s.cost);
            let mut timing = spell.as_ref().map_or(Timing::Sorcery, |s| s.timing);
            let ctx = self.face_ctx(card, face, &f, cost);
            program::face::mutate(self.mutation, &ctx, &mut f, &mut timing);
            // The listing reads the face's own timing flag before the spell, so
            // a mutation that gives a spell instant timing clears it too.
            if timing == Timing::Instant {
                f.sorcery_timed = false;
            }
        }
        f
    }

    /// Engine point (CR 700.13): a crime is counted only where some card has a
    /// crime trigger (`counts_crimes`), so the real cards' own fact goes through it.
    fn has_crimes(&self) -> bool {
        let counted = self.book.has_crimes();
        if !gx_state::mutant::on("crime-counted-only-with-a-trigger") {
            return counted;
        }
        let hears = |t: Trigger<'_>| t.on == gx_prog::spell::On::CommitsCrime;
        let trigger = (1..=self.rows)
            .flat_map(|c| (0..2).flat_map(move |f| (0..8).map(move |i| (c, f, i))))
            .any(|(c, f, i)| self.book.trigger(c, f, i).is_some_and(hears));
        gx_view::ce::part::counts_crimes(trigger, counted)
    }

    fn face_down(&self, profile: u8) -> Face {
        if self.mutation == Mutation::CloakNoWard {
            Face::FACE_DOWN
        } else {
            self.book.face_down(profile)
        }
    }

    fn spell(&self, card: u16, face: u8) -> Option<Spell<'_>> {
        self.book
            .spell(card, face)
            .map(|s| self.mutate_spell(card, face, s))
    }

    fn spell_by_routine(&self, routine: u16) -> Option<Spell<'_>> {
        self.book
            .spell_by_routine(routine)
            .map(|s| self.mutate_spell(routine, 0, s))
    }

    fn printed_loyalty(&self, card: u16, face: u8) -> i16 {
        usize::from(card)
            .checked_sub(1)
            .and_then(|r| self.printed_loyalty.get(r))
            .and_then(|fs| fs.get(usize::from(face)))
            .and_then(|v| *v)
            .map_or(0, i16::from)
    }

    fn ability(&self, card: u16, face: u8, i: u8) -> Option<Ability<'_>> {
        // `EquipFirstOnly` (CR 702.6d): an Equipment keeps only its first
        // ability, so a real card's second equip ability is never listed.
        if i > 0
            && self.mutation == Mutation::Attach(mutant::attach::M::EquipFirstOnly)
            && self.book.face(card, face).attach == attach::EQUIPMENT
        {
            return None;
        }
        let mut a = self.mutate_ability(self.book.ability(card, face, i)?);
        // CR 702.6a: a real Equipment's abilities are activated at any time.
        if self.mutation == Mutation::EquipAnyTime
            && self.book.face(card, face).attach == attach::EQUIPMENT
        {
            a.effect.timing = Timing::Instant;
        }
        Some(a)
    }

    fn printed_ability_masks(&self, card: u16, face: u8) -> Option<([u8; 3], u8)> {
        (self.mutation == Mutation::None)
            .then(|| self.book.printed_ability_masks(card, face))
            .flatten()
    }

    fn ability_by_routine(&self, routine: u16) -> Option<Ability<'_>> {
        self.book
            .ability_by_routine(routine)
            .map(|a| self.mutate_ability(a))
    }

    fn plain_mana_word(&self, c: u16, f: u8, i: u8) -> Option<Option<(u32, u8)>> {
        // The cheap test of a payment window reads it, so its wrong engines do too.
        use mutant::eng_window_losing::M;
        let cheap = [
            M::PayWindowObjectIsNoSource,
            M::OwnRandomDiscardTakesNothing,
        ];
        (self.mutation == Mutation::None
            || cheap
                .iter()
                .any(|&m| self.mutation == Mutation::EngWindowLosing(m)))
        .then(|| self.book.plain_mana_word(c, f, i))
        .flatten()
    }

    fn plain_mana_multi(&self, c: u16, f: u8, w: u8, sid: u8) -> Option<Option<(u32, u8)>> {
        (self.mutation == Mutation::None)
            .then(|| self.book.plain_mana_multi(c, f, w, sid))
            .flatten()
    }

    fn trigger(&self, card: u16, face: u8, i: u8) -> Option<Trigger<'_>> {
        self.book
            .trigger(card, face, i)
            .map(|t| self.mutate_trigger(t))
    }

    fn trigger_by_routine(&self, routine: u16) -> Option<Trigger<'_>> {
        self.book
            .trigger_by_routine(routine)
            .map(|t| self.mutate_trigger(t))
    }

    /// The book's mode pick (CR 700.2d).
    fn mode_pick(&self, routine: u16) -> ModePick {
        self.book.mode_pick(routine)
    }

    /// `ModeBudgetIgnored` (CR 107.18, 700.2i): no mode has a weight, so each
    /// weighs one pawprint and the budget admits more than it should.
    fn mode_weights(&self, routine: u16) -> &[u8] {
        if self.mutation == Mutation::Cr2Costs(mutant::cr2_costs::M::ModeBudgetIgnored) {
            &[]
        } else {
            self.book.mode_weights(routine)
        }
    }

    fn trigger_cond(&self, routine: u16) -> Cond {
        let c = self.book.trigger_cond(routine);
        // CR 603.8 (`StateTriggersIgnored`): a state row's condition never holds.
        let state = self
            .book
            .trigger_by_routine(routine)
            .is_some_and(|t| t.on == gx_prog::spell::On::State);
        if state && self.mutation == Mutation::StateTriggersIgnored {
            return Cond { kind: u8::MAX, ..c };
        }
        c
    }

    fn entry_counter_seat(&self, ctl: u8, owner: u8) -> u8 {
        if self.mutation == Mutation::Pb13b(mutant::pb13b::M::EntryCountersByOwner) {
            owner
        } else {
            self.book.entry_counter_seat(ctl, owner)
        }
    }

    fn ward_life(&self, card: u16, face: u8) -> u8 {
        if matches!(self.mutation, Mutation::WardLifeFree | Mutation::LifeFree) {
            0
        } else {
            self.book.ward_life(card, face)
        }
    }

    fn repl_routine(&self, routine: u16) -> Option<ReplDef> {
        self.repl_routine_at(routine, 0)
    }

    fn repl_routine_at(&self, routine: u16, index: u16) -> Option<ReplDef> {
        let def = self.book.repl_routine_at(routine, index)?;
        let is_prevention = def.flags & gx_view::repl_index::flags::PREVENTION != 0;
        if matches!(
            self.mutation,
            Mutation::BodyDefIgnored | Mutation::NoReplacements
        ) || (self.mutation == Mutation::PreventionIgnored && is_prevention)
            || (self.mutation == Mutation::InsteadIgnored && !is_prevention)
        {
            return None;
        }
        Some(def)
    }

    /// As a real game answers it, so that scenarios on real cards take the same short way.
    fn has_cant_move(&self) -> bool {
        self.stub_cant_move || self.book.has_cant_move()
    }
    fn has_cant_enter(&self) -> bool {
        self.stub_cant_enter || self.book.has_cant_enter()
    }

    fn has_chance_rows(&self) -> bool {
        self.stub_chance || self.book.has_chance_rows()
    }

    fn player_rules(&self, card: u16, face: u8) -> &[PlayerRule] {
        let rules = self.book.player_rules(card, face);
        if matches!(
            self.mutation,
            Mutation::NoReplacements | Mutation::SkipIgnored
        ) && rules
            .iter()
            .all(|r| r.what() == gx_prog::player_rule::kind::SKIP_STEP)
        {
            &[]
        } else {
            rules
        }
    }

    fn repl_defs(&self, card: u16, face: u8) -> &[ReplDef] {
        self.replacements(self.book.repl_defs(card, face))
    }

    fn granted_static(&self, routine: u16) -> Option<gx_view::ce::part::GrantedStatic<'_>> {
        let own = self.book.granted_static(routine)?;
        let repl = self.replacements(own.repl);
        Some(gx_view::ce::part::GrantedStatic { repl, ..own })
    }

    fn statics(&self, card: u16, face: u8) -> &[Static] {
        if self.mutation == Mutation::StaticPumpIgnored {
            &[]
        } else {
            self.book.statics(card, face)
        }
    }

    fn part(&self, routine: u16, part: u8) -> Option<Part> {
        let mut p = self.book.part(routine, part)?;
        // CR 707.2: a real copy takes none of the copiable values.
        if self.mutation == Mutation::CopyValuesLost && p.op == gx_view::ce::part::Op::Copy {
            return None;
        }
        if self.mutation == Mutation::Cr2Layers(mutant::cr2_layers::M::ColoursDropped)
            && matches!(
                p.op,
                gx_view::ce::part::Op::SetColors | gx_view::ce::part::Op::AddColors
            )
        {
            p.op = gx_view::ce::part::Op::AddColors;
            p.arg = 0;
        }
        // An effect's requirement is dropped, or read as "can't", with a card's own (CR 508.1d).
        let must = u64::from(ch_flag::MUST_ATTACK >> 4);
        if p.op == gx_view::ce::part::Op::Rule && p.arg & must != 0 {
            let cant = match self.mutation {
                Mutation::Cr2Combat(mutant::cr2_combat::M::MustAttackDropped) => 0,
                Mutation::Cr2Combat(mutant::cr2_combat::M::MustAttackAsCant) => {
                    u64::from(ch_flag::CANT_ATTACK >> 4)
                }
                _ => return Some(p),
            };
            p.arg = p.arg & !must | cant;
            if p.p == gx_core::control::combat::require::GOAD {
                p.p = 0;
            }
        }
        Some(p)
    }

    fn layout(&self, card: u16) -> u8 {
        self.book.layout(card)
    }

    /// Read off the book's word, made once: the method itself reads every routine of the book.
    fn has_source_pick(&self) -> bool {
        self.book.rare() & gx_prog::rare::SOURCE_PICK != 0
    }

    /// As `has_source_pick`; the word has one bit for this and for pairs.
    fn links_cards(&self) -> bool {
        self.book.rare() & gx_prog::rare::LINKED != 0
    }

    /// As `has_source_pick`.
    fn has_source_while(&self) -> bool {
        self.book.rare() & gx_prog::rare::SOURCE_WHILE != 0
    }

    /// As `has_source_pick`.
    fn has_delayed_source(&self) -> bool {
        self.book.rare() & gx_prog::rare::DELAYED_SOURCE != 0
    }

    fn has_turn_rules(&self) -> bool {
        // The wrong engine that drops every attack requirement reads no row of one either.
        self.mutation != Mutation::Cr2Combat(mutant::cr2_combat::M::MustAttackDropped)
            && self.book.has_turn_rules()
    }

    fn combat_checks(&self, card: u16, face: u8) -> &[CombatCheck] {
        let checks = self.book.combat_checks(card, face);
        if self.mutation == Mutation::Cr2Combat(mutant::cr2_combat::M::BlockReqDropped)
            && checks.iter().all(|c| {
                matches!(
                    c.kind,
                    gx_prog::combat::Kind::BlockRequire
                        | gx_prog::combat::Kind::BeBlockedRequire
                        | gx_prog::combat::Kind::LureRequire
                )
            })
        {
            return &[];
        }
        if self.mutation == Mutation::Cr2Combat(mutant::cr2_combat::M::MustAttackDropped)
            && checks
                .iter()
                .all(|c| c.kind == gx_prog::combat::Kind::AttackHostController)
        {
            return &[];
        }
        checks
    }

    fwd! {
        fn subtypes(&self, card: u16, face: u8) -> Subtypes;
        fn subtype_types(&self, id: u16) -> u16;
        fn subtype_id_end(&self) -> u16;
        fn subtype_name(&self, id: u16) -> Option<&str>;
        fn has_statics(&self) -> bool;
        fn statics_off_field(&self) -> Option<&[u64]>;
        fn card_masks(&self) -> Option<gx_view::ce::part::CardMasks<'_>>;
        fn meld_pair(&self, card: u16) -> Option<(u16, u16)>;
        fn split_flags(&self, card: u16) -> u8;
        fn has_aftermath(&self) -> bool;
        fn tally_clamp(&self) -> &Clamp;
        fn tally_reads(&self) -> u64;
        fn dungeons(&self) -> &[gx_prog::dungeon::Dungeon];
        fn history_watches(&self) -> &[gx_prog::spell::tally::Watch];
        fn history_kept(&self) -> &[gx_prog::spell::tally::Kept];
        fn has_mana_spent(&self) -> bool;
        fn has_spell_copy(&self) -> bool;
        fn some_routine(&self, is: &mut dyn FnMut(u16) -> bool) -> bool;
        fn has_damage_pairs(&self) -> bool;
        fn reads_combat_seats(&self) -> bool;
        fn reads_arrivals(&self) -> bool;
        fn reads_counters_put(&self) -> bool;
        fn reads_fought(&self) -> bool;
        fn reads_crewed(&self) -> bool;
        fn reads_base_size(&self) -> bool;
        fn reads_was_cast(&self) -> bool;
        fn shares_target_types(&self) -> bool;
        fn reads_pairs(&self) -> bool;
        fn keeps_choices(&self) -> bool;
        fn has_prevented_trigger(&self) -> bool;
        fn features(&self) -> Features;
        fn has_mana_trigger(&self) -> bool;
        fn has_landwalk(&self) -> bool;
        fn basic_land_subtypes(&self) -> [u16; 5];
        fn siege_subtype(&self) -> u16;
        fn role_subtype(&self) -> u16;
        fn face_down_subtype(&self, profile: u8) -> u16;
        fn attachment_subtypes(&self) -> [u16; 2];
        fn has_entries(&self) -> bool;
        fn has_turn_entries(&self) -> bool;
        fn has_entry_sizes(&self) -> bool;
        fn entry(&self, card: u16, face: u8) -> Entry;
        fn turn_entry(&self, card: u16, face: u8) -> Entry;
        fn printed_defense(&self, card: u16, face: u8) -> i16;
        fn has_entry_grants(&self) -> bool;
        fn has_yard_entry_grants(&self) -> bool;
        fn entry_grants(&self, card: u16, face: u8) -> &[Grant];
        fn identity(&self, card: u16) -> u8;
        fn has_flex_pips(&self) -> bool;
        fn flex_pips(&self, card: u16, face: u8) -> &[FlexPip];
        fn has_cost_mods(&self) -> bool;
        fn cost_mods(&self, card: u16, face: u8) -> &[CostMod];
        fn has_part_filters(&self) -> bool;
        fn part_filter(&self, routine: u16, part: u8) -> Option<&Filter>;
        fn side_flags(&self) -> u32;
        fn side_filter(&self, table: u8, key: u32) -> Option<&Filter>;
        fn cast_extra(&self, card: u16, face: u8, record: u8) -> Option<&CastExtra>;
        fn words(&self, card: u16, face: u8) -> u16;
        fn pick_rules(&self, routine: u16) -> Option<&PickRules>;
        fn permit_printed(&self, card: u16, face: u8, record: u8) -> Option<u16>;
        fn permit_made(&self, routine: u16, index: u8) -> Option<u16>;
        fn permit(&self, at: u16) -> Option<&Permit>;
        fn has_count_status(&self) -> bool;
        fn mode_targets(&self, routine: u16) -> &[u8];
        fn up_to_targets(&self, routine: u16) -> u16;
        fn target_counts(&self, routine: u16) -> u16;
        fn run_word(&self, routine: u16) -> u8;
        fn prints_zero_mana(&self, routine: u16) -> bool;
        fn ability_sort(&self, routine: u16) -> u8;
        fn mana_with_prev(&self, routine: u16) -> bool;
        fn has_run_words(&self) -> bool;
        fn target_totals(&self, routine: u16) -> &[gx_prog::spell::TargetTotal];
        fn has_target_totals(&self) -> bool;
        fn mode_costs(&self, routine: u16) -> &[gx_prog::spell::Pips];
        fn mode_same(&self, routine: u16) -> u32;
        fn mode_when(&self, routine: u16) -> Option<&gx_prog::spell::ModeWhen>;
        fn mode_chooser(&self, routine: u16) -> u8;
        fn mode_history(&self, routine: u16) -> u8;
        fn once_with_prev(&self, routine: u16) -> bool;
        fn once_ever(&self, routine: u16) -> bool;
        fn trigger_count(&self, routine: u16) -> Option<gx_prog::spell::CountRead>;
        fn trigger_cond_members(&self, routine: u16) -> [Cond; 2];
        fn has_hand_abilities(&self) -> bool;
        fn has_any_player_abilities(&self) -> bool;
        fn hand_abilities(&self, card: u16, face: u8) -> u8;
        fn printed_abilities(&self, card: u16, face: u8) -> u8;
        fn has_graveyard_abilities(&self) -> bool;
        fn has_exile_abilities(&self) -> bool;
        fn gives_hand_abilities(&self) -> bool;
        fn has_graveyard_triggers(&self) -> bool;
        fn has_command_triggers(&self) -> bool;
        fn trigger_zone(&self, card: u16, face: u8, i: u8) -> u8;
        fn has_cda(&self) -> bool;
        fn cda(&self, card: u16, face: u8) -> &[Cda];
        fn cost_ability(&self, routine: u16) -> Option<Ability<'_>>;
        fn has_casting(&self) -> bool;
        fn has_mode_costs(&self) -> bool;
        fn has_counter_limits(&self) -> bool;
        fn counter_limit(&self, card: u16, face: u8) -> Option<(u8, u16)>;
        fn has_when_attacked(&self) -> bool;
        fn has_suspend(&self) -> bool;
        fn suspend(&self, card: u16) -> Option<(u8, Pips)>;
        fn has_foretell(&self) -> bool;
        fn foretell_cost(&self, card: u16) -> Option<Pips>;
        fn has_plot(&self) -> bool;
        fn plots_from_top(&self) -> bool;
        fn plot_cost(&self, card: u16) -> Option<Pips>;
        fn has_face_down_cast(&self, card: u16) -> bool;
        fn morph_cost(&self, card: u16) -> Option<Pips>;
        fn is_megamorph(&self, card: u16) -> bool;
        fn face_down_profile(&self, card: u16) -> u8;
        fn morph_flex(&self, card: u16) -> &[gx_prog::spell::Leg];
        fn plot_flex(&self, card: u16) -> &[gx_prog::spell::Leg];
        fn suspend_flex(&self, card: u16) -> &[gx_prog::spell::Leg];
        fn has_madness(&self) -> bool;
        fn madness_cost(&self, card: u16, face: u8) -> Option<Pips>;
        fn madness_x(&self, card: u16, face: u8) -> u8;
        fn has_first_tap(&self) -> bool;
        fn has_first_counter(&self) -> bool;
        fn has_activated_trigger(&self) -> bool;
        fn has_miracle(&self) -> bool;
        fn miracle(&self, card: u16, face: u8) -> bool;
        fn gives_miracle(&self, card: u16, face: u8) -> bool;
        fn has_rebound(&self) -> bool;
        fn rebound(&self, card: u16, face: u8) -> bool;
        fn reads_cast_from(&self, card: u16, face: u8) -> bool;
        fn has_alt_riders(&self) -> bool;
        fn alt_rider(&self, card: u16, face: u8) -> u8;
        fn casting(&self, card: u16, face: u8) -> &[Casting];
        fn added_cost(&self, n: u8) -> Option<(u16, u8, u8)>;
        fn has_restricted_mana(&self) -> bool;
        fn mana_only(&self) -> &[gx_prog::mana_only::Row];
        fn mana_tells_copies_apart(&self) -> bool;
        fn mana_riders(&self) -> &[gx_prog::mana_rider::Row];
        fn rare_counters(&self) -> &[u8];
        fn mana_sources(&self) -> &[gx_prog::filter::Filter];
        fn has_rules(&self) -> bool;
        fn has_unless_rules(&self) -> bool;
        fn has_combat_checks(&self) -> bool;
        fn has_as_unblocked(&self) -> bool;
        fn effect_block(&self, routine: u16, part: u8) -> Option<&CombatCheck>;
        fn has_player_rules(&self) -> bool;
        fn has_search_top(&self) -> bool;
        fn gives_cast_ban(&self) -> bool;
        fn gives_wide_rule(&self) -> bool;
        fn gives_replacement(&self) -> bool;
        fn effects_bar_targets(&self) -> bool;
        fn gives_spell_cost(&self) -> bool;
        fn has_play_permits(&self) -> bool;
        fn has_loyalty_grants(&self) -> bool;
        fn has_retain_mana(&self) -> bool;
        fn cant_be_countered(&self, card: u16, face: u8) -> Option<&gx_prog::spell::Cond>;
        fn cant_be_copied(&self, card: u16, face: u8) -> bool;
        fn trigger_cant_be_countered(&self, routine: u16) -> bool;
        fn has_class_levels(&self) -> bool;
        fn static_min_level(&self, card: u16, face: u8, i: u8) -> u8;
        fn trigger_min_level(&self, card: u16, face: u8, i: u8) -> u8;
        fn ability_level_req(&self, routine: u16) -> (u8, u8);
        fn has_cases(&self) -> bool;
        fn static_requires_solved(&self, card: u16, face: u8, i: u8) -> bool;
        fn ability_requires_solved(&self, routine: u16) -> bool;
        fn trigger_case_gate(&self, card: u16, face: u8, i: u8) -> u8;
        fn trigger_solves_by_routine(&self, routine: u16) -> bool;
        fn record_min_level(&self, card: u16, face: u8, source: u8, i: u8) -> u8;
        fn creature_rank(&self, id: u16) -> u8;
        fn typed_mana_asks(&self) -> u8;
        fn chosen_type_mana(&self) -> bool;
        fn typed_mana(&self) -> &[gx_prog::mana_only::Typed];
        fn is_creature_subtype(&self, id: u16) -> bool;
        fn ward_costs(&self) -> &[Pips];
        fn ward_cost(&self, card: u16, face: u8) -> Pips;
        fn ward_parts(&self, i: u8) -> Option<(Pips, &[gx_prog::spell::Leg])>;
        fn enchant_controller(&self, card: u16, face: u8) -> u8;
        fn has_enchant_filters(&self) -> bool;
        fn enchant_filter(&self, card: u16, face: u8) -> Option<&Filter>;
        fn protection_filters(&self, card: u16, face: u8) -> &[Filter];
        fn granted_protection_filter(&self, id: u8) -> Option<&Filter>;
        fn granted_protection_keeps(&self, id: u8) -> u8;
        fn trigger_batch(&self, routine: u16) -> bool;
        fn has_static_conds(&self) -> bool;
        fn static_cond(&self, card: u16, face: u8, i: u8) -> u8;
        fn has_dynamic_static_conds(&self) -> bool;
        fn has_hand_stack_reads(&self) -> bool;
        fn gives_split_second(&self) -> bool;
        fn static_cond_arg(&self, card: u16, face: u8, i: u8) -> (u16, u8);
        fn static_cond_filter(&self, card: u16, face: u8, i: u8) -> Option<&Filter>;
        fn static_cond_tree(&self, card: u16, face: u8, i: u8) -> Option<gx_prog::static_cond::Compound<'_>>;
        fn has_ascend(&self) -> bool;
        fn gives_designations(&self) -> u8;
        fn has_trigger_again(&self) -> bool;
        fn has_made_trigger_rule(&self) -> bool;
        fn trigger_again(&self, card: u16, face: u8, k: u8) -> Option<gx_prog::again::Again>;
        fn choosable_names(&self) -> &[u32];
        fn name_count(&self) -> u32;
        fn named_face(&self, id: u32) -> Option<Face>;
        fn numbered_name(&self, number: u32) -> u32;
        fn has_whole_draws(&self) -> bool;
        fn has_repl_defs(&self) -> bool;
        fn repl_token(&self, card: u16, rider: u16) -> u16;
        fn repl_filter(&self, card: u16, face: u8, k: u16) -> Option<&Filter>;
        fn repl_cond(&self, card: u16, face: u8, k: u16) -> Option<(&gx_prog::spell::Cond, u16)>;
        fn repl_body(&self, k: u8) -> Option<&gx_prog::repl::body::Body>;
        fn has_repl_routines(&self) -> bool;
        fn attraction_subtype(&self) -> u16;
        fn lights(&self, card: u16, face: u8) -> u8;
        fn has_stickers(&self) -> bool;
        fn counts_stickers(&self) -> bool;
        fn sticker_sheet(&self, card: u16) -> Option<&gx_prog::sticker::Sheet>;
        fn name_words(&self, name: u32) -> &[u16];
        fn name_of(&self, words: &[u16]) -> u32;
        fn has_sagas(&self) -> bool;
        fn saga_subtype(&self) -> u16;
        fn final_chapter(&self, card: u16, face: u8) -> u8;
        fn trigger_chapter(&self, card: u16, face: u8, i: u8) -> u8;
        fn read_ahead(&self, card: u16, face: u8) -> bool;
        fn has_rooms(&self) -> bool;
        fn trigger_door(&self, card: u16, face: u8, i: u8) -> u8;
        fn end_cost(&self, routine: u16, part: u8) -> Option<Pips>;
        fn has_end_costs(&self) -> bool;
        fn has_bands(&self) -> bool;
        fn trigger_band(&self, card: u16, face: u8, i: u8) -> u32;
        fn ability_band(&self, routine: u16) -> u32;
        fn has_prepare(&self) -> bool;
        fn enters_prepared(&self, card: u16, face: u8) -> bool;
        fn copy_except(&self, id: u16) -> gx_prog::copy::CopyExcept;
        fn has_copy_abilities(&self) -> bool;
    }
}
