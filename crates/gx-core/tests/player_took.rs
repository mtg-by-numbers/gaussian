//! End-to-end runtime test for `ForEachPlayer` mandatory payment with
//! `PlayerTook` fallback (CR 101.4, 118.12, 608.2c, 608.2h):
//! "Clockwork Rat" (invented card): when this creature enters, each opponent
//! discards a card; for each opponent who can't, you draw a card.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::{self, TriggerRow, types};
use gx_core::act;
use gx_core::control::game::{self, Options, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_front::{json, lower, ogram::FaceRec};
use gx_prog::filter::Filter;
use gx_prog::op::{assemble, d02_ir_program_filters::Op};
use gx_prog::spell::{Ability, Leg, Spell, Timing, Trigger, leg};
use gx_state::event::{EmitStore, Event};
use gx_state::journal::Undo;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Part, Program, Static, features::Features};
use gx_view::derive::PullCx;

type St = n4::Store;
type Dv = n4::Derived;
type J = Undo;

const RAT: u16 = 2;
const RT_RAT: u16 = 200;
const DECK: [u16; 20] = [1; 20];
const DISCARD_ONE: [Leg; 1] = [Leg {
    kind: leg::DISCARD,
    n: 1,
    filter: Filter::ANY,
}];

const RAT_JSON: &str = concat!(
    r#"{"characteristics":{"card_types":["Artifact","Creature"],"supertypes":[],"subtypes":["Rat"],"#,
    r#""mana_cost":[{"Generic":3},{"Color":"Black"}],"power_toughness":[2,1]},"abilities":[{"kind":"Triggered","args":{"#,
    r#""announcement":{"modes":null,"targets":[]},"intervening_if":null,"limits":{"per_turn":null,"total":null},"#,
    r#""event":{"ZoneChange":{"from":null,"objects":{"kind":"SameObject","args":{"kind":"Source"}},"to":"Battlefield"}},"#,
    r#""body":{"instructions":[{"kind":"ForEachPlayer","args":{"binding":0,"in_chosen_direction":false,"starting_with":null,"#,
    r#""players":{"kind":"OpponentsOf","args":{"kind":"AbilityController"}},"body":{"instructions":[{"kind":"Effect","args":{"#,
    r#""result":0,"operation":{"kind":"PayCost","args":{"optional":false,"player":{"kind":"Bound","args":0},"#,
    r#""cost":{"parts":[{"Discard":{"count":{"kind":"Constant","args":1},"filter":{"kind":"Any"},"random":false}}]}}}}}]}}}, "#,
    r#"{"kind":"Effect","args":{"result":4294967295,"operation":{"kind":"Draw","args":{"#,
    r#""players":{"kind":"One","args":{"kind":"AbilityController"}},"amount":{"kind":"CountPlayers","args":{"#,
    r#""kind":"Intersection","args":[{"kind":"OpponentsOf","args":{"kind":"AbilityController"}},{"kind":"Intersection","args":["#,
    r#"{"kind":"OpponentsOf","args":{"kind":"AbilityController"}},{"kind":"Matching","args":{"binding":0,"condition":{"#,
    r#""kind":"Not","args":{"kind":"PlayerTook","args":{"player":{"kind":"Bound","args":0},"result":0}}}}}]}]}}}}}}]}}}]}"#,
);

fn compile_rat() -> TriggerRow {
    let rec = FaceRec {
        oracle_id: "00000000-0000-0000-0000-000000000001".into(),
        name: "Clockwork Rat".into(),
        pool: true,
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        face_index: 0,
        printed_pt: "Known".into(),
        meld: None,
        card: json::parse(RAT_JSON.as_bytes()).expect("valid json"),
    };
    let card = lower::lower(&rec).expect("Clockwork Rat lowers");
    let row = layout::compile(&card, &Subtypes::default()).expect("Clockwork Rat compiles");
    assert_eq!(row.triggers.len(), 1);
    row.triggers.into_iter().next().expect("trigger row")
}

