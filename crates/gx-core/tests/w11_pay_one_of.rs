//! Mandatory `OneOf` resolving payments (`PAY_OR`, CR 118.8, 118.12) and the
//! `RETURN_FROM_GRAVEYARD` / `EXILE_FROM_HAND` cost legs (CR 118.3, 400.3,
//! 406.2, 602.2b) in `gx-core`. Invented cards only.

gx_alloc::install!();

use gx_core::control::activate::operand;
use gx_core::control::cast;
use gx_core::control::game::{self, Options, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, Topic, apply, step};
use gx_core::legal::{self, class, code};
use gx_prog::filter::Filter;
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Ability, Leg, Spell, Timing, leg};
use gx_prog::spell_legs::{EXILE_FROM_HAND, RETURN_FROM_GRAVEYARD};
use gx_state::event::Event;
use gx_state::journal::Undo;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Part, Program, Static};

type St = n4::Store;
type Dv = n4::Derived;
type J = Undo;

const CHOICE: u16 = 2;
const RELIC: u16 = 3;
const GY_RET: u16 = 4;
const HAND_EX: u16 = 5;
const OPT_CHOICE: u16 = 6;
const ROUTINES: u16 = 100;
const DECK: [u16; 20] = [1; 20];

const SAC_ONE: [Leg; 1] = [Leg {
    kind: leg::SACRIFICE_OTHER,
    n: 1,
    filter: Filter::ANY,
}];
const DISCARD_ONE: [Leg; 1] = [Leg {
    kind: leg::DISCARD,
    n: 1,
    filter: Filter::ANY,
}];
const RETURN_GY: [Leg; 1] = [Leg {
    kind: RETURN_FROM_GRAVEYARD,
    n: 1,
    filter: Filter::ANY,
}];
const EXILE_HAND: [Leg; 1] = [Leg {
    kind: EXILE_FROM_HAND,
    n: 1,
    filter: Filter::ANY,
}];

const fn routine(card: u16) -> u16 {
    ROUTINES + card * 8
}

struct Book {
    choice: [Op; 8],
    opt_choice: [Op; 8],
    gain: [Op; 3],
    ret: [Op; 2],
}

fn text(t: &str) -> [Op; 8] {
    let mut o = [Op::ZERO; 8];
    assemble(t, &mut o).unwrap();
    o
}

impl Book {
    fn new() -> Self {
        let mut gain = [Op::ZERO; 3];
        assemble("GAIN_LIFE ctx.controller, #2\nRET", &mut gain).unwrap();
        let mut ret = [Op::ZERO; 2];
        assemble("RET", &mut ret).unwrap();
        // Mandatory OneOf: option 0 = sacrifice another (PAY_OR = 4),
        // option 1 = discard a card (PAY_MUST | 1 = 33).
        // Optional OneOf spell: option 0 = sacrifice another (0),
        // option 1 = discard a card (1), if paid draw 2.
        Self {
            choice: text(
                "PAY_COST r0, #4, #0\nPAY_COST r0, #16, #0\nJUMP_IF r0, #5\n\
                 PAY_COST r0, #33, #0\nPAY_COST r0, #17, #0\nJUMP_IF_NOT r0, #7\n\
                 GAIN_LIFE ctx.controller, #3\nRET",
            ),
            opt_choice: text(
                "PAY_COST r0, #0, #0\nPAY_COST r0, #16, #0\nJUMP_IF r0, #5\n\
                 PAY_COST r0, #1, #0\nPAY_COST r0, #17, #0\nJUMP_IF_NOT r0, #7\n\
                 DRAW ctx.controller, #2\nRET",
            ),
            gain,
            ret,
        }
    }

    fn ability_of(&self, card: u16, i: u8) -> Option<Ability<'_>> {
        if i != 0 {
            return None;
        }
        let (ops, costs): (&[Op], &'static [Leg]) = match card {
            CHOICE => (&self.choice, &[]),
            GY_RET => (&self.gain, &RETURN_GY),
            HAND_EX => (&self.gain, &EXILE_HAND),
            _ => return None,
        };
        Some(Ability {
            any_player: false,
            cost: [0; 8],
            tap: false,
            mana: false,
            effect: Spell {
                ops,
                timing: Timing::Instant,
                regs: 1,
                routine: routine(card),
                ..Spell::EMPTY
            },
            costs,
            identity: 0,
            zone: 0,
        })
    }
}

