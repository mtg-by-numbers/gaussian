//! CR 601.2f, 118.7: a spell's own reduction under a condition ("this spell costs {1} less to
//! cast if you control a Wizard") compiles to one record and one number beside it, 1 while the
//! condition holds and else 0, whose count ops stand behind the end of the spell's routine; so does
//! an alternative cost under one (CR 118.9). Another rule, or a condition that asks for more than
//! players and the objects of a zone, is refused by name. The release cards `fe1556cc` and
//! `6cf50e21` (FDN) lower to `Casting::If` and compile so. Skips, saying so, when the release is
//! absent.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_front::{lower, ogram};
use gx_ir::ability::Ability;
use gx_ir::card::Card;
use gx_ir::casting::Casting;
use gx_ir::cost::{Cost, CostPart, ManaCost};
use gx_ir::effect::Body;
use gx_ir::filter::{CardType, Filter, ObjSet, PlayerRef, PlayerSet, Relation, SetProp, Zone};
use gx_ir::flow::Cond;
use gx_ir::value::{Cmp, Value};
use gx_prog::casting::flag;
use gx_prog::spell::GENERIC;

/// The `{B}` lane of `Pips` (W U B R G C S generic).
const B: usize = 2;

fn count(filter: Filter) -> Value {
    Value::Count(Box::new(ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter,
    }))
}

fn yours(f: Filter) -> Filter {
    Filter::AllOf(vec![
        Filter::AllOf(vec![Filter::Permanent, f]),
        Filter::Controller(Relation::You),
    ])
}

fn at_least(v: Value, n: i32) -> Cond {
    Cond::Compare(v, Cmp::Ge, Value::Fixed(n))
}

fn compiled(cond: Cond, rule: Casting) -> Result<layout::Row, String> {
    let card = Card {
        types: vec![CardType::Instant],
        abilities: vec![
            Ability::Casting(Box::new(Casting::If(Box::new(cond), Box::new(rule)))),
            Ability::Spell(Body::default()),
        ],
        ..Card::default()
    };
    layout::compile(&card, &Subtypes::default())
}

fn one_less() -> Casting {
    Casting::ReduceSelf(vec![(None, 1)])
}

/// CR 601.2f: a condition of a cost does not read a set to share a colour with, whoever's
/// permanents it counts, and refuses.
#[test]
fn a_cost_condition_that_shares_a_colour_with_a_set_refuses() {
    let set = || ObjSet::Zone {
        zone: Zone::Graveyard,
        players: Some(PlayerSet::One(PlayerRef::You)),
        filter: Filter::Any,
    };
    let shares = || Filter::SharesWithSet(SetProp::Colours, Box::new(set()));
    let theirs = Filter::AllOf(vec![
        shares(),
        Filter::Zone(Zone::Battlefield),
        Filter::Controller(Relation::You),
    ]);
    for cond in [
        at_least(count(yours(shares())), 1),
        Cond::OpponentCount(theirs, Cmp::Ge, Value::Fixed(1)),
    ] {
        assert_eq!(
            compiled(cond, one_less()).err().as_deref(),
            Some("engine:conditional cast cost condition")
        );
    }
}

/// The one record of `row`, once it is seen to have one number, a condition's, whose ops are the
/// last of the routine, behind its end.
fn conditional(row: &layout::Row) -> gx_prog::casting::Casting {
    let ([rec], [(0, Value::When(_, one))], [read]) = (
        row.casting.records.as_slice(),
        row.casting.numbers.as_slice(),
        row.casting.reads.as_slice(),
    ) else {
        panic!("one record and its number: {:?}", row.casting);
    };
    assert_eq!(**one, Value::Fixed(1));
    assert!(read.from > 0 && read.from < read.to);
    // The assembler ends each routine with one more `RET`.
    assert_eq!(usize::from(read.to) + 1, row.ops.len());
    assert!(
        gx_prog::op::Instr::decode(row.ops[usize::from(read.from) - 1])
            .is_ok_and(|i| i.op == gx_prog::op::Opcode::Ret)
    );
    *rec
}

fn zone_count(zone: Zone, players: Option<PlayerSet>, filter: Filter) -> Value {
    Value::Count(Box::new(ObjSet::Zone {
        zone,
        players,
        filter,
    }))
}

