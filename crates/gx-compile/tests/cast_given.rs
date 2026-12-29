//! A trigger on a spell cast from a named zone (CR 601.2a, 603.2): the row tests
//! `cond::EVENT_CAST_FROM`, the zone the cast event carries, when the spell is
//! cast and never as the ability resolves; no fact is kept for the spell.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::{self, compile};
use gx_front::lower::index::Index;
use gx_front::ogram::{self, Release};
use gx_ir::ability::{Ability, TriggerEvent};
use gx_ir::card::Card;
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{CardType, Filter, PlayerRef, PlayerSet, Zone};
use gx_ir::flow::Cond;
use gx_prog::spell::cond;

fn card(zone: Zone) -> Card {
    Card {
        types: vec![CardType::Creature],
        abilities: vec![Ability::Triggered {
            event: TriggerEvent::Cast {
                players: PlayerSet::All,
                spells: Filter::Any,
            },
            body: Body {
                effects: vec![
                    Effect::Intervening(Cond::OnEvent(Box::new(Cond::SpellCastFrom(zone)))),
                    Effect::GainLife(PlayerSet::One(PlayerRef::You), gx_ir::value::Value::Fixed(1)),
                ],
                ..Default::default()
            },
        }],
        ..Card::default()
    }
}

fn row(c: &Card) -> layout::Row {
    compile(c, &Subtypes::default()).expect("compiles")
}

/// The row's test holds the zone code + 1; the face asks for no fact, and the
/// routine holds no re-test.
#[test]
fn the_row_tests_the_zone_the_event_carries() {
    for (zone, want) in [
        (Zone::Library, 1),
        (Zone::Hand, 2),
        (Zone::Graveyard, 4),
        (Zone::Exile, 6),
    ] {
        let r = row(&card(zone));
        let t = &r.triggers[0].cond;
        assert_eq!(
            (t.kind, t.cmp, t.value),
            (cond::EVENT_CAST_FROM, gx_prog::filter::cmp::EQ, want),
            "{zone:?}"
        );
        assert!(!r.mech.cast_from && !r.reads_cast_from(), "{zone:?}");
    }
}

/// CR 601.2a, 603.2, 108.3: `SpellCastFromCaster` sets `EVENT_CAST_CASTER_OWNS`
/// on `cond::EVENT_CAST_FROM`, and `Cond::Not` sets `cmp::NE`.
#[test]
fn caster_owned_and_negated_event_cast_rows_encode_flags_and_cmp() {
    let make = |c: Cond| Card {
        types: vec![CardType::Creature],
        abilities: vec![Ability::Triggered {
            event: TriggerEvent::Cast {
                players: PlayerSet::All,
                spells: Filter::Any,
            },
            body: Body {
                effects: vec![
                    Effect::Intervening(Cond::OnEvent(Box::new(c))),
                    Effect::GainLife(
                        PlayerSet::One(PlayerRef::You),
                        gx_ir::value::Value::Fixed(1),
                    ),
                ],
                ..Default::default()
            },
        }],
        ..Card::default()
    };
    let pos = row(&make(Cond::SpellCastFromCaster(Zone::Hand))).triggers[0].cond;
    assert_eq!(
        (pos.kind, pos.cmp, pos.value),
        (
            cond::EVENT_CAST_FROM,
            gx_prog::filter::cmp::EQ,
            2 | cond::EVENT_CAST_CASTER_OWNS
        )
    );
    let neg = row(&make(Cond::Not(Box::new(Cond::SpellCastFromCaster(
        Zone::Hand,
    )))))
    .triggers[0]
        .cond;
    assert_eq!(
        (neg.kind, neg.cmp, neg.value),
        (
            cond::EVENT_CAST_FROM,
            gx_prog::filter::cmp::NE,
            2 | cond::EVENT_CAST_CASTER_OWNS
        )
    );
    let neg_exile = row(&make(Cond::Not(Box::new(Cond::SpellCastFrom(Zone::Exile))))).triggers[0]
        .cond;
    assert_eq!(
        (neg_exile.kind, neg_exile.cmp, neg_exile.value),
        (cond::EVENT_CAST_FROM, gx_prog::filter::cmp::NE, 6)
    );
}

/// CR 404.1, 108.3: "from your graveyard" is the zone plus an owner test of the
/// spell, and the owner test reaches the row's filter on the event's object.
#[test]
fn an_owner_test_of_the_spell_reaches_the_row_filter() {
    let mut c = card(Zone::Graveyard);
    let any = row(&c).triggers[0].filter;
    let Ability::Triggered { event: TriggerEvent::Cast { spells, .. }, .. } = &mut c.abilities[0]
    else {
        unreachable!("the card's one ability is a cast trigger");
    };
    *spells = Filter::Owner(gx_ir::filter::Relation::You);
    let owned = row(&c).triggers[0].filter;
    assert_ne!(any, owned);
}