impl Program for Book {
    fn face(&self, card: u16, _: u8) -> Face {
        if card == OPT_CHOICE {
            Face {
                types: gx_prog::subtype_kinds::ty::INSTANT,
                ..Face::default()
            }
        } else {
            Face::default()
        }
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
    fn spell(&self, card: u16, _: u8) -> Option<Spell<'_>> {
        (card == OPT_CHOICE).then(|| Spell {
            ops: &self.opt_choice,
            timing: Timing::Instant,
            regs: 1,
            routine: routine(OPT_CHOICE),
            ..Spell::EMPTY
        })
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        (r == routine(OPT_CHOICE))
            .then(|| self.spell(OPT_CHOICE, 0))
            .flatten()
    }
    fn ability(&self, card: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        self.ability_of(card, i)
    }
    fn ability_by_routine(&self, r: u16) -> Option<Ability<'_>> {
        let k = r.checked_sub(ROUTINES)?;
        self.ability_of(k / 8, (k % 8) as u8)
    }
    fn cost_ability(&self, key: u16) -> Option<Ability<'_>> {
        let j = key >> 15;
        let base = key & 0x7fff;
        if base != routine(CHOICE) && base != routine(OPT_CHOICE) {
            return None;
        }
        Some(Ability {
            any_player: false,
            cost: [0; 8],
            tap: false,
            mana: false,
            effect: Spell {
                ops: &self.ret,
                timing: Timing::Instant,
                regs: 1,
                routine: key,
                ..Spell::EMPTY
            },
            costs: if j == 0 { &SAC_ONE } else { &DISCARD_ONE },
            identity: 0,
            zone: 0,
        })
    }
}

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: Book,
    next_id: u32,
}

fn decision(o: Outcome) -> Decision {
    match o {
        Outcome::Decision(d) => {
            assert!(d.count > 0, "a decision with no option: {d:?}");
            d
        }
        other => panic!("{other:?}"),
    }
}

impl World {
    fn new() -> Self {
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book: Book::new(),
            next_id: 300,
        };
        w.g.set_rng(&Xoshiro256::from_seed(5));
        let decks: [&[u16]; 4] = [&DECK; 4];
        w.with(|cx| {
            let setup = Setup {
                decks: &decks,
                life: 20,
                format: 0,
            };
            game::start_with(cx, &setup, Options { autopay: false }).unwrap();
        });
        w
    }

    fn put(&mut self, card: u16, seat: u8, z: u8) -> u16 {
        let id = self.next_id;
        self.next_id += 1;
        let o = self.with(|cx| {
            let b = cx.batch().unwrap();
            let to = pack_dest(z, Pos::Bottom);
            let ev = Event::zone_move(b, id, to, Cause::Create).with_b(u32::from(card));
            cx.emit_with(&ev, &[]).unwrap()
        });
        self.g.slots[o.slot as usize].set_controller(seat);
        self.g.slots[o.slot as usize].set_owner(seat);
        o.slot
    }

    fn clear_hand(&mut self, seat: u8) {
        let hand = zone::hand(usize::from(seat));
        let lib = zone::library(usize::from(seat));
        let slots: Vec<u16> = self
            .g
            .slots
            .iter()
            .enumerate()
            .filter(|(_, s)| s.zone == hand)
            .map(|(i, _)| i as u16)
            .collect();
        for si in slots {
            let obj = gx_state::store::ObjRef {
                slot: si,
                incarnation: self.g.slots[usize::from(si)].incarnation,
            };
            self.with(|cx| {
                let b = cx.batch().unwrap();
                let ev =
                    Event::zone_move(b, obj.to_u32(), pack_dest(lib, Pos::Bottom), Cause::Effect);
                cx.emit_with(&ev, &[]).unwrap()
            });
        }
    }

    fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, J, (), St, StoreRng>) -> R) -> R {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut log = ();
        let mut cx =
            Ctx::<J, (), St, StoreRng>::new(&mut *self.g, &mut *self.d, &mut log, &mut env);
        f(&mut cx)
    }

    fn step(&mut self) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        step::<J, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env).unwrap()
    }

    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        apply::<J, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env, d.tag, i).unwrap()
    }

    fn try_code(&mut self, d: &Decision, i: u16) -> Option<u32> {
        let posing = d.frame;
        self.with(|cx| {
            let f = cx.frame(posing).unwrap();
            legal::nth(cx, f, d.kind, u32::from(i))
        })
    }

    fn codes(&mut self, d: &Decision) -> Vec<u32> {
        (0..d.count).filter_map(|i| self.try_code(d, i)).collect()
    }

    fn index(&mut self, d: &Decision, want: u32) -> Option<u16> {
        (0..d.count).find(|&i| self.try_code(d, i) == Some(want))
    }

    fn reach_main(&mut self) -> Decision {
        let mut d = decision(self.step());
        while !(d.kind == DecisionKind::Priority && d.seat == 0) {
            let i = self.index(&d, code(class::PASS, 0)).unwrap_or(0);
            d = decision(self.apply(&d, i));
        }
        d
    }

    fn pass_round(&mut self, mut d: Decision) -> Decision {
        while d.kind == DecisionKind::Priority {
            let i = self.index(&d, code(class::PASS, 0)).unwrap();
            d = decision(self.apply(&d, i));
        }
        d
    }
}