struct Book {
    trig: TriggerRow,
    ret: [Op; 2],
}

impl Book {
    fn new() -> Self {
        let mut ret = [Op::ZERO; 2];
        assemble("RET", &mut ret).expect("ret");
        Self {
            trig: compile_rat(),
            ret,
        }
    }
    fn rat_trigger(&self) -> Trigger<'_> {
        let effect = Spell {
            ops: &self.trig.ops,
            consts: &self.trig.words,
            timing: Timing::Instant,
            regs: self.trig.regs,
            routine: RT_RAT,
            ..Spell::EMPTY
        };
        Trigger {
            on: self.trig.on,
            seat: self.trig.seat,
            this: self.trig.this,
            filter: self.trig.filter,
            effect,
        }
    }
}

impl Program for Book {
    fn face(&self, card: u16, _: u8) -> Face {
        if card == RAT {
            Face {
                types: types::ARTIFACT | types::CREATURE,
                power: 2,
                toughness: 1,
                name: u32::from(RAT),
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
    fn features(&self) -> Features {
        Features {
            triggers: true,
            ..Features::NONE
        }
    }
    fn trigger(&self, c: u16, _: u8, i: u8) -> Option<Trigger<'_>> {
        (c == RAT && i == 0).then(|| self.rat_trigger())
    }
    fn trigger_by_routine(&self, r: u16) -> Option<Trigger<'_>> {
        (r == RT_RAT).then(|| self.rat_trigger())
    }
    fn cost_ability(&self, key: u16) -> Option<Ability<'_>> {
        let effect = Spell {
            ops: &self.ret,
            timing: Timing::Instant,
            routine: RT_RAT,
            ..Spell::EMPTY
        };
        (key == RT_RAT).then_some(Ability {
            effect,
            costs: &DISCARD_ONE,
            ..Ability::default()
        })
    }
}

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: Book,
}

fn decision(o: Outcome) -> Decision {
    match o {
        Outcome::Decision(d) => {
            assert!(d.count > 0);
            d
        }
        other => panic!("{other:?}"),
    }
}

impl World {
    fn new(seats: usize) -> Self {
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book: Book::new(),
        };
        w.g.set_rng(&Xoshiro256::from_seed(7));
        let decks: [&[u16]; 4] = [&DECK; 4];
        w.with(|cx| {
            game::start_with(
                cx,
                &Setup {
                    decks: &decks[..seats],
                    life: 20,
                    format: 0,
                },
                Options { autopay: false },
            )
            .expect("start")
        });
        w
    }
    fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, J, (), St, StoreRng>) -> R) -> R {
        let (mut src, mut log) = (StoreRng, ());
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        f(&mut Ctx::<J, (), St, StoreRng>::new(
            &mut *self.g,
            &mut *self.d,
            &mut log,
            &mut env,
        ))
    }
    fn step(&mut self) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        step::<J, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env).expect("step")
    }
    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        apply::<J, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env, d.tag, i)
            .expect("apply")
    }
    fn priority(&mut self) -> Decision {
        let mut o = self.step();
        for _ in 0..2000 {
            let d = decision(o);
            if d.kind == DecisionKind::Priority {
                return d;
            }
            o = self.apply(&d, 0);
        }
        panic!("no priority")
    }
    fn empty_hand(&mut self, seat: u8) {
        let (hz, gz) = (
            zone::hand(usize::from(seat)),
            zone::graveyard(usize::from(seat)),
        );
        while let Some(slot) = {
            let r = self.g.regions();
            zone::segment(r.order, r.zones, r.index, hz)
                .first()
                .copied()
        } {
            let oref = ObjRef {
                slot,
                incarnation: self.g.slots[slot as usize].incarnation,
            };
            self.with(|cx| {
                let b = cx.batch().expect("batch");
                let ev =
                    Event::zone_move(b, oref.to_u32(), pack_dest(gz, Pos::Top), Cause::Discard);
                cx.emit_with(&ev, &[]).expect("move");
            });
        }
    }
    fn enter_rat_and_resolve(&mut self, ctl: u8) -> Vec<u8> {
        let to = pack_dest(zone::battlefield(n4::N), Pos::Bottom);
        let ev = Event::zone_move(0, 400, to, Cause::Create)
            .with_b(u32::from(RAT) | u32::from(ctl) << 24);
        let mut p = PullCx::new(&self.book, &mut *self.x);
        act::act::<J, (), St>(&mut *self.g, &mut *self.d, &mut (), &mut p, &[ev], &[], &[])
            .expect("act");
        self.with(|cx| gx_core::control::trigger::hook(cx).expect("hook"));
        let (mut choosers, mut o, mut seen_stack) = (Vec::new(), self.step(), false);
        for _ in 0..200 {
            seen_stack |= self.stack_len() > 0;
            let d = decision(o);
            if d.kind == DecisionKind::Priority && seen_stack && self.stack_len() == 0 {
                break;
            }
            if d.kind == DecisionKind::Choose {
                choosers.push(d.seat);
            }
            o = self.apply(&d, 0);
        }
        assert!(seen_stack && self.stack_len() == 0);
        choosers
    }
    fn hand_len(&self, seat: u8) -> u16 {
        self.g.zones[usize::from(zone::hand(usize::from(seat)))].len
    }
    fn yard_len(&self, seat: u8) -> u16 {
        self.g.zones[usize::from(zone::graveyard(usize::from(seat)))].len
    }
    fn stack_len(&self) -> u16 {
        self.g.zones[usize::from(zone::stack(n4::N))].len
    }
}

