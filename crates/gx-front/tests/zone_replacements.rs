//! Where an object goes instead (`gx_front::lower::replace_dies`; CR 614.1a,
//! 614.1c, 614.12, 113.6, 401.3): "creatures your opponents control enter
//! tapped" lowers to `Repl::Entering`, "an instant or sorcery card, not a
//! token, that would be put into a graveyard from anywhere is exiled instead"
//! to `Repl::ToGraveyardInstead` and "if this would be put into a graveyard
//! from anywhere, reveal it and shuffle it into its owner's library instead"
//! to `Repl::SelfToLibraryShuffled`. The shapes are the release's own for
//! Oracle ids 55f3c721, b8ca5877, 1b09d0cf and 2d7e00b6; every other shape
//! keeps today's refusal.

gx_alloc::install!();

#[path = "named_faces/mod.rs"]
mod named_faces;

use gx_front::census::Schema;
use gx_front::ir::effect::Destination;
use gx_front::ir::filter::{CardType, Filter, KeywordFamily, Relation, Zone};
use gx_front::json::{Value, parse};
use gx_front::lower::{self, ability, replace};
use gx_front::ogram;
use gx_ir::enter::{Came, Changed, Entering};
use gx_ir::ability::{Ability, Repl};

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

/// The pinned release, or `None` when it is absent.
fn release() -> Option<ogram::Release> {
    let Some(dir) = ogram::default_dir() else {
        println!("zone_replacements: SKIP: {}", ogram::ABSENT);
        return None;
    };
    Some(ogram::Release::open(&dir).expect("the pinned release checks"))
}

/// Runs `each` over the faces whose Oracle id starts with `prefix`; false with
/// no release.
fn visit(prefix: &str, mut each: impl FnMut(&Schema, &ogram::FaceRec)) -> bool {
    let Some((schema, faces)) = named_faces::faces(release, include_str!("zone_replacements.rs")) else {
        return false;
    };
    let mut seen = 0;
    for f in faces.iter().filter(|f| f.oracle_id.starts_with(prefix)) {
        seen += 1;
        each(&schema, f);
    }
    assert!(seen > 0, "{prefix} is in the release and in this file");
    true
}

/// The replacement of face `f`: the one `Replacement` ability it lowers to,
/// by the whole-card judgement (so every kind the ability names is accepted).
fn replacement(schema: &Schema, f: &ogram::FaceRec, id: &str) -> Repl {
    let l = lower::judge(schema, f).unwrap_or_else(|r| panic!("{id}: {r:?}"));
    let found: Vec<&Repl> = l
        .card
        .abilities
        .iter()
        .filter_map(|a| match a {
            Ability::Replacement(r) => Some(r),
            _ => None,
        })
        .collect();
    let [one] = found.as_slice() else {
        panic!("{id}: one replacement, got {found:?}")
    };
    (*one).clone()
}