/// CR 118.8, 118.12: with both options payable, `PAY_OR` asks Yes/No.
/// Answering No falls through to option 1 (`PAY_MUST`), which discards a card.
#[test]
fn pay_or_asks_when_both_payable_and_no_falls_through_to_must() {
    let mut w = World::new();
    let src = w.put(CHOICE, 0, zone::battlefield(4));
    let relic = w.put(RELIC, 0, zone::battlefield(4));
    let _ = w.reach_main();
    w.clear_hand(0);
    let card = w.put(RELIC, 0, zone::hand(0));
    let d = decision(w.step());
    let act = w
        .index(&d, code(class::ACTIVATE, operand(src, 0)))
        .expect("activate offered");
    let d = decision(w.apply(&d, act));
    let d = w.pass_round(d);
    assert_eq!(d.kind, DecisionKind::Choose);
    assert_eq!(
        w.codes(&d),
        vec![code(class::CHOOSE, 0), code(class::CHOOSE, 1)]
    );
    // Decline option 0 (sacrifice) -> option 1 (discard) pays without asking.
    let no = w.index(&d, code(class::CHOOSE, 0)).unwrap();
    let d = decision(w.apply(&d, no));
    assert_eq!(d.kind, DecisionKind::Choose);
    let pick = w
        .index(&d, code(class::CHOOSE, u32::from(card) + 16))
        .expect("discard pick");
    let d = decision(w.apply(&d, pick));
    assert_eq!(d.kind, DecisionKind::Priority);
    assert_eq!(w.g.slots[usize::from(relic)].zone, zone::battlefield(4));
    assert_eq!(w.g.slots[usize::from(card)].zone, zone::graveyard(0));
    assert_eq!(w.g.seats[0].life, 23);
}

/// CR 118.8, 118.12: with only option 0 payable (hand empty), `PAY_OR` does
/// not ask Yes/No — it immediately requires the sacrifice of option 0.
#[test]
fn pay_or_auto_pays_option_zero_when_option_one_is_unpayable() {
    let mut w = World::new();
    let src = w.put(CHOICE, 0, zone::battlefield(4));
    let relic = w.put(RELIC, 0, zone::battlefield(4));
    let _ = w.reach_main();
    w.clear_hand(0);
    let d = decision(w.step());
    let act = w
        .index(&d, code(class::ACTIVATE, operand(src, 0)))
        .expect("activate offered");
    let d = decision(w.apply(&d, act));
    let d = w.pass_round(d);
    assert_eq!(d.kind, DecisionKind::Choose);
    assert_eq!(
        w.codes(&d),
        vec![code(class::CHOOSE, u32::from(relic) + 16)]
    );
    let d = decision(w.apply(&d, 0));
    assert_eq!(d.kind, DecisionKind::Priority);
    assert_eq!(w.g.slots[usize::from(relic)].zone, zone::graveyard(0));
    assert_eq!(w.g.seats[0].life, 23);
}

