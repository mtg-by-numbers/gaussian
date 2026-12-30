//! A required additional cost with a part that is not mana (CR 601.2b, 601.2h,
//! 118.3, 118.8): discard, sacrifice, fixed life payment, tapping untapped
//! permanents, and supported zone moves lower to `Casting::AdditionalCost`; a
//! part the lowering does not take keeps `shape:additional cost parts`.
//!
//! A choice, "sacrifice a creature or pay {3}{B}" (CR 118.8), lowers to one
//! `CostPart::OneOf` part (the M1P-13a lane), anywhere a cost is lowered.
//!
//! The samples are the release's own `AdditionalCost` bodies (Oracle ids
//! `1cb0610b`, `498c10c9`, `540693f3`, `d437ecc2`, `6d87415b`, `07c7e4d4`,
//! `0ee28549`, `784108b9`, `03025ec0`).

gx_alloc::install!();

use gx_front::fields;
use gx_front::json::{Value, parse};
use gx_front::lower::casting;
use gx_front::lower::index::Index;
use gx_front::ogram::{self, Release};
use gx_ir::ability::Ability;
use gx_ir::casting::Casting;
use gx_ir::cost::{CostPart, Many};
use gx_ir::effect::Destination;
use gx_ir::filter::{ObjSet, Zone};
use gx_ir::value::Value as Num;

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

fn lowered(x: &str) -> Casting {
    match casting::ability(&json(x)) {
        Some(Ok(Ability::Casting(c))) => *c,
        other => panic!("not a casting ability: {other:?}"),
    }
}

fn refusal(x: &str) -> String {
    match casting::ability(&json(x)) {
        Some(Err(e)) => e,
        other => panic!("not refused: {other:?}"),
    }
}

/// `1cb0610b` and `498c10c9`: discard a card.
const DISCARD: &str = r#"{"AdditionalCost":{"cost":{"parts":[{"Discard":{"count":{"args":1,"kind":"Constant"},"filter":{"kind":"Any"},"random":false}}]},"optional":false,"repetition":"Once"}}"#;

/// `540693f3`: sacrifice a creature.
const SACRIFICE: &str = r#"{"AdditionalCost":{"cost":{"parts":[{"Sacrifice":{"choose":{"Exactly":{"args":1,"kind":"Constant"}},"objects":{"args":{"filter":{"args":"Creature","kind":"CardType"},"kind":"Permanent","scope":{"Shared":"Battlefield"}},"kind":"Zone"}}}]},"optional":false,"repetition":"Once"}}"#;

/// CR 118.3: with no number chosen a move takes every object of its set: "exiles all cards from
/// their graveyard" is all of it, never one card, and all of a hand is refused.
#[test]
fn a_move_of_a_whole_graveyard_as_a_cost_is_all_of_it() {
    let text = r#"{"parts":[{"Move":{"destination":{"Exile":{"arrival":{"counters":[],"states":[]},"visibility":"FaceUp"}},"selections":[{"choose":null,"objects":{"args":{"filter":{"kind":"Any"},"kind":"Card","scope":{"Players":{"players":{"args":{"kind":"AbilityController"},"kind":"One"},"zone":"Graveyard"}}},"kind":"Zone"}}]}}]}"#;
    let all = gx_front::lower::ability::cost(&json(text)).expect("lowers");
    assert!(
        matches!(all.parts.as_slice(), [CostPart::MoveAll { .. }]),
        "{all:?}"
    );
    let hand = json(&text.replace("Graveyard", "Hand"));
    assert_eq!(
        gx_front::lower::ability::cost(&hand).expect_err("refused"),
        "shape:cost move all"
    );
}

/// `c82cc78b`: "sacrifice X creatures", the X announced with the spell.
const SACRIFICE_X: &str = r#"{"AdditionalCost":{"cost":{"parts":[{"Sacrifice":{"choose":{"Exactly":{"kind":"AnnouncedX"}},"objects":{"args":{"filter":{"args":"Creature","kind":"CardType"},"kind":"Permanent","scope":{"Shared":"Battlefield"}},"kind":"Zone"}}}]},"optional":false,"repetition":"Once"}}"#;

