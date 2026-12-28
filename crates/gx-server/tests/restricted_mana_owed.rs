//! `gx-server` `write_ask` reports `"owed"` with restricted mana admitted for
//! the spell being cast (CR 106.6, 601.2g; issue #1426 item 11).
//!
//! Opens a `stage::MANA` decision on a `{1}{W}` subtype-restricted spell with
//! 1 pooled matching `{W}` and asserts JSON `"owed"` reports only `{1}`
//! remaining (`[0,0,0,0,0,0,0,1]`), not `{1}{W}` (`[1,0,0,0,0,0,0,1]`).

gx_alloc::install!();

use core::mem::offset_of;

use gx_bench::real::RealBook;
use gx_core::control::activate::operand;
use gx_core::control::game::{self, Options, Setup};
use gx_core::control::land;
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, Topic, apply, step};
use gx_core::legal::{self, class, class_of, code};
use gx_front::ir::ability::{Ability, Limits};
use gx_front::ir::card::Card;
use gx_front::ir::cost::{Cost, CostPart, ManaCost};
use gx_front::ir::effect::{Body, Effect, Mana};
use gx_front::ir::filter::CardType;
use gx_front::ir::mana::{ManaMore, Use};
use gx_front::lower::Lowered;
use gx_server::json::Out;
use gx_server::posed;
use gx_server::session::{Dv, Scratch, St};
use gx_server::view::{self, Defs, For, Numbers};
use gx_server::wire;
use gx_state::event::{Event, EventKind as K};
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
use gx_state::store::ObjRef;
use gx_state::store::d13_multiplayer::SeatHeader;
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::derive::Buffer;

const PLAIN_WELL: u16 = 1;
const SUB_WELL: u16 = 2;
const SUB_SPELL: u16 = 3;
const ABIL_WELL: u16 = 4;
const DOWN_BEAST: u16 = 5;
const DECK: [u16; 20] = [PLAIN_WELL; 20];

fn invented(id: &str, card: Card) -> Lowered {
    Lowered {
        oracle_id: id.to_owned(),
        name: String::new(),
        kinds: Default::default(),
        card,
        ..Default::default()
    }
}

fn book() -> RealBook {
    let plain_well = invented(
        "00000000-0000-0000-0000-000000142601",
        Card {
            types: vec![CardType::Artifact],
            abilities: vec![Ability::Activated {
                cost: Cost {
                    parts: vec![CostPart::Tap],
                },
                limits: Limits::default(),
                body: Body {
                    targets: Vec::new(),
                    effects: vec![Effect::AddMana(vec![(Mana::W, 1)])],
                    ..Default::default()
                },
            }],
            ..Card::default()
        },
    );
    let sub_well = invented(
        "00000000-0000-0000-0000-000000142602",
        Card {
            types: vec![CardType::Artifact],
            abilities: vec![Ability::Activated {
                cost: Cost {
                    parts: vec![CostPart::Tap],
                },
                limits: Limits::default(),
                body: Body {
                    targets: Vec::new(),
                    effects: vec![Effect::AddManaMore(Box::new(ManaMore {
                        mana: vec![(Mana::W, 1)],
                        spell: Use::Any,
                        ability: Use::None,
                        spell_subtype: Some("Construct".into()),
                        ability_subtype: None,
                        ability_any_zone: false,
                        prohibition: false,
                        of_chosen: None,
                        spell_prop: None,
                    }))],
                    ..Default::default()
                },
            }],
            ..Card::default()
        },
    );
    let sub_spell = invented(
        "00000000-0000-0000-0000-000000142603",
        Card {
            types: vec![CardType::Creature],
            subtypes: vec!["Construct".into()],
            cost: Some(ManaCost {
                pips: [1, 0, 0, 0, 0, 0],
                generic: 1,
                ..ManaCost::default()
            }),
            pt: Some((2, 2)),
            ..Card::default()
        },
    );
    // "Spend only to activate abilities" (CR 106.6): spell use none, ability
    // use any, so its unit's class is 1.
    let abil_well = invented(
        "00000000-0000-0000-0000-000000142604",
        Card {
            types: vec![CardType::Artifact],
            abilities: vec![Ability::Activated {
                cost: Cost {
                    parts: vec![CostPart::Tap],
                },
                limits: Limits::default(),
                body: Body {
                    targets: Vec::new(),
                    effects: vec![Effect::AddManaMore(Box::new(ManaMore {
                        mana: vec![(Mana::W, 1)],
                        spell: Use::None,
                        ability: Use::Any,
                        spell_subtype: None,
                        ability_subtype: None,
                        ability_any_zone: false,
                        prohibition: false,
                        of_chosen: None,
                        spell_prop: None,
                    }))],
                    ..Default::default()
                },
            }],
            ..Card::default()
        },
    );
    // A face-down 2/2 whose printed cost is {2}: turning it face up is a
    // special action (CR 116.2b, 708.7).
    let down_beast = invented(
        "00000000-0000-0000-0000-000000142605",
        Card {
            types: vec![CardType::Creature],
            cost: Some(ManaCost {
                generic: 2,
                ..ManaCost::default()
            }),
            pt: Some((2, 2)),
            ..Card::default()
        },
    );
    RealBook::of(&[&plain_well, &sub_well, &sub_spell, &abil_well, &down_beast])
        .expect("invented cards compile")
}

