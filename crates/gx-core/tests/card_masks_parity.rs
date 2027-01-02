//! Parity tests for `Program::card_masks()` across `gx-core` consumers:
//! `player_rules`, `cost_mods`, `special_hand`, `any_player`, `yard_cast`, and `top_permit` look.

gx_alloc::install!();

use gx_compile::layout::types::{ARTIFACT, CREATURE, INSTANT, LAND};
use gx_core::control::{Ctx, DecisionKind, Env, Outcome, StoreRng, apply, game::{self, Setup}, player_rules, step};
use gx_core::legal::{self, class};
use gx_prog::{casting::{self, Casting}, costmod::{self, CostMod}, filter::Filter, op::{assemble, d02_ir_program_filters::Op}, player_rule::{PlayerRule, kind as pr_kind, permit}, spell::{Ability, Spell, Timing}};
use gx_state::{event::{Event, emit, mana as unit}, journal::{FullLog, FullLogError, FullMark, NoJournal}, rng::Xoshiro256, scratch::n4::Scratch, store::n4, zone::{self, Cause, Pos, pack_dest}};
use gx_view::ce::part::{CardMasks, Face, Program};

const G_C: [u32; 1] = [unit::word(unit::key(0, 4, unit::GENERIC), 1)];
const FOREST: u16 = 1; const ANY_P: u16 = 2; const COST_MOD: u16 = 3; const RULE_LOOK: u16 = 4;
const FLASHBACK: u16 = 5; const SUSPEND: u16 = 6; const VANILLA: u16 = 7;
const DECK: [u16; 20] = [VANILLA; 20];

const COST_MODS: [CostMod; 1] = [CostMod { flags: costmod::flag::YOU, pips: [0, 0, 0, 0, 0, 0, 0, 1], ..CostMod::NONE }];
const RULES: [PlayerRule; 2] = [PlayerRule { kind: pr_kind::HAND_SIZE, n: 0, filter: Filter::ANY }, PlayerRule { kind: pr_kind::PLAY_FROM_TOP, n: permit::LOOK, filter: Filter::ANY }];
const FLASHBACKS: [Casting; 1] = [Casting { flags: casting::flag::FLASHBACK, pips: [0, 0, 0, 0, 1, 0, 0, 0], ..Casting::NONE }];
const MASKS: CardMasks<'static> = CardMasks { player_rules: &[1 << RULE_LOOK], cost_mods: &[1 << COST_MOD], special_hand: &[1 << SUSPEND], any_player: &[1 << ANY_P], yard_cast: &[1 << FLASHBACK], statics: &[0] };

struct Book { masked: bool, mana_ops: [Op; 2], ret_ops: [Op; 1] }
impl Book {
    fn new(masked: bool) -> Self {
        let (mut mana_ops, mut ret_ops) = ([Op::ZERO; 2], [Op::ZERO; 1]);
        assemble("ADD_MANA ctx.controller, k0\nRET", &mut mana_ops).unwrap(); assemble("RET", &mut ret_ops).unwrap();
        Self { masked, mana_ops, ret_ops }
    }
}
impl Program for Book {
    fn face(&self, c: u16, _: u8) -> Face {
        let types = match c { FOREST => LAND, COST_MOD | RULE_LOOK | ANY_P => ARTIFACT, FLASHBACK | SUSPEND => INSTANT, _ => CREATURE };
        Face { types, power: if types == CREATURE { 2 } else { 0 }, toughness: if types == CREATURE { 2 } else { 0 }, sorcery_timed: types != INSTANT, name: u32::from(c), ..Face::default() }
    }
    fn has_statics(&self) -> bool { false }
    fn has_cost_mods(&self) -> bool { true }
    fn cost_mods(&self, c: u16, _: u8) -> &[CostMod] { if c == COST_MOD { &COST_MODS } else { &[] } }
    fn has_player_rules(&self) -> bool { true }
    fn has_play_permits(&self) -> bool { true }
    fn player_rules(&self, c: u16, _: u8) -> &[PlayerRule] { if c == RULE_LOOK { &RULES } else { &[] } }
    fn has_any_player_abilities(&self) -> bool { true }
    fn has_casting(&self) -> bool { true }
    fn casting(&self, c: u16, _: u8) -> &[Casting] { if c == FLASHBACK { &FLASHBACKS } else { &[] } }
    fn has_suspend(&self) -> bool { true }
    fn suspend(&self, c: u16) -> Option<(u8, [u8; 8])> { (c == SUSPEND).then_some((2, [0, 0, 0, 0, 1, 0, 0, 0])) }
    fn spell(&self, c: u16, _: u8) -> Option<Spell<'_>> {
        let (cost, timing) = match c { VANILLA => ([0, 0, 0, 0, 0, 0, 0, 1], Timing::Sorcery), FLASHBACK | SUSPEND => ([0, 0, 0, 0, 1, 0, 0, 1], Timing::Instant), _ => return None };
        Some(Spell { cost, ops: &self.ret_ops, timing, routine: 200 + c, regs: 1, ..Spell::EMPTY })
    }
    fn ability(&self, c: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        match (c, i) {
            (FOREST, 0) => Some(Ability { any_player: false, cost: [0; 8], tap: true, mana: true, costs: &[], identity: 0, zone: 0, effect: Spell { ops: &self.mana_ops, consts: &G_C, timing: Timing::Instant, routine: 10, regs: 1, ..Spell::EMPTY } }),
            (ANY_P, 0) => Some(Ability { any_player: true, cost: [0, 0, 0, 0, 0, 0, 0, 1], tap: false, mana: false, costs: &[], identity: 0, zone: 0, effect: Spell { ops: &self.ret_ops, timing: Timing::Instant, routine: 11, regs: 1, ..Spell::EMPTY } }),
            _ => None,
        }
    }
    fn card_masks(&self) -> Option<CardMasks<'_>> { self.masked.then_some(MASKS) }
}