const RANDOM: &str = r#"{"AdditionalCost":{"cost":{"parts":[{"Discard":{"count":{"args":1,"kind":"Constant"},"filter":{"kind":"Any"},"random":true}}]},"optional":false,"repetition":"Once"}}"#;

const LIFE: &str = r#"{"AdditionalCost":{"cost":{"parts":[{"Life":{"args":3,"kind":"Constant"}}]},"optional":false,"repetition":"Once"}}"#;

const LIFE_WITH_MANA: &str = r#"{"AdditionalCost":{"cost":{"parts":[{"Mana":[{"Generic":1}]},{"Life":{"args":2,"kind":"Constant"}}]},"optional":false,"repetition":"Once"}}"#;

const LIFE_X: &str = r#"{"AdditionalCost":{"cost":{"parts":[{"Life":{"kind":"AnnouncedX"}}]},"optional":false,"repetition":"Once"}}"#;

/// `728d2e30`: "discard X cards", the X announced with the spell.
const DISCARD_X: &str = r#"{"AdditionalCost":{"cost":{"parts":[{"Discard":{"count":{"kind":"AnnouncedX"},"filter":{"kind":"Any"},"random":false}}]},"optional":false,"repetition":"Once"}}"#;

/// A random discard of X stays refused.
const RANDOM_X: &str = r#"{"AdditionalCost":{"cost":{"parts":[{"Discard":{"count":{"kind":"AnnouncedX"},"filter":{"kind":"Any"},"random":true}}]},"optional":false,"repetition":"Once"}}"#;

const LIFE_ZERO: &str = r#"{"AdditionalCost":{"cost":{"parts":[{"Life":{"args":0,"kind":"Constant"}}]},"optional":false,"repetition":"Once"}}"#;

const TAP_CREATURES: &str = r#"{"AdditionalCost":{"cost":{"parts":[{"ChangeTapState":{"selections":[{"choose":{"Exactly":{"args":3,"kind":"Constant"}},"objects":{"args":{"filter":{"args":[{"args":"Creature","kind":"CardType"},{"args":"White","kind":"Color"},{"args":{"args":{"kind":"AbilityController"},"kind":"One"},"kind":"ControlledBy"},{"args":{"kind":"Tapped"},"kind":"Not"}],"kind":"AllOf"},"kind":"Permanent","scope":{"Shared":"Battlefield"}},"kind":"Zone"}}],"symbol":false,"tapped":true}}]},"optional":false,"repetition":"Once"}}"#;

const TAP_ANY: &str = r#"{"AdditionalCost":{"cost":{"parts":[{"ChangeTapState":{"selections":[{"choose":"AnyNumber","objects":{"args":{"filter":{"args":[{"args":"Creature","kind":"CardType"},{"args":{"args":{"kind":"AbilityController"},"kind":"One"},"kind":"ControlledBy"},{"args":{"kind":"Tapped"},"kind":"Not"}],"kind":"AllOf"},"kind":"Permanent","scope":{"Shared":"Battlefield"}},"kind":"Zone"}}],"symbol":false,"tapped":true}}]},"optional":false,"repetition":"Once"}}"#;

const BOUNCE_LAND: &str = r#"{"AdditionalCost":{"cost":{"parts":[{"Move":{"destination":{"OwnersHand":{"counters":[],"states":[]}},"selections":[{"choose":{"Exactly":{"args":1,"kind":"Constant"}},"objects":{"args":{"filter":{"args":[{"args":"Land","kind":"CardType"},{"args":{"args":{"kind":"AbilityController"},"kind":"One"},"kind":"ControlledBy"}],"kind":"AllOf"},"kind":"Permanent","scope":{"Shared":"Battlefield"}},"kind":"Zone"}}]}}]},"optional":false,"repetition":"Once"}}"#;

