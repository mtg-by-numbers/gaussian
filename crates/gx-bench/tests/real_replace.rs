//! The real-card program serves compiled replacement and prevention
//! definitions (D-M2, CR 614.1, 614.1a, 615.1): `Program::has_repl_defs` and
//! `Program::repl_defs` are facts of the compiled table, so a program whose
//! cards carry none pays nothing. Invented rows prove the serving without a
//! card release; with the release, the cards whose Oracle text has the two
//! M1 shapes lower and compile. Prints counts only, never a name.

gx_alloc::install!();

use gx_bench::real::RealBook;
use gx_front::ir::ability::{Ability, DamageClass, Repl};
use gx_front::ir::card::Card;
use gx_front::ir::effect::Destination;
use gx_front::ir::filter::{CardType, Filter, ObjRef, Zone};
use gx_front::lower::{self, Lowered};
use gx_front::ogram;
use gx_state::event::EventKind;
use gx_view::ce::part::Program;
use gx_view::repl_index::{ReplDef, class, filter, flags, qual, routine};

/// All combat damage to this is prevented (CR 615.1, 510.2).
fn no_combat_damage() -> Repl {
    Repl::PreventDamage {
        sources: Filter::Any,
        objects: Filter::SameObject(ObjRef::Source),
        players: None,
        kind: DamageClass::Combat,
    }
}

fn card(r: Repl) -> Lowered {
    Lowered {
        card: Card {
            types: vec![CardType::Creature],
            pt: Some((2, 2)),
            abilities: vec![Ability::Replacement(r)],
            ..Card::default()
        },
        ..Lowered::default()
    }
}

fn book(cards: &[Lowered]) -> RealBook {
    let refs: Vec<&Lowered> = cards.iter().collect();
    RealBook::of(&refs).expect("the invented cards compile")
}

/// CR 615.1, 510.2: a compiled prevention is served as the prevention row,
/// combat damage only, affected the source.
#[test]
fn prevent_combat_damage_to_self_is_served() {
    let b = book(&[card(no_combat_damage())]);
    assert!(b.has_repl_defs());
    assert_eq!(
        b.repl_defs(1, 0),
        &[ReplDef {
            kind: EventKind::DamageDealt,
            zq: 0,
            qualifier: qual::COMBAT,
            class: class::OTHER,
            flags: flags::PREVENTION,
            routine: routine::code(routine::PREVENT, routine::ALL),
            affected: filter::SELF,
            source: filter::ANY,
        }]
    );
}

/// CR 614.1a: a compiled gain-life amount is served as the modified-amount
/// row, affected the source's controller.
#[test]
fn gain_life_plus_is_served() {
    let b = book(&[card(Repl::GainLifePlus(2))]);
    assert!(b.has_repl_defs());
    assert_eq!(
        b.repl_defs(1, 0),
        &[ReplDef {
            kind: EventKind::GainLife,
            zq: 0,
            qualifier: qual::ANY,
            class: class::OTHER,
            flags: 0,
            routine: routine::code(routine::ADD, 2),
            affected: filter::YOU,
            source: filter::ANY,
        }]
    );
}

/// A program of cards with no definition answers none, so the index pays one
/// flag test per slot.
#[test]
fn a_program_without_definitions_pays_nothing() {
    let b = book(&[Lowered {
        card: Card {
            types: vec![CardType::Creature],
            pt: Some((1, 1)),
            ..Card::default()
        },
        ..Lowered::default()
    }]);
    assert!(!b.has_repl_defs());
    assert!(b.repl_defs(1, 0).is_empty());
    assert!(b.repl_defs(2, 0).is_empty());
}

