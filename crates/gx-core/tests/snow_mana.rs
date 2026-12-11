//! Snow-source mana tagging in `add_mana`, mana potential, and autopay
//! (CR 106.3, 107.4h, 205.4g, 601.2g, 605.3a).

gx_alloc::install!();

use gx_core::control::activate::{self, potential};
use gx_core::control::cast::autopay::{self, Auto};
use gx_core::control::game::{self, Options, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::{class, class_of, code};
use gx_core::mana as core_mana;
use gx_prog::filter::Filter as SpellFilter;
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Ability, Leg, SNOW as PIP_SNOW, Spell, Timing, leg, mana_bit};
use gx_state::event::{Event, EventKind as K, mana};
use gx_state::journal::Undo;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::features::Features;
use gx_view::ce::part::{Face, Filter as CeFilter, Op as CeOp, Part, Program, Static, attach, layer};

type St = n4::Store;
type Dv = n4::Derived;
type J = Undo;

const SUP_SNOW: u8 = 1 << 3;
const TY_LAND: u16 = 1 << 8;
const TY_ARTIFACT: u16 = 1 << 0;
const DECK_SPELL: u16 = 1;
const PLAIN_FOREST: u16 = 2;
const SNOW_FOREST: u16 = 3;
const SNOW_SAC_ROCK: u16 = 4;
const SNOW_DUAL: u16 = 5;
const SNOW_FILTER: u16 = 6;
const SNOW_AURA: u16 = 7;
const SNOW_ACTIVATOR: u16 = 8;

const KW: [u32; 1] = [mana::word(mana::key(0, 0, mana::GENERIC), 1)];
const KU: [u32; 1] = [mana::word(mana::key(0, 1, mana::GENERIC), 1)];
const KG: [u32; 1] = [mana::word(mana::key(0, 4, mana::GENERIC), 1)];
const KGG: [u32; 1] = [mana::word(mana::key(0, 4, mana::GENERIC), 2)];
const KC: [u32; 1] = [mana::word(mana::key(0, 5, mana::GENERIC), 1)];
const SAC_SELF: [Leg; 1] = [Leg {
    kind: leg::SACRIFICE_SELF,
    n: 1,
    filter: SpellFilter::ANY,
}];
const AURA_STATICS: [Static; 1] = [Static {
    routine: 90,
    parts: 1,
    zones: gx_view::ce::part::zone_bit::BATTLEFIELD,
}];
const ONE_SNOW: [u8; 8] = [0, 0, 0, 0, 0, 0, 1, 0];
const TWO_SNOW: [u8; 8] = [0, 0, 0, 0, 0, 0, 2, 0];
const GREEN_SNOW: [u8; 8] = [0, 0, 0, 0, 1, 0, 1, 0];
const ONE_GEN: [u8; 8] = [0, 0, 0, 0, 0, 0, 0, 1];
const DECK: [u16; 20] = [DECK_SPELL; 20];

fn face(types: u16, supertypes: u8, att: u8) -> Face {
    Face { types, supertypes, attach: att, ..Face::default() }
}

struct Book {
    spell: [Op; 2],
    add: [Op; 3],
    cost: [u8; 8],
    flex_mana: bool,
}

impl Book {
    fn new(cost: [u8; 8], flex_mana: bool) -> Self {
        let (mut spell, mut add) = ([Op::ZERO; 2], [Op::ZERO; 3]);
        assemble("RET", &mut spell).unwrap();
        assemble("ADD_MANA ctx.controller, k0\nRET", &mut add).unwrap();
        Self { spell, add, cost, flex_mana }
    }

    fn ability_of(&self, card: u16, i: u8) -> Option<Ability<'_>> {
        let (rt, consts, tap, cost, costs, is_mana): (u16, &[u32], bool, [u8; 8], &[Leg], bool) =
            match (card, i) {
                (PLAIN_FOREST, 0) => (20, &KG, true, [0; 8], &[], true),
                (SNOW_FOREST, 0) => (21, &KG, true, [0; 8], &[], true),
                (SNOW_SAC_ROCK, 0) => (22, &KG, false, [0; 8], &SAC_SELF, true),
                (SNOW_DUAL, 0) => (23, &KW, true, [0; 8], &[], true),
                (SNOW_DUAL, 1) => (24, &KU, true, [0; 8], &[], true),
                (SNOW_FILTER, 0) => (25, &KC, true, [0; 8], &[], true),
                (SNOW_FILTER, 1) => (26, &KGG, true, ONE_GEN, &[], true),
                (SNOW_ACTIVATOR, 0) => (27, &[], false, ONE_SNOW, &[], false),
                _ => return None,
            };
        let ops = if is_mana { &self.add[..] } else { &self.spell[..] };
        Some(Ability {
            any_player: false,
            cost,
            tap,
            mana: is_mana && mana_bit(false, true, false, false),
            effect: Spell { ops, consts, routine: rt, timing: Timing::Instant, ..Spell::EMPTY },
            costs,
            identity: 0,
            zone: 0,
        })
    }
}