/// CR 601.2f, 118.9: whatever a condition counts, its record is the plain reduction or the plain
/// alternative cost, and the condition is the number beside it.
#[test]
fn a_condition_is_a_number_beside_its_record() {
    use gx_ir::arith::History;
    let you = || PlayerSet::One(PlayerRef::You);
    let creature = || Filter::Type(CardType::Creature);
    let wizard = || Filter::Subtype("Wizard".into());
    let all = |f: Vec<Filter>| Filter::AllOf(f);
    let theirs = all(vec![
        Filter::Zone(Zone::Battlefield),
        Filter::Type(CardType::Land),
        Filter::Controller(Relation::You),
    ]);
    let no_card = zone_count(Zone::Hand, Some(you()), all(vec![Filter::Card, creature()]));
    for cond in [
        at_least(count(yours(Filter::Type(CardType::Artifact))), 2),
        at_least(count(all(vec![Filter::Permanent, creature()])), 13),
        at_least(count(yours(wizard())), 1),
        Cond::Not(Box::new(at_least(count(yours(wizard())), 1))),
        at_least(count(yours(all(vec![creature(), Filter::Attacking]))), 3),
        at_least(zone_count(Zone::Graveyard, Some(you()), creature()), 4),
        at_least(zone_count(Zone::Graveyard, None, wizard()), 1),
        at_least(zone_count(Zone::Hand, None, creature()), 1),
        Cond::Compare(no_card, Cmp::Eq, Value::Fixed(0)),
        Cond::OpponentCount(theirs, Cmp::Ge, Value::Fixed(7)),
        at_least(history(you(), History::LifeGained), 3),
        at_least(history(PlayerSet::All, History::CreaturesDied), 1),
        at_least(history(you(), History::Attacked), 1),
        Cond::OpponentHistory(History::SpellsCast, Cmp::Ge, Value::Fixed(2)),
        Cond::All(vec![at_least(count(yours(creature())), 1); 4]),
    ] {
        let row = compiled(cond.clone(), one_less()).unwrap_or_else(|e| panic!("{cond:?}: {e}"));
        let rec = conditional(&row);
        assert_eq!(rec.flags, flag::REDUCE | flag::VALUE);
        assert_eq!(rec.pips[GENERIC], 1);
        let row = compiled(cond.clone(), pay_black()).unwrap_or_else(|e| panic!("{cond:?}: {e}"));
        let rec = conditional(&row);
        assert_eq!(rec.flags, flag::ALTERNATIVE);
        assert_eq!((rec.pips[B], rec.pips[GENERIC]), (1, 0));
    }
}

/// CR 601.2a: the card being cast is on the stack as its cost is fixed, so a count of a zone off the
/// battlefield leaves it out; a battlefield count has it nowhere.
#[test]
fn a_count_of_a_zone_leaves_the_card_itself_out() {
    let you = Some(PlayerSet::One(PlayerRef::You));
    let itself = |v: Value| {
        let row = compiled(at_least(v, 1), one_less()).expect("compiles");
        format!("{:?}", row.casting.numbers).contains("SameObject(Source)")
    };
    let creature = || Filter::Type(CardType::Creature);
    assert!(itself(zone_count(Zone::Graveyard, you, creature())));
    assert!(itself(zone_count(Zone::Hand, you, creature())));
    assert!(!itself(count(yours(creature()))));
}

#[test]
fn other_shapes_are_refused_by_name() {
    let wizard = |n| at_least(count(yours(Filter::Subtype("Wizard".into()))), n);
    let refused = |k: Cond, rule: Casting| compiled(k, rule).map(|_| ()).unwrap_err();
    assert_eq!(
        refused(wizard(1), Casting::Convoke),
        "engine:conditional cast cost rule"
    );
    let why = "engine:conditional cast cost condition";
    assert_eq!(refused(wizard(0), one_less()), why);
    let target = Cond::Is(gx_ir::filter::ObjRef::Target(0), Filter::Tapped);
    let mixed = Cond::All(vec![wizard(1), target.clone()]);
    assert_eq!(refused(mixed, one_less()), why);
    assert_eq!(refused(target, pay_black()), why);
}

