//! The invented card table of `trigger_player_subject.rs`: the routines, the
//! trigger rows and the face and timing table behind them (no card text).

use gx_compile::layout::types::{CREATURE, ENCHANTMENT};
use gx_core::control::step::id;
use gx_prog::filter::{Filter, sig};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op as Instr;
use gx_prog::spell::{On, Spell, Trigger, seat, this};
use gx_view::ce::part::features::Features;
use gx_view::ce::part::{Face, Program, Static};

/// `dmgtrig::bits::COMBAT`: combat damage to any player.
pub(super) const COMBAT_PLAYER: u8 = 1 << 4;

pub(super) const FILL: u16 = 1;
pub(super) const VOLE: u16 = 10; // 2/2 vanilla creature
pub(super) const DRAW_WATCHER: u16 = 20; // enchantment: whenever an opponent draws, that player loses 1 life
pub(super) const ANY_DRAW_WATCHER: u16 = 21; // enchantment: whenever a player draws, that player loses 1 life
pub(super) const RAIDER: u16 = 22; // 2/2 creature: whenever this deals combat damage to a player, that player loses 2 life
pub(super) const ENTERS_WATCHER: u16 = 23; // enchantment: whenever a creature enters, controller gains ctx.event_a + 1 life
pub(super) const DIES_WATCHER: u16 = 24; // enchantment: whenever a creature dies, controller gains ctx.event_a + 1 life
pub(super) const GAIN_WATCHER: u16 = 25; // enchantment: whenever a player gains life, that player loses 1 life
pub(super) const LOSE_WATCHER: u16 = 26; // enchantment: whenever a player loses life, that player gains 1 life
pub(super) const BATCH_DRAW_WATCHER: u16 = 27; // enchantment: batch draw trigger (must write reserve == 0)
pub(super) const STEP_WATCHER: u16 = 28; // enchantment: whenever a step begins for any player, controller gains event_a + 1
pub(super) const TAP_WATCHER: u16 = 29; // enchantment: whenever a permanent becomes tapped, controller gains event_a + 1

pub(super) const RT_DRAW_OPP: u16 = 201;
pub(super) const RT_DRAW_ANY: u16 = 202;
pub(super) const RT_COMBAT_DMG: u16 = 203;
pub(super) const RT_ENTERS: u16 = 204;
pub(super) const RT_DIES: u16 = 205;
pub(super) const RT_GAIN_LIFE: u16 = 206;
pub(super) const RT_LOSE_LIFE: u16 = 207;
pub(super) const RT_BATCH_DRAW: u16 = 208;
pub(super) const RT_STEP: u16 = 209;
pub(super) const RT_TAP: u16 = 210;

pub(super) const DECK: [u16; 30] = [FILL; 30];

pub(super) struct Book {
    lose_event_1: [Instr; 2],
    lose_event_2: [Instr; 2],
    gain_event_1: [Instr; 2],
    gain_event_plus_1: [Instr; 3],
}

impl Book {
    pub(super) fn new() -> Self {
        let mut lose_event_1 = [Instr::ZERO; 2];
        assemble("LOSE_LIFE ctx.event_a, #1\nRET", &mut lose_event_1).expect("lose_event_1");
        let mut lose_event_2 = [Instr::ZERO; 2];
        assemble("LOSE_LIFE ctx.event_a, #2\nRET", &mut lose_event_2).expect("lose_event_2");
        let mut gain_event_1 = [Instr::ZERO; 2];
        assemble("GAIN_LIFE ctx.event_a, #1\nRET", &mut gain_event_1).expect("gain_event_1");
        let mut gain_event_plus_1 = [Instr::ZERO; 3];
        assemble(
            "ADD r0, ctx.event_a, #1\nGAIN_LIFE ctx.controller, r0\nRET",
            &mut gain_event_plus_1,
        )
        .expect("gain_event_plus_1");
        Self {
            lose_event_1,
            lose_event_2,
            gain_event_1,
            gain_event_plus_1,
        }
    }

