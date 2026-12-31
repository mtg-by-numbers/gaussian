//! `Change::GrantAbility` (CR 613.1f, 113.10, 113.10a) of an activated
//! ability: a static or an effect that grants one compiles its row after the
//! card's own abilities, named by a layer-6 `GrantActivated` part; the row is
//! served by routine only (`Row::granted_abilities`). A granted mana ability
//! compiles the same way, a mana row (CR 605.1a). A static with no card list
//! to hold the row and a ninth ability refuse by name. Granted encore at the
//! grantee's own mana cost is a graveyard row marked granted; a printed one
//! refuses by name.
//!
//! The cards are invented IR: no card text.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::compile;
use gx_compile::statics::{Op, row};
use gx_ir::ability::{Ability, Limits};
use gx_ir::card::Card;
use gx_ir::change::Change;
use gx_ir::continuous::Continuous;
use gx_ir::cost::{Cost, CostPart};
use gx_ir::effect::{Body, Effect, Mana, Players, Recipient, Target, TargetKind};
use gx_ir::filter::{CardType, Filter, ObjSet, PlayerRef, PlayerSet, Zone};
use gx_ir::statics::{Scope, StaticAbility};
use gx_ir::value::Value;

/// "{T}: you gain 1 life", or with `mana` "{T}: add {G}".
fn tap_ability(mana: bool) -> Ability {
    let effect = if mana {
        Effect::AddMana(vec![(Mana::G, 1)])
    } else {
        Effect::GainLife(PlayerSet::One(PlayerRef::You), Value::Fixed(1))
    };
    Ability::Activated {
        cost: Cost {
            parts: vec![CostPart::Tap],
        },
        limits: Limits::default(),
        body: Body {
            targets: Vec::new(),
            effects: vec![effect],
            ..Default::default()
        },
    }
}

fn grant(a: Ability) -> Change {
    Change::GrantAbility(Box::new(a))
}

fn creatures_have(a: Ability) -> StaticAbility {
    StaticAbility {
        scope: Scope::Objects(ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            filter: Filter::Type(CardType::Creature),
        }),
        changes: vec![grant(a)],
        cond: None,
    }
}

fn creature(abilities: Vec<Ability>) -> Card {
    Card {
        types: vec![CardType::Creature],
        abilities,
        ..Card::default()
    }
}

#[test]
fn a_static_grant_with_no_card_list_refuses_by_name() {
    let s = creatures_have(tap_ability(false));
    let e = row(&s, &Subtypes::default(), &mut Vec::new()).expect_err("refused");
    assert_eq!(e, "engine:granted ability kind");
}

#[test]
fn a_static_grant_compiles_after_the_cards_own_abilities() {
    let own = tap_ability(false);
    let card = creature(vec![
        own,
        Ability::Static(creatures_have(tap_ability(false))),
    ]);
    let r = compile(&card, &Subtypes::default()).expect("compiles");
    assert_eq!(r.abilities.len(), 2);
    assert_eq!(r.granted_abilities, 1);
    assert_eq!(r.statics[0].parts[0].op, Op::GrantActivated(1));
    assert!(r.abilities[1].tap && !r.abilities[1].mana);
    // Every per-ability table lines up with the ability list.
    assert_eq!(r.effects.abilities.len(), 2);
    assert_eq!(r.tokens.abilities.len(), 2);
}

#[test]
fn an_effect_grant_compiles_onto_the_ability_list() {
    let card = Card {
        types: vec![CardType::Instant],
        abilities: vec![Ability::Spell(Body {
            targets: vec![Target {
                kind: TargetKind::Object(Zone::Battlefield),
                filter: Filter::Type(CardType::Creature),
                players: Players::All,
            }],
            effects: vec![Effect::Continuous(Continuous {
                duration: gx_ir::continuous::Duration::EndOfTurn,
                changes: vec![grant(tap_ability(false))],
                on: Recipient::Target(0),
            })],
            ..Default::default()
        })],
        ..Card::default()
    };
    let r = compile(&card, &Subtypes::default()).expect("compiles");
    assert_eq!(r.abilities.len(), 1);
    assert_eq!(r.granted_abilities, 1);
    let ops: Vec<Op> = r.effects.spell.iter().flatten().map(|p| p.op).collect();
    assert_eq!(ops, vec![Op::GrantActivated(0)]);
}

#[test]
fn a_granted_mana_ability_compiles_a_mana_row() {
    let card = creature(vec![Ability::Static(creatures_have(tap_ability(true)))]);
    let r = compile(&card, &Subtypes::default()).expect("compiles");
    assert_eq!(r.granted_abilities, 1);
    assert!(r.abilities.last().is_some_and(|a| a.mana && a.tap));
}