struct NoLog;
impl FullLog for NoLog {
    fn append(&mut self, _: &Event) {} fn mark(&self) -> FullMark { FullMark::ZERO }
    fn check(&self, _: FullMark) -> Result<(), FullLogError> { Ok(()) } fn restore(&mut self, _: FullMark) -> Result<(), FullLogError> { Ok(()) }
}

fn run_snapshot(masked: bool, with_rules: bool) -> (Vec<u32>, bool, u8) {
    let book = Book::new(masked);
    let (mut g, mut d, mut x) = (Box::new(n4::Store::EMPTY), Box::new(n4::Derived::ZERO), Box::new(Scratch::ZERO));
    g.set_rng(&Xoshiro256::from_seed(7));
    let (decks, mut src, mut log) = ([&DECK[..]; 2], StoreRng, NoLog);
    let mut env = Env::new(&mut src, &book, &mut *x);
    game::start(&mut Ctx::<NoJournal, dyn FullLog, n4::Store, StoreRng>::new(&mut *g, &mut *d, &mut log, &mut env), &Setup { decks: &decks, life: 40, format: 0 }).unwrap();
    let (mut next, bf) = (500u16, pack_dest(zone::battlefield(n4::N), Pos::Top));
    let (gy, hd) = (pack_dest(zone::graveyard(0), Pos::Top), pack_dest(zone::hand(0), Pos::Top));
    let mut put = |g: &mut n4::Store, d: &mut n4::Derived, card: u16, dest: u32, ctl: u8| {
        let ev = Event::zone_move(0, u32::from(next), dest, Cause::Create).with_b(u32::from(card) | u32::from(ctl) << 24);
        next += 1;
        emit::<NoJournal, dyn FullLog, n4::Store>(g, d, &mut NoLog, &ev, &[]).unwrap();
    };
    for (c, z, p) in [(FOREST, bf, 0), (COST_MOD, bf, 0), (VANILLA, bf, 0), (ANY_P, bf, 1), (VANILLA, bf, 1), (FLASHBACK, gy, 0), (VANILLA, gy, 0), (SUSPEND, hd, 0), (VANILLA, hd, 0)] {
        put(&mut g, &mut d, c, z, p);
    }
    if with_rules { put(&mut g, &mut d, RULE_LOOK, bf, 0); }
    let Outcome::Decision(mut dec) = step::<NoJournal, dyn FullLog, n4::Store, StoreRng>(&mut g, &mut d, &mut log, &mut env).unwrap() else { panic!() };
    while !(dec.kind == DecisionKind::Priority && dec.seat == 0 && g.turn_plan.active == 0 && g.turn_plan.cursor == gx_core::control::step::id::MAIN1) {
        let Outcome::Decision(next_d) = apply::<NoJournal, dyn FullLog, n4::Store, StoreRng>(&mut g, &mut d, &mut log, &mut env, dec.tag, 0).unwrap() else { panic!() };
        dec = next_d;
    }
    let mut cx = Ctx::<NoJournal, dyn FullLog, n4::Store, StoreRng>::new(&mut *g, &mut *d, &mut log, &mut env);
    let (mut buf, f) = ([0u32; 128], cx.frame(dec.frame).unwrap());
    let mut sink = legal::Sink::all(&mut buf);
    legal::enumerate(&mut cx, f, dec.kind, &mut sink);
    let (n, no_max) = (sink.count() as usize, player_rules::hand_size(&mut cx, 0, 7).unwrap().is_none());
    (buf[..n].to_vec(), no_max, cx.g.slots[usize::from(cx.g.zone_slots(zone::library(0))[0])].known)
}

#[test]
fn card_masks_parity_with_and_without_rules() {
    for with_rules in [true, false] {
        let (u, m) = (run_snapshot(false, with_rules), run_snapshot(true, with_rules));
        assert_eq!(m, u, "card_masks parity (with_rules={with_rules})");
        assert_eq!((m.1, m.2 & 1 != 0), (with_rules, with_rules));
        assert!([class::MANA, class::CAST, class::ACTIVATE, class::SPECIAL].into_iter().all(|cls| m.0.iter().any(|&c| legal::class_of(c) == cls)));
    }
}
