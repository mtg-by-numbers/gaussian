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
use gx_server::view::{self, Defs, For};
use gx_server::wire;
use gx_state::event::Event;
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
use gx_state::store::d13_multiplayer::SeatHeader;
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::derive::Buffer;

const PLAIN_WELL: u16 = 1;
const SUB_WELL: u16 = 2;
const SUB_SPELL: u16 = 3;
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
                    }))],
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
    RealBook::of(&[&plain_well, &sub_well, &sub_spell]).expect("invented cards compile")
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

    let p = posed::pose(&mut g, &mut d, &mut x, &book, win);
    let pulled = gx_view::chars::pull(&*g, &mut *d, &book, &mut *x).is_ok();
    let ch = d.view();
    let mut defs = Defs::default();
    let mut out = Out::new();
    out.obj();
    {
        let mut f = For {
            g: &mut g,
            seat,
            defs: &mut defs,
        };
        view::write_ask(&mut out, &mut f, pulled.then_some(&ch), &book, &p);
    }
    out.end_obj();
    let json = out.finish();
    let val = wire::read(&json).expect("valid JSON");
    let pay = val.get("pay").expect("pay object present");
    let owed: Vec<i64> = pay
        .get("owed")
        .and_then(|v| v.arr())
        .expect("owed array")
        .iter()
        .map(|v| v.int().expect("int"))
        .collect();
    assert_eq!(
        owed,
        vec![0, 0, 0, 0, 0, 0, 0, 1],
        "pooled subtype-1 {{W}} must cover the {{W}} pip, leaving only {{1}} owed; got {json}"
    );
}
