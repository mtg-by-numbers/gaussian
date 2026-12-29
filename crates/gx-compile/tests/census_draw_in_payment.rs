//! A draw that is replaced by a routine, which asks or looks at cards, can't be made while a cost is being paid:
//! the engine stops there by name (`gx-core`'s `control::replace::ran`). No compiled card leads there, for no mana
//! ability draws (CR 605.1a: one that moves a card from a library uses the stack) and no cost does. But a mana
//! ability can deal damage, and a card can have a draw or a routine follow damage (CR 605.3b, 615.5): only
//! combat damage is never dealt while a cost is paid. This fails for the first card that leads there: the
//! routine must run inside a payment first, or that card be refused by name.
//! Without the release it skips.

gx_alloc::install!();
use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_compile::replace::{ReplDef, kind, qual};
use gx_front::{lower, ogram};
use gx_ir::ability::{Ability, Limits, Repl, TriggerEvent};
use gx_ir::card::Card;
use gx_ir::continuous::Duration;
use gx_ir::cost::{Cost, CostPart};
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{CardType, Filter, ObjRef, PlayerRef, PlayerSet};
use gx_ir::shield::{BodyAct, BodyStep, BodyWhen, DamageBody, DamageClass, MadePrinted};
use gx_prog::op::Opcode;
use gx_prog::repl::body::{self, act};

/// Whether to pay `p` draws a card. Every part is named, so a new one is asked here too.
fn draws(p: &CostPart) -> bool {
    match p {
        CostPart::OneOf(costs) => costs.iter().any(|c| c.parts.iter().any(draws)),
        CostPart::Mana(_)
        | CostPart::Tap
        | CostPart::Untap
        | CostPart::Sacrifice { .. }
        | CostPart::Discard { .. }
        | CostPart::PayLife(_)
        | CostPart::RemoveCounters { .. }
        | CostPart::TapUntapped { .. }
        | CostPart::TapPower { .. }
        | CostPart::ReduceGenericEach { .. }
        | CostPart::Move { .. }
        | CostPart::ReduceGenericIf { .. }
        | CostPart::PutCountersOnSource { .. }
        | CostPart::Loyalty(_)
        | CostPart::LoyaltyX
        | CostPart::Behold(_)
        | CostPart::ManaAnyNumberOfTimes(_)
        | CostPart::DiscardHand
        | CostPart::TapX { .. }
        | CostPart::PayEnergy(_)
        | CostPart::PayEnergyAnyAmount
        | CostPart::SacrificeX { .. }
        | CostPart::ManaChosenX(_)
        | CostPart::CollectEvidence(_)
        | CostPart::Blight(_)
        | CostPart::Exert
        | CostPart::TapHost
        | CostPart::DiscardX { .. }
        | CostPart::ExileX { .. }
        | CostPart::RevealHand
        | CostPart::ManaCostOf(_)
        | CostPart::SacrificeAll { .. }
        | CostPart::PayEnergyOneOrMore
        | CostPart::ManaCounted { .. }
        | CostPart::RemoveCountersFrom { .. }
        | CostPart::RevealCards { .. } => false,
    }
}

/// Whether one of `defs` has cards drawn or a routine run for damage that a mana ability can deal.
fn follows_damage(defs: &[ReplDef], bodies: &[body::Body]) -> bool {
    let there = |d: &&ReplDef| d.kind == kind::DAMAGE_DEALT && d.qualifier != qual::COMBAT;
    defs.iter()
        .filter(there)
        .filter_map(|d| bodies.get(usize::from(body::row(d.routine)?)))
        .any(|b| {
            b.steps
                .iter()
                .any(|s| matches!(s.act, act::DRAW | act::RUN))
        })
}

/// [`follows_damage`] of what the face `r` has, and of what its spell, activated and triggered abilities make for
/// later.
fn follows_there(r: &layout::Row) -> bool {
    let mut made = (r.abilities.iter().map(|a| (&a.created, &a.created_bodies)))
        .chain(r.triggers.iter().map(|t| (&t.created, &t.created_bodies)));
    follows_damage(&r.repl, &r.repl_bodies)
        || follows_damage(&r.created, &r.created_bodies)
        || made.any(|(d, b)| follows_damage(d, b))
}