/// CR 118.3, 400.3, 406.2, 602.2b: `RETURN_FROM_GRAVEYARD` and
/// `EXILE_FROM_HAND` are not offered when their source zone is empty, and
/// move the chosen card to hand / exile when paid.
#[test]
fn return_from_graveyard_and_exile_from_hand_legs_check_and_pay() {
    // Empty graveyard + empty hand: neither is offered.
    let mut empty = World::new();
    let gy_e = empty.put(GY_RET, 0, zone::battlefield(4));
    let hx_e = empty.put(HAND_EX, 0, zone::battlefield(4));
    let d = empty.reach_main();
    // Clear hand before checking: activate on a fresh priority after passing a
    // step, or simply check empty graveyard while hand is non-empty (gy_e is
    // unpayable, hx_e is payable).
    assert!(
        empty
            .index(&d, code(class::ACTIVATE, operand(gy_e, 0)))
            .is_none()
    );
    assert!(
        empty
            .index(&d, code(class::ACTIVATE, operand(hx_e, 0)))
            .is_some()
    );

    // One card in graveyard, empty hand: gy_src is offered, hx_src is not;
    // paying gy_src moves the card to hand, making hx_src offered; paying
    // hx_src moves the card to exile.
    let mut w = World::new();
    let gy_src = w.put(GY_RET, 0, zone::battlefield(4));
    let hx_src = w.put(HAND_EX, 0, zone::battlefield(4));
    let c = w.put(RELIC, 0, zone::graveyard(0));
    let d = w.reach_main();
    // Pass around once after clearing hand? No: clear hand on turn 0 before
    // priority is opened on seat 0 by stepping past mulligans — or pass once
    // with `w.clear_hand(0)` inside the first decision:
    let _ = d;
    w.clear_hand(0);
    // Re-list legal actions directly against the current store.
    let gy_i = w
        .index(&d, code(class::ACTIVATE, operand(gy_src, 0)))
        .expect("gy_src offered");
    assert!(
        w.index(&d, code(class::ACTIVATE, operand(hx_src, 0)))
            .is_none()
    );

    // Activate gy_src, pick c -> c returns to hand.
    let d = decision(w.apply(&d, gy_i));
    let pick = w.index(&d, code(class::CHOOSE, u32::from(c) + 16)).unwrap();
    let d = decision(w.apply(&d, pick));
    assert_eq!(d.kind, DecisionKind::Priority);
    assert_eq!(w.g.slots[usize::from(c)].zone, zone::hand(0));

    // Now c is in hand -> hx_src is offered; activate -> c goes to exile.
    let hx_i = w
        .index(&d, code(class::ACTIVATE, operand(hx_src, 0)))
        .expect("hx_src offered");
    let d = decision(w.apply(&d, hx_i));
    let pick = w.index(&d, code(class::CHOOSE, u32::from(c) + 16)).unwrap();
    let d = decision(w.apply(&d, pick));
    assert_eq!(d.kind, DecisionKind::Priority);
    assert_eq!(w.g.slots[usize::from(c)].zone, zone::exile(4));
}

