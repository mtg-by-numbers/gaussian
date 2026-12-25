//! A trigger on a spell cast from a named zone (CR 601.2a, 603.2): the zone of a
//! cast event's spell is a condition of the event
//! (`Intervening(OnEvent(SpellCastFrom))`), the member `ObjectFilter::Cast`
//! taken out of the spell filter.

gx_alloc::install!();

use gx_front::json::{Value, parse};
use gx_front::lower::flow;
use gx_front::lower::index::Index;
use gx_front::ogram::{self, Release};
use gx_ir::ability::{Ability, TriggerEvent};
use gx_ir::effect::Effect;
use gx_ir::filter::Zone;
use gx_ir::flow::Cond;

/// Real commander: "from exile" or a land from exile, a token (an "A or B" trigger).
const EXILE_OR_LAND: &str = "d8e6294d-51cc-44ff-8bc6-b0a168e4f423";
/// Real creature: a spell its controller casts from exile, a counter on a creature.
const EXILE: &str = "ecfabd06-c059-4f3d-9e5f-587364033cac";
/// Real creature: a spell cast from a graveyard by anybody, or a card entering from one.
const GRAVEYARD: &str = "ef5c93ae-91e0-4edb-b8a3-1171a3694bb8";

fn v(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

const YOU: &str = r#"{"kind":"One","args":{"kind":"AbilityController"}}"#;

fn event(spells: &str) -> Value {
    v(&format!(
        r#"{{"Spell":{{"event":"Cast","players":{YOU},"spells":{spells}}}}}"#
    ))
}

fn cast(by: &str, from: &str) -> String {
    format!(r#"{{"kind":"Cast","args":{{"by":{by},"from":{from}}}}}"#)
}

#[test]
fn a_cast_member_of_the_spell_filter_becomes_the_event_condition() {
    let exile = cast("null", r#"{"Shared":"Exile"}"#);
    let (inner, lead) = flow::cast_zone_of_event(&event(&exile))
        .expect("a cast event")
        .expect("lowers");
    assert_eq!(
        lead,
        Some(Effect::Intervening(Cond::OnEvent(Box::new(
            Cond::SpellCastFrom(Zone::Exile)
        ))))
    );
    assert_eq!(inner, event(r#"{"kind":"Any"}"#));
    // "Was cast" at all is every cast event: no condition.
    let (_, lead) = flow::cast_zone_of_event(&event(&cast("null", "null")))
        .expect("a cast event")
        .expect("lowers");
    assert_eq!(lead, None);
    // The rest of an `AllOf` stays the spell filter.
    let all = format!(
        r#"{{"kind":"AllOf","args":[{exile},{{"args":"Creature","kind":"CardType"}}]}}"#
    );
    let (inner, lead) = flow::cast_zone_of_event(&event(&all))
        .expect("a cast event")
        .expect("lowers");
    assert!(lead.is_some());
    assert_eq!(inner, event(r#"{"args":"Creature","kind":"CardType"}"#));
    // No cast member, or no cast event: nothing to take out.
    assert!(flow::cast_zone_of_event(&event(r#"{"kind":"Any"}"#)).is_none());
    assert!(flow::cast_zone_of_event(&v(r#"{"Turn":{"point":"UpkeepBegins"}}"#)).is_none());
    // The caster is the event's players: another `by` refuses by name.
    let by = cast(YOU, "null");
    let r = flow::cast_zone_of_event(&event(&by)).expect("a cast event");
    assert_eq!(r.err(), Some("shape:cast by in a cast trigger".to_owned()));
}

/// CR 400.1, 404.1, 601.2a: the cast event carries the zone and not whose it is,
/// so a trigger on one's own graveyard or hand is the zone plus an owner test of
/// the spell; on every player's it is the zone alone; another player's refuses.
#[test]
fn a_zone_of_one_player_is_the_zone_and_an_owner_test() {
    for (zone, want) in [("Graveyard", Zone::Graveyard), ("Hand", Zone::Hand)] {
        let of = |who: &str| {
            let from = format!(r#"{{"Players":{{"players":{who},"zone":"{zone}"}}}}"#);
            flow::cast_zone_of_event(&event(&cast("null", &from))).expect("a cast event")
        };
        let lead = Some(Effect::Intervening(Cond::OnEvent(Box::new(
            Cond::SpellCastFrom(want),
        ))));
        let (inner, l) = of(YOU).expect("lowers");
        assert_eq!(l, lead);
        let owned = format!(r#"{{"args":{YOU},"kind":"OwnedBy"}}"#);
        assert_eq!(inner, event(&owned));
        let (inner, l) = of(r#"{"kind":"All"}"#).expect("lowers");
        assert_eq!((l, inner), (lead, event(r#"{"kind":"Any"}"#)));
        let opp = r#"{"kind":"Opponents","args":{"kind":"AbilityController"}}"#;
        assert_eq!(
            of(opp).err(),
            Some("shape:cast from one player's zone in a cast trigger".to_owned())
        );
    }
}

fn lowered(ix: &Index, oid: &str) -> Option<Vec<Ability>> {
    ix.lower_one(oid).expect("lower_one succeeds").map(|l| l.card.abilities)
}

#[test]
fn the_real_faces_lower() {
    let Some(dir) = ogram::default_dir() else {
        println!("cast_given: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = Release::open(&dir).expect("pinned release opens");
    let ix = Index::open(&rel).expect("lowered index opens");
    let casts = |abs: &[Ability], z: Zone| {
        abs.iter()
            .filter(|a| {
                matches!(a, Ability::Triggered { event: TriggerEvent::Cast { .. }, body }
                    if body.effects.first() == Some(&Effect::Intervening(Cond::OnEvent(
                        Box::new(Cond::SpellCastFrom(z))))))
            })
            .count()
    };
    let abs = lowered(&ix, EXILE_OR_LAND).expect("lowers");
    assert_eq!(casts(&abs, Zone::Exile), 1, "{abs:?}");
    let abs = lowered(&ix, EXILE).expect("lowers");
    assert_eq!(casts(&abs, Zone::Exile), 1, "{abs:?}");
    let abs = lowered(&ix, GRAVEYARD).expect("lowers");
    assert_eq!(casts(&abs, Zone::Graveyard), 1, "{abs:?}");
    // Real creature: triggers on an instant or sorcery with MV >= 5 cast from
    // the caster's hand (`PlayerRef::CasterOf(Candidate)`).
    let abs = lowered(&ix, "655ee0db-1913-464f-bd06-072c6bf446bd").expect("lowers");
    assert_eq!(casts(&abs, Zone::Hand), 1, "{abs:?}");
}

/// CR 601.2a, 401.1, 402.1, 108.3, 112.2: `CasterOf(Candidate)` lowers for
/// controller-only positive casts (`OwnedBy(You)` + `SpellCastFrom`), for
/// non-controller positive casts (`SpellCastFromCaster`), and for negated
/// "from anywhere other than its caster's hand" casts (`Not(SpellCastFromCaster)`).
#[test]
fn caster_of_candidate_hand_and_library_lower_positive_and_negated() {
    let caster = r#"{"kind":"One","args":{"kind":"CasterOf","args":{"kind":"Candidate"}}}"#;
    let from_hand = format!(r#"{{"Players":{{"players":{caster},"zone":"Hand"}}}}"#);
    let from_lib = format!(r#"{{"Players":{{"players":{caster},"zone":"Library"}}}}"#);

    // Controller positive hand: keeps OwnedBy(You) + SpellCastFrom(Hand).
    let (inner, lead) = flow::cast_zone_of_event(&event(&cast("null", &from_hand)))
        .expect("a cast event")
        .expect("lowers");
    assert_eq!(
        lead,
        Some(Effect::Intervening(Cond::OnEvent(Box::new(
            Cond::SpellCastFrom(Zone::Hand)
        ))))
    );
    let owned = format!(r#"{{"args":{YOU},"kind":"OwnedBy"}}"#);
    assert_eq!(inner, event(&owned));

    // Controller positive library: OwnedBy(You) + SpellCastFrom(Library).
    let (inner, lead) = flow::cast_zone_of_event(&event(&cast("null", &from_lib)))
        .expect("a cast event")
        .expect("lowers");
    assert_eq!(
        lead,
        Some(Effect::Intervening(Cond::OnEvent(Box::new(
            Cond::SpellCastFrom(Zone::Library)
        ))))
    );
    assert_eq!(inner, event(&owned));

    // Any-player positive hand: SpellCastFromCaster(Hand), no OwnedBy(You) in spell filter.
    let any_ev = v(&format!(
        r#"{{"Spell":{{"event":"Cast","players":{{"kind":"All"}},"spells":{}}}}}"#,
        cast("null", &from_hand)
    ));
    let (inner, lead) = flow::cast_zone_of_event(&any_ev)
        .expect("a cast event")
        .expect("lowers");
    assert_eq!(
        lead,
        Some(Effect::Intervening(Cond::OnEvent(Box::new(
            Cond::SpellCastFromCaster(Zone::Hand)
        ))))
    );
    assert_eq!(
        inner,
        v(r#"{"Spell":{"event":"Cast","players":{"kind":"All"},"spells":{"kind":"Any"}}}"#)
    );

    // Controller and opponent negated hand: Not(SpellCastFromCaster(Hand)), no OwnedBy(You).
    let not_hand = format!(r#"{{"kind":"Not","args":{}}}"#, cast("null", &from_hand));
    let (inner, lead) = flow::cast_zone_of_event(&event(&not_hand))
        .expect("a cast event")
        .expect("lowers");
    assert_eq!(
        lead,
        Some(Effect::Intervening(Cond::OnEvent(Box::new(Cond::Not(
            Box::new(Cond::SpellCastFromCaster(Zone::Hand))
        )))))
    );
    assert_eq!(inner, event(r#"{"kind":"Any"}"#));

    let opp_ev = v(&format!(
        r#"{{"Spell":{{"event":"Cast","players":{{"args":{{"kind":"AbilityController"}},"kind":"OpponentsOf"}},"spells":{not_hand}}}}}"#
    ));
    let (inner, lead) = flow::cast_zone_of_event(&opp_ev)
        .expect("a cast event")
        .expect("lowers");
    assert_eq!(
        lead,
        Some(Effect::Intervening(Cond::OnEvent(Box::new(Cond::Not(
            Box::new(Cond::SpellCastFromCaster(Zone::Hand))
        )))))
    );
    assert_eq!(
        inner,
        v(r#"{"Spell":{"event":"Cast","players":{"args":{"kind":"AbilityController"},"kind":"OpponentsOf"},"spells":{"kind":"Any"}}}"#)
    );

    // Negated "was cast" without a zone refuses.
    let not_any = format!(r#"{{"kind":"Not","args":{}}}"#, cast("null", "null"));
    assert_eq!(
        flow::cast_zone_of_event(&event(&not_any))
            .expect("a cast event")
            .err(),
        Some("shape:negated cast without a zone".to_owned())
    );
}
