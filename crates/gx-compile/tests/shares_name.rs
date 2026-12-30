//! "With the same name as target N" (CR 201.2a, 115.3, 608.2c): a routine set
//! whose filter holds `SharesNameWith(Target(i))` compiles to the `SHARES_NAME`
//! atom and reads the targets; any other reference refuses by name. Invented
//! cards only.

gx_alloc::install!();

use gx_compile::filter::{self, Site, Subtypes};
use gx_compile::layout;
use gx_ir::ability::Ability;
use gx_ir::card::Card;
use gx_ir::cost::ManaCost;
use gx_ir::effect::{Body, Effect, Players, Target, TargetKind};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, SetProp, SharedProp, Zone};

fn sorcery(share: Filter) -> Card {
    let set = ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::AnyOf(vec![
            Filter::AllOf(vec![
                Filter::Not(Box::new(Filter::SameObject(ObjRef::Target(0)))),
                share,
            ]),
            Filter::SameObject(ObjRef::Target(0)),
        ]),
    };
    Card {
        lights: 0,
        stickers: None,
        types: vec![CardType::Sorcery],
        supertypes: Vec::new(),
        subtypes: Vec::new(),
        cost: Some(ManaCost {
            pips: [0, 0, 1, 0, 0, 0],
            generic: 1,
            ..ManaCost::default()
        }),
        pt: None,
        abilities: vec![Ability::Spell(Body {
            targets: vec![Target {
                kind: TargetKind::Object(Zone::Battlefield),
                filter: Filter::Type(CardType::Creature),
                players: Players::All,
            }],
            effects: vec![Effect::Destroy(set)],
            ..Default::default()
        })],
        paragraphs: Vec::new(),
    }
}

#[test]
fn a_name_shared_with_a_target_compiles() {
    let row = layout::compile(
        &sorcery(Filter::SharesNameWith(ObjRef::Target(0))),
        &Subtypes::default(),
    );
    assert!(row.is_ok(), "{:?}", row.err());
}

#[test]
fn a_name_shared_with_the_source_compiles() {
    let row = layout::compile(
        &sorcery(Filter::SharesNameWith(ObjRef::Source)),
        &Subtypes::default(),
    );
    assert!(row.is_ok(), "{:?}", row.err());
}

#[test]
fn a_name_shared_with_anything_else_refuses_by_name() {
    for o in [ObjRef::SourceCard, ObjRef::Target(4)] {
        let row = layout::compile(&sorcery(Filter::SharesNameWith(o)), &Subtypes::default());
        assert_eq!(
            row.err().as_deref(),
            Some("engine:filter shares name"),
            "{o:?}"
        );
    }
}

/// CR 201.2a, 603.2: the event's object is read in a trigger only.
#[test]
fn a_name_shared_with_the_events_object_needs_a_trigger() {
    let f = Filter::SharesNameWith(ObjRef::EventSubject);
    let row = layout::compile(&sorcery(f), &Subtypes::default());
    assert_eq!(
        row.err().as_deref(),
        Some("engine:event group outside batch trigger")
    );
}

#[test]
fn a_negated_name_relation_refuses_by_name() {
    // CR 201.2c: "a different name" is false for an object with no name; the
    // atom's NE is true for one, so the negated form is not lowered.
    let row = layout::compile(
        &sorcery(Filter::Not(Box::new(Filter::SharesNameWith(
            ObjRef::Target(0),
        )))),
        &Subtypes::default(),
    );
    assert_eq!(row.err().as_deref(), Some("engine:filter different name"));
}

#[test]
fn a_colour_or_type_shared_with_a_target_compiles_and_anything_else_refuses_by_name() {
    // CR 105.2, 205.2a, 115.3: the positive form over a target is an atom.
    for p in [SharedProp::Colours, SharedProp::CardTypes, SharedProp::PermanentTypes] {
        let row = layout::compile(
            &sorcery(Filter::SharesWith(p, ObjRef::Target(0))),
            &Subtypes::default(),
        );
        assert!(row.is_ok(), "{p:?}: {:?}", row.err());
        // CR 603.2: a spell has no event to name an object.
        // CR 105.2, 608.2h: a colour may be shared with the spell itself; a type of it is not asked for.
        let row = layout::compile(
            &sorcery(Filter::SharesWith(p, ObjRef::Source)),
            &Subtypes::default(),
        );
        let why = (p != SharedProp::Colours).then_some("engine:filter shares with");
        assert_eq!(row.err().as_deref(), why, "{p:?} the source");
        for (o, why) in [
            (ObjRef::Target(4), "engine:filter shares with"),
            (ObjRef::EventSubject, "engine:event group outside batch trigger"),
        ] {
            let row = layout::compile(&sorcery(Filter::SharesWith(p, o)), &Subtypes::default());
            assert_eq!(row.err().as_deref(), Some(why), "{p:?} {o:?}");
        }
        let neg = Filter::Not(Box::new(Filter::SharesWith(p, ObjRef::Target(0))));
        let row = layout::compile(&sorcery(neg), &Subtypes::default());
        assert_eq!(row.err().as_deref(), Some("engine:filter does not share"), "{p:?}");
    }
}

#[test]
fn something_shared_with_a_set_compiles_where_it_is_asked_and_refuses_by_name_elsewhere() {
    // CR 109.3: one set a filter, read for each candidate.
    let set = |zone| {
        Box::new(ObjSet::Zone {
            zone,
            players: (zone == Zone::Graveyard).then_some(PlayerSet::One(PlayerRef::You)),
            filter: Filter::Any,
        })
    };
    let shares = |p, zone| Filter::SharesWithSet(p, set(zone));
    let refusal = |f| layout::compile(&sorcery(f), &Subtypes::default()).err();
    for p in [
        SetProp::Name,
        SetProp::Colours,
        SetProp::CardTypes,
        SetProp::CreatureTypes,
        SetProp::LandTypes,
    ] {
        assert_eq!(refusal(shares(p, Zone::Graveyard)), None, "{p:?}");
        let neg = Filter::Not(Box::new(shares(p, Zone::Battlefield)));
        assert_eq!(refusal(neg), None, "not {p:?}");
        // CR 201.2a: "another" of the set is the same question with the object left out.
        let other = Filter::SharesWithOther(p, set(Zone::Battlefield));
        assert_eq!(refusal(other), None, "another {p:?}");
    }
    assert_eq!(
        refusal(shares(SetProp::Name, Zone::Hand)).as_deref(),
        Some("engine:filter shares with a set")
    );
    let two = Filter::AllOf(vec![
        shares(SetProp::Name, Zone::Graveyard),
        shares(SetProp::Name, Zone::Battlefield),
    ]);
    assert_eq!(
        refusal(two).as_deref(),
        Some("engine:filter shares with two sets")
    );
    // To have nothing in common with any of two sets is one question; with one or the other is not.
    let none = |zone| Filter::Not(Box::new(shares(SetProp::Name, zone)));
    let both = vec![none(Zone::Graveyard), none(Zone::Battlefield)];
    let event = |f| {
        let st = Subtypes::default();
        filter::compile_with(&f, Site::TriggerSubject, &st, filter::fills::TRIGGER).err()
    };
    assert_eq!(event(Filter::AllOf(both.clone())), None);
    assert_eq!(
        event(Filter::AnyOf(both)).as_deref(),
        Some("engine:filter shares with two sets")
    );
}