/// "{T}: Add one mana of any color" granted: one mana row per colour, as a
/// printed choice is (CR 605.1a, 106.1), each named by its own part.
#[test]
fn a_granted_choice_of_mana_types_is_one_row_per_type() {
    let any = Ability::Activated {
        cost: Cost {
            parts: vec![CostPart::Tap],
        },
        limits: Limits::default(),
        body: Body {
            targets: Vec::new(),
            effects: vec![Effect::AddManaChoice {
                colours: vec![Mana::W, Mana::U, Mana::B, Mana::R, Mana::G],
                amount: 1,
                identity: false,
            }],
            ..Default::default()
        },
    };
    let card = creature(vec![Ability::Static(creatures_have(any))]);
    let r = compile(&card, &Subtypes::default()).expect("compiles");
    assert_eq!(r.granted_abilities, 5);
    assert!(r.abilities.iter().all(|a| a.mana && a.tap));
    let ops: Vec<Op> = r.statics[0].parts.iter().map(|p| p.op).collect();
    assert_eq!(ops, (0..5).map(Op::GrantActivated).collect::<Vec<_>>());
}

#[test]
fn own_and_granted_abilities_past_twelve_refuse_by_name() {
    let mut abilities: Vec<Ability> = (0..12).map(|_| tap_ability(false)).collect();
    abilities.push(Ability::Static(creatures_have(tap_ability(false))));
    let e = compile(&creature(abilities), &Subtypes::default()).expect_err("refused");
    assert_eq!(e, "engine:granted abilities");
}

/// "{T}: Add one mana of any color", the printed ability and the granted one
/// both: five mana rows each (CR 605.1a).
fn any_colour(limits: Limits) -> Ability {
    Ability::Activated {
        cost: Cost {
            parts: vec![CostPart::Tap],
        },
        limits,
        body: Body {
            targets: Vec::new(),
            effects: vec![Effect::AddManaChoice {
                colours: vec![Mana::W, Mana::U, Mana::B, Mana::R, Mana::G],
                amount: 1,
                identity: false,
            }],
            ..Default::default()
        },
    }
}

/// A card that prints a choice of five mana types and grants the same five
/// holds five rows, not ten: each grant names the printed row of its colour
/// (CR 113.10a, 605.1a), and the face stays within its eight.
#[test]
fn a_grant_equal_to_a_printed_mana_row_names_that_row() {
    let card = creature(vec![
        any_colour(Limits::default()),
        Ability::Static(creatures_have(any_colour(Limits::default()))),
    ]);
    let r = compile(&card, &Subtypes::default()).expect("compiles");
    assert_eq!(r.abilities.len(), 5);
    assert_eq!(r.granted_abilities, 0);
    let ops: Vec<Op> = r.statics[0].parts.iter().map(|p| p.op).collect();
    assert_eq!(ops, (0..5).map(Op::GrantActivated).collect::<Vec<_>>());
    assert_eq!(r.effects.abilities.len(), r.abilities.len());
    assert_eq!(r.tokens.abilities.len(), r.abilities.len());
}

/// Printed rows of another kind of mana (one fixed colour) are not the
/// granted colours: the grant appends its five and names them after the printed.
#[test]
fn a_grant_unlike_the_printed_row_is_appended() {
    let card = creature(vec![
        tap_ability(true),
        Ability::Static(creatures_have(any_colour(Limits::default()))),
    ]);
    let r = compile(&card, &Subtypes::default()).expect("compiles");
    // The printed {T}: Add {G} has mana_with_prev == false while the granted
    // 5-colour {G} row has mana_with_prev == true, so all five are appended.
    assert_eq!(r.abilities.len(), 6);
    assert_eq!(r.granted_abilities, 5);
    let ops: Vec<Op> = r.statics[0].parts.iter().map(|p| p.op).collect();
    assert_eq!(ops, (1..6).map(Op::GrantActivated).collect::<Vec<_>>());
}

/// A row with a leg keeps a mark by routine id (CR 602.5b): a granted
/// once-each-turn row equal to a printed one is not shared, so the card keeps
/// both.
#[test]
fn a_granted_once_a_turn_row_is_never_shared() {
    let once = |a: Ability| match a {
        Ability::Activated { cost, mut limits, body } => {
            limits.once_each_turn = true;
            Ability::Activated { cost, limits, body }
        }
        other => other,
    };
    let card = creature(vec![
        once(tap_ability(true)),
        Ability::Static(creatures_have(once(tap_ability(true)))),
    ]);
    let r = compile(&card, &Subtypes::default()).expect("compiles");
    assert_eq!(r.abilities.len(), 2);
    assert_eq!(r.granted_abilities, 1);
    assert_eq!(r.statics[0].parts[0].op, Op::GrantActivated(1));
}

