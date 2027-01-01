//! End-to-end compile + runtime test for `Effect::May([Effect::PayMust(..),
//! Effect::Reflexive { after: 0, .. }])` (CR 118.3, 118.12, 608.2d): when the
//! controller cannot afford the payment, resolving the triggered ability poses
//! no `Choose` (`YES`/`NO`) decision and skips directly to priority.

gx_alloc::install!();

use gx_bench::real::RealBook;
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, Topic, apply, step};
use gx_core::legal::operand::{Action, OBJECT_BASE, decode};
use gx_core::legal::{self, arg_of, class, class_of};
use gx_front::ir::ability::{Ability, TriggerEvent};
use gx_front::ir::card::{Card, Layout};
use gx_front::ir::cost::{Cost, CostPart, ManaCost};
use gx_front::ir::effect::{Body, Effect, Players, Target, TargetKind};
use gx_front::ir::filter::{
    CardType, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Relation, Zone,
};
use gx_front::ir::flow::Cond;
use gx_front::ir::keyword::Keyword;
use gx_front::ir::pay::Pay;
use gx_front::ir::value::Value;
use gx_front::lower::Lowered;
use gx_state::event::{EmitStore, Event};
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef as Ref, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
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
        face_names: Vec::new(),
        levels: Vec::new(),
        case: None,
        meld: None,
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