/// "You may pay {B} rather than pay this spell's mana cost".
fn pay_black() -> Casting {
    let b = ManaCost {
        pips: [0, 0, 1, 0, 0, 0],
        ..ManaCost::default()
    };
    Casting::AlternativeCost(Box::new(Cost {
        parts: vec![CostPart::Mana(b)],
    }))
}

#[test]
fn a_second_alternative_cost_is_refused() {
    let card = Card {
        types: vec![CardType::Sorcery],
        abilities: vec![
            Ability::Casting(Box::new(pay_black())),
            Ability::Casting(Box::new(Casting::If(
                Box::new(at_least(count(yours(Filter::Subtype("Wizard".into()))), 1)),
                Box::new(pay_black()),
            ))),
            Ability::Spell(Body::default()),
        ],
        ..Card::default()
    };
    assert_eq!(
        layout::compile(&card, &Subtypes::default())
            .err()
            .as_deref(),
        Some("engine:alternative cost")
    );
}

/// The release card `6cf50e21` (FDN): "you may pay {B} rather than pay this
/// spell's mana cost if there are thirteen or more creatures on the
/// battlefield" lowers to `Casting::If` and compiles to an alternative-cost
/// record with its condition beside it.
#[test]
fn the_release_conditional_alternative_cost_compiles() {
    let Some(dir) = ogram::default_dir() else {
        println!("cost-changes: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let cards = lower::cached_shared(&rel).expect("the faces decode");
    let l = cards
        .iter()
        .find(|l| l.oracle_id.starts_with("6cf50e21"))
        .expect("the card lowers");
    let row = layout::compile(&l.card, &Subtypes::default()).expect("compiles");
    let rec = conditional(&row);
    assert!(rec.alternative());
    assert_eq!((rec.pips[B], rec.pips[GENERIC]), (1, 0));
}

/// The release card `fe1556cc` (FDN): "costs {1} less to cast if you control
/// a Wizard" lowers to `Casting::If` and compiles to a reduction with its condition beside it.
#[test]
fn the_release_wizard_reduction_compiles() {
    let Some(dir) = ogram::default_dir() else {
        println!("cost-changes: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let cards = lower::cached_shared(&rel).expect("the faces decode");
    let l = cards
        .iter()
        .find(|l| l.oracle_id.starts_with("fe1556cc"))
        .expect("the card lowers");
    assert!(
        l.card
            .abilities
            .iter()
            .any(|a| matches!(a, Ability::Casting(c) if matches!(**c, Casting::If(..)))),
        "no conditional casting ability"
    );
    let row = layout::compile(&l.card, &Subtypes::default()).expect("compiles");
    let rec = conditional(&row);
    assert!(rec.reduces());
    assert_eq!(rec.pips[GENERIC], 1);
}

/// A reduction read from target 0 (CR 601.2c, 601.2f) on a spell with no
/// target slot is refused by name: no target would be read.
#[test]
fn a_target_reduction_without_one_target_is_refused() {
    let tapped = Filter::AllOf(vec![Filter::Type(CardType::Creature), Filter::Tapped]);
    let cond = Cond::Is(gx_ir::filter::ObjRef::Target(0), tapped);
    let e = compiled(cond, one_less()).expect_err("no target slot");
    assert_eq!(e, "engine:targets match slots");
}

/// The release card `d96141af` (FDN): "costs {3} less to cast if it targets
/// a tapped creature" compiles to a `TARGETS_MATCH` reduction of {3}
/// (CR 601.2c, 601.2f), with a second target slot too. "{3} more" is that much more always and that much less for
/// any other target, so there it has to be the only one.
#[test]
fn the_release_target_reduction_compiles() {
    let Some(dir) = ogram::default_dir() else {
        println!("cost-changes: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let cards = lower::cached_shared(&rel).expect("the faces decode");
    let l = cards
        .iter()
        .find(|l| l.oracle_id.starts_with("d96141af"))
        .expect("the card lowers");
    let row = layout::compile(&l.card, &Subtypes::default()).expect("compiles");
    let rec = row
        .casting
        .records
        .iter()
        .find(|r| r.targets_match())
        .expect("a TARGETS_MATCH record");
    assert_eq!(rec.flags, flag::REDUCE | flag::TARGETS_MATCH);
    assert_eq!(rec.pips[GENERIC], 3);
    assert!(!rec.alt.filter.is_any());
    let mut two = l.card.clone();
    for a in &mut two.abilities {
        if let Ability::Spell(b) = a {
            let t = b.targets[0].clone();
            b.targets.push(t);
        }
    }
    let of = |r: &gx_compile::layout::Row| {
        let of = r.casting.records.iter();
        of.map(|r| (r.flags, r.pips[GENERIC])).collect::<Vec<_>>()
    };
    let both = layout::compile(&two, &Subtypes::default()).expect("two target slots");
    assert_eq!(of(&both), of(&row));
    for (card, one) in [(&l.card, true), (&two, false)] {
        let mut dear = card.clone();
        for a in &mut dear.abilities {
            if let Ability::Casting(c) = a
                && let Casting::If(_, rule) = &mut **c
            {
                **rule = Casting::AdditionalMana(vec![(None, 3)]);
            }
        }
        let dear = layout::compile(&dear, &Subtypes::default());
        if one {
            let always = (flag::ADDITIONAL, 3);
            assert_eq!(of(&dear.expect("one target")), [always, of(&row)[0]]);
        } else {
            let e = dear.expect_err("one of two targets");
            assert_eq!(e, "engine:targets match slots");
        }
    }
}

fn history(p: PlayerSet, h: gx_ir::arith::History) -> Value {
    Value::Expr(Box::new(gx_ir::arith::Expr::TurnHistory(p, h)))
}

/// CR 601.2f, 500.4: a tally `act` writes only for a program that reads it stands in the
/// condition beside the record, and the card's row says that it compares it, so the program has
/// it written.
#[test]
fn a_tally_beside_a_record_is_written_for_its_program() {
    use gx_ir::arith::History;
    use gx_prog::spell::tally;
    let own = history(PlayerSet::One(PlayerRef::You), History::Descended);
    let row = compiled(at_least(own, 1), one_less()).expect("compiles");
    conditional(&row);
    assert_eq!(row.tally_clamp().of(usize::from(tally::DESCENDED)), 2);
}

/// CR 118.3, 118.9, 601.2b, 601.2f, 701.16a: `CostPart::RevealHand` and
/// zero-cards-in-hand casting conditions compile; activated `RevealHand` refuses.
#[test]
fn reveal_hand_and_zero_hand_type_compile() {
    let hand_lands = ObjSet::Zone {
        zone: Zone::Hand,
        players: Some(PlayerSet::One(PlayerRef::You)),
        filter: Filter::AllOf(vec![Filter::Card, Filter::Type(CardType::Land)]),
    };
    let no_lands = Cond::Compare(Value::Count(Box::new(hand_lands)), Cmp::Eq, Value::Fixed(0));
    let alt = Casting::AlternativeCost(Box::new(Cost {
        parts: vec![CostPart::RevealHand],
    }));
    let rec = conditional(&compiled(no_lands, alt).expect("alt"));
    assert_eq!(rec.flags, flag::ALTERNATIVE);
    assert_eq!(
        (rec.pips, rec.alt.kind),
        ([0; 8], gx_prog::spell_legs::REVEAL_HAND)
    );

    let act = Card {
        types: vec![CardType::Artifact],
        abilities: vec![Ability::Activated {
            cost: Cost {
                parts: vec![CostPart::RevealHand],
            },
            body: Body::default(),
            limits: gx_ir::ability::Limits::default(),
        }],
        ..Card::default()
    };
    assert_eq!(
        layout::compile(&act, &Subtypes::default()).err().as_deref(),
        Some("engine:cost part reveal hand")
    );

    let Some(dir) = ogram::default_dir() else {
        println!("reveal-hand-cost: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let cards = lower::cached_shared(&rel).expect("the faces decode");
    let l = cards
        .iter()
        .find(|l| l.oracle_id == "e36f4649-934d-4e8a-bd5f-39f164ea6937")
        .expect("e36f4649 lowers");
    let row = layout::compile(&l.card, &Subtypes::default()).expect("e36f4649 compiles");
    let r = conditional(&row);
    assert!(r.alternative());
    assert_eq!(
        (r.pips, r.alt.kind),
        ([0; 8], gx_prog::spell_legs::REVEAL_HAND)
    );
}