fn find_code(
    g: &mut St,
    d: &mut Dv,
    x: &mut Scratch,
    book: &RealBook,
    dec: &Decision,
    pred: impl Fn(u32) -> bool,
) -> Option<u16> {
    let mut src = StoreRng;
    let mut env = Env::new(&mut src, book, x);
    let mut log = ();
    let mut cx = Ctx::<NoJournal, (), St, StoreRng>::new(g, d, &mut log, &mut env);
    let f = cx.frame(dec.frame).unwrap();
    (0..dec.count).find(|&i| legal::nth(&mut cx, f, dec.kind, u32::from(i)).is_some_and(&pred))
}

fn main_priority(g: &mut St, d: &mut Dv, x: &mut Scratch, book: &RealBook) -> Decision {
    let mut src = StoreRng;
    let mut env = Env::new(&mut src, book, x);
    let mut o = step::<NoJournal, (), St, StoreRng>(g, d, &mut (), &mut env).unwrap();
    for _ in 0..2000 {
        let Outcome::Decision(dec) = o else {
            panic!("expected decision, got {o:?}");
        };
        let active = g.header.seat_fields[offset_of!(SeatHeader, active)];
        if dec.kind == DecisionKind::Priority && dec.seat == active && g.turn_plan.cursor == 3 {
            return dec;
        }
        let pick = if dec.kind == DecisionKind::Mulligan {
            find_code(g, d, x, book, &dec, |c| c == code(class::KEEP, 0)).unwrap_or(0)
        } else {
            find_code(g, d, x, book, &dec, |c| c == code(class::PASS, 0)).unwrap_or(0)
        };
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, book, x);
        o = apply::<NoJournal, (), St, StoreRng>(g, d, &mut (), &mut env, dec.tag, pick).unwrap();
    }
    panic!("no main phase priority");
}

/// Poses `win` and writes its `"pay"` object, returning the `"owed"` pips
/// and the whole JSON line (17 "Adapter to the reference web client").
fn owed_of(
    g: &mut St,
    d: &mut Dv,
    x: &mut Scratch,
    book: &RealBook,
    seat: u8,
    win: Decision,
) -> (Vec<i64>, String) {
    let p = posed::pose(g, d, x, book, win);
    let pulled = gx_view::chars::pull(&*g, &mut *d, book, &mut *x).is_ok();
    let ch = d.view();
    let mut defs = Defs::default();
    let mut out = Out::new();
    out.obj();
    {
        let nums = Numbers::of(g);
        let mut f = For {
            g,
            seat,
            defs: &mut defs,
            nums: &nums,
        };
        view::write_ask(&mut out, &mut f, pulled.then_some(&ch), book, &p);
    }
    out.end_obj();
    let json = out.finish();
    let val = wire::read(&json).expect("valid JSON");
    let owe = val
        .get("pay")
        .expect("pay object present")
        .get("owed")
        .and_then(|v| v.arr())
        .expect("owed array")
        .iter()
        .map(|v| v.int().expect("int"))
        .collect();
    (owe, json)
}

