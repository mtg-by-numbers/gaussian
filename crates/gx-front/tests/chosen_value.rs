//! Chosen creature type and colour (CR 614.1c, 607.2, 205.3m, 105.1): the entry
//! choice, the readers of the choice (the `Chosen` filter leaf, the source's
//! `ChosenType` static, `Chosen` mana) and the four pool cards that carry them.
//! The shapes are the release's own JSON, built here; the real-release test
//! skips when no release is present.

gx_alloc::install!();

#[path = "named_faces/mod.rs"]
mod named_faces;

use gx_front::ir::ability::Ability;
use gx_front::ir::cda::CdaChange;
use gx_front::ir::change::Change;
use gx_front::ir::enter::{Choose, Entry};
use gx_front::ir::filter::{Colour, Filter};
use gx_front::json::{self, Value};
use gx_front::lower::{self, enter};
use gx_front::ogram;

/// The pinned release, or `None` when it is absent.
fn release() -> Option<ogram::Release> {
    let Some(dir) = ogram::default_dir() else {
        println!("chosen_value: SKIP: {}", ogram::ABSENT);
        return None;
    };
    Some(ogram::Release::open(&dir).expect("the pinned release checks"))
}

fn parse(s: &str) -> Value {
    json::parse(s.as_bytes()).expect("json parses")
}

/// The release's entry choice of `kind` with `count` and `except` as written.
fn choice_with(kind: &str, options: &str, count: &str, except: &str) -> Value {
    parse(&format!(
        r#"{{"active":"SourceEntering","event":{{"Enter":{{"objects":{{"kind":"SameObject","args":{{"kind":"Source"}}}}}}}},
        "body":{{"instructions":[{{"kind":"Effect","args":{{"result":4294967295,"operation":{{"kind":"ChooseValue",
        "args":{{"choosers":{{"kind":"One","args":{{"kind":"AbilityController"}}}},"kind":"{kind}","terms":{{"count":{count},
        "options":{options},"except":{except},"ordered":false,"random":false,"secret":false,"unchosen":false}}}}}}}}}}]}}}}"#
    ))
}

const ONE: &str = r#"{"Exactly":{"kind":"Constant","args":1}}"#;

/// The release's entry choice of one kind (count exactly one, no exceptions).
fn entry_choice(kind: &str, options: &str) -> Value {
    choice_with(kind, options, ONE, "[]")
}

fn lowered_entry(x: &Value) -> Entry {
    match enter::ability(x) {
        Some(Ok(Ability::Enter(e))) => *e,
        other => panic!("expected an entry, got {other:?}"),
    }
}

/// CR 614.1c, 205.3m: "as this enters, choose a creature type".
#[test]
fn entry_choice_of_a_creature_type_lowers() {
    let e = lowered_entry(&entry_choice("CreatureType", "[]"));
    assert_eq!(
        e,
        Entry {
            choose: Some(Choose::CreatureType),
            ..Entry::default()
        }
    );
}

/// CR 614.1c, 105.1: "as this enters, choose a colour" (options: any colour).
#[test]
fn entry_choice_of_a_colour_lowers() {
    let opts =
        r#"[{"kind":"Term","args":{"family":"ChoosableColor","form":"AnyColor","operands":[]}}]"#;
    let e = lowered_entry(&entry_choice("Color", opts));
    assert_eq!(e.choose, Some(Choose::Colour));
}

/// The release's "choose a colour other than X" options: one `Other` term
/// whose one operand is the vocabulary word `word`.
fn other_than(word: &str) -> String {
    format!(
        r#"[{{"kind":"Term","args":{{"family":"ChoosableColor","form":"Other","operands":[{{"kind":"Vocabulary","args":{{"family":"Color","form":"{word}"}}}}]}}}}]"#
    )
}

/// CR 614.1c, 105.1: "as this enters, choose a colour other than black".
#[test]
fn entry_choice_of_a_colour_other_than_lowers() {
    for (word, c) in [
        ("White", Colour::W),
        ("Blue", Colour::U),
        ("Black", Colour::B),
        ("Red", Colour::R),
        ("Green", Colour::G),
    ] {
        let e = lowered_entry(&entry_choice("Color", &other_than(word)));
        assert_eq!(e.choose, Some(Choose::ColourExcept(c)), "{word}");
    }
}