impl Program for Book {
    fn face(&self, card: u16, _: u8) -> Face {
        match card {
            PLAIN_FOREST => face(TY_LAND, 0, 0),
            SNOW_FOREST | SNOW_DUAL | SNOW_FILTER => face(TY_LAND, SUP_SNOW, 0),
            SNOW_SAC_ROCK => face(TY_ARTIFACT, SUP_SNOW, 0),
            SNOW_AURA => face(TY_ARTIFACT, 0, attach::FORTIFICATION),
            SNOW_ACTIVATOR => face(TY_ARTIFACT, 0, 0),
            _ => Face::default(),
        }
    }
    fn statics(&self, card: u16, _: u8) -> &[Static] {
        if card == SNOW_AURA { &AURA_STATICS } else { &[] }
    }
    fn part(&self, routine: u16, part: u8) -> Option<Part> {
        (routine == 90 && part == 0).then_some(Part {
            ext: 0,
            layer: layer::L4,
            op: CeOp::AddTypes,
            arg: u64::from(SUP_SNOW) << 16,
            p: 0,
            t: 0,
            from_regs: false,
            cda: false,
            filter: CeFilter::ATTACHED,
        })
    }
    fn features(&self) -> Features {
        Features { flex_mana: self.flex_mana, ..Features::NONE }
    }
    fn spell(&self, card: u16, _: u8) -> Option<Spell<'_>> {
        (card == DECK_SPELL).then_some(Spell {
            cost: self.cost,
            timing: Timing::Instant,
            ops: &self.spell,
            regs: 1,
            routine: 10,
            ..Spell::EMPTY
        })
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        (r == 10).then(|| self.spell(DECK_SPELL, 0).unwrap())
    }
    fn ability(&self, card: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        self.ability_of(card, i)
    }
    fn ability_by_routine(&self, r: u16) -> Option<Ability<'_>> {
        (2..=8)
            .flat_map(|c| (0..2).map(move |i| (c, i)))
            .filter_map(|(c, i)| self.ability_of(c, i))
            .find(|a| a.effect.routine == r)
    }
}

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: Book,
}

fn dec_of(o: Outcome) -> Decision {
    match o {
        Outcome::Decision(d) => d,
        other => panic!("{other:?}"),
    }
}

impl World {
    fn new(cost: [u8; 8], flex_mana: bool, autopay: bool, cards: &[u16]) -> (Self, Vec<ObjRef>) {
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book: Book::new(cost, flex_mana),
        };
        w.g.set_rng(&Xoshiro256::from_seed(3));
        let decks: [&[u16]; 4] = [&DECK; 4];
        w.with(|cx| {
            game::start_with(cx, &Setup { decks: &decks, life: 20, format: 0 }, Options { autopay })
                .unwrap();
        });
        let placed = cards
            .iter()
            .enumerate()
            .map(|(k, &card)| {
                let o = w.with(|cx| {
                    let b = cx.batch().unwrap();
                    let to = pack_dest(zone::battlefield(4), Pos::Bottom);
                    let ev = Event::zone_move(b, 300 + k as u32, to, Cause::Create)
                        .with_b(u32::from(card));
                    cx.emit_with(&ev, &[]).unwrap()
                });
                w.g.slots[o.slot as usize].set_controller(0);
                o
            })
            .collect();
        (w, placed)
    }
    fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, J, (), St, StoreRng>) -> R) -> R {
        let (mut src, mut log) = (StoreRng, ());
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut cx = Ctx::<J, (), St, StoreRng>::new(&mut *self.g, &mut *self.d, &mut log, &mut env);
        f(&mut cx)
    }
    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        apply::<J, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env, d.tag, i).unwrap()
    }
    fn code(&mut self, d: &Decision, i: u16) -> u32 {
        self.with(|cx| {
            let f = cx.frame(d.frame).unwrap();
            gx_core::legal::nth(cx, f, d.kind, u32::from(i)).unwrap()
        })
    }
    fn find(&mut self, d: &Decision, cls: u8) -> Option<u16> {
        (0..d.count).find(|&i| class_of(self.code(d, i)) == cls)
    }
    fn act_mana(&mut self, d: &Decision, slot: u16) -> Decision {
        let want = code(class::MANA, activate::operand(slot, 0));
        let i = (0..d.count).find(|&i| self.code(d, i) == want).unwrap();
        dec_of(self.apply(d, i))
    }
    fn p0_priority(&mut self) -> Decision {
        let mut src = StoreRng;
        let mut o = {
            let mut env = Env::new(&mut src, &self.book, &mut *self.x);
            step::<J, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env).unwrap()
        };
        for _ in 0..200 {
            let d = dec_of(o);
            if d.kind == DecisionKind::Priority && d.seat == 0 {
                return d;
            }
            o = self.apply(&d, 0);
        }
        panic!("did not reach seat 0 priority");
    }
    fn tapped(&self, slot: u16) -> bool {
        self.g.slots[usize::from(slot)].status & status::TAPPED != 0
    }
    fn snow_units(&mut self, seat: u8) -> u32 {
        core_mana::pool(&mut *self.g, seat)
            .iter()
            .filter(|&&c| mana::count(c) > 0 && mana::attr(mana::key_of(c)) & mana::SNOW != 0)
            .map(|&c| u32::from(mana::count(c)))
            .sum()
    }
}