#[test]
fn write_ask_counts_pooled_restricted_mana_in_owed() {
    let book = book();
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut x = Box::new(Scratch::ZERO);
    g.set_rng(&Xoshiro256::from_seed(11));
    let decks: [&[u16]; 4] = [&DECK; 4];
    let mut sub_wells = [0u16; 4];
    {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &book, &mut *x);
        let mut log = ();
        let mut cx = Ctx::<NoJournal, (), St, StoreRng>::new(&mut *g, &mut *d, &mut log, &mut env);
        let setup = Setup {
            decks: &decks,
            life: 20,
            format: 0,
        };
        game::start_with(&mut cx, &setup, Options { autopay: false }).unwrap();
        let mut next = 300u32;
        for s in 0..4u8 {
            for card in [PLAIN_WELL, SUB_WELL] {
                let b = cx.batch().unwrap();
                let ev = Event::zone_move(
                    b,
                    next,
                    pack_dest(zone::battlefield(4), Pos::Bottom),
                    Cause::Create,
                )
                .with_b(u32::from(card));
                next += 1;
                let o = cx.emit_with(&ev, &[]).unwrap().slot;
                cx.g.slots[usize::from(o)].set_controller(s);
                cx.g.slots[usize::from(o)].status &= !status::SICK;
                if card == SUB_WELL {
                    sub_wells[usize::from(s)] = o;
                }
            }
            let b = cx.batch().unwrap();
            let ev = Event::zone_move(
                b,
                next,
                pack_dest(zone::hand(usize::from(s)), Pos::Bottom),
                Cause::Create,
            )
            .with_b(u32::from(SUB_SPELL));
            next += 1;
            cx.emit_with(&ev, &[]).unwrap();
        }
    }

    let prio = main_priority(&mut g, &mut d, &mut x, &book);
    let seat = prio.seat;

    // Tap sub_well to pool 1 Construct-restricted {W}, leaving plain_well untapped.
    let tap_sub = find_code(&mut g, &mut d, &mut x, &book, &prio, |c| {
        c == code(class::MANA, operand(sub_wells[usize::from(seat)], 0))
    })
    .expect("sub_well taps");
    let prio = {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &book, &mut *x);
        let Outcome::Decision(p) = apply::<NoJournal, (), St, StoreRng>(
            &mut g,
            &mut d,
            &mut (),
            &mut env,
            prio.tag,
            tap_sub,
        )
        .unwrap() else {
            panic!("expected priority after tapping sub_well");
        };
        p
    };

    let cast_idx = find_code(&mut g, &mut d, &mut x, &book, &prio, |c| {
        class_of(c) == class::CAST
    })
    .expect("Construct {1}{W} spell must be castable");

    let win = {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &book, &mut *x);
        let Outcome::Decision(win) = apply::<NoJournal, (), St, StoreRng>(
            &mut g,
            &mut d,
            &mut (),
            &mut env,
            prio.tag,
            cast_idx,
        )
        .unwrap() else {
            panic!("expected mana window");
        };
        win
    };
    assert_eq!((win.kind, win.topic), (DecisionKind::Choose, Topic::Mana));

    let (owed, json) = owed_of(&mut g, &mut d, &mut x, &book, seat, win);
    assert_eq!(
        owed,
        vec![0, 0, 0, 0, 0, 0, 0, 1],
        "pooled subtype-1 {{W}} must cover the {{W}} pip, leaving only {{1}} owed; got {json}"
    );
}

