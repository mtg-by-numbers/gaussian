//! `gx-scenario::run::engine::mutant::ext`: the wave-2 hook tables
//! (cr2-seams). [`ext_groups!`] lists the lane groups once (the wave-2
//! lanes, then the M1 lane stubs of SEAM-M1) and generates
//! the `Game::ext_*` and `Mutation::ext_*` methods the engine's call sites
//! use: each matches the active mutation, runs that group's
//! [`Hooks`](super::hooks::Hooks) method and otherwise answers the default.
//! Lanes never edit this file.

use super::hooks::{FaceCtx, Hooks};
use super::{Before, Mutation};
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

/// Runs `$call` with `$h` bound to the hook group of the active mutation
/// `$m` (one of the listed variants of `$enum`), else `$default`.
macro_rules! ext_match {
    ($m:expr, $enum:ident { $($var:ident),* $(,)? }, $default:expr, |$h:ident| $call:expr) => {
        match $m {
            $($enum::$var($h) => $call,)*
            _ => $default,
        }
    };
}

/// The lane groups' dispatch, written once for the engine.
macro_rules! ext_groups {
    ($($file:ident :: $var:ident),* $(,)?) => {
        impl Mutation {
            /// The deck check's format row as the active group reads it.
            pub(in crate::run::engine) fn ext_deck_format(self, format: &mut Format) {
                ext_match!(self, Mutation { $($var),* }, (), |h| h.deck_format(format))
            }

            /// A card's deck-check facts as the active group reads them.
            pub(in crate::run::engine) fn ext_deck_facts(self, facts: &mut DeckFacts) {
                ext_match!(self, Mutation { $($var),* }, (), |h| h.deck_facts(facts))
            }

            /// A seat's starting life as the active group reads it.
            pub(in crate::run::engine) fn ext_start_life(self, row: u8, seats: u8, life: i32) -> i32 {
                ext_match!(self, Mutation { $($var),* }, life, |h| h.start_life(row, seats, life))
            }

            /// The answered legal index, if the active group overrides it.
            pub(in crate::run::engine) fn ext_choice(
                self,
                index: u32,
                count: u32,
                kind: Kind,
            ) -> Option<u32> {
                ext_match!(self, Mutation { $($var),* }, None, |h| h.choice(index, count, kind))
            }

            /// A card-table row's face and timing as the active group reads them.
            pub(in crate::run::engine) fn ext_row(
                self,
                ctx: &FaceCtx<'_>,
                face: &mut Face,
                timing: &mut Timing,
            ) {
                ext_match!(self, Mutation { $($var),* }, (), |h| h.row(ctx, face, timing))
            }

            /// A routine's assembly text as the active group reads it.
            pub(in crate::run::engine) fn ext_text(self, t: &str) -> Option<String> {
                ext_match!(self, Mutation { $($var),* }, None, |h| h.text(t))
            }
        }

        impl<G: Layout> Game<G> {
            /// An `op`'s registers as the active group reads them.
            pub(in crate::run::engine) fn ext_regs(&mut self, code: Opcode, regs: [u32; 8]) -> [u32; 8] {
                let m = self.mutation;
                ext_match!(m, Mutation { $($var),* }, regs, |h| h.regs(self, code, regs))
            }

            /// Whether the legal listing holds `want`, as the active group reads it.
            pub(in crate::run::engine) fn ext_listed(&mut self, want: u32, found: bool) -> bool {
                let m = self.mutation;
                ext_match!(m, Mutation { $($var),* }, found, |h| h.listed(self, want, found))
            }

            /// An `op` the active group answers itself.
            pub(in crate::run::engine) fn ext_op(&mut self, code: Opcode, regs: &[u32; 8]) -> Option<u32> {
                let m = self.mutation;
                ext_match!(m, Mutation { $($var),* }, None, |h| h.op(self, code, regs))
            }

            /// A decision verb the active group answers itself.
            pub(in crate::run::engine) fn ext_decide(&mut self, a: &Action) -> Option<u32> {
                let m = self.mutation;
                ext_match!(m, Mutation { $($var),* }, None, |h| h.decide(self, a))
            }

            /// A concession the active group answers itself.
            pub(in crate::run::engine) fn ext_concede(&mut self, seat: u8) -> Option<u32> {
                let m = self.mutation;
                ext_match!(m, Mutation { $($var),* }, None, |h| h.concede(self, seat))
            }

            /// What the active group saves before an action.
            pub(in crate::run::engine) fn ext_before(
                &mut self,
                code: Option<Opcode>,
                regs: &[u32; 8],
            ) -> Option<Box<dyn Any>> {
                let m = self.mutation;
                ext_match!(m, Mutation { $($var),* }, None, |h| h.before(self, code, regs))
            }

            /// The active group's break of the store after an action, once.
            pub(in crate::run::engine) fn ext_after(&mut self, b: &Before) -> Result<(), Refusal> {
                let m = self.mutation;
                ext_match!(m, Mutation { $($var),* }, Ok(()), |h| h.after(self, b, b.ext.as_deref()))
            }

            /// The active group's edit of the store after the deal.
            pub(in crate::run::engine) fn ext_dealt(&mut self) -> Result<(), Refusal> {
                let m = self.mutation;
                ext_match!(m, Mutation { $($var),* }, Ok(()), |h| h.dealt(self))
            }

            /// An attack as the active group reads it.
            pub(in crate::run::engine) fn ext_attack(&self, seat: u8, slot: u16, t: u32) -> (u16, u32) {
                ext_match!(self.mutation, Mutation { $($var),* }, (slot, t), |h| h.attack(self, seat, slot, t))
            }
        }
    };
}