/// Damage to a player is prevented and the controller of its source draws as many cards, for the rest of the turn.
fn made(kind: DamageClass) -> Body {
    let repl = Repl::DamageBody(Box::new(DamageBody {
        sources: Filter::Any,
        objects: None,
        players: Some(PlayerSet::One(PlayerRef::You)),
        kind,
        when: BodyWhen::Always,
        prevents: true,
        steps: vec![BodyStep {
            act: BodyAct::DealerDraws,
            times: 1,
            fixed: 0,
            prevented: true,
        }],
    }));
    Body {
        effects: vec![Effect::MakePrinted(Box::new(MadePrinted {
            repl,
            on: None,
            until: Duration::EndOfTurn,
            once: false,
        }))],
        ..Body::default()
    }
}

/// An activated and a triggered ability that make such a replacement are found too.
#[test]
fn damage_that_an_ability_lets_become_a_draw_is_found() {
    let st = Subtypes::default();
    for (of, found) in [(DamageClass::Any, true), (DamageClass::Combat, false)] {
        let activated = Ability::Activated {
            cost: Cost {
                parts: vec![CostPart::Tap],
            },
            limits: Limits::default(),
            body: made(of),
        };
        let triggered = Ability::Triggered {
            event: TriggerEvent::Attacks(Filter::SameObject(ObjRef::Source)),
            body: made(of),
        };
        for ability in [activated, triggered] {
            let card = Card {
                types: vec![CardType::Creature],
                abilities: vec![ability],
                ..Card::default()
            };
            let face = layout::compile(&card, &st).expect("the ability compiles");
            assert!(face.repl.is_empty() && face.created.is_empty());
            assert_eq!(follows_there(&face), found, "{of:?}: {card:?}");
        }
    }
}

/// Damage to this permanent is prevented and the controller of its source draws as many cards: it is found for
/// any damage and for noncombat damage, not for combat damage alone.
#[test]
fn damage_that_becomes_a_draw_is_found() {
    let st = Subtypes::default();
    for (of, found) in [
        (DamageClass::Any, true),
        (DamageClass::Noncombat, true),
        (DamageClass::Combat, false),
    ] {
        let repl = Repl::DamageBody(Box::new(DamageBody {
            sources: Filter::Any,
            objects: Some(Filter::SameObject(ObjRef::Source)),
            players: None,
            kind: of,
            when: BodyWhen::Always,
            prevents: true,
            steps: vec![BodyStep {
                act: BodyAct::DealerDraws,
                times: 1,
                fixed: 0,
                prevented: true,
            }],
        }));
        let card = Card {
            types: vec![CardType::Artifact],
            abilities: vec![Ability::Replacement(repl)],
            ..Card::default()
        };
        let face = layout::compile(&card, &st).expect("the replacement compiles");
        assert_eq!(follows_there(&face), found, "{of:?}");
    }
}

#[test]
fn no_card_is_drawn_inside_a_payment() {
    let Some(dir) = ogram::default_dir() else {
        println!("census: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let run = lower::census_with_tokens_shared(&rel).expect("the faces decode");
    let st = Subtypes::default();
    let (mut mana, mut drawing, mut found) = (0, 0, Vec::new());
    for l in run.cards.iter() {
        let faces: Vec<&gx_ir::card::Card> = std::iter::once(&l.card).chain(&l.faces).collect();
        let levels: Vec<gx_compile::class::ClassBar> = l
            .levels
            .iter()
            .map(|lv| gx_compile::class::ClassBar {
                cost: lv.cost,
                first: lv.first,
            })
            .collect();
        let case = l.case.map(|m| gx_compile::case::CaseBar {
            to_solve: m.to_solve,
            solved_first: m.solved_first,
        });
        let Ok(rows) = layout::compile_lowered(&faces, l.layout, &levels, case, &st) else {
            continue;
        };
        let paid = faces
            .iter()
            .flat_map(|f| &f.abilities)
            .any(|a| matches!(a, Ability::Activated { cost, .. } if cost.parts.iter().any(draws)));
        let mut inside = paid;
        for a in rows.iter().flat_map(|r| &r.abilities) {
            let draw = a.ops.iter().any(|o| o.opcode == Opcode::Draw as u8);
            mana += usize::from(a.mana);
            drawing += usize::from(draw);
            inside |= a.mana && draw;
        }
        // What a face has, and what its spells and abilities make for later.
        inside |= rows.iter().any(follows_there);
        if inside {
            found.push(l.oracle_id.clone());
        }
    }
    println!(
        "census: mana abilities {mana}, abilities that draw {drawing}, inside a payment {found:?}"
    );
    assert!(found.is_empty(), "draws while a cost is paid: {found:?}");
    assert!(
        mana > 1000 && drawing > 100,
        "the census found {mana} and {drawing}"
    );
}