/// An exclusion that is not exactly one colour word stays refused.
#[test]
fn other_colour_exclusions_stay_refused() {
    let none = r#"[{"kind":"Term","args":{"family":"ChoosableColor","form":"Other","operands":[]}}]"#;
    let two = other_than("Black").replace(
        r#"}}]}}]"#,
        r#"}},{"kind":"Vocabulary","args":{"family":"Color","form":"Red"}}]}}]"#,
    );
    let word = other_than("Colorless");
    let kind = entry_choice("CreatureType", &other_than("Black"));
    for x in [
        entry_choice("Color", none),
        entry_choice("Color", &two),
        entry_choice("Color", &word),
        kind,
    ] {
        assert_eq!(enter::ability(&x), Some(Err("shape:enter choice".into())));
    }
}

/// The ten pool cards that choose a colour other than a named one lower
/// (by Oracle id, never by name).
#[test]
fn the_ten_other_colour_cards_lower() {
    let Some((schema, faces)) = named_faces::faces(release, include_str!("chosen_value.rs")) else {
        return;
    };
    const IDS: [&str; 10] = [
        "15f1fe23-5af4-4fc4-8cde-2e0bf9f9be0c",
        "1999b5ac-21fb-4d99-ad72-58bf507f9a59",
        "69fc70b8-b143-4662-ac95-e2743037239d",
        "91fceb34-0f2d-4392-be27-00dcd765637f",
        "a8052556-8962-4130-86a8-6fb7b6a324f7",
        "b574c540-9f8a-4fd4-8809-d02c9b099ddc",
        "bff416bb-d193-4c45-b2c1-7c297dbfad08",
        "d1946630-e224-40db-8f0d-388b09622288",
        "dd6e67c0-66a1-49b7-8a86-3cf4b209fd07",
        "dde6bce5-8bbe-4866-b5aa-2c05c7d37241",
    ];
    let mut seen = 0;
    for f in faces {
        if !IDS.contains(&f.oracle_id.as_str()) {
            continue;
        }
        seen += 1;
        if let Err(r) = lower::judge(&schema, f) {
            panic!("{} refuses: {r:?}", f.oracle_id);
        }
    }
    assert_eq!(seen, 10, "every id is one face");
}