const EXILE_CREATURE: &str = r#"{"AdditionalCost":{"cost":{"parts":[{"Move":{"destination":{"Exile":{"arrival":{"counters":[],"states":[]},"visibility":"FaceUp"}},"selections":[{"choose":{"Exactly":{"args":1,"kind":"Constant"}},"objects":{"args":{"filter":{"args":[{"args":"Creature","kind":"CardType"},{"args":{"args":{"kind":"AbilityController"},"kind":"One"},"kind":"ControlledBy"}],"kind":"AllOf"},"kind":"Permanent","scope":{"Shared":"Battlefield"}},"kind":"Zone"}}]}}]},"optional":false,"repetition":"Once"}}"#;

const EXILE_GY: &str = r#"{"AdditionalCost":{"cost":{"parts":[{"Move":{"destination":{"Exile":{"arrival":{"counters":[],"states":[]},"visibility":"FaceUp"}},"selections":[{"choose":{"Exactly":{"args":2,"kind":"Constant"}},"objects":{"args":{"filter":{"args":"Creature","kind":"CardType"},"kind":"Card","scope":{"Players":{"players":{"args":{"kind":"AbilityController"},"kind":"One"},"zone":"Graveyard"}}},"kind":"Zone"}}]}}]},"optional":false,"repetition":"Once"}}"#;

const EXILE_HAND: &str = r#"{"AdditionalCost":{"cost":{"parts":[{"Move":{"destination":{"Exile":{"arrival":{"counters":[],"states":[]},"visibility":"FaceUp"}},"selections":[{"choose":{"Exactly":{"args":1,"kind":"Constant"}},"objects":{"args":{"filter":{"kind":"Any"},"kind":"Card","scope":{"Players":{"players":{"args":{"kind":"AbilityController"},"kind":"One"},"zone":"Hand"}}},"kind":"Zone"}}]}}]},"optional":false,"repetition":"Once"}}"#;

const RETURN_GY: &str = r#"{"AdditionalCost":{"cost":{"parts":[{"Move":{"destination":{"OwnersHand":{"counters":[],"states":[]}},"selections":[{"choose":{"Exactly":{"args":1,"kind":"Constant"}},"objects":{"args":{"filter":{"args":"Creature","kind":"CardType"},"kind":"Card","scope":{"Players":{"players":{"args":{"kind":"AbilityController"},"kind":"One"},"zone":"Graveyard"}}},"kind":"Zone"}}]}}]},"optional":false,"repetition":"Once"}}"#;

const MOVE_SOURCE: &str = r#"{"AdditionalCost":{"cost":{"parts":[{"Move":{"destination":{"Exile":{"arrival":{"counters":[],"states":[]},"visibility":"FaceUp"}},"selections":[{"choose":null,"objects":{"args":{"kind":"Source"},"kind":"One"}}]}}]},"optional":false,"repetition":"Once"}}"#;

const MOVE_HAND_TO_HAND: &str = r#"{"AdditionalCost":{"cost":{"parts":[{"Move":{"destination":{"OwnersHand":{"counters":[],"states":[]}},"selections":[{"choose":{"Exactly":{"args":1,"kind":"Constant"}},"objects":{"args":{"filter":{"kind":"Any"},"kind":"Card","scope":{"Players":{"players":{"args":{"kind":"AbilityController"},"kind":"One"},"zone":"Hand"}}},"kind":"Zone"}}]}}]},"optional":false,"repetition":"Once"}}"#;

const MOVE_X: &str = r#"{"AdditionalCost":{"cost":{"parts":[{"Move":{"destination":{"Exile":{"arrival":{"counters":[],"states":[]},"visibility":"FaceUp"}},"selections":[{"choose":{"Exactly":{"kind":"AnnouncedX"}},"objects":{"args":{"filter":{"kind":"Any"},"kind":"Card","scope":{"Players":{"players":{"args":{"kind":"AbilityController"},"kind":"One"},"zone":"Graveyard"}}},"kind":"Zone"}}]}}]},"optional":false,"repetition":"Once"}}"#;

