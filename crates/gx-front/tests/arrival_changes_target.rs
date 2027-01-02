//! A target put onto the battlefield with its arrival changed lowers to the plain put and an
//! effect with no end on what arrives, as it enters (CR 400.7, 608.2c, 611.2e, 613.1d): the changes are
//! read from the arrival, never dropped, and the put's own effect index is the one they name.

gx_alloc::install!();

use gx_front::lower;
use gx_front::ogram::{self, Release};

/// A sorcery that returns up to X targets and, when X is large, makes them 4/4 creatures.
const X_TARGETS: &str = "fdfac093-a5c0-47b4-9052-e0af517d83cf";
/// An ability that returns one target and adds a creature type to it.
const ONE_TARGET: &str = "301d1d8e-d3fc-4010-8b29-4724fa0b31cd";
/// An instant that puts a set of cards onto the battlefield as artifacts and nothing else.
const GROUP: &str = "4d891515-39da-492e-ac19-1aa524245449";
/// Every card with permanents that enter as its text says they are, or with counters of two kinds.
const ENTER_CHANGED: &[&str] = &[
    "08c59e5e-d01c-49b7-a812-8ea75e9e945d",
    "0db3b29e-e21c-4240-8e5e-959ba6bcf706",
    "0e13c283-f462-441f-a8a5-0c75a59ff1d9",
    "0ea58cfe-b37c-49a6-a3be-7e60065b8238",
    "11e3f1d3-9d78-4c00-b965-e14407fd5210",
    "151c867f-cc77-42de-9ae5-5fd2233ccdab",
    "27400927-9aba-4fb3-90c4-490d01969e60",
    "27e83bae-0ffe-4cc7-a6c0-cbca25f2ba4e",
    "2b22cf44-7b03-4919-9812-6796bf193484",
    "2b757d32-09a3-49cd-ada4-84b5335178ce",
    "301d1d8e-d3fc-4010-8b29-4724fa0b31cd",
    "34ef174e-1b3d-43d5-9f72-3d35befbdd7f",
    "3577c47e-76d3-4659-b922-31c4b74be3a0",
    "39e32fdf-93bf-4390-8275-0d7d10ad7360",
    "3ae3b901-4d36-40e2-b861-26209fa1e823",
    "3b577179-10d0-43f1-ac17-9dd2d12c965d",
    "3cbed112-9f2b-46b4-a9c3-bfd8a6856f79",
    "40262ae5-1472-4777-b759-d1752c0b0148",
    "48848570-00c4-4a89-a84c-e3df47a8b0d2",
    "4d891515-39da-492e-ac19-1aa524245449",
    "4df179b4-7c6b-4e63-9d7d-62f4df377989",
    "4e769107-0f32-4181-9e57-ffebc2228d3a",
    "4ef583ab-e0a0-4e4b-bd65-af766038b1fd",
    "5924cbb0-19b5-449c-a7c5-722e744a54f8",
    "6665bfe2-942c-4b3d-a976-776fe00c99f4",
    "6c87c261-00a8-46f2-92c8-42009a0a2faf",
    "7022ae9a-2589-493b-a050-a230fd02f80b",
    "71ac4d8c-5b58-4ea8-996b-f0289717c4bb",
    "77216636-f76d-4c5e-b1ac-ab1844753f05",
    "7fca595e-1902-40fd-a359-622caa612b6a",
    "8110f092-41b0-4e53-a7d7-f7e3cbc4a52a",
    "820052b3-d217-4b30-acc4-fa5af7465e9e",
    "86be501c-6f05-4ce0-adb0-7adb135bfb93",
    "892c8fd1-9553-4ced-84ec-9fc35c314c76",
    "9038a457-ce01-4f6d-9e2b-5220f08b4290",
    "922c6e1b-abcf-40e0-847e-9ebb7d0b6fd4",
    "93cddbad-92ef-4b30-a0e7-981aee714bce",
    "943fc88d-c281-46bb-9dc7-1052f789362b",
    "947b40a2-e272-4ef6-85fb-3d767a21bc7a",
    "98a389f4-2905-47f3-b60e-3d4afb3e5cb0",
    "98e698ae-1a69-469c-9cfb-0e3fedeb71d4",
    "9cdb1cf6-2bf1-401b-83ae-6f3f7512e5a6",
    "9d2460c3-8eeb-4f35-b6f6-748c478664c7",
    "a59b854c-0e04-4581-b9d3-1516263d7ace",
    "aeec05f1-43ea-4012-82d8-cded5494535d",
    "afeba4d7-b659-4fb1-84dd-27704fbb2621",
    "b03d6bc2-d9f1-4d03-b1b3-77993bec6547",
    "b047cd3f-9129-41cc-8b91-b0dc970f5068",
    "b3de29cb-7d7d-4566-b5bf-37e571bd5d78",
    "b48a149c-aead-43b2-a99e-c964d6d28aa0",
    "b6f52260-9ad5-4024-acf9-d77f3c08c872",
    "bc0daba2-c51c-44b0-a4a3-806f2acd9aa6",
    "be5138fd-3e92-42b9-93c5-311e66bd443f",
    "c0ebc1df-51ea-413b-bb88-7666a53ad783",
    "c4b6dd8f-cdef-413a-a820-ec47e168b3bd",
    "cb905eb0-bb20-41c0-9695-0f5c71972561",
    "cc9f9f14-a11c-4e33-9e11-8bf6ef13cf2b",
    "cffb615c-2de0-4c65-9d0b-08a649ba0695",
    "d0ecea04-9768-4b09-8718-dd59135251e3",
    "d748bad4-dd4c-4553-9fcc-e462260f6ff3",
    "d90a5213-3363-4cd1-97d6-4fc057f78b2a",
    "dcc51bcb-a61e-471f-8a01-7fcbc069fcba",
    "e7c5a568-3855-4a20-9edf-01a8a6a4ba97",
    "f9b46a1a-474f-4fac-8d71-131c1720e4c0",
    "fdfac093-a5c0-47b4-9052-e0af517d83cf",
    "ffc1fe11-0ecb-4497-a266-0817c79477e9",
];

