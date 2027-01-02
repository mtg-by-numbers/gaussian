//! A damage source that has left is read as it last existed (CR 113.7a, 608.2h,
//! 609.7; issue 4674): every filter atom asked of a replacement's source filter
//! is either refused by name or answers the same for the source as it left as it
//! did for the source alive. A departed source's candidate has no slot, so the
//! facts only a slot gives (counters, attachment, printed kinds, this-turn
//! history, combat marks) read zero. Invented filters only.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::replace::ProgFilters;
use gx_ir::filter::{CardType, Colour, Filter, ObjRef, Prop, Relation, Supertype, Zone};
use gx_ir::keyword::Keyword;
use gx_ir::value::{Cmp, Value};
use gx_prog::filter::{self as pf, Candidate, FilterCx, sig, status};

/// The signature of a creature permanent of seat 1 that is red, 3/3, tapped.
fn sig_of(zone_bit: u32) -> u128 {
    (1u128 << 2) << sig::TYPES
        | (1u128 << 3) << sig::COLOURS
        | (1u128 << 1) << sig::CTL
        | (1u128 << 1) << sig::OWNER
        | (1u128 << zone_bit) << sig::ZONE
        | (1u128 << (sig::STATUS + status::TAPPED))
}

/// The source as it left, with the counters and the entry of this turn that `gx-core` fills in from its
/// last-known row (CR 608.2h), and as it was alive (every slot fact set).
fn pair() -> (Candidate, Candidate) {
    let left = Candidate {
        sig: sig_of(2),
        power: 3,
        toughness: 3,
        mana_value: 3,
        obj: 40,
        counters: 2,
        turn_history: pf::turn_history::ENTERED,
        ..Candidate::default()
    };
    let alive = Candidate {
        defender: 3,
        printed: 0xff,
        turn_history: 0xff,
        attached_to: 41,
        worn: 0xff,
        family: 0xff,
        blocked_by: 1,
        seat_history: 0xff,
        host: 1,
        ..left
    };
    (left, alive)
}

/// One filter of each kind of atom a damage source could name, with whether the
/// source site accepts it: an accepted atom reads the signature, the printed
/// numbers and the entry choice, all of which a departed source keeps.
fn atoms() -> Vec<(&'static str, Filter, bool)> {
    let you = Filter::Controller(Relation::You);
    let cmp = |p| Filter::Compare(p, Cmp::Ge, Value::Fixed(2));
    vec![
        ("any", Filter::Any, true),
        ("type", Filter::Type(CardType::Creature), true),
        ("artifact", Filter::Type(CardType::Artifact), true),
        ("supertype", Filter::Supertype(Supertype::Legendary), true),
        ("colour", Filter::Colour(Colour::R), true),
        ("colourless", Filter::Colourless, true),
        ("multicoloured", Filter::Multicoloured, true),
        ("controller you", you.clone(), true),
        ("controller opponent", Filter::Controller(Relation::Opponent), true),
        ("owner you", Filter::Owner(Relation::You), true),
        ("zone battlefield", Filter::Zone(Zone::Battlefield), true),
        ("zone stack", Filter::Zone(Zone::Stack), true),
        ("same object", Filter::SameObject(ObjRef::Source), true),
        ("power", cmp(Prop::Power), true),
        ("toughness", cmp(Prop::Toughness), true),
        ("mana value", cmp(Prop::ManaValue), true),
        ("subtype", Filter::Subtype("Elf".into()), true),
        ("token", Filter::Token, true),
        ("card", Filter::Card, true),
        ("permanent", Filter::Permanent, true),
        ("spell", Filter::Spell, true),
        ("keyword", Filter::Keyword(Keyword::Flying), true),
        ("commander", Filter::Commander, true),
        ("chosen colour", Filter::ChosenColour, true),
        ("chosen type", Filter::ChosenType, true),
        ("named", Filter::Named("Stand-in".into()), false),
        ("transformed", Filter::Transformed, true),
        ("not", Filter::Not(Box::new(Filter::Type(CardType::Land))), true),
        ("all of", Filter::AllOf(vec![Filter::Type(CardType::Creature), you.clone()]), true),
        ("any of", Filter::AnyOf(vec![Filter::Colour(Colour::R), Filter::Colour(Colour::G)]), true),
        // What only a slot gives: refused, never read as zero.
        ("counters", Filter::Counters { kind: gx_ir::effect::Counter::PlusOne, cmp: Cmp::Ge, value: Value::Fixed(1) }, true),
        ("attached to", Filter::AttachedTo(ObjRef::Source), false),
        ("entered this turn", Filter::EnteredThisTurn, true),
        ("dealt damage this turn", Filter::DealtDamageThisTurn, false),
        ("was dealt damage this turn", Filter::WasDealtDamageThisTurn, false),
        ("attacked this turn", Filter::AttackedThisTurn, false),
        ("dealt damage to controller", Filter::DealtDamageToControllerBySource, false),
        ("attacking player", Filter::AttackingPlayer(Relation::You), false),
        ("blocked by", Filter::BlockedBy(ObjRef::Source), false),
        ("blocking", Filter::BlockingObject(ObjRef::Source), false),
        ("source card", Filter::SameObject(ObjRef::SourceCard), false),
        ("event player", Filter::Controller(Relation::EventSubject), false),
        ("target", Filter::SameObject(ObjRef::Target(0)), false),
    ]
}

#[test]
fn every_atom_of_a_damage_source_is_refused_or_reads_a_departed_source_as_it_was() {
    let st = Subtypes::default();
    let cx = FilterCx {
        controller: 1,
        source: 9,
        ..FilterCx::default()
    };
    let (left, alive) = pair();
    let mut bad = Vec::new();
    for (name, f, accepted) in atoms() {
        let mut rows = Vec::new();
        match ProgFilters::new(&st, &mut rows).source(&f, false) {
            Ok(_) if !accepted => bad.push(format!("`{name}` compiles but is listed refused")),
            Ok(code) => {
                let Some(row) = rows.get(usize::from(code & 0x3fff)).or(rows.first()) else {
                    continue;
                };
                if pf::test(row, &left, &cx) != pf::test(row, &alive, &cx) {
                    bad.push(format!("`{name}` reads a fact only a live slot holds"));
                }
            }
            Err(why) if accepted => bad.push(format!("`{name}` is refused: {why}")),
            Err(_) => {}
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}
