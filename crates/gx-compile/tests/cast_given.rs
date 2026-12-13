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
    for (zone, want) in [(Zone::Hand, 2), (Zone::Graveyard, 4), (Zone::Exile, 6)] {
        let r = row(&card(zone));
        let t = &r.triggers[0].cond;
        assert_eq!((t.kind, t.value), (cond::EVENT_CAST_FROM, want), "{zone:?}");
        assert!(!r.mech.cast_from && !r.reads_cast_from(), "{zone:?}");
    }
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