/// A choice of another count or with exceptions stays refused, and one of a number that says no lowest
/// and highest (CR 107.1).
#[test]
fn other_entry_choices_stay_refused() {
    let two = choice_with("CreatureType", "[]", &ONE.replace('1', "2"), "[]");
    let except = choice_with("CreatureType", "[]", ONE, r#"[{"kind":"Any"}]"#);
    let number = entry_choice("Number", "[]");
    for x in [two, except] {
        assert_eq!(enter::ability(&x), Some(Err("shape:enter choice".into())));
    }
    assert_eq!(enter::ability(&number), Some(Err("shape:choice of a number".into())));
}

/// CR 607.2: the `Chosen` filter leaf reads the source's choice.
#[test]
fn chosen_filter_leaves_lower() {
    let f =
        |k: &str| lower::filter::filter(&parse(&format!(r#"{{"kind":"Chosen","args":"{k}"}}"#)));
    assert_eq!(f("CreatureType"), Ok(Filter::ChosenType));
    assert_eq!(f("Color"), Ok(Filter::ChosenColour));
    assert!(f("Number").is_err());
}

/// CR 607.2, 613.1d: the source's "is the chosen type in addition" static, and the set of
/// "becomes the creature type of your choice" (CR 205.3m).
#[test]
fn chosen_type_static_change_lowers() {
    let c = parse(r#"{"kind":"ChosenType","args":{"kind":"CreatureType","mode":"Add"}}"#);
    let got = lower::cda::change(&c)
        .expect("a family arm")
        .expect("lowers");
    let Change::Cda(x) = got else {
        panic!("expected a Cda change");
    };
    assert_eq!(x.change, CdaChange::AddChosenType);
    let set = parse(r#"{"kind":"ChosenType","args":{"kind":"CreatureType","mode":"Set"}}"#);
    // CR 205.3m, 608.2d: "becomes the creature type of your choice" sets them.
    let Some(Ok(Change::Cda(x))) = lower::cda::change(&set) else {
        panic!("a set lowers");
    };
    assert_eq!(x.change, CdaChange::SetChosenType);
    // Another kind of chosen type stays refused.
    let other = parse(r#"{"kind":"ChosenType","args":{"kind":"CardType","mode":"Set"}}"#);
    assert!(lower::cda::change(&other).is_none_or(|r| r.is_err()));
}

/// The four pool cards of the M1 lists that carry a chosen type or colour
/// lower (by Oracle id, never by name).
#[test]
fn the_four_chosen_cards_lower() {
    let Some((schema, faces)) = named_faces::faces(release, include_str!("chosen_value.rs")) else {
        return;
    };
    const IDS: [&str; 4] = [
        "4fb00dbe-1f82-4ba6-b18c-97e816d10d3a",
        "3525e263-e29a-49bf-a29f-fb3ce43bbd33",
        "8cf38025-5821-45a0-9483-266353b7e82d",
        "1f91297a-ec2b-4ea8-9198-aa1daac20ff8",
    ];
    let mut seen = 0;
    for f in faces {
        if !IDS.contains(&f.oracle_id.as_str()) {
            continue;
        }
        seen += 1;
        if let Err(r) = lower::judge(&schema, f) {
            panic!("{} refuses: {r:?}", f.oracle_id);
        }
    }
    assert_eq!(seen, 4, "every id is one face");
}

/// The ten pool cards of "becomes the creature type of your choice" (an activated ability on the
/// source, an enchanted creature, a spell mode, a turned-face-up trigger) lower, by Oracle id.
#[test]
fn the_ten_becomes_a_chosen_type_cards_lower() {
    let Some((schema, faces)) = named_faces::faces(release, include_str!("chosen_value.rs")) else {
        return;
    };
    const IDS: [&str; 10] = [
        "02c4abd0-9a68-4a85-954b-3f64666c1f8d",
        "0f9c4b56-7ad7-4262-8079-3eee5f0cdd3b",
        "268f423e-b368-4561-ae24-db0f7ca775f4",
        "50fe31e9-473e-4d2f-b1b5-3eef3c7bb0e6",
        "5c679c43-5990-4dcf-a36e-865c17bdea32",
        "6a291cf5-13cc-4e04-a565-f36650fbe5a1",
        "7108f2a2-1541-4bbf-aeb8-2a892a6dc337",
        "bb97f7c6-6a75-4f4e-b74e-c57ce98a08fc",
        "bbb2ac2e-de5c-441a-9707-5ced64df43a6",
        "c3acf94e-3adc-4397-a736-3f6072a5967d",
    ];
    let mut seen = 0;
    for f in faces {
        if !IDS.contains(&f.oracle_id.as_str()) {
            continue;
        }
        seen += 1;
        if let Err(r) = lower::judge(&schema, f) {
            panic!("{} refuses: {r:?}", f.oracle_id);
        }
    }
    assert_eq!(seen, 10, "every id is one face");
}

/// The three pool cards whose static reads "is the chosen color" from the
/// colour chosen as the permanent entered (CR 105.3, 607.2d, 613.1e) lower,
/// by Oracle id; the fourth (every zone) drops `Change::ChosenColor` and keeps
/// `ObjectSet::AnyZone`.
#[test]
fn the_three_static_chosen_colour_cards_lower() {
    use gx_front::ir::cda::Mode;
    for (m, want) in [("Set", Mode::Set), ("Add", Mode::Add)] {
        let c = parse(&format!(r#"{{"kind":"ChosenColor","args":{{"mode":"{m}"}}}}"#));
        let Some(Ok(Change::Cda(x))) = lower::cda::change(&c) else {
            panic!("{m} lowers");
        };
        assert_eq!(x.change, CdaChange::ChosenColor(want));
    }
    let Some((schema, faces)) = named_faces::faces(release, include_str!("chosen_value.rs")) else {
        return;
    };
    const IDS: [&str; 3] = [
        "410b7faf-365c-4b73-a64d-bddbe49cfded",
        "4634fd4e-5b38-4cfb-ab73-bf3b14b3bdee",
        "c63402b2-1f8c-4004-82d8-48ea26bfe3fc",
    ];
    const EVERY_ZONE: &str = "baf93873-35e6-4bf2-bdcc-78a5206422fb";
    let mut seen = 0;
    let mut saw_every_zone = false;
    for f in faces {
        if f.oracle_id == EVERY_ZONE {
            saw_every_zone = true;
            let errs = lower::judge(&schema, f).expect_err("every-zone still refuses");
            assert!(
                !errs.iter().any(|e| e.contains("ChosenColor")),
                "no ChosenColor refusal left: {errs:?}"
            );
            continue;
        }
        if !IDS.contains(&f.oracle_id.as_str()) {
            continue;
        }
        seen += 1;
        if let Err(r) = lower::judge(&schema, f) {
            panic!("{} refuses: {r:?}", f.oracle_id);
        }
    }
    assert_eq!(seen, 3, "every id is one face");
    assert!(saw_every_zone, "every-zone card seen");
}

const PLAYERS: &str = r#"[{"kind":"Players","args":{"kind":"All"}}]"#;
const OPPONENTS: &str =
    r#"[{"kind":"Players","args":{"kind":"OpponentsOf","args":{"kind":"AbilityController"}}}]"#;

/// CR 614.12, 102.3: "as this enters, choose a player" and "... an opponent"; any other set of
/// players refuses.
#[test]
fn entry_choice_of_a_player_lowers() {
    let entry = |options: &str| lowered_entry(&entry_choice("Player", options));
    assert_eq!(entry(PLAYERS).choose, Some(Choose::Player));
    assert_eq!(entry(OPPONENTS).choose, Some(Choose::Opponent));
    let theirs = OPPONENTS.replace("AbilityController", "EventSubject");
    for no in ["[]", theirs.as_str()] {
        assert!(matches!(
            enter::ability(&entry_choice("Player", no)),
            Some(Err(_))
        ));
    }
}

/// CR 607.2d: "the chosen player" is a player the face chooses as it enters: a face that names one
/// and chooses none refuses, and so does one that only chooses in a resolution.
#[test]
fn a_face_that_names_the_chosen_player_must_choose_one() {
    use gx_front::ogram::FaceRec;
    let face = |abilities: &[&str]| FaceRec {
        oracle_id: "00000000-0000-0000-0000-000000000000".into(),
        name: "Stub Card".into(),
        pool: true,
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        face_index: 0,
        printed_pt: "Known".into(),
        meld: None,
        card: parse(&format!(
            r#"{{"abilities":[{}],"characteristics":{{"card_types":["Artifact"],"color_indicator":[],"defense":null,"loyalty":null,"mana_cost":null,"power_toughness":null,"subtypes":[],"supertypes":[]}}}}"#,
            abilities.join(",")
        )),
    };
    let enters = format!(
        r#"{{"kind":"Replacement","args":{{"active":"SourceEntering","event":{{"Enter":{{"objects":{{"kind":"SameObject","args":{{"kind":"Source"}}}}}}}},"body":{{"instructions":[{{"kind":"Effect","args":{{"result":4294967295,"operation":{{"kind":"ChooseValue","args":{{"choosers":{{"kind":"One","args":{{"kind":"AbilityController"}}}},"kind":"Player","terms":{{"count":{ONE},"options":{PLAYERS},"except":[],"ordered":false,"random":false,"secret":false,"unchosen":false}}}}}}}}}}]}}}}}}"#
    );
    let step = r#"{"kind":"Triggered","args":{"announcement":{"modes":null,"targets":[]},"body":{"instructions":[{"kind":"Effect","args":{"operation":{"kind":"Draw","args":{"amount":{"kind":"Constant","args":1},"players":{"kind":"One","args":{"kind":"AbilityController"}}}},"result":4294967295}}]},"event":{"Turn":{"players":{"kind":"One","args":{"kind":"Chosen"}},"point":"UpkeepBegins"}},"intervening_if":null,"limits":{"per_turn":null,"total":null}}}"#;
    let kept = Err("shape:chosen player kept".to_string());
    assert_eq!(lower::lower(&face(&[step])).map(|_| ()), kept);
    assert_eq!(lower::lower(&face(&[&enters, step])).map(|_| ()), Ok(()));
    // What a triggered ability chose stays with it: a static that reads "the chosen name" has none.
    let choice = |what: &str| format!(
        r#"{{"instructions":[{{"kind":"Effect","args":{{"result":4294967295,"operation":{{"kind":"ChooseValue","args":{{"choosers":{{"kind":"One","args":{{"kind":"AbilityController"}}}},"kind":"{what}","terms":{{"count":{ONE},"options":[],"except":[],"ordered":false,"random":false,"secret":false,"unchosen":false}}}}}}}}}}]}}"#
    );
    let named = format!(
        r#"{{"kind":"Triggered","args":{{"announcement":{{"modes":null,"targets":[]}},"body":{},"event":{{"ZoneChange":{{"from":null,"objects":{{"kind":"SameObject","args":{{"kind":"Source"}}}},"to":"Battlefield"}}}},"intervening_if":null,"limits":{{"per_turn":null,"total":null}}}}}}"#,
        choice("CreatureType")
    );
    let reads = r#"{"kind":"Static","args":{"affected":{"Objects":{"kind":"Zone","args":{"filter":{"kind":"Chosen","args":"CreatureType"},"kind":"Permanent","scope":{"Shared":"Battlefield"}}}},"changes":[{"kind":"GrantKeyword","args":{"kind":"Trample"}}],"kind":"Ordinary"}}"#;
    let refused = Err("shape:choice of a triggered ability kept".to_string());
    assert_eq!(lower::lower(&face(&[&named, reads])).map(|_| ()), refused);
    assert_eq!(lower::lower(&face(&[&named])).map(|_| ()), Ok(()));
    assert_eq!(lower::lower(&face(&[reads])).map(|_| ()), Ok(()));
}