/// Issue #3881 (CR 608.2d, 118.12): an attack trigger with "you may tap
/// another untapped creature you control. If you do, draw a card" poses ONE
/// `Topic::Permanent` pick list with `[CHOOSE(ally), DONE]` and no `YES`/`NO`,
/// runs/skips the `If(Paid(0))` body accordingly, and skips with 0 allies.
#[test]
fn attack_trigger_optional_tap_poses_one_pick_list_with_done() {
    let bf = zone::battlefield(4);
    let other_cre = ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::AllOf(vec![
            Filter::Type(CardType::Creature),
            Filter::Controller(Relation::You),
            Filter::Not(Box::new(Filter::SameObject(ObjRef::Source))),
        ]),
    };
    let trig = Ability::Triggered {
        event: TriggerEvent::Attacks(Filter::SameObject(ObjRef::Source)),
        body: Body {
            effects: vec![
                Effect::Pay(Box::new(Pay {
                    cost: Cost {
                        parts: vec![CostPart::TapUntapped {
                            count: 1,
                            set: other_cre,
                        }],
                    },
                })),
                Effect::If {
                    cond: Cond::Paid(0),
                    then: vec![Effect::Draw(
                        PlayerSet::One(PlayerRef::You),
                        Value::Fixed(1),
                    )],
                    otherwise: vec![],
                },
            ],
            ..Default::default()
        },
    };
    let mk = |id: u8, abilities| {
        lowered(
            &format!("00000000-0000-0000-0000-0000000000{id:02}"),
            Card {
                types: vec![CardType::Creature],
                pt: Some((2, 2)),
                cost: Some(ManaCost::default()),
                abilities,
                ..Card::default()
            },
        )
    };
    let cards = [
        mk(1, vec![Ability::Keyword(Keyword::Haste), trig]),
        mk(2, vec![]),
        filler_card(),
    ];
    let refs: Vec<&Lowered> = cards.iter().collect();
    let book = RealBook::of(&refs).expect("compiles");
    let go = |g: &mut St, d: &mut Dv, x: &mut Scratch, a: Option<(u32, u16)>| {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &book, x);
        let o = match a {
            None => step::<J, (), St, StoreRng>(g, d, &mut (), &mut env).unwrap(),
            Some((t, i)) => apply::<J, (), St, StoreRng>(g, d, &mut (), &mut env, t, i).unwrap(),
        };
        let Outcome::Decision(dec) = o else {
            panic!("expected decision: {o:?}");
        };
        dec
    };
    let list = |g: &mut St, d: &mut Dv, x: &mut Scratch, dec: &Decision| {
        let (mut out, mut src, mut log) = ([0u32; 64], StoreRng, ());
        let mut env = Env::new(&mut src, &book, x);
        let mut cx = Ctx::<J, (), St, StoreRng>::new(g, d, &mut log, &mut env);
        let f = cx.frame(dec.frame).unwrap();
        let mut sink = legal::Sink::all(&mut out);
        legal::enumerate(&mut cx, f, dec.kind, &mut sink);
        let n = sink.count() as usize;
        out[..n].to_vec()
    };

    // mode 0: pick ally (tapped + draws 1); 1: DONE (untapped + no draw); 2: 0 allies (no Choose).
    for mode in [0u8, 1, 2] {
        let mut g = Box::new(St::EMPTY);
        let mut d = Box::new(Dv::ZERO);
        let mut x = Box::new(Scratch::ZERO);
        g.set_rng(&Xoshiro256::from_seed(17));
        let mut deck = vec![3u16; 60];
        deck[..2].copy_from_slice(if mode < 2 { &[1, 2] } else { &[1, 3] });
        let decks: [&[u16]; 4] = [&deck; 4];
        {
            use gx_core::control::game::{Options, Setup, start_with};
            let (mut src, mut log) = (StoreRng, ());
            let mut env = Env::new(&mut src, &book, &mut *x);
            let mut cx = Ctx::<J, (), St, StoreRng>::new(&mut *g, &mut *d, &mut log, &mut env);
            let s = Setup {
                decks: &decks,
                life: 20,
                format: 0,
            };
            start_with(&mut cx, &s, Options { autopay: false }).unwrap();
        }
        let mut dec = go(&mut g, &mut d, &mut x, None);
        while dec.kind != DecisionKind::Priority {
            let k = list(&mut g, &mut d, &mut x, &dec)
                .iter()
                .position(|&c| class_of(c) == class::KEEP)
                .unwrap_or(0) as u16;
            dec = go(&mut g, &mut d, &mut x, Some((dec.tag, k)));
        }
        let seat = dec.seat;
        let hand = |g: &St| g.zones[zone::hand(usize::from(seat)) as usize].len;
        let mut put = |cid: u16| -> u16 {
            let (mut src, mut log) = (StoreRng, ());
            let mut env = Env::new(&mut src, &book, &mut *x);
            let mut cx = Ctx::<J, (), St, StoreRng>::new(&mut *g, &mut *d, &mut log, &mut env);
            let r = cx.g.regions();
            let s = (0..r.slots.len())
                .find(|&s| r.slots[s].card == cid && r.slots[s].owner() == seat)
                .unwrap() as u16;
            let o = Ref {
                slot: s,
                incarnation: r.slots[usize::from(s)].incarnation,
            };
            let b = cx.batch().unwrap();
            let ev = Event::zone_move(b, o.to_u32(), pack_dest(bf, Pos::Top), Cause::Effect);
            cx.emit_with(&ev, &[]).unwrap();
            s
        };
        let (atk, ally) = (put(1), (mode < 2).then(|| put(2)));
        while dec.kind != DecisionKind::DeclareAttackers {
            dec = go(&mut g, &mut d, &mut x, Some((dec.tag, 0)));
        }
        let i = list(&mut g, &mut d, &mut x, &dec)
            .iter()
            .position(|&c| matches!(decode(c), Action::Attack { slot, .. } if slot == atk))
            .unwrap() as u16;
        dec = go(&mut g, &mut d, &mut x, Some((dec.tag, i)));
        let hand0 = hand(&g);
        if let Some(ally) = ally {
            while dec.kind != DecisionKind::Choose {
                dec = go(&mut g, &mut d, &mut x, Some((dec.tag, 0)));
            }
            assert_eq!(
                (dec.kind, dec.topic),
                (DecisionKind::Choose, Topic::Permanent),
                "{dec:?}"
            );
            assert_eq!(
                list(&mut g, &mut d, &mut x, &dec),
                vec![
                    legal::code(class::CHOOSE, OBJECT_BASE + u32::from(ally)),
                    legal::code(class::DONE, 0)
                ]
            );
            dec = go(&mut g, &mut d, &mut x, Some((dec.tag, u16::from(mode))));
            let tapped = g.slots[usize::from(ally)].status & status::TAPPED != 0;
            assert_eq!(
                (dec.kind, tapped, hand(&g)),
                (
                    DecisionKind::Priority,
                    mode == 0,
                    hand0 + u16::from(mode == 0)
                )
            );
        } else {
            let mut saw = false;
            for _ in 0..20 {
                assert_ne!(dec.kind, DecisionKind::Choose);
                saw |= g.zones[zone::stack(4) as usize].len > 0;
                if saw && g.zones[zone::stack(4) as usize].len == 0 {
                    break;
                }
                dec = go(&mut g, &mut d, &mut x, Some((dec.tag, 0)));
            }
            assert!(saw && hand(&g) == hand0);
        }
    }
}