/// CR 614.1c, 614.12: lands you control enter untapped, a filter row of the
/// card's own, and the same body over the source itself is not this shape.
#[test]
fn your_lands_enter_untapped() {
    visit("e8d20361", |schema, f| {
        let got = replacement(schema, f, "e8d20361");
        assert!(matches!(&got, Repl::Entering(c) if c.to == Entering::Untapped && c.came == Came::Anywhere), "{got:?}");
    });
    let untapped = effect(r#"{"SetTapped":false}"#);
    let own = replacement_ability("Battlefield", &enter(SELF), &[untapped]);
    assert!(ability::ability(&own).is_err());
}

/// CR 614.1c, 614.12: opponents' creatures enter tapped.
#[test]
fn opponents_creatures_enter_tapped() {
    visit("55f3c721", |schema, f| {
        assert_eq!(
            replacement(schema, f, "55f3c721"),
            Changed::plain(Filter::AllOf(vec![
                Filter::Type(CardType::Creature),
                Filter::Controller(Relation::Opponent),
            ]), Entering::Tapped)
        );
    });
}

/// CR 614.1a: an instant or sorcery card that is not a token goes to exile
/// from any graveyard-bound move.
#[test]
fn instants_and_sorceries_go_to_exile_instead() {
    visit("b8ca5877", |schema, f| {
        assert_eq!(
            replacement(schema, f, "b8ca5877"),
            Repl::ToGraveyardInstead {
                objects: Filter::AllOf(vec![
                    Filter::AnyOf(vec![
                        Filter::Type(CardType::Instant),
                        Filter::Type(CardType::Sorcery),
                    ]),
                    Filter::Any,
                    Filter::Not(Box::new(Filter::Token)),
                ]),
                to: Destination::Exile, uncycled: false,
            }
        );
    });
}

/// CR 614.1a, 113.6, 401.3, 701.20a: revealed and shuffled into the owner's
/// library from anywhere.
#[test]
fn the_self_shuffle_lowers() {
    for id in ["1b09d0cf", "2d7e00b6"] {
        visit(id, |schema, f| {
            assert_eq!(
                replacement(schema, f, id),
                Repl::SelfToLibraryShuffled { reveal: true },
                "{id}"
            );
        });
    }
}

const CREATURE_OPP: &str = r#"{"args":[{"args":"Creature","kind":"CardType"},{"args":{"args":{"kind":"AbilityController"},"kind":"OpponentsOf"},"kind":"ControlledBy"}],"kind":"AllOf"}"#;
const SELF: &str = r#"{"args":{"kind":"Source"},"kind":"SameObject"}"#;
const REVEAL: &str = r#"{"args":{"operation":{"args":{"objects":{"args":{"kind":"Source"},"kind":"One"}},"kind":"Reveal"},"result":4294967295},"kind":"Effect"}"#;

fn effect(change: &str) -> String {
    format!(
        r#"{{"args":{{"operation":{{"args":{{"change":{change}}},"kind":"ModifyEvent"}},"result":4294967294}},"kind":"Effect"}}"#
    )
}

fn replacement_ability(active: &str, event: &str, body: &[String]) -> Value {
    json(&format!(
        r#"{{"args":{{"active":{active:?},"body":{{"instructions":[{}]}},"event":{event}}},"kind":"Replacement"}}"#,
        body.join(",")
    ))
}

fn enter(objects: &str) -> String {
    format!(r#"{{"Enter":{{"objects":{objects}}}}}"#)
}

fn to_graveyard(from: &str, objects: &str) -> String {
    format!(r#"{{"ZoneChange":{{"from":{from},"objects":{objects},"to":"Graveyard"}}}}"#)
}

/// The shapes the lane lowers, as the control: the tests below change one
/// thing each.
#[test]
fn the_control_shapes_lower() {
    let tapped = effect(r#"{"SetTapped":true}"#);
    let a = replacement_ability(
        "Battlefield",
        &enter(CREATURE_OPP),
        std::slice::from_ref(&tapped),
    );
    assert_eq!(
        ability::ability(&a).expect("lowers"),
        Ability::Replacement(Changed::plain(Filter::AllOf(vec![
            Filter::Type(CardType::Creature),
            Filter::Controller(Relation::Opponent),
        ]), Entering::Tapped))
    );
    // CR 614.1c, 614.12: "permanents enter tapped" (`Any`).
    let a = replacement_ability("Battlefield", &enter(r#"{"kind":"Any"}"#), &[tapped]);
    assert_eq!(
        ability::ability(&a).expect("lowers"),
        Ability::Replacement(Changed::plain(Filter::Any, Entering::Tapped))
    );
    let shuffle = effect(r#"{"SetDestination":"OwnersLibraryShuffled"}"#);
    let a = replacement_ability(
        "Everywhere",
        &to_graveyard("null", SELF),
        &[REVEAL.to_string(), shuffle],
    );
    assert_eq!(
        ability::ability(&a).expect("lowers"),
        Ability::Replacement(Repl::SelfToLibraryShuffled { reveal: true })
    );
}

/// Another filter, active zone, source zone, destination, body or field keeps
/// the ability's refusal.
#[test]
fn every_other_shape_keeps_its_refusal() {
    let tapped = effect(r#"{"SetTapped":true}"#);
    let shuffle = effect(r#"{"SetDestination":"OwnersLibraryShuffled"}"#);
    let exile = effect(r#"{"SetDestination":"Exile"}"#);
    let any_creature = r#"{"args":"Creature","kind":"CardType"}"#;
    let others = [
        // The source's own entry.
        replacement_ability(
            "SourceEntering",
            &enter(CREATURE_OPP),
            std::slice::from_ref(&tapped),
        ),
        // A move from a named zone, or the self move elsewhere than every zone.
        replacement_ability(
            "Everywhere",
            &to_graveyard(r#""Battlefield""#, SELF),
            &[REVEAL.to_string(), shuffle.clone()],
        ),
        replacement_ability(
            "Battlefield",
            &to_graveyard("null", SELF),
            &[REVEAL.to_string(), shuffle.clone()],
        ),
        // No reveal, a reveal of something else, or exile in the shuffle's place.
        replacement_ability("Everywhere", &to_graveyard("null", SELF), &[shuffle]),
        replacement_ability(
            "Everywhere",
            &to_graveyard("null", SELF),
            &[REVEAL.to_string(), exile.clone()],
        ),
        // Moving to a destination other than exile stays refused.
        replacement_ability(
            "Battlefield",
            &to_graveyard("null", any_creature),
            &[effect(r#"{"SetDestination":"Hand"}"#)],
        ),
    ];
    for a in &others {
        let err = ability::ability(a).expect_err("refused");
        assert!(!err.is_empty(), "{a:?}");
    }
    // General card/permanent filters going to a graveyard from anywhere lower to
    // `Repl::ToGraveyardInstead` (CR 614.1a).
    assert_eq!(
        ability::ability(&replacement_ability(
            "Battlefield",
            &to_graveyard("null", any_creature),
            &[exile],
        )),
        Ok(Ability::Replacement(Repl::ToGraveyardInstead {
            objects: Filter::Type(CardType::Creature),
            to: Destination::Exile, uncycled: false,
        }))
    );
}

/// "And it wasn't cycled" is a word of the replacement (CR 702.29a), said of any move but one from the battlefield.
#[test]
fn a_move_that_leaves_cycled_cards_out_says_so() {
    let objects = r#"{"kind":"AllOf","args":[{"kind":"HasActivatedAbility","args":"Cycling"},
        {"kind":"Not","args":{"kind":"History","args":{"event":"Cycled","window":"ThisGame"}}}]}"#;
    let of = |from: &str, objects: &str| {
        let exile = effect(r#"{"SetDestination":"Exile"}"#);
        ability::ability(&replacement_ability("Battlefield", &to_graveyard(from, objects), &[exile]))
    };
    let Ok(Ability::Replacement(Repl::ToGraveyardInstead { objects: read, uncycled, .. })) =
        of("null", objects)
    else {
        panic!("not lowered: {:?}", of("null", objects));
    };
    assert!(uncycled);
    assert_eq!(read, Filter::HasFamily(KeywordFamily::Cycling));
    assert!(of(r#""Battlefield""#, objects).is_err());
    assert!(of("null", &objects.replace("ThisGame", "ThisTurn")).is_err());
}

/// CR 614.1a, 614.6: `ReplacementEvent::Either` of an opponent-owned nontoken
/// creature dying or an opponent-owned creature card not on the battlefield
/// going to a graveyard (Oracle id ebfafabc) lowers as two replacement
/// registrations sharing one body; an `Either` where one leg refuses stays
/// refused as a whole.
#[test]
fn the_either_opponent_creature_exile_lowers() {
    visit("ebfafabc", |schema, f| {
        let l = lower::judge(schema, f).unwrap_or_else(|e| panic!("ebfafabc: {e:?}"));
        let repls: Vec<&Repl> = l
            .card
            .abilities
            .iter()
            .filter_map(|a| match a {
                Ability::Replacement(r) => Some(r),
                _ => None,
            })
            .collect();
        assert_eq!(
            repls,
            vec![
                &Repl::DiesInstead {
                    objects: Filter::AllOf(vec![
                        Filter::Type(CardType::Creature),
                        Filter::Owner(Relation::Opponent),
                        Filter::Not(Box::new(Filter::Token)),
                    ]),
                    to: Destination::Exile,
                },
                &Repl::ToGraveyardInstead {
                    objects: Filter::AllOf(vec![
                        Filter::Type(CardType::Creature),
                        Filter::Not(Box::new(Filter::Zone(Zone::Battlefield))),
                        Filter::Owner(Relation::Opponent),
                    ]),
                    to: Destination::Exile, uncycled: false,
                },
            ]
        );
    });
    // One supported leg beside one unsupported leg must refuse the whole Either.
    let exile = effect(r#"{"SetDestination":"Exile"}"#);
    let good = to_graveyard(r#""Battlefield""#, r#"{"kind":"Any"}"#);
    let bad = to_graveyard(r#""Hand""#, r#"{"args":"Creature","kind":"CardType"}"#);
    let partial = replacement_ability("Battlefield", &format!(r#"{{"Either":[{good},{bad}]}}"#), &[exile]);
    assert!(replace::abilities(&partial).is_none());
    assert!(ability::ability(&partial).is_err());
}

/// A `Discard` replacement event over `card`, by `causes`.
fn discard(card: &str, causes: &str, effect_only: bool) -> String {
    format!(
        r#"{{"Discard":{{"card":{card},"causes":{causes},"effect_only":{effect_only},"players":{{"args":{{"kind":"AbilityController"}},"kind":"One"}}}}}}"#
    )
}

const BY_OPPONENT: &str = r#"{"args":{"args":{"kind":"AbilityController"},"kind":"OpponentsOf"},"kind":"ControlledBy"}"#;

/// CR 614.1a, 701.9a, 113.6: a card that an opponent's spell or ability
/// makes its owner discard goes onto the battlefield in place of the graveyard.
#[test]
fn discard_by_an_opponent_puts_it_onto_the_battlefield() {
    let onto = effect(r#"{"SetDestination":"OwnersBattlefield"}"#);
    let a = replacement_ability("Everywhere", &discard(SELF, BY_OPPONENT, false), &[onto]);
    assert_eq!(
        ability::ability(&a).expect("lowers"),
        Ability::Replacement(Repl::SelfDiscardedInstead {
            by: Relation::Opponent,
            to: Destination::BattlefieldYours,
        })
    );
}

/// Any causer, an effect-only discard, another card, another zone or another
/// destination keeps the refusal.
#[test]
fn discard_by_any_player_refuses() {
    let onto = effect(r#"{"SetDestination":"OwnersBattlefield"}"#);
    let exile = effect(r#"{"SetDestination":"Exile"}"#);
    let counters = effect(
        r#"{"AddCounters":{"amount":{"args":2,"kind":"Constant"},"kind":{"PowerToughness":[1,1]}}}"#,
    );
    let any_cause = r#"{"kind":"Any"}"#;
    let others = [
        replacement_ability("Everywhere", &discard(SELF, any_cause, false), std::slice::from_ref(&onto)),
        replacement_ability("Everywhere", &discard(SELF, BY_OPPONENT, true), std::slice::from_ref(&onto)),
        replacement_ability(
            "Everywhere",
            &discard(r#"{"kind":"Any"}"#, BY_OPPONENT, false),
            std::slice::from_ref(&onto),
        ),
        replacement_ability("Battlefield", &discard(SELF, BY_OPPONENT, false), std::slice::from_ref(&onto)),
        replacement_ability("Everywhere", &discard(SELF, BY_OPPONENT, false), &[exile]),
        // Onto the battlefield with counters is another shape (#5771 PR 3).
        replacement_ability("Everywhere", &discard(SELF, BY_OPPONENT, false), &[onto, counters]),
    ];
    for a in &others {
        assert!(ability::ability(a).is_err(), "{a:?}");
    }
}

/// CR 614.1a, 701.20a: a card an opponent has you discard, revealed and put on top if you like. What only an effect
/// causes, and not a cost, is refused, as is a causer who is anyone, and another place.
#[test]
fn a_card_an_opponent_has_you_discard_may_go_on_top() {
    let reveal = r#"{"kind":"Effect","args":{"operation":{"kind":"Reveal","args":{"objects":{"kind":"One","args":{"kind":"Discarded"}}}},"result":1}}"#;
    let may = |place: &str| {
        let put = effect(&format!(r#"{{"SetDestination":"{place}"}}"#));
        format!(
            r#"{{"kind":"Optional","args":{{"body":{{"instructions":[{reveal},{put}]}},"decider":{{"kind":"AbilityController"}}}}}}"#
        )
    };
    let lower = |active: &str, causes: &str, only: bool, place: &str| {
        let a = replacement_ability(active, &discard("null", causes, only), &[may(place)]);
        ability::ability(&a).ok()
    };
    let top = "OwnersLibraryTop";
    assert_eq!(
        lower("Battlefield", BY_OPPONENT, false, top),
        Some(Ability::Replacement(Repl::MayDiscardOnTop { by: Relation::Opponent }))
    );
    assert_eq!(lower("Everywhere", BY_OPPONENT, false, top), None);
    assert_eq!(lower("Battlefield", r#"{"kind":"Any"}"#, false, top), None);
    assert_eq!(lower("Battlefield", BY_OPPONENT, true, top), None);
    assert_eq!(lower("Battlefield", BY_OPPONENT, false, "OwnersLibraryBottom"), None);
}

/// The pinned release's own cards of the shape lower (CR 614.1a, 701.9a):
/// the card's replacements hold the discard one. The card that also enters
/// with two +1/+1 counters keeps its refusal (#5771 PR 3).
#[test]
fn real_discard_instead_faces_lower() {
    let want = Repl::SelfDiscardedInstead {
        by: Relation::Opponent,
        to: Destination::BattlefieldYours,
    };
    visit("2c189e3b", |schema, f| {
        let lowered = lower::judge(schema, f).is_ok_and(|l| {
            l.card.abilities.iter().any(|a| matches!(a, Ability::Replacement(r) if *r == want))
        });
        assert!(!lowered, "2c189e3b: the counters are not dropped");
    });
    for id in ["18ac2282", "2441696b", "ee2ab1ab"] {
        visit(id, |schema, f| {
            let l = lower::judge(schema, f).unwrap_or_else(|r| panic!("{id}: {r:?}"));
            assert!(
                l.card
                    .abilities
                    .iter()
                    .any(|a| matches!(a, Ability::Replacement(r) if *r == want)),
                "{id}"
            );
        });
    }
}

/// CR 614.1a, 700.4: what would die goes to exile, to its owner's hand or to an end of its owner's library.
#[test]
fn what_would_die_goes_to_exile_a_hand_or_an_end_of_a_library() {
    let to = |place: &str| {
        let a = replacement_ability(
            "Battlefield",
            &to_graveyard(r#""Battlefield""#, SELF),
            &[effect(&format!(r#"{{"SetDestination":"{place}"}}"#))],
        );
        match ability::ability(&a) {
            Ok(Ability::Replacement(Repl::DiesInstead { to, .. })) => Some(to),
            _ => None,
        }
    };
    assert_eq!(to("Exile"), Some(Destination::Exile));
    assert_eq!(to("OwnersHand"), Some(Destination::Hand));
    assert_eq!(to("OwnersLibraryTop"), Some(Destination::LibraryTop));
    assert_eq!(to("OwnersLibraryBottom"), Some(Destination::LibraryBottom));
}