fn text(id: &str) -> Option<String> {
    let Some(dir) = ogram::default_dir() else {
        println!("arrival_changes_target: SKIP: {}", ogram::ABSENT);
        return None;
    };
    let rel = Release::open(&dir).expect("the pinned release checks");
    let l = lower::cached_shared(&rel)
        .expect("census")
        .iter()
        .find(|l| l.oracle_id == id)
        .cloned()
        .unwrap_or_else(|| panic!("{id} lowers"));
    Some(format!("{:?}", l.card.abilities))
}

#[test]
fn an_arrival_change_reads_the_put_that_made_the_arrival() {
    let Some(t) = text(X_TARGETS) else { return };
    // The put is effect 0 of the branch; the change names it.
    assert!(t.contains("Entering(0)"), "{t}");
    assert!(t.contains("Put {"), "{t}");
}

#[test]
fn a_one_target_return_with_a_changed_arrival_lowers() {
    let Some(t) = text(ONE_TARGET) else { return };
    assert!(t.contains("Entering(0)"), "{t}");
}

/// CR 611.2e: a group whose text says what it is enters so.
#[test]
fn a_group_that_enters_with_other_card_types_lowers() {
    let Some(t) = text(GROUP) else { return };
    assert!(t.contains("Entering(0)"), "{t}");
}