ext_groups! {
    cr2_game::Cr2Game,
    cr2_turns::Cr2Turns,
    cr2_combat::Cr2Combat,
    cr2_pwbattle::Cr2Pwbattle,
    cr2_status::Cr2Status,
    cr2_choose::Cr2Choose,
    cr2_objects::Cr2Objects,
    cr2_delayed::Cr2Delayed,
    cr2_layers::Cr2Layers,
    cr2_costs::Cr2Costs,
    cr2_queries::Cr2Queries,
    cr2_tokens::Cr2Tokens,
    cr2_keywords::Cr2Keywords,
    cr2_layouts::Cr2Layouts,
    cr2_damage::Cr2Damage,
    pb13a::Pb13a,
    cr_608_copy_token::Cr608CopyToken,
    cr_608_target_lki::Cr608TargetLki,
    cr_609_impossible::Cr609Impossible,
    cr_613_stamp_attach::Cr613StampAttach,
    cr_613_stamp_face::Cr613StampFace,
    cr_613_stamp_transform::Cr613StampTransform,
    cr_701_scry::Cr701Scry,
    cr_701_ledger::Cr701Ledger,
    cr_7xx_ledger_a::Cr7xxLedgerA,
    cr_4_5_ledger::Cr45Ledger,
    cr_5xx_ledger_d::Cr5xxLedgerD,
    cr_left_d::CrLeftD,
    cr_4806_own::Cr4806Own,
    cr_701_surveil::Cr701Surveil,
    cr_701_search::Cr701Search,
    m1_l17::M1L17,
    m1_l19::M1L19,
    m1_l21::M1L21,
    m1_l22::M1L22,
    m1_l25::M1L25,
    m1_r7::M1R7,
    m1_s1::M1S1,
    m1_s4::M1S4,
    m1_s5::M1S5,
    m1_s7::M1S7,
    m1_s10::M1S10,
    m1_s11::M1S11,
    m1_t2::M1T2,
    m1_t3::M1T3,
    m1_t4::M1T4,
    m1_t5::M1T5,
    m1_t7::M1T7,
    m1_t8::M1T8,
    m1_t10::M1T10,
    m1_t12::M1T12,
    m1_t13::M1T13,
    m1_t14b::M1T14b,
    m1_t15::M1T15,
    m1_t16::M1T16,
    m1_counters::M1Counters,
    m1_state::M1State,
    m1_thisway::M1Thisway,
    m1_z4::M1Z4,
    m1_z5::M1Z5,
    m1_z7::M1Z7,
    m1_z8::M1Z8,
    m1_z9::M1Z9,
    m1_z10::M1Z10,
    m1_z11::M1Z11,
    m1_z13::M1Z13,
    core_link::CoreLink,
    core_word::CoreWord,
    core_copy::CoreCopy,
    core_trig::CoreTrig,
    core_value::CoreValue,
    m1p_impulse::M1pImpulse,
    m1p_look::M1pLook,
    m1p_reveal::M1pReveal,
    m1p_permit::M1pPermit,
    m1p_raid::M1pRaid,
    m1p_history::M1pHistory,
    m1p_copytok::M1pCopytok,
    m1p_created::M1pCreated,
    m1p_dmgrepl::M1pDmgrepl,
    m1p_zonerepl::M1pZonerepl,
    m1p_loyalty::M1pLoyalty,
    m1p_combat::M1pCombat,
    m1p_counters::M1pCounters,
    m1p_kw::M1pKw,
    m1p_fight::M1pFight,
    m1p_addcost::M1pAddcost,
    m1p_costred::M1pCostred,
    m1p_mana::M1pMana,
    m1p_subject::M1pSubject,
    m1p_targets::M1pTargets,
    m1p_delayed::M1pDelayed,
    m1p_small::M1pSmall,
    m1p_count::M1pCount,
    m1p_choose::M1pChoose,
    m1p_yard::M1pYard,
    m1p_behold::M1pBehold,
    cgap_costs::CgapCosts,
    pb1::Pb1,
    pb3a::Pb3a,
    pb4b::Pb4b,
    pb8::Pb8,
    pb9::Pb9,
    pb12::Pb12,
    adventures::Adventures,
    stack_exits::StackExits,
    aftermath::Aftermath,
    rules_lists::RulesLists,
    rules_scn_107_112::RulesScn107,
    rules_scn_113_117::RulesScn113,
    rules_scn_118_307::RulesScn118,
    rules_scn_400_406::RulesScn400,
    rules_scn_400_603b::RulesScn400b,
    rules_scn_508_607::RulesScn508,
    rules_scn_607_615b::RulesScn607b,
    rules_scn_609_616::RulesScn609,
    rules_scn_700_903::RulesScn700,
    rules_scn_701_708::RulesScn701,
    rules_scn_vz_a::RulesScnVzA,
    rules_scn_vz_b::RulesScnVzB,
    rules_scn_vz_c::RulesScnVzC,
    r6_mid::R6Mid,
    follows_edges_a::FollowsEdgesA,
    follows_edges_b::FollowsEdgesB,
    follows_edges_c::FollowsEdgesC,
    follows_edges_d::FollowsEdgesD,
    follows_edges_e::FollowsEdgesE,
    follows_edges_f::FollowsEdgesF,
    follows_edges_g::FollowsEdgesG,
    follows_edges_h::FollowsEdgesH,
    follows_edges_i::FollowsEdgesI,
    follows_edges_j::FollowsEdgesJ,
    look_take::LookTake,
    until_next_turn::UntilNextTurn,
    goad_real::GoadReal,
    look_rest::LookRest,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::run::engine::ScenarioProgram;
    use gx_state::store::n4;
    use std::cell::Cell;

    thread_local! {
        static ONE: Cell<u32> = const { Cell::new(0) };
        static TWO: Cell<u32> = const { Cell::new(0) };
    }

    #[derive(Clone, Copy)]
    struct One;
    #[derive(Clone, Copy)]
    struct Two;
    #[derive(Clone, Copy)]
    enum Test {
        None,
        One(One),
        Two(Two),
    }

    impl Hooks for One {
        fn after<G: Layout>(
            self,
            _: &mut Game<G>,
            _: &Before,
            _: Option<&dyn Any>,
        ) -> Result<(), Refusal> {
            ONE.with(|c| c.set(c.get() + 1));
            Ok(())
        }
    }
    impl Hooks for Two {
        fn after<G: Layout>(
            self,
            _: &mut Game<G>,
            _: &Before,
            _: Option<&dyn Any>,
        ) -> Result<(), Refusal> {
            TWO.with(|c| c.set(c.get() + 1));
            Ok(())
        }
    }

    /// The table's dispatch, over two test groups: only the active group's
    /// `after` runs, and the real `Game::ext_after` runs none.
    #[test]
    fn ext_after_runs_only_for_the_active_group() {
        let sc = crate::dsl::parse(
            "scenario t\ncites 119.5\nsource cr-rule 119.5\nseats 2\n[setup]\nturn p1 main1\n",
        )
        .expect("parses");
        // A wave-1 mutation with a before/after hook still makes a `Before`.
        let mut g: Game<n4::Store> =
            Game::new(&sc, Mutation::LifeUnchanged, ScenarioProgram::default());
        let b = g
            .before(Some(Opcode::GainLife), &[0; 8])
            .expect("a mutant saves a Before");
        let run = |m: Test, g: &mut Game<n4::Store>| {
            ext_match!(m, Test { One, Two }, Ok(()), |h| h.after(g, &b, None))
        };
        assert!(run(Test::One(One), &mut g).is_ok());
        assert_eq!((ONE.with(Cell::get), TWO.with(Cell::get)), (1, 0));
        assert!(run(Test::Two(Two), &mut g).is_ok());
        assert!(run(Test::Two(Two), &mut g).is_ok());
        assert_eq!((ONE.with(Cell::get), TWO.with(Cell::get)), (1, 2));
        assert!(run(Test::None, &mut g).is_ok());
        assert_eq!((ONE.with(Cell::get), TWO.with(Cell::get)), (1, 2));
        // The real table, with no group's mutation active, does nothing.
        assert!(g.ext_after(&b).is_ok());
        assert_eq!((ONE.with(Cell::get), TWO.with(Cell::get)), (1, 2));
    }
}