const MOVE_X_HAND: &str = r#"{"AdditionalCost":{"cost":{"parts":[{"Move":{"destination":{"Exile":{"arrival":{"counters":[],"states":[]},"visibility":"FaceUp"}},"selections":[{"choose":{"Exactly":{"kind":"AnnouncedX"}},"objects":{"args":{"filter":{"kind":"Any"},"kind":"Card","scope":{"Players":{"players":{"args":{"kind":"AbilityController"},"kind":"One"},"zone":"Hand"}}},"kind":"Zone"}}]}}]},"optional":false,"repetition":"Once"}}"#;

const MOVE_X_RETURN: &str = r#"{"AdditionalCost":{"cost":{"parts":[{"Move":{"destination":{"OwnersHand":{"counters":[],"states":[]}},"selections":[{"choose":{"Exactly":{"kind":"AnnouncedX"}},"objects":{"args":{"filter":{"kind":"Any"},"kind":"Card","scope":{"Players":{"players":{"args":{"kind":"AbilityController"},"kind":"One"},"zone":"Graveyard"}}},"kind":"Zone"}}]}}]},"optional":false,"repetition":"Once"}}"#;

const MOVE_X_BATTLEFIELD: &str = r#"{"AdditionalCost":{"cost":{"parts":[{"Move":{"destination":{"Exile":{"arrival":{"counters":[],"states":[]},"visibility":"FaceUp"}},"selections":[{"choose":{"Exactly":{"kind":"AnnouncedX"}},"objects":{"args":{"filter":{"args":"Creature","kind":"CardType"},"kind":"Permanent","scope":{"Shared":"Battlefield"}},"kind":"Zone"}}]}}]},"optional":false,"repetition":"Once"}}"#;

const TWO_PARTS: &str = r#"{"AdditionalCost":{"cost":{"parts":[{"Life":{"args":2,"kind":"Constant"}},{"Discard":{"count":{"args":1,"kind":"Constant"},"filter":{"kind":"Any"},"random":false}}]},"optional":false,"repetition":"Once"}}"#;

const MANA_ONLY: &str = r#"{"AdditionalCost":{"cost":{"parts":[{"Mana":[{"Generic":1}]}]},"optional":false,"repetition":"Once"}}"#;

const OPTIONAL: &str = r#"{"AdditionalCost":{"cost":{"parts":[{"Discard":{"count":{"args":1,"kind":"Constant"},"filter":{"kind":"Any"},"random":false}}]},"optional":true,"repetition":"Once"}}"#;

fn lowered_all_fields(x: &str) -> Casting {
    let v = json(x);
    let (res, ledger) = fields::armed(&v, || casting::ability(&v));
    let Some(Ok(Ability::Casting(c))) = res else {
        panic!("not a casting ability: {res:?}");
    };
    let unread = ledger.unread(&v);
    assert!(unread.is_empty(), "unread fields for {x}: {unread:?}");
    *c
}

/// CR 601.2b: a required discard of one card is the cost's own part.
#[test]
fn a_discard_additional_cost_lowers() {
    let Casting::AdditionalCost(c) = lowered(DISCARD) else {
        panic!("not an additional cost");
    };
    assert!(matches!(
        c.parts.as_slice(),
        [CostPart::Discard {
            count: 1,
            random: false,
            ..
        }]
    ));
}

#[test]
fn a_sacrifice_additional_cost_lowers() {
    let Casting::AdditionalCost(c) = lowered(SACRIFICE) else {
        panic!("not an additional cost");
    };
    assert!(matches!(
        c.parts.as_slice(),
        [CostPart::Sacrifice { count: 1, .. }]
    ));
}