/// 2-player: opponent with cards in hand discards 1, controller draws 0.
#[test]
fn two_player_opponent_discards_controller_draws_zero() {
    let mut w = World::new(2);
    let (ctl, opp) = (w.priority().seat, 0);
    let opp = if ctl == 0 { 1 } else { opp };
    let (ctl_before, opp_before, yard_before) = (w.hand_len(ctl), w.hand_len(opp), w.yard_len(opp));
    assert_eq!(w.enter_rat_and_resolve(ctl), vec![opp]);
    assert_eq!(
        (w.hand_len(opp), w.yard_len(opp), w.hand_len(ctl)),
        (opp_before - 1, yard_before + 1, ctl_before)
    );
}

/// 2-player: opponent with empty hand cannot discard, controller draws 1.
#[test]
fn two_player_empty_hand_opponent_controller_draws_one() {
    let mut w = World::new(2);
    let ctl = w.priority().seat;
    let opp = 1 - ctl;
    w.empty_hand(opp);
    let ctl_before = w.hand_len(ctl);
    assert!(w.enter_rat_and_resolve(ctl).is_empty());
    assert_eq!((w.hand_len(opp), w.hand_len(ctl)), (0, ctl_before + 1));
}

/// 3-player and 4-player mixed: opponents with cards discard 1, empty-handed
/// opponents cannot discard, and controller draws 1 per empty-handed opponent.
#[test]
fn multiplayer_mixed_discard_and_empty_hand() {
    for (seats, empty_offsets, want_draws) in [(3usize, &[2u8][..], 1u16), (4, &[1, 3], 2)] {
        let mut w = World::new(seats);
        let ctl = w.priority().seat;
        let empties: Vec<u8> = empty_offsets
            .iter()
            .map(|&k| (ctl + k) % seats as u8)
            .collect();
        for &s in &empties {
            w.empty_hand(s);
        }
        let discarder = (0..seats as u8)
            .find(|&s| s != ctl && !empties.contains(&s))
            .unwrap();
        let (ctl_before, disc_before, yard_before) = (
            w.hand_len(ctl),
            w.hand_len(discarder),
            w.yard_len(discarder),
        );
        assert_eq!(w.enter_rat_and_resolve(ctl), vec![discarder]);
        assert_eq!(
            (w.hand_len(discarder), w.yard_len(discarder)),
            (disc_before - 1, yard_before + 1)
        );
        assert_eq!(w.hand_len(ctl), ctl_before + want_draws);
    }
}