/// CR 611.2e: the release has no verb, so the cards read as "is" or "has" are listed. Read the text
/// of a card that is new here: one that says "becomes" or "gains" must not be, unless it says so of what
/// another permanent makes of it "as it enters" (CR 614.12).
#[test]
fn every_card_whose_permanents_enter_changed_is_listed() {
    let Some(dir) = ogram::default_dir() else {
        println!("arrival_changes_target: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = Release::open(&dir).expect("the pinned release checks");
    let mut ids: Vec<String> = lower::cached_shared(&rel)
        .expect("census")
        .iter()
        // `Repl::Entering(Changed { .. })` is a replacement of what other permanents do as they enter.
        .filter(|l| {
            let text = format!("{:?}", l.card.abilities).replace("Entering(Changed", "");
            text.contains("Entering(")
        })
        .map(|l| l.oracle_id.clone())
        .collect();
    ids.sort();
    ids.dedup();
    assert_eq!(ids, ENTER_CHANGED);
}

/// CR 611.2e, 608.2c: a one-card return whose separate indefinite effect says "if it's a creature"
/// keeps the creature guard over the returned object (`Returned(0)`), not the dead object.
#[test]
fn a_one_card_return_with_a_separate_is_effect_lowers() {
    let Some(t) = text("820052b3-d217-4b30-acc4-fa5af7465e9e") else { return };
    assert!(t.contains("Entering(0)"), "{t}");
    assert!(t.contains("Is(Returned(0), Type(Creature))"), "{t}");
    assert!(!t.contains("EventSubject"), "{t}");
}

/// CR 611.2e, last sentence: a returned card that "becomes" something else stays after entry.
#[test]
fn a_one_card_return_that_becomes_stays_after_entry() {
    let Some(t) = text("aaa14260-2537-4668-8517-c825118777cc") else { return };
    assert!(!t.contains("Entering("), "{t}");
}

/// CR 611.2e: a one-object return whose separate indefinite type-change reads `InZone(Battlefield,
/// Transition { After })` (as 0ea58cfe-b37c-49a6-a3be-7e60065b8238 does, without its look-back
/// intervening-if) lowers to `ObjSet::Entering(0)`.
#[test]
fn a_one_object_transition_with_set_card_types_lowers_to_entering() {
    let raw = r#"{
        "format_version": 1,
        "identity": {"face_index": 0, "layout": "normal", "provider_id": "test-one-transition"},
        "name": "Stand-in Relic",
        "status": "unique",
        "context": {"printed_power_toughness": {"kind": "Absent"}},
        "readings": [{"card": {
            "name": "Stand-in Relic",
            "schema_version": 246,
            "characteristics": {
                "card_types": ["Sorcery"], "supertypes": [], "subtypes": [],
                "color_indicator": [], "mana_cost": [{"Color": "White"}],
                "power_toughness": null, "loyalty": null, "defense": null
            },
            "abilities": [{
                "kind": "Spell",
                "args": {
                    "announcement": {
                        "modes": null,
                        "targets": [{
                            "slot": 0, "chooser": null, "constraints": [], "distribute": null,
                            "players": null,
                            "count": {"Exactly": {"kind": "Constant", "args": 1}},
                            "kind": {"Object": {"kind": "Card", "zones": ["Graveyard"]}},
                            "filter": {"kind": "AllOf", "args": [
                                {"kind": "CardType", "args": "Creature"},
                                {"kind": "InZone", "args": {"Players": {
                                    "players": {"kind": "One", "args": {"kind": "AbilityController"}},
                                    "zone": "Graveyard"
                                }}}
                            ]}
                        }]
                    },
                    "body": {"instructions": [
                        {"kind": "Effect", "args": {
                            "result": 0,
                            "operation": {"kind": "Move", "args": {
                                "objects": {"kind": "One", "args": {"kind": "Target", "args": {"slot": 0, "index": 0}}},
                                "destination": {"Battlefield": {
                                    "controller": {"Player": {"kind": "AbilityController"}},
                                    "arrival": {"controller": null, "counters": [], "states": [], "tapped": false}
                                }},
                                "qualifiers": []
                            }}
                        }},
                        {"kind": "Effect", "args": {
                            "result": 4294967295,
                            "operation": {"kind": "CreateContinuousEffect", "args": {
                                "affected": {"Objects": {"kind": "InZone", "args": {
                                    "zone": "Battlefield",
                                    "objects": {"kind": "Transition", "args": {"phase": "After", "result": 0}}
                                }}},
                                "changes": [{"kind": "SetCardTypes", "args": ["Artifact"]}],
                                "duration": "Indefinite",
                                "evaluation": "Snapshot",
                                "source": {"kind": "Source"}
                            }}
                        }}
                    ]}
                }
            }]
        }}]
    }"#;
    let face = gx_front::ogram::FaceRec::of(gx_front::json::parse(raw.as_bytes()).expect("valid json"));
    let card = lower::lower(&face).expect("lowers");
    let dbg = format!("{:?}", card.abilities);
    assert!(dbg.contains("Entering(0)"), "{dbg}");
}