#[test]
fn the_real_faces_compile() {
    let Some(dir) = ogram::default_dir() else {
        println!("cast_given: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = Release::open(&dir).expect("pinned release opens");
    let ix = Index::open(&rel).expect("lowered index opens");
    for (oid, n) in [
        ("d8e6294d-51cc-44ff-8bc6-b0a168e4f423", 1),
        ("ecfabd06-c059-4f3d-9e5f-587364033cac", 1),
        ("ef5c93ae-91e0-4edb-b8a3-1171a3694bb8", 1),
        // Cascade given to the spells its controller casts from hand (#4664):
        // one cast trigger per instance, each testing the zone.
        ("ec726c54-987b-48ed-8ffa-ec73a5e35333", 2),
        ("9ceac4c6-e62e-4445-852c-b2c621e4a83b", 1),
        ("2cbccc46-bdef-4dfb-90a4-0278c5c8488a", 1),
        // From anywhere: no zone to test.
        ("eca32dcd-6845-433e-a631-ed1f0ee78f25", 0),
        // Cascade and storm granted by a static over the stack's spells: a given cast row.
        ("55e4d4b2-1bd8-4c29-a21a-c014a974b715", 0),
        ("1b3d7411-7a25-4353-83c0-d09525a4fa08", 0),
        ("258f5045-3aa7-4b95-a15f-3172577294a8", 0),
        // Real creatures casting from anywhere other than their caster's hand (#7326).
        ("23f86ee2-b1e3-45c2-bfd5-044919033922", 1),
        ("292aafef-8945-4827-90b2-1dd9764e517b", 1),
        ("3778e06c-62c7-4b8f-90ff-b2fc2d2e213c", 1),
        ("52925539-423a-42ec-91b9-0d39e7df565c", 1),
        ("7986908d-8af2-465a-8597-26e92ca2f1c9", 1),
        ("89505f24-6c96-4062-8171-1851f7e7395b", 1),
        ("8fb39f48-10a1-4d9c-870a-eeda070bf12b", 1),
        ("95e66851-7aff-4559-91b4-6b8a95c6e1f8", 1),
        ("afacc200-16ff-40f3-9d43-268438131d24", 1),
        ("b32484ee-c7d8-472d-818f-2c37783d028a", 1),
        ("e4275202-4960-4cde-b941-27be8163ad6e", 1),
    ] {
        let l = ix.lower_one(oid).expect("lower_one").expect("lowers");
        let r = match compile(&l.card, &Subtypes::default()) {
            Ok(r) => r,
            // Its other alternative is a land entering from exile, a zone change
            // the program has no event for (not this slice): the cast arm lowers.
            Err(e) if oid.starts_with("d8e6294d") => {
                assert_eq!(e, "engine:zone change trigger");
                continue;
            }
            Err(e) => panic!("{oid}: {e}"),
        };
        let tests = r
            .triggers
            .iter()
            .filter(|t| t.cond.kind == cond::EVENT_CAST_FROM)
            .count();
        assert_eq!(tests, n, "{oid}");
    }
}

/// An ability a permanent gives to the spells cast is a cast row marked
/// `SPELL_SOURCE`, so its source is the spell (CR 113.7); a plain cast row is
/// not.
#[test]
fn a_given_cast_row_names_the_spell_as_its_source() {
    let mut given = card(Zone::Hand);
    let Ability::Triggered { event, .. } = &mut given.abilities[0] else {
        unreachable!()
    };
    let TriggerEvent::Cast { players, spells } = event.clone() else {
        unreachable!()
    };
    *event = TriggerEvent::CastGiven { players, spells };
    let bit = gx_prog::spell::this::SPELL_SOURCE;
    assert_eq!(row(&given).triggers[0].this & bit, bit);
    assert_eq!(row(&card(Zone::Hand)).triggers[0].this & bit, 0);
}

/// CR 601.2a, 601.2f: "spells you cast from your graveyard cost {1} less" is a cost
/// modifier whose spell filter tests the zone the spell is cast from; the filter reads
/// it, and no other site compiles the zone atom (it is filled only as a cost is set).
#[test]
fn a_cost_modifier_over_spells_cast_from_a_zone_reads_the_cast_zone() {
    use gx_ir::costred::{CostMod, Scale, Who};
    use gx_ir::filter::Relation;
    let yard = Filter::AllOf(vec![
        Filter::CastFrom(Zone::Graveyard),
        Filter::Owner(Relation::You),
    ]);
    let c = Card {
        types: vec![CardType::Creature],
        abilities: vec![Ability::CostMod(Box::new(CostMod {
            of: gx_ir::costred::Priced::Spells,
            who: Who::You,
            spells: yard.clone(),
            pips: vec![(None, 1)],
            increase: false,
            scale: Scale::Fixed,
            coloured_only: false,
            cond: None,
        }))],
        ..Card::default()
    };
    let r = row(&c);
    let f = &r.cost_mods.mods[0].filter;
    assert!(f.reads_cast_from());
    assert!(!r.reads_cast_from());
    // The same filter as a trigger's spell filter has no zone to read.
    let mut t = card(Zone::Graveyard);
    let Ability::Triggered { event: TriggerEvent::Cast { spells, .. }, .. } = &mut t.abilities[0]
    else {
        unreachable!()
    };
    *spells = yard;
    assert_eq!(
        compile(&t, &Subtypes::default()).err().as_deref(),
        Some("engine:cast from filter site")
    );
}