/// The release's two shapes lower to the two variants and compile to rows.
/// Skips, saying so, when the card release is absent.
#[test]
fn the_release_shapes_lower_and_compile() {
    let Some(dir) = ogram::default_dir() else {
        println!("release shapes: SKIP: card release absent");
        return;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let all = lower::cached(&rel).expect("the faces decode");
    let st = gx_compile::filter::Subtypes::default();
    let (mut prevent, mut gain, mut cards) = (0, 0, 0);
    for l in &all {
        st.next_judged();
        let mut any = false;
        for a in &l.card.abilities {
            match a {
                Ability::Replacement(r) if *r == no_combat_damage() => {
                    prevent += 1;
                    any = true;
                }
                Ability::Replacement(Repl::GainLifePlus(_)) => {
                    gain += 1;
                    any = true;
                }
                _ => {}
            }
        }
        // A Class compiles with its level bars (`compile_lowered`), not alone.
        if any && l.levels.is_empty() {
            cards += 1;
            let row = gx_compile::layout::compile(&l.card, &st)
                .expect("a card with a replacement definition compiles");
            assert!(!row.repl.is_empty(), "the row carries the definition");
        }
    }
    assert!(prevent >= 1, "the release has the combat prevention shape");
    assert!(gain >= 1, "the release has the gain-life plus shape");
    let find = |id| all.iter().find(|l| l.oracle_id == id).expect("card lowers");
    let ab_book = RealBook::of(&[
        find("49984248-4800-4f46-933a-fedd970ae910"),
        find("174dfb7f-fe1e-4089-80c4-1788a9307263"),
    ])
    .expect("real ability shield cards compile");
    for r in [
        ab_book.ability(1, 0, 0).expect("ab").effect.routine,
        ab_book.trigger(2, 0, 0).expect("tr").effect.routine,
    ] {
        let d = ab_book.repl_routine(r).expect("real shield served");
        assert_eq!(
            (d.qualifier, d.source, d.affected),
            (qual::COMBAT, filter::ANY, filter::ANY)
        );
    }
    println!("release shapes: cards={cards} prevention={prevent} gain={gain}");
}

/// CR 614.1, 615.1, 602.2, 603.3, 514.2: activated and triggered combat shields
/// are served by routine id, prevent combat damage, end at cleanup, and undo on rollback.
#[test]
fn ability_and_trigger_created_shields_prevent_expire_and_rollback() {
    use gx_core::act::{self, Acted};
    use gx_core::control::leave::{Ends, shield_ends};
    use gx_core::exec::{Context, Exec, Routine, Work};
    use gx_core::replace::result::PREVENTED;
    use gx_front::ir::{
        ability::TriggerEvent, cost::Cost, effect::*, filter::*, shield::CreatedShield,
    };
    use gx_state::event::{
        Event, emit,
        emit::{DEALT_COMBAT, open_mark, rollback},
    };
    use gx_state::journal::Undo;
    use gx_state::rng::{Rng, Xoshiro256};
    use gx_state::store::n4::{Derived as Dv, N, Store as St};
    use gx_state::zone::{self, Cause, Pos, pack_dest};

    let sh = CreatedShield {
        sources: Filter::Any,
        combat_only: true,
        gain_prevented: false,
    };
    let body = Body {
        effects: vec![Effect::CreateShield(Box::new(sh))],
        ..Default::default()
    };
    let mk = |a| Lowered {
        card: Card {
            types: vec![CardType::Creature],
            pt: Some((2, 2)),
            abilities: vec![a],
            ..Card::default()
        },
        ..Lowered::default()
    };
    let to = Effect::PreventToObject(Box::new(gx_front::ir::shield::PreventToObject {
        set: ObjSet::One(ObjRef::Target(0)),
        combat_only: true,
    }));
    let by = Effect::CreateShield(Box::new(CreatedShield {
        sources: Filter::SameObject(ObjRef::Target(0)),
        combat_only: true,
        gain_prevented: false,
    }));
    let pair = Body {
        targets: vec![Target {
            kind: TargetKind::Object(Zone::Battlefield),
            filter: Filter::Type(CardType::Creature),
            players: Players::All,
        }],
        effects: vec![to, by],
        ..Default::default()
    };
    let b = book(&[
        mk(Ability::Activated {
            cost: Cost::default(),
            limits: Default::default(),
            body: body.clone(),
        }),
        mk(Ability::Triggered {
            event: TriggerEvent::BecomesBlocked(Filter::SameObject(ObjRef::Source)),
            body,
        }),
        mk(Ability::Activated {
            cost: Cost::default(),
            limits: Default::default(),
            body: pair,
        }),
    ]);
    let (ab, tr) = (b.ability(1, 0, 0).unwrap(), b.trigger(2, 0, 0).unwrap());
    let pr = b.ability(3, 0, 0).unwrap().effect.routine;
    let (d0, d1) = (b.repl_routine_at(pr, 0).unwrap(), b.repl_routine_at(pr, 1).unwrap());
    assert_eq!((d0.affected, d0.source, d1.affected, d1.source), (filter::SELF, filter::ANY, filter::ANY, filter::SELF));
    assert!(b.repl_routine_at(pr, 2).is_none());
    assert!(
        b.has_repl_routines() && b.repl_routine(1).is_none() && b.repl_routine(0x7C00).is_none()
    );

    for sp in [&ab.effect, &tr.effect] {
        let def = b.repl_routine(sp.routine).expect("served");
        assert_eq!(
            (def.kind, def.qualifier, def.flags),
            (EventKind::DamageDealt, qual::COMBAT, flags::PREVENTION)
        );

        let (mut g, mut d) = (Box::new(St::EMPTY), Box::new(Dv::ZERO));
        let mut x = Box::new(gx_state::scratch::n4::Scratch::ZERO);
        g.header.seat_fields[0] = 2;
        (g.seats[0].life, g.seats[1].life) = (20, 20);
        let (bf, st) = (
            pack_dest(zone::battlefield(N), Pos::Bottom),
            pack_dest(zone::stack(N), Pos::Top),
        );
        let mut put = |s, dest, bb| {
            emit::<Undo, (), St>(
                &mut g,
                &mut d,
                &mut (),
                &Event::zone_move(0, s, dest, Cause::Create).with_b(bb),
                &[],
            )
            .unwrap()
        };
        let (atk, src, so) = (put(0, bf, 1), put(1, bf, 1), put(2, st, 1 | (1u32 << 24)));
        (
            g.slots[so.slot as usize].stack_ability,
            g.slots[so.slot as usize].stack_source,
        ) = (sp.routine, src.to_u32());

        let snap = *g;
        let armed = gx_alloc::check::arm();
        let mark = open_mark::<Undo, (), St>(&mut *g, &()).unwrap();
        let (mut staged, mut payload) = ([Event::ZERO; 16], [0u16; 64]);
        let mut ctx = Context::seats(1, 0);
        ctx.slots[gx_prog::op::Ctx::Source as usize] = src.to_u32();
        let work = Work {
            staged: &mut staged,
            payload: &mut payload,
            derive: gx_view::derive::PullCx::new(&b, &mut *x),
        };
        Exec::new(ctx, work)
            .run::<Undo, (), St, Rng>(
                &mut g,
                &mut d,
                &mut (),
                &mut Rng::new(Xoshiro256::from_seed(1)),
                &Routine {
                    ops: sp.ops,
                    consts: sp.consts,
                },
                100,
            )
            .unwrap();
        assert_eq!(g.shields[0].rider, sp.routine);

        let combat = Event::new(EventKind::DamageDealt, 0)
            .with_a(atk.to_u32())
            .with_b(1)
            .with_c(4)
            .with_flags(DEALT_COMBAT);
        let nonc = Event::new(EventKind::DamageDealt, 0)
            .with_a(atk.to_u32())
            .with_b(1)
            .with_c(3);
        let mut pcx = gx_view::derive::PullCx::new(&b, &mut *x);
        let hit = |g: &mut St, d: &mut Dv, pcx: &mut gx_view::derive::PullCx<'_>, e: &[Event]| {
            let out = act::act::<Undo, (), St>(g, d, &mut (), pcx, e, &[], &[]).unwrap();
            (out, g.seats[1].life)
        };
        assert!(
            matches!(hit(&mut g, &mut d, &mut pcx, &[combat]), (Acted::Done { result: r, .. }, 20) if r & PREVENTED != 0)
        );
        assert!(
            matches!(hit(&mut g, &mut d, &mut pcx, &[nonc]), (Acted::Done { result: r, .. }, 17) if r & PREVENTED == 0)
        );

        let (mut ends, mut n) = ([Event::ZERO; 8], 0);
        shield_ends(&*g, Ends::Cleanup, |ev| {
            ends[n] = ev;
            n += 1;
            Ok(())
        })
        .unwrap();
        assert_eq!(n, 1);
        hit(&mut g, &mut d, &mut pcx, &ends[..n]);
        assert!(
            matches!(hit(&mut g, &mut d, &mut pcx, &[combat]), (Acted::Done { result: r, .. }, 13) if r & PREVENTED == 0)
        );

        rollback::<Undo, (), St>(&mut g, &mut d, &mut (), mark, &mut [Event::ZERO; 4], &[])
            .unwrap();
        assert_eq!(armed.disarm(), 0);
        assert!(*g == snap);
    }
}

