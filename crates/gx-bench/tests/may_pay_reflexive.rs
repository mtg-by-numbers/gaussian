//! End-to-end compile + runtime test for `Effect::May([Effect::PayMust(..),
//! Effect::Reflexive { after: 0, .. }])` (CR 118.3, 118.12, 608.2d): when the
//! controller cannot afford the payment, resolving the triggered ability poses
//! no `Choose` (`YES`/`NO`) decision and skips directly to priority.

gx_alloc::install!();

use gx_bench::real::RealBook;
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::{self, arg_of, class, class_of};
use gx_front::ir::ability::{Ability, TriggerEvent};
use gx_front::ir::card::{Card, Layout};
use gx_front::ir::cost::{Cost, CostPart, ManaCost};
use gx_front::ir::effect::{Body, Effect, Players, Target, TargetKind};
use gx_front::ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Zone};
use gx_front::ir::pay::Pay;
use gx_front::ir::value::Value;
use gx_front::lower::Lowered;
use gx_state::event::{EmitStore, Event};
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef as Ref, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use std::collections::BTreeSet;

type St = n4::Store;
type Dv = n4::Derived;
type J = NoJournal;

fn lowered(oracle_id: &str, card: Card) -> Lowered {
    Lowered {
        oracle_id: oracle_id.into(),
        name: String::new(),
        kinds: BTreeSet::new(),
        card,
        layout: Layout::Normal,
        faces: Vec::new(),
        levels: Vec::new(),
        case: None,
    }
}

/// Invented creature with an enters-the-battlefield trigger:
/// "When this creature enters, you may pay {2}{W}. When you do, tap target creature."
/// Lowered in the exact `Effect::May([Effect::PayMust(..), Effect::Reflexive])`
/// shape produced from the oracle grammar.
fn may_pay_reflexive_creature() -> Lowered {
    let mut cost = ManaCost {
        generic: 2,
        ..ManaCost::default()
    };
    cost.pips[0] = 1;
    let trigger = Ability::Triggered {
        event: TriggerEvent::ZoneChange {
            from: None,
            to: Zone::Battlefield,
            objects: Filter::SameObject(ObjRef::Source),
        },
        body: Body {
            targets: Vec::new(),
            effects: vec![Effect::May(vec![
                Effect::PayMust(Box::new(Pay {
                    cost: Cost {
                        parts: vec![CostPart::Mana(cost)],
                    },
                })),
                Effect::Reflexive {
                    after: 0,
                    body: Box::new(Body {
                        targets: vec![Target {
                            kind: TargetKind::Object(Zone::Battlefield),
                            filter: Filter::Type(CardType::Creature),
                            players: Players::All,
                        }],
                        effects: vec![Effect::Tap(ObjSet::One(ObjRef::Target(0)))],
                        ..Default::default()
                    }),
                },
            ])],
            ..Default::default()
        },
    };
    lowered(
        "00000000-0000-0000-0000-000000000001",
        Card {
            types: vec![CardType::Creature],
            pt: Some((2, 2)),
            cost: Some(ManaCost::default()),
            abilities: vec![trigger],
            ..Card::default()
        },
    )
}

/// Filler sorcery with no triggers so libraries have cards.
fn filler_card() -> Lowered {
    lowered(
        "00000000-0000-0000-0000-000000000002",
        Card {
            types: vec![CardType::Sorcery],
            cost: Some(ManaCost {
                generic: 1,
                ..ManaCost::default()
            }),
            abilities: vec![Ability::Spell(Body {
                effects: vec![Effect::GainLife(
                    PlayerSet::One(PlayerRef::You),
                    Value::Fixed(1),
                )],
                ..Default::default()
            })],
            ..Card::default()
        },
    )
}