/// CR 118.12, 608.2d: an optional `OneOf` resolving spell ("you may sacrifice
/// an artifact or discard a card; if you do, draw two cards") poses sequential
/// `YesNo` pay asks (`CHOOSE 0` decline, `CHOOSE 1` pay) so the controller can
/// pay either option or decline both without paying.
#[test]
fn optional_one_of_spell_poses_sequential_yes_no_and_allows_declining() {
    let hand_count = |w: &World| -> usize {
        let h = zone::hand(0);
        w.g.slots.iter().filter(|s| s.zone == h).count()
    };

    // 1. Both options payable: decline option 0 -> asked option 1 -> decline -> draw 0.
    let mut w = World::new();
    let relic = w.put(RELIC, 0, zone::battlefield(4));
    let spell = w.put(OPT_CHOICE, 0, zone::hand(0));
    let card = w.put(RELIC, 0, zone::hand(0));
    let d = w.reach_main();
    let before = hand_count(&w);
    let cast_i = w
        .index(&d, code(class::CAST, cast::operand(spell, 0, 0)))
        .expect("cast offered");
    let d = decision(w.apply(&d, cast_i));
    let d = w.pass_round(d);
    assert_eq!((d.kind, d.topic), (DecisionKind::Choose, Topic::YesNo));
    assert_eq!(
        w.codes(&d),
        vec![code(class::CHOOSE, 0), code(class::CHOOSE, 1)]
    );
    let no = w.index(&d, code(class::CHOOSE, 0)).unwrap();
    let d = decision(w.apply(&d, no));
    assert_eq!((d.kind, d.topic), (DecisionKind::Choose, Topic::YesNo));
    let no = w.index(&d, code(class::CHOOSE, 0)).unwrap();
    let d = decision(w.apply(&d, no));
    assert_eq!(d.kind, DecisionKind::Priority);
    assert_eq!(w.g.slots[usize::from(relic)].zone, zone::battlefield(4));
    assert_eq!(w.g.slots[usize::from(card)].zone, zone::hand(0));
    assert_eq!(hand_count(&w), before - 1);

    // 2. Both options payable: decline option 0 -> accept option 1 -> discard & draw 2.
    let mut w = World::new();
    let relic = w.put(RELIC, 0, zone::battlefield(4));
    let spell = w.put(OPT_CHOICE, 0, zone::hand(0));
    let card = w.put(RELIC, 0, zone::hand(0));
    let d = w.reach_main();
    let before = hand_count(&w);
    let cast_i = w
        .index(&d, code(class::CAST, cast::operand(spell, 0, 0)))
        .unwrap();
    let d = decision(w.apply(&d, cast_i));
    let d = w.pass_round(d);
    let no = w.index(&d, code(class::CHOOSE, 0)).unwrap();
    let d = decision(w.apply(&d, no));
    let yes = w.index(&d, code(class::CHOOSE, 1)).unwrap();
    let d = decision(w.apply(&d, yes));
    let pick = w
        .index(&d, code(class::CHOOSE, u32::from(card) + 16))
        .expect("discard pick");
    let d = decision(w.apply(&d, pick));
    assert_eq!(d.kind, DecisionKind::Priority);
    assert_eq!(w.g.slots[usize::from(relic)].zone, zone::battlefield(4));
    assert_eq!(w.g.slots[usize::from(card)].zone, zone::graveyard(0));
    assert_eq!(hand_count(&w), before);

    // 3. Both options payable: accept option 0 -> sacrifice, skip option 1, draw 2.
    let mut w = World::new();
    let relic = w.put(RELIC, 0, zone::battlefield(4));
    let spell = w.put(OPT_CHOICE, 0, zone::hand(0));
    let card = w.put(RELIC, 0, zone::hand(0));
    let d = w.reach_main();
    let before = hand_count(&w);
    let cast_i = w
        .index(&d, code(class::CAST, cast::operand(spell, 0, 0)))
        .unwrap();
    let d = decision(w.apply(&d, cast_i));
    let d = w.pass_round(d);
    let yes = w.index(&d, code(class::CHOOSE, 1)).unwrap();
    let d = decision(w.apply(&d, yes));
    let pick = w
        .index(&d, code(class::CHOOSE, u32::from(relic) + 16))
        .expect("sacrifice pick");
    let d = decision(w.apply(&d, pick));
    assert_eq!(d.kind, DecisionKind::Priority);
    assert_eq!(w.g.slots[usize::from(relic)].zone, zone::graveyard(0));
    assert_eq!(w.g.slots[usize::from(card)].zone, zone::hand(0));
    assert_eq!(hand_count(&w), before + 1);

    // 4. Only option 1 payable (no permanent to sacrifice): skip option 0, decline option 1.
    let mut w = World::new();
    let spell = w.put(OPT_CHOICE, 0, zone::hand(0));
    let card = w.put(RELIC, 0, zone::hand(0));
    let d = w.reach_main();
    let before = hand_count(&w);
    let cast_i = w
        .index(&d, code(class::CAST, cast::operand(spell, 0, 0)))
        .unwrap();
    let d = decision(w.apply(&d, cast_i));
    let d = w.pass_round(d);
    assert_eq!((d.kind, d.topic), (DecisionKind::Choose, Topic::YesNo));
    let no = w.index(&d, code(class::CHOOSE, 0)).unwrap();
    let d = decision(w.apply(&d, no));
    assert_eq!(d.kind, DecisionKind::Priority);
    assert_eq!(w.g.slots[usize::from(card)].zone, zone::hand(0));
    assert_eq!(hand_count(&w), before - 1);
}