#[test]
fn snow_land_tags_runtime_potential_and_autopay() {
    let (mut w, p) = World::new(ONE_SNOW, false, true, &[PLAIN_FOREST, SNOW_FOREST]);
    let (plain, snow) = (p[0], p[1]);
    assert!(plain.slot < snow.slot);
    let dec = w.p0_priority();
    let cast_i = w.find(&dec, class::CAST).expect("cast of {S} spell legal with snow land");
    assert_eq!(w.with(|cx| autopay::next(cx, 0, &ONE_SNOW)), Auto::Activate(snow.slot, 0));
    assert_eq!(dec_of(w.apply(&dec, cast_i)).kind, DecisionKind::Priority);
    assert!(!w.tapped(plain.slot) && w.tapped(snow.slot));
}

#[test]
fn add_mana_runtime_and_self_sacrifice_tag_snow_mana() {
    let (mut w, p) = World::new(ONE_SNOW, false, false, &[PLAIN_FOREST, SNOW_FOREST]);
    let dec = w.p0_priority();
    let dec = w.act_mana(&dec, p[0].slot);
    assert_eq!(w.snow_units(0), 0);
    let _ = w.act_mana(&dec, p[1].slot);
    assert_eq!(w.snow_units(0), 1);

    let (mut w2, p2) = World::new(ONE_SNOW, false, false, &[SNOW_SAC_ROCK]);
    let dec2 = w2.p0_priority();
    assert!(w2.find(&dec2, class::CAST).is_some());
    let _ = w2.act_mana(&dec2, p2[0].slot);
    assert_eq!(w2.snow_units(0), 1);
}

#[test]
fn layer4_snow_supertype_respects_plain_memo_per_slot() {
    let (mut w, p) = World::new(ONE_SNOW, false, false, &[PLAIN_FOREST, PLAIN_FOREST, SNOW_AURA]);
    w.with(|cx| {
        let b = cx.batch().unwrap();
        let ev = Event::new(K::Attach, b).with_a(p[2].to_u32()).with_b(p[1].to_u32());
        cx.emit_with(&ev, &[]).unwrap();
    });
    let dec = w.p0_priority();
    let sup = w.with(|cx| potential(cx, 0));
    assert!(core_mana::pays(&sup, &ONE_SNOW, 0) && core_mana::pays(&sup, &GREEN_SNOW, 0));
    assert!(!core_mana::pays(&sup, &TWO_SNOW, 0));
    let dec = w.act_mana(&dec, p[0].slot);
    assert_eq!(w.snow_units(0), 0);
    let _ = w.act_mana(&dec, p[1].slot);
    assert_eq!(w.snow_units(0), 1);
}

#[test]
fn flexible_and_coupled_snow_sources_pay_snow_costs() {
    let (mut w, p) = World::new(ONE_SNOW, true, true, &[SNOW_DUAL, SNOW_ACTIVATOR]);
    let dec = w.p0_priority();
    let act_i = w.find(&dec, class::ACTIVATE).expect("{S} activation listed with snow dual");
    assert_eq!(w.with(|cx| autopay::next(cx, 0, &ONE_SNOW)), Auto::Activate(p[0].slot, 0));
    assert_eq!(dec_of(w.apply(&dec, act_i)).kind, DecisionKind::Priority);
    assert!(w.tapped(p[0].slot));

    let (mut w2, _) = World::new(TWO_SNOW, false, false, &[PLAIN_FOREST, SNOW_FILTER]);
    let _ = w2.p0_priority();
    let sup = w2.with(|cx| potential(cx, 0));
    assert_eq!(TWO_SNOW[PIP_SNOW], 2);
    assert!(core_mana::pays(&sup, &TWO_SNOW, 0));
}