/// CR 118.3, 118.8, 601.2b, 601.2h: fixed life, tap-untapped, and supported
/// zone-move required additional costs lower with zero unread fields.
#[test]
fn life_tap_and_move_additional_costs_lower_and_read_all_fields() {
    let Casting::AdditionalCost(c) = lowered_all_fields(LIFE) else {
        panic!("not an additional cost");
    };
    assert_eq!(c.parts.as_slice(), &[CostPart::PayLife(Num::Fixed(3))]);

    let Casting::AdditionalCost(c) = lowered_all_fields(LIFE_WITH_MANA) else {
        panic!("not an additional cost");
    };
    assert!(matches!(
        c.parts.as_slice(),
        [CostPart::Mana(m), CostPart::PayLife(Num::Fixed(2))] if m.generic == 1
    ));

    let Casting::AdditionalCost(c) = lowered_all_fields(TAP_CREATURES) else {
        panic!("not an additional cost");
    };
    assert!(matches!(
        c.parts.as_slice(),
        [CostPart::TapUntapped {
            count: 3,
            set: ObjSet::Zone {
                zone: Zone::Battlefield,
                players: None,
                ..
            },
        }]
    ));

    for (raw, want_zone, want_count, want_to) in [
        (BOUNCE_LAND, Zone::Battlefield, 1, Destination::Hand),
        (EXILE_CREATURE, Zone::Battlefield, 1, Destination::Exile),
        (EXILE_GY, Zone::Graveyard, 2, Destination::Exile),
        (EXILE_HAND, Zone::Hand, 1, Destination::Exile),
        (RETURN_GY, Zone::Graveyard, 1, Destination::Hand),
    ] {
        let Casting::AdditionalCost(c) = lowered_all_fields(raw) else {
            panic!("not an additional cost");
        };
        assert!(
            matches!(
                c.parts.as_slice(),
                [CostPart::Move {
                    set: ObjSet::Zone { zone, .. },
                    count,
                    to,
                }] if *zone == want_zone && *count == want_count && *to == want_to
            ),
            "unexpected parts for {raw}: {:?}",
            c.parts
        );
    }
}

/// `f43c68f1`: a card discarded at random is one part, picked by nobody (CR 701.9b).
#[test]
fn a_random_discard_lowers_to_its_part() {
    let Casting::AdditionalCost(c) = lowered(RANDOM) else {
        panic!("not an additional cost")
    };
    assert!(matches!(
        c.parts[..],
        [CostPart::Discard {
            count: 1,
            random: true,
            ..
        }]
    ));
}

/// A part the engine cannot pay while casting, an optional
/// cost, an announced-X or zero count, a source move, and two non-mana parts
/// keep their refusal by name.
#[test]
fn other_shapes_keep_the_refusal() {
    for x in [
        LIFE_ZERO,
        TAP_ANY,
        MOVE_SOURCE,
        MOVE_HAND_TO_HAND,
        TWO_PARTS,
        RANDOM_X,
        MOVE_X_HAND,
        MOVE_X_RETURN,
        MOVE_X_BATTLEFIELD,
        OPTIONAL,
    ] {
        assert_eq!(refusal(x), "shape:additional cost parts", "{x}");
    }
}

/// `afaef788`: "pay X life", the X announced with the spell (CR 107.3a, 601.2b):
/// one `PayLife` of the announced X, with or without a mana part beside it.
#[test]
fn pay_x_life_lowers_to_an_x_life_part() {
    let Casting::AdditionalCost(c) = lowered(LIFE_X) else {
        panic!("not an additional cost")
    };
    assert_eq!(c.parts, vec![CostPart::PayLife(Num::X)]);
}

#[test]
fn a_mana_only_additional_cost_is_still_mana() {
    assert!(matches!(lowered(MANA_ONLY), Casting::AdditionalMana(_)));
}