/// Issue #4214 (CR 608.2d, 118.12): "draw a card, then discard two cards
/// unless you discard an artifact or creature card" (`OneOf` or `AnyOf`) poses
/// `[CHOOSE(artifact), DONE]` with 1 artifact + 1 land in hand (no `UNLESS`),
/// and poses no `Choose` when no matching card is in hand.
#[test]
fn unless_discard_two_types_poses_one_pick_list_or_skips_when_empty() {
    use gx_front::ir::discard::Discard;

    let disc = |f| CostPart::Discard { count: 1, filter: f, random: false };
    let sp = |id: u8, part: CostPart| lowered(
        &format!("00000000-0000-0000-0000-0000000000{id:02}"),
        Card {
            types: vec![CardType::Instant],
            cost: Some(ManaCost::default()),
            abilities: vec![Ability::Spell(Body {
                effects: vec![
                    Effect::Draw(PlayerSet::One(PlayerRef::You), Value::Fixed(1)),
                    Effect::Pay(Box::new(Pay { cost: Cost { parts: vec![part] } })),
                    Effect::If {
                        cond: Cond::Not(Box::new(Cond::Paid(0))),
                        then: vec![Effect::Discard(Box::new(Discard::Cards {
                            players: PlayerSet::One(PlayerRef::You),
                            count: Value::Fixed(2),
                            random: false,
                        }))],
                        otherwise: vec![],
                    },
                ],
                ..Default::default()
            })],
            ..Card::default()
        },
    );
    let (art, cre) = (Filter::Type(CardType::Artifact), Filter::Type(CardType::Creature));
    let cards = [
        sp(11, CostPart::OneOf(vec![Cost { parts: vec![disc(art.clone())] }, Cost { parts: vec![disc(cre.clone())] }])),
        sp(12, disc(Filter::AnyOf(vec![art, cre]))),
        lowered("00000000-0000-0000-0000-000000000013", Card { types: vec![CardType::Artifact], cost: Some(ManaCost::default()), ..Card::default() }),
        lowered("00000000-0000-0000-0000-000000000014", Card { types: vec![CardType::Land], ..Card::default() }),
    ];
    let refs: Vec<&Lowered> = cards.iter().collect();
    let book = RealBook::of(&refs).expect("compiles");
    let go = |g: &mut St, d: &mut Dv, x: &mut Scratch, a: Option<(u32, u16)>| {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &book, x);
        let o = match a {
            None => step::<J, (), St, StoreRng>(g, d, &mut (), &mut env).unwrap(),
            Some((t, i)) => apply::<J, (), St, StoreRng>(g, d, &mut (), &mut env, t, i).unwrap(),
        };
        let Outcome::Decision(dec) = o else { panic!("expected decision: {o:?}"); };
        dec
    };
    let list = |g: &mut St, d: &mut Dv, x: &mut Scratch, dec: &Decision| {
        let (mut out, mut src, mut log) = ([0u32; 64], StoreRng, ());
        let mut env = Env::new(&mut src, &book, x);
        let mut cx = Ctx::<J, (), St, StoreRng>::new(g, d, &mut log, &mut env);
        let f = cx.frame(dec.frame).unwrap();
        let mut sink = legal::Sink::all(&mut out);
        legal::enumerate(&mut cx, f, dec.kind, &mut sink);
        let n = sink.count() as usize;
        out[..n].to_vec()
    };

    // mode 0: pick artifact (1 left); 1: DONE (discards 2); 2: 2 lands (no Choose).
    for (spell_cid, mode) in [(1u16, 0u8), (1, 1), (1, 2), (2, 0), (2, 1), (2, 2)] {
        let (mut g, mut d, mut x) = (Box::new(St::EMPTY), Box::new(Dv::ZERO), Box::new(Scratch::ZERO));
        g.set_rng(&Xoshiro256::from_seed(23));
        let mut deck = vec![4u16; 60];
        deck[..2].copy_from_slice(&[spell_cid, if mode < 2 { 3 } else { 4 }]);
        let decks: [&[u16]; 4] = [&deck; 4];
        {
            use gx_core::control::game::{Options, Setup, start_with};
            let (mut src, mut log) = (StoreRng, ());
            let mut env = Env::new(&mut src, &book, &mut *x);
            let mut cx = Ctx::<J, (), St, StoreRng>::new(&mut *g, &mut *d, &mut log, &mut env);
            let s = Setup { decks: &decks, life: 20, format: 0 };
            start_with(&mut cx, &s, Options { autopay: false }).unwrap();
        }
        let mut dec = go(&mut g, &mut d, &mut x, None);
        while dec.kind != DecisionKind::Priority {
            let k = list(&mut g, &mut d, &mut x, &dec).iter().position(|&c| class_of(c) == class::KEEP).unwrap_or(0) as u16;
            dec = go(&mut g, &mut d, &mut x, Some((dec.tag, k)));
        }
        let (seat, hz, lz, gz) = (dec.seat, zone::hand(usize::from(dec.seat)), zone::library(usize::from(dec.seat)), zone::graveyard(usize::from(dec.seat)));
        let art_slot = {
            let (mut src, mut log) = (StoreRng, ());
            let mut env = Env::new(&mut src, &book, &mut *x);
            let mut cx = Ctx::<J, (), St, StoreRng>::new(&mut *g, &mut *d, &mut log, &mut env);
            let mv = |cx: &mut Ctx<'_, '_, J, (), St, StoreRng>, s: u16, z: u8, pos: Pos| {
                let o = Ref { slot: s, incarnation: cx.g.regions().slots[usize::from(s)].incarnation };
                let b = cx.batch().unwrap();
                cx.emit_with(&Event::zone_move(b, o.to_u32(), pack_dest(z, pos), Cause::Effect), &[]).unwrap();
            };
            let hand: Vec<u16> = (0..cx.g.regions().slots.len()).filter(|&s| cx.g.regions().slots[s].zone == hz).map(|s| s as u16).collect();
            for s in hand { mv(&mut cx, s, lz, Pos::Bottom); }
            let find = |cx: &mut Ctx<'_, '_, J, (), St, StoreRng>, cid: u16| -> u16 {
                let r = cx.g.regions();
                (0..r.slots.len()).find(|&s| r.slots[s].card == cid && r.slots[s].owner() == seat && r.slots[s].zone == lz).unwrap() as u16
            };
            let sp_s = find(&mut cx, spell_cid);
            mv(&mut cx, sp_s, hz, Pos::Top);
            let top = find(&mut cx, if mode < 2 { 3 } else { 4 });
            mv(&mut cx, top, lz, Pos::Top);
            (mode < 2).then_some(top)
        };
        for _ in 0..4 { dec = go(&mut g, &mut d, &mut x, Some((dec.tag, 0))); }
        let cast_i = list(&mut g, &mut d, &mut x, &dec).iter().position(|&c| {
            class_of(c) == class::CAST && g.slots[usize::from(gx_core::control::cast::split(arg_of(c)).0)].card == spell_cid
        }).unwrap() as u16;
        dec = go(&mut g, &mut d, &mut x, Some((dec.tag, cast_i)));
        if let Some(art) = art_slot {
            while dec.kind != DecisionKind::Choose { dec = go(&mut g, &mut d, &mut x, Some((dec.tag, 0))); }
            assert_eq!((dec.kind, dec.topic), (DecisionKind::Choose, Topic::Permanent), "{dec:?}");
            assert_eq!(list(&mut g, &mut d, &mut x, &dec), vec![legal::code(class::CHOOSE, OBJECT_BASE + u32::from(art)), legal::code(class::DONE, 0)]);
            dec = go(&mut g, &mut d, &mut x, Some((dec.tag, u16::from(mode))));
            assert_eq!((dec.kind, g.zones[usize::from(hz)].len), (DecisionKind::Priority, u16::from(mode == 0)));
            if mode == 0 { assert_eq!(g.slots[usize::from(art)].zone, gz); }
        } else {
            for _ in 0..10 {
                assert_ne!(dec.kind, DecisionKind::Choose, "{dec:?}");
                if g.zones[usize::from(zone::stack(4))].len == 0 { break; }
                dec = go(&mut g, &mut d, &mut x, Some((dec.tag, 0)));
            }
            assert_eq!((dec.kind, g.zones[usize::from(hz)].len), (DecisionKind::Priority, 0));
        }
    }
}