/// CR 121.2a: only a replacement of a whole instruction to draw makes a draw ask before its first card
/// (`Program::has_whole_draws`); one of each single draw doesn't.
#[test]
fn only_a_replaced_instruction_to_draw_is_asked_about_before_the_first_card() {
    use gx_front::ir::ability::{DrawnInstead, Replaced};
    use gx_front::ir::effect::{Body, Effect};
    use gx_front::ir::filter::{PlayerRef, PlayerSet};
    let you = PlayerSet::One(PlayerRef::You);
    let whole = Repl::TextInstead(
        Replaced::Draws(you, 1),
        Box::new(Body {
            effects: vec![Effect::Draw(you, gx_front::ir::value::Value::Fixed(1))],
            ..Default::default()
        }),
    );
    let each = Repl::DrawInstead {
        players: you,
        later: false,
        instead: DrawnInstead::Draw(2),
        optional: false,
    };
    assert!(book(&[card(whole)]).has_whole_draws());
    assert!(!book(&[card(each)]).has_whole_draws());
}

/// CR 614.17b, 614.1a: a card that is exiled instead of dying, and one that says what can't enter, forbid no move out of a zone, so the costs of their game ask nothing before they take an object (`Program::has_cant_move`). No card of the
/// bench decks forbids one either.
#[test]
fn a_program_that_only_redirects_moves_forbids_none() {
    let b = book(&[
        card(Repl::DiesInstead {
            objects: Filter::SameObject(ObjRef::Source),
            to: Destination::Exile,
        }),
        card(Repl::CantEnter {
            cards: Filter::Type(CardType::Creature),
            from: Some(Zone::Graveyard),
        }),
    ]);
    assert!([1, 2].iter().all(|&c| b.repl_defs(c, 0)[0].kind == EventKind::ZoneMove));
    assert!(!b.has_cant_move());
    assert!(b.has_cant_enter());
    let Ok(real) = gx_bench::real_cmdr::load_fixed() else {
        println!("bench decks: SKIP: {}", ogram::ABSENT);
        return;
    };
    assert!(!real.book.has_cant_move() && !real.book.has_cant_enter());
    assert!(!real.book.has_whole_draws());
}