/// `d437ecc2`: sacrifice a creature or pay {3}{B}.
const CHOICE: &str = r#"{"args":{"AdditionalCost":{"cost":{"parts":[{"Choice":[{"parts":[{"Sacrifice":{"choose":{"Exactly":{"args":1,"kind":"Constant"}},"objects":{"args":{"filter":{"args":"Creature","kind":"CardType"},"kind":"Permanent","scope":{"Shared":"Battlefield"}},"kind":"Zone"}}}]},{"parts":[{"Mana":[{"Generic":3},{"Color":"Black"}]}]}]}]},"optional":false,"repetition":"Once"}},"kind":"Casting"}"#;

/// CR 601.2b, 118.8: a required cost paid one way of two is one `OneOf`
/// part whose options are a sacrifice and mana.
#[test]
fn a_choice_additional_cost_lowers_to_one_of() {
    let a = gx_front::lower::ability::ability(&json(CHOICE)).expect("lowers");
    let Ability::Casting(c) = a else {
        panic!("not a casting ability: {a:?}");
    };
    let Casting::AdditionalCost(c) = *c else {
        panic!("not an additional cost");
    };
    let [CostPart::OneOf(opts)] = c.parts.as_slice() else {
        panic!("not one choice: {:?}", c.parts);
    };
    assert!(matches!(
        (&opts[0].parts[..], &opts[1].parts[..]),
        ([CostPart::Sacrifice { count: 1, .. }], [CostPart::Mana(m)]) if m.generic == 3 && m.pips[2] == 1
    ));
}

/// A choice with fewer than two options keeps a refusal by name.
#[test]
fn a_one_option_choice_is_refused() {
    let one = r#"{"parts":[{"Choice":[{"parts":[{"Mana":[{"Generic":3}]}]}]}]}"#;
    assert_eq!(
        gx_front::lower::ability::cost(&json(one)).err().as_deref(),
        Some("shape:cost choice")
    );
}