    pub(super) fn trig_of(&self, rt: u16) -> Option<Trigger<'_>> {
        let mut creature_filter = Filter::ANY;
        creature_filter.n = 1;
        creature_filter.clauses[0].mask = u128::from(CREATURE) << sig::TYPES;
        creature_filter.clauses[0].want = creature_filter.clauses[0].mask;
        let cf = creature_filter.with_reads();
        let (l1, l2, g1, gp1) = (
            self.lose_event_1.as_slice(),
            self.lose_event_2.as_slice(),
            self.gain_event_1.as_slice(),
            self.gain_event_plus_1.as_slice(),
        );
        let (on, who, rel, filter, ops, regs) = match rt {
            RT_DRAW_OPP => (On::Draw, seat::OPPONENT, this::ANY, Filter::ANY, l1, 0),
            RT_DRAW_ANY => (On::Draw, seat::ANY, this::ANY, Filter::ANY, l1, 0),
            RT_COMBAT_DMG => (On::Damage, COMBAT_PLAYER, this::SOURCE, Filter::ANY, l2, 0),
            RT_ENTERS => (On::Enter, seat::ANY, this::ANY, cf, gp1, 1),
            RT_DIES => (On::Die, seat::ANY, this::ANY, cf, gp1, 1),
            RT_GAIN_LIFE => (On::GainLife, seat::ANY, this::ANY, Filter::ANY, l1, 0),
            RT_LOSE_LIFE => (On::LoseLife, seat::ANY, this::ANY, Filter::ANY, g1, 0),
            RT_BATCH_DRAW => (
                On::Draw,
                seat::ANY,
                this::ANY | this::BATCH,
                Filter::ANY,
                l1,
                0,
            ),
            RT_STEP => (
                On::Step(id::UPKEEP),
                seat::ANY,
                this::ANY,
                Filter::ANY,
                gp1,
                1,
            ),
            RT_TAP => (On::Tapped, seat::ANY, this::ANY, Filter::ANY, gp1, 1),
            _ => return None,
        };
        Some(Trigger {
            on,
            seat: who,
            this: rel,
            filter,
            effect: Spell {
                ops,
                routine: rt,
                regs,
                ..Spell::EMPTY
            },
        })
    }
}

impl Program for Book {
    fn face(&self, card: u16, _face: u8) -> Face {
        let (types, power, toughness) = match card {
            VOLE | RAIDER => (CREATURE, 2, 2),
            DRAW_WATCHER | ANY_DRAW_WATCHER | ENTERS_WATCHER | DIES_WATCHER | GAIN_WATCHER
            | LOSE_WATCHER | BATCH_DRAW_WATCHER | STEP_WATCHER | TAP_WATCHER => (ENCHANTMENT, 0, 0),
            _ => return Face::default(),
        };
        Face {
            types,
            power,
            toughness,
            name: u32::from(card),
            ..Face::default()
        }
    }

    fn statics(&self, _card: u16, _face: u8) -> &[Static] {
        &[]
    }

    fn features(&self) -> Features {
        Features {
            triggers: true,
            ..Features::NONE
        }
    }

    fn trigger(&self, card: u16, _face: u8, i: u8) -> Option<Trigger<'_>> {
        if i != 0 {
            return None;
        }
        match card {
            DRAW_WATCHER => self.trig_of(RT_DRAW_OPP),
            ANY_DRAW_WATCHER => self.trig_of(RT_DRAW_ANY),
            RAIDER => self.trig_of(RT_COMBAT_DMG),
            ENTERS_WATCHER => self.trig_of(RT_ENTERS),
            DIES_WATCHER => self.trig_of(RT_DIES),
            GAIN_WATCHER => self.trig_of(RT_GAIN_LIFE),
            LOSE_WATCHER => self.trig_of(RT_LOSE_LIFE),
            BATCH_DRAW_WATCHER => self.trig_of(RT_BATCH_DRAW),
            STEP_WATCHER => self.trig_of(RT_STEP),
            TAP_WATCHER => self.trig_of(RT_TAP),
            _ => None,
        }
    }

    fn trigger_by_routine(&self, routine: u16) -> Option<Trigger<'_>> {
        self.trig_of(routine)
    }

    fn trigger_batch(&self, routine: u16) -> bool {
        routine == RT_BATCH_DRAW
    }
}