/// CR 118.3, 118.12, 608.2d: resolving a compiled
/// `Effect::May([Effect::PayMust({2}{W}), Effect::Reflexive { after: 0, .. }])`
/// trigger when its controller has 0 mana and 0 mana sources poses NO `Choose`
/// (`YES`/`NO`) decision; priority returns directly with an empty stack.
#[test]
fn unpayable_may_pay_reflexive_poses_no_choice_with_zero_mana() {
    let cards = [may_pay_reflexive_creature(), filler_card()];
    let refs: Vec<&Lowered> = cards.iter().collect();
    let book = RealBook::of(&refs).expect("compiles into RealBook");

    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut x = Box::new(Scratch::ZERO);
    g.set_rng(&Xoshiro256::from_seed(11));

    // Deck: card id 1 (our creature) + 59 copies of card id 2 (filler).
    let mut deck = vec![2u16; 60];
    deck[0] = 1;
    let decks: [&[u16]; 4] = [&deck; 4];
    {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &book, &mut *x);
        let mut log = ();
        let mut cx = Ctx::<J, (), St, StoreRng>::new(&mut *g, &mut *d, &mut log, &mut env);
        gx_core::control::game::start_with(
            &mut cx,
            &gx_core::control::game::Setup {
                decks: &decks,
                life: 20,
                format: 0,
            },
            gx_core::control::game::Options { autopay: false },
        )
        .unwrap();
    }

    let step_fn = |g: &mut St, d: &mut Dv, x: &mut Scratch| -> Decision {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &book, x);
        match step::<J, (), St, StoreRng>(g, d, &mut (), &mut env).unwrap() {
            Outcome::Decision(dec) => dec,
            other => panic!("expected decision, got {other:?}"),
        }
    };
    let apply_fn = |g: &mut St, d: &mut Dv, x: &mut Scratch, dec: &Decision, i: u16| -> Decision {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &book, x);
        match apply::<J, (), St, StoreRng>(g, d, &mut (), &mut env, dec.tag, i).unwrap() {
            Outcome::Decision(dec) => dec,
            other => panic!("expected decision, got {other:?}"),
        }
    };

    // Advance past opening mulligans to the first Priority decision, then put
    // seat `active`'s creature (card id 1) into their hand and advance until
    // casting it is offered (main1). Seat `active` has 0 mana and 0 lands.
    let mut dec = step_fn(&mut g, &mut d, &mut x);
    for _ in 0..200 {
        if dec.kind == DecisionKind::Priority {
            break;
        }
        let mut out = [0u32; 64];
        let n = {
            let mut src = StoreRng;
            let mut env = Env::new(&mut src, &book, &mut *x);
            let mut log = ();
            let mut cx = Ctx::<J, (), St, StoreRng>::new(&mut *g, &mut *d, &mut log, &mut env);
            let f = cx.frame(dec.frame).unwrap();
            let mut sink = legal::Sink::all(&mut out);
            legal::enumerate(&mut cx, f, dec.kind, &mut sink);
            sink.count() as usize
        };
        let keep = out[..n.min(64)]
            .iter()
            .position(|&c| class_of(c) == class::KEEP)
            .unwrap_or(0) as u16;
        dec = apply_fn(&mut g, &mut d, &mut x, &dec, keep);
    }
    assert_eq!(dec.kind, DecisionKind::Priority);
    let active = dec.seat;

    {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &book, &mut *x);
        let mut log = ();
        let mut cx = Ctx::<J, (), St, StoreRng>::new(&mut *g, &mut *d, &mut log, &mut env);
        let r = cx.g.regions();
        if let Some(slot) = (0..r.slots.len()).find(|&s| {
            r.slots[s].card == 1
                && r.slots[s].owner() == active
                && r.slots[s].zone == zone::library(usize::from(active))
        }) {
            let slot = slot as u16;
            let o = Ref {
                slot,
                incarnation: r.slots[slot as usize].incarnation,
            };
            let b = cx.batch().unwrap();
            let dest = pack_dest(zone::hand(usize::from(active)), Pos::Top);
            cx.emit_with(&Event::zone_move(b, o.to_u32(), dest, Cause::Effect), &[])
                .unwrap();
        }
    }

    // Advance until casting card 1 is offered, then cast it.
    let mut cast_idx = None;
    for _ in 0..400 {
        if dec.kind == DecisionKind::Priority {
            let mut out = [0u32; 64];
            let n = {
                let mut src = StoreRng;
                let mut env = Env::new(&mut src, &book, &mut *x);
                let mut log = ();
                let mut cx = Ctx::<J, (), St, StoreRng>::new(&mut *g, &mut *d, &mut log, &mut env);
                let f = cx.frame(dec.frame).unwrap();
                let mut sink = legal::Sink::all(&mut out);
                legal::enumerate(&mut cx, f, dec.kind, &mut sink);
                sink.count() as usize
            };
            if let Some(i) = out[..n.min(64)].iter().position(|&c| {
                class_of(c) == class::CAST
                    && g.slots[usize::from(gx_core::control::cast::split(arg_of(c)).0)].card == 1
            }) {
                cast_idx = Some(i as u16);
                break;
            }
        }
        dec = apply_fn(&mut g, &mut d, &mut x, &dec, 0);
    }
    let cast_idx = cast_idx.expect("creature spell offered to cast");
    dec = apply_fn(&mut g, &mut d, &mut x, &dec, cast_idx);

    // Resolve the creature spell, then its ETB trigger, passing around all 4
    // seats. With 0 mana, NO `Choose` (`YES`/`NO`) decision may be posed.
    let mut saw_trigger = false;
    for _ in 0..30 {
        assert_ne!(
            dec.kind,
            DecisionKind::Choose,
            "CR 118.3, 118.12, 608.2d: unpayable payment must pose no Choose decision: {dec:?}"
        );
        if g.zones[zone::battlefield(4) as usize].len > 0
            && g.zones[zone::stack(4) as usize].len > 0
        {
            saw_trigger = true;
        }
        if saw_trigger && g.zones[zone::stack(4) as usize].len == 0 {
            break;
        }
        dec = apply_fn(&mut g, &mut d, &mut x, &dec, 0);
    }
    assert!(saw_trigger, "the ETB trigger went on the stack");
    assert_eq!(
        dec.kind,
        DecisionKind::Priority,
        "trigger resolved straight back to priority without posing Choose: {dec:?}"
    );
    assert_eq!(g.zones[zone::stack(4) as usize].len, 0);
}