/// CR 118.3, 118.8, 601.2b, 601.2h: real pool cards previously blocked solely
/// by `shape:additional cost parts` lower through `Index::open`, while
/// announced-X and any-number forms stay refused.
#[test]
fn release_life_tap_and_move_additional_cost_cards_lower() {
    let Some(dir) = ogram::default_dir() else {
        println!("additional_cost_parts: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = Release::open(&dir).expect("the pinned release checks");
    let ix = Index::open(&rel).expect("lowered cache index");
    for (id, needle) in [
        // Fixed life payment.
        ("6d87415b-0618-48e1-9510-320c4611ecda", "PayLife(Fixed(3))"),
        ("a9e33138-e1c0-4b69-b868-1ce8493c073d", "PayLife(Fixed(3))"),
        // The X of the spell, paid in life (CR 107.3a).
        ("025939a0-424a-41bf-8fc9-2ef9ea5485f7", "PayLife(X)"),
        // The X of the spell, paid in cards (CR 107.3a).
        ("728d2e30-2f36-4054-81db-29b01e376a82", "Announced { many: X, part: Discard"),
        ("561c68d8-b727-48d8-a832-2e42d1345fac", "Announced { many: X, part: Move"),
        ("00e36265-0cd8-4084-adf5-d1ed44f0d689", "Announced { many: X, part: Move"),
        // Tap untapped permanents.
        ("07c7e4d4-6452-437b-9f17-b0ec1fd9f702", "TapUntapped"),
        ("18ba355d-a25f-4a5d-b734-11739b0b86af", "TapUntapped"),
        ("abec56eb-7b3d-4bd8-93c7-bd7049c859c3", "TapUntapped"),
        ("dd8e9f28-39da-4336-9259-0e34358749d9", "TapUntapped"),
        ("ee2c8714-6e85-4eb5-9bd6-057b6abfb136", "TapUntapped"),
        // Move: battlefield to hand / exile, graveyard to exile.
        ("0ee28549-5909-4372-8376-34010b7b6654", "to: Hand"),
        ("1065eceb-9150-4ea4-bd6d-acaabda14e00", "to: Hand"),
        ("20393369-fdee-45ea-8584-451f38b1c002", "to: Hand"),
        ("3b6d773b-e2f7-4e74-9e77-f2e0d369a31e", "to: Hand"),
        ("ea1fc580-a640-4f49-8f29-405c2830eca8", "to: Hand"),
        ("784108b9-dc85-4344-8c71-d527c4f850c0", "to: Exile"),
        ("03025ec0-75fe-439d-b0c1-9bdb0f0ff336", "zone: Graveyard"),
        ("10fd868f-45b3-4e2f-89d9-5c0b8a92f9fe", "zone: Graveyard"),
        ("498707db-258f-423a-9ff6-9e294fce84d6", "zone: Graveyard"),
        ("51f1ceb9-2305-4a4e-b422-7dd7f8deef98", "zone: Graveyard"),
        // A counter on a creature of the caster's.
        ("367ec7c5-8c76-4af6-b941-a3a8c2ff67ff", "PutCountersOn"),
        ("464749e1-9df2-47d0-8fcd-516f566022b5", "PutCountersOn"),
        // A card at random.
        ("144d42b8-5c44-4a36-9028-75229047e56c", "random: true"),
        ("2b6d95b5-0680-43ae-9ff3-8e287a9eb837", "random: true"),
        // A card of a kind that may be shown, or a permanent of the kind controlled.
        ("1fb3b5a3-ca4b-4cbf-ab58-71c960f3efd0", "OptionalOr"),
        ("fbed6f1a-e224-413c-b13e-3555caaef02a", "OptionalOr"),
        ("46bc0aaf-987f-4c8d-b98b-50b90f97c9a3", "CantBeCountered(Some"),
    ] {
        let lowered = ix
            .lower_one(id)
            .unwrap_or_else(|e| panic!("lower_one({id}) failed: {e:?}"))
            .unwrap_or_else(|| panic!("{id} should lower"));
        let dbg = format!("{:?}", lowered.card.abilities);
        assert!(dbg.contains(needle), "{id}: expected {needle} in {dbg}");
    }
    let id = "eb23bbb0-dd12-44f1-8645-d92f46cbe8ff";
    assert!(
        ix.lower_one(id).expect("lookup ok").is_none(),
        "{id} should stay refused"
    );
}

/// `728d2e30`: "discard X cards" is one discard, X times (CR 107.3a, 701.9a).
#[test]
fn discard_x_lowers_to_a_discard_x_part() {
    let Casting::AdditionalCost(c) = lowered(DISCARD_X) else {
        panic!("not an additional cost")
    };
    assert_eq!(
        c.parts,
        vec![CostPart::times_x(CostPart::Discard {
            count: 1,
            filter: gx_ir::filter::Filter::Any,
            random: false,
        })]
    );
}

/// `561c68d8`: "exile X cards from your graveyard" is one exile, X times, of the
/// caster's graveyard (CR 107.3a, 406.2).
#[test]
fn exile_x_from_the_graveyard_lowers_to_an_exile_x_part() {
    let Casting::AdditionalCost(c) = lowered(MOVE_X) else {
        panic!("not an additional cost")
    };
    let [CostPart::Announced { many: Many::X, part }] = c.parts.as_slice() else {
        panic!("not one part of X: {:?}", c.parts)
    };
    let CostPart::Move { set, count: 1, .. } = &**part else {
        panic!("no exile: {part:?}")
    };
    assert!(matches!(
        set,
        ObjSet::Zone {
            zone: Zone::Graveyard,
            ..
        }
    ));
}

/// CR 107.3a, 602.2b: an activation cost reads the X of an exile from the graveyard as a spell's does; an
/// X discard outside an additional cost keeps its refusal.
#[test]
fn an_activation_cost_reads_an_x_exile_and_refuses_an_x_discard() {
    let cost = |part: &str| gx_front::lower::ability::cost(&json(&format!(r#"{{"parts":[{part}]}}"#)));
    let discard = r#"{"Discard":{"count":{"kind":"AnnouncedX"},"filter":{"kind":"Any"},"random":false}}"#;
    assert_eq!(cost(discard).expect_err("refused"), "shape:discard count");
    let exile = r#"{"Move":{"destination":{"Exile":{"arrival":{"counters":[],"states":[]},"visibility":"FaceUp"}},"selections":[{"choose":{"Exactly":{"kind":"AnnouncedX"}},"objects":{"args":{"filter":{"kind":"Any"},"kind":"Card","scope":{"Players":{"players":{"args":{"kind":"AbilityController"},"kind":"One"},"zone":"Graveyard"}}},"kind":"Zone"}}]}}"#;
    let read = cost(exile).expect("an exile of X cards");
    let [CostPart::Announced { many: Many::X, part }] = read.parts.as_slice() else {
        panic!("not one part of X: {:?}", read.parts)
    };
    assert!(matches!(**part, CostPart::Move { count: 1, .. }));
}

/// `c82cc78b`: "sacrifice X creatures" is one sacrifice, X times (CR 107.3a, 701.21a).
#[test]
fn sacrifice_x_lowers_to_a_sacrifice_x_part() {
    let Casting::AdditionalCost(c) = lowered(SACRIFICE_X) else {
        panic!("not an additional cost")
    };
    let [CostPart::Announced { many: Many::X, part }] = c.parts.as_slice() else {
        panic!("not one part of X: {:?}", c.parts)
    };
    assert!(matches!(**part, CostPart::Sacrifice { count: 1, .. }));
}

/// CR 601.2c, 601.2f, 118.9d: mana "for each target beyond the first" lowers
/// to `PerTarget` (including release cards), a fixed life payment too (CR 119.4),
/// while any other per-target part refuses `shape:per-target cost parts`.
#[test]
fn release_mana_per_target_costs_lower() {
    let mana_js = r#"{"AdditionalCost":{"cost":{"parts":[{"Mana":[{"Generic":2},{"Color":"White"}]}]},"optional":false,"repetition":{"TargetsBeyond":1}}}"#;
    let Casting::PerTarget { cost, beyond } = lowered(mana_js) else { panic!("PerTarget") };
    assert_eq!(beyond, 1);
    assert_eq!(
        cost.parts,
        vec![CostPart::Mana(gx_ir::cost::ManaCost { generic: 2, pips: [1, 0, 0, 0, 0, 0], ..Default::default() })]
    );
    let life_js = r#"{"AdditionalCost":{"cost":{"parts":[{"Life":{"args":3,"kind":"Constant"}}]},"optional":false,"repetition":{"TargetsBeyond":0}}}"#;
    let Casting::PerTarget { cost, beyond } = lowered(life_js) else { panic!("PerTarget") };
    assert_eq!(beyond, 0);
    assert_eq!(cost.parts, vec![CostPart::PayLife(gx_ir::value::Value::Fixed(3))]);
    let sac_js = r#"{"AdditionalCost":{"cost":{"parts":[{"Discard":{"count":1}}]},"optional":false,"repetition":{"TargetsBeyond":0}}}"#;
    assert_eq!(
        gx_front::lower::casting::ability(&json(sac_js)).expect("ok").expect_err("refused"),
        "shape:per-target cost parts"
    );
    let Some(dir) = ogram::default_dir() else {
        println!("release_mana_per_target_costs_lower: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = Release::open(&dir).expect("release opens");
    let ix = Index::open(&rel).expect("index opens");
    for id in ["925a0b9b-a1fa-4aad-89d9-e2698ac3582f", "8ac493f2-9519-44d7-b6ac-8c020ad2cede", "df032801-fccf-4bff-aa88-d01650b6c81e"] {
        let l = ix.lower_one(id).expect("ok").unwrap_or_else(|| panic!("{id} should lower"));
        assert!(format!("{:?}", l.card.abilities).contains("PerTarget"), "{id}");
    }
}