/// CR 106.6, 116.2b, 708.7 (#1459 item 33): a `COST_ONLY` `Activate` frame
/// is not an activated ability, so the `"owed"` readout must not let
/// ability-only restricted mana pay it: with one ability-only `{W}` pooled
/// and a `{2}` turn-face-up, `{2}` stays owed.
#[test]
fn cost_only_frame_owed_excludes_ability_only_restricted_mana() {
    let book = book();
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut x = Box::new(Scratch::ZERO);
    g.set_rng(&Xoshiro256::from_seed(13));
    let decks: [&[u16]; 4] = [&DECK; 4];
    let mut wells = [0u16; 4];
    let mut down = [0u16; 4];
    {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &book, &mut *x);
        let mut log = ();
        let mut cx = Ctx::<NoJournal, (), St, StoreRng>::new(&mut *g, &mut *d, &mut log, &mut env);
        let setup = Setup {
            decks: &decks,
            life: 20,
            format: 0,
        };
        game::start_with(&mut cx, &setup, Options { autopay: false }).unwrap();
        let mut next = 300u32;
        for s in 0..4u8 {
            for card in [ABIL_WELL, PLAIN_WELL, PLAIN_WELL, DOWN_BEAST] {
                let b = cx.batch().unwrap();
                let ev = Event::zone_move(
                    b,
                    next,
                    pack_dest(zone::battlefield(4), Pos::Bottom),
                    Cause::Create,
                )
                .with_b(u32::from(card));
                next += 1;
                let o = cx.emit_with(&ev, &[]).unwrap().slot;
                cx.g.slots[usize::from(o)].set_controller(s);
                cx.g.slots[usize::from(o)].status &= !status::SICK;
                if card == ABIL_WELL {
                    wells[usize::from(s)] = o;
                }
                if card == DOWN_BEAST {
                    down[usize::from(s)] = o;
                    let inc = cx.g.slots[usize::from(o)].incarnation;
                    let src = ObjRef {
                        slot: o,
                        incarnation: inc,
                    };
                    let b = cx.batch().unwrap();
                    // CR 701.40b, 708.7: a manifested creature card turns up for its mana cost.
                    let ev = Event::new(K::TurnFaceDown, b)
                        .with_a(src.to_u32())
                        .with_cause(gx_view::ce::part::face_down::MANIFEST);
                    cx.emit_with(&ev, &[]).unwrap();
                }
            }
        }
    }

    let prio = main_priority(&mut g, &mut d, &mut x, &book);
    let seat = prio.seat;

    // Pool one ability-only {W}; the two plain wells stay untapped, so the
    // action is still affordable from the seat's mana potential (CR 601.2g).
    let tap_well = find_code(&mut g, &mut d, &mut x, &book, &prio, |c| {
        c == code(class::MANA, operand(wells[usize::from(seat)], 0))
    })
    .expect("the restricted well taps");
    let prio = {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &book, &mut *x);
        let Outcome::Decision(p) = apply::<NoJournal, (), St, StoreRng>(
            &mut g,
            &mut d,
            &mut (),
            &mut env,
            prio.tag,
            tap_well,
        )
        .unwrap() else {
            panic!("expected priority after tapping the restricted well");
        };
        p
    };

    let turn = code(
        class::SPECIAL,
        land::operand(down[usize::from(seat)], land::action::TURN_FACE_UP as u8),
    );
    let pick = find_code(&mut g, &mut d, &mut x, &book, &prio, |c| c == turn)
        .expect("the turn-face-up special action is offered");
    let win = {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &book, &mut *x);
        let Outcome::Decision(win) =
            apply::<NoJournal, (), St, StoreRng>(&mut g, &mut d, &mut (), &mut env, prio.tag, pick)
                .unwrap()
        else {
            panic!("expected the cost-only frame's mana window");
        };
        win
    };
    assert_eq!((win.kind, win.topic), (DecisionKind::Choose, Topic::Mana));

    let (owed, json) = owed_of(&mut g, &mut d, &mut x, &book, seat, win);
    assert_eq!(
        owed,
        vec![0, 0, 0, 0, 0, 0, 0, 2],
        "CR 106.6: ability-only restricted mana cannot pay a turn-face-up, so both generic pips stay owed; got {json}"
    );
}