/// Encore at the mana cost of the card that has it (CR 702.141a, 118.6,
/// 613.1f, #6278): a granted one is one graveyard row marked granted, its
/// source's mana cost a leg before the exile leg, so the granting card works no
/// graveyard ability itself; a printed one has no row and refuses by name.
#[test]
fn encore_at_its_own_mana_cost_is_a_granted_graveyard_row() {
    use gx_compile::cycling::{self, GRANTED, GRAVEYARD};
    use gx_ir::filter::ObjRef;
    use gx_ir::keyword::Keyword;
    use gx_prog::spell_legs::{MANA_COST_OF_SOURCE, MOVE_SELF_EXILE};
    let encore = || {
        Ability::Keyword(Keyword::EncoreCost(Box::new(Cost {
            parts: vec![CostPart::ManaCostOf(ObjRef::Source)],
        })))
    };
    let yard = StaticAbility {
        scope: Scope::Objects(ObjSet::Zone {
            zone: Zone::Graveyard,
            players: Some(PlayerSet::One(PlayerRef::You)),
            filter: Filter::Type(CardType::Creature),
        }),
        changes: vec![grant(encore())],
        cond: None,
    };
    let st = Subtypes::default();
    let r = compile(&creature(vec![Ability::Static(yard)]), &st).expect("compiles");
    assert_eq!(r.granted_abilities, 1);
    assert_eq!(r.statics[0].parts[0].op, Op::GrantActivated(0));
    let ab = &r.abilities[0];
    assert_eq!((ab.zone, ab.cost, ab.sorcery), (GRAVEYARD | GRANTED, [0; 8], true));
    let legs: Vec<u8> = ab.legs.iter().map(|l| l.kind).collect();
    assert_eq!(legs, [MANA_COST_OF_SOURCE, MOVE_SELF_EXILE]);
    assert_eq!(cycling::hand_mask(&r.abilities), 0, "not the granting card's own");
    assert!(cycling::graveyard_any(&r.abilities));
    let printed = compile(&creature(vec![encore()]), &st);
    assert_eq!(printed.err().as_deref(), Some("engine:encore cost"));
}

/// CR 106.1, 605.3c: a split choice-of-colour mana ability (printed or granted)
/// marks every row past its first with `mana_with_prev`, while distinct printed
/// mana abilities stay unmarked.
#[test]
fn split_mana_ability_marks_mana_with_prev_only_within_one_printed_ability() {
    let st = Subtypes::default();
    let card = creature(vec![
        any_colour(Limits::default()),
        tap_ability(true),
        tap_ability(true),
    ]);
    let r = compile(&card, &st).expect("compiles");
    let marks: Vec<bool> = r.abilities.iter().map(|a| a.mana_with_prev).collect();
    assert_eq!(marks, vec![false, true, true, true, true, false, false]);

    let granter = creature(vec![Ability::Static(creatures_have(any_colour(
        Limits::default(),
    )))]);
    let r = compile(&granter, &st).expect("compiles");
    let marks: Vec<bool> = r.abilities.iter().map(|a| a.mana_with_prev).collect();
    assert_eq!(marks, vec![false, true, true, true, true]);
}

/// CR 113.10a, 605.3c: `same_row` refuses to share a printed row with a
/// granted row whose `mana_with_prev` differs, in either direction.
#[test]
fn a_grant_with_differing_mana_with_prev_is_not_shared() {
    let st = Subtypes::default();

    // (a) Printed split any-colour ([false, true, true, true, true]) + granted
    // standalone "{T}: Add {G}" (false): must append a 6th row with false.
    let card = creature(vec![
        any_colour(Limits::default()),
        Ability::Static(creatures_have(tap_ability(true))),
    ]);
    let r = compile(&card, &st).expect("compiles");
    assert_eq!(r.abilities.len(), 6);
    assert_eq!(r.granted_abilities, 1);
    assert!(!r.abilities[5].mana_with_prev);
    let ops: Vec<Op> = r.statics[0].parts.iter().map(|p| p.op).collect();
    assert_eq!(ops, vec![Op::GrantActivated(5)]);

    // (b) Two distinct printed abilities ("{T}: Add {W}" and "{T}: Add {G}",
    // both false) + granted "{T}: Add {W} or {G}" ([false, true]): shares only
    // {W} (row 0) and appends {G} (row 2) with mana_with_prev == true.
    let tap_white = Ability::Activated {
        cost: Cost {
            parts: vec![CostPart::Tap],
        },
        limits: Limits::default(),
        body: Body {
            targets: Vec::new(),
            effects: vec![Effect::AddMana(vec![(Mana::W, 1)])],
            ..Default::default()
        },
    };
    let wg_choice = Ability::Activated {
        cost: Cost {
            parts: vec![CostPart::Tap],
        },
        limits: Limits::default(),
        body: Body {
            targets: Vec::new(),
            effects: vec![Effect::AddManaChoice {
                colours: vec![Mana::W, Mana::G],
                amount: 1,
                identity: false,
            }],
            ..Default::default()
        },
    };
    let card = creature(vec![
        tap_white,
        tap_ability(true),
        Ability::Static(creatures_have(wg_choice)),
    ]);
    let r = compile(&card, &st).expect("compiles");
    assert_eq!(r.abilities.len(), 3);
    assert_eq!(r.granted_abilities, 1);
    assert!(r.abilities[2].mana_with_prev);
    let ops: Vec<Op> = r.statics[0].parts.iter().map(|p| p.op).collect();
    assert_eq!(ops, vec![Op::GrantActivated(0), Op::GrantActivated(2)]);
}
