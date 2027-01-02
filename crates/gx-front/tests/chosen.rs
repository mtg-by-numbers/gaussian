//! "The colour of your choice" lowered by the reader `lower::chosen` (CR
//! 608.2d, 105.1): the controller's choice of any one colour, then the
//! instructions that name it, lower to `Effect::ChooseAmong` of five lists in
//! W U B R G order, each naming its colour; an instruction after the last
//! that names the choice stays outside. Another chooser's is
//! `Effect::ChooseAmongBy`; other short lists (land types, card types, odd or
//! even) are read alike. A choice nothing names keeps the
//! `Operation::ChooseValue` refusal. A granted protection
//! from a colour lowers to `Change::GrantKeyword(Keyword::Protection)` (CR
//! 702.16a).

gx_alloc::install!();

use gx_front::ir::ability::Ability;
use gx_front::census::Schema;
use gx_front::ir::cda::{CdaChange, Mode};
use gx_front::ir::change::Change;
use gx_front::ir::filter::{Colour, ObjRef, PlayerRef};
use gx_front::ir::effect::{Effect, Recipient};
use gx_front::ir::keyword::Keyword;
use gx_front::json;
use gx_front::lower;
use gx_front::ogram::{self, FaceRec};

const YOU: &str = r#"{"kind":"One","args":{"kind":"AbilityController"}}"#;
const THEIRS: &str = r#"{"kind":"One","args":{"kind":"ControllerOf","args":{"kind":"Target","args":{"index":0,"slot":0}}}}"#;
const CHOSEN: &str = r#"{"kind":"Chosen","args":"Color"}"#;
const ANY_COLOUR: &str = r#"[{"kind":"Term","args":{"family":"ChoosableColor","form":"AnyColor","operands":[]}}]"#;
const RED: &str = r#"{"kind":"Color","args":"Red"}"#;
const SCRY: &str = r#"{"kind":"Effect","args":{"result":4294967293,"operation":{"kind":"Scry","args":{"amount":{"kind":"Constant","args":1},"players":{"kind":"One","args":{"kind":"AbilityController"}}}}}}"#;

/// The choice of one colour by `chooser`.
fn choose(chooser: &str) -> String {
    format!(
        r#"{{"kind":"Effect","args":{{"result":4294967295,"operation":{{"kind":"ChooseValue","args":{{"choosers":{chooser},"kind":"Color","terms":{{"count":{{"Exactly":{{"kind":"Constant","args":1}}}},"except":[],"options":[{{"kind":"Term","args":{{"family":"ChoosableColor","form":"AnyColor","operands":[]}}}}],"ordered":false,"random":false,"secret":false,"unchosen":false}}}}}}}}}}"#
    )
}

/// Target 0 gains protection from the colours `quality` names until end of turn.
fn protect(quality: &str) -> String {
    format!(
        r#"{{"kind":"Effect","args":{{"result":4294967294,"operation":{{"kind":"CreateContinuousEffect","args":{{"affected":{{"Objects":{{"kind":"One","args":{{"kind":"Target","args":{{"index":0,"slot":0}}}}}}}},"changes":[{{"kind":"GrantKeyword","args":{{"kind":"Protection","args":{{"Objects":{{"filter":{quality},"kind":"Any"}}}}}}}}],"duration":"EndOfTurn","evaluation":"Snapshot","source":{{"kind":"Source"}}}}}}}}}}"#
    )
}

/// An instant targeting a creature you control, doing `instructions`.
fn card(instructions: &[String]) -> FaceRec {
    let body = format!(
        r#"{{"characteristics":{{"card_types":["Instant"],"supertypes":[],"subtypes":[],"mana_cost":[{{"Color":"White"}}],"power_toughness":null}},"abilities":[{{"kind":"Spell","args":{{"announcement":{{"modes":null,"targets":[{{"chooser":null,"constraints":[],"count":{{"Exactly":{{"args":1,"kind":"Constant"}}}},"distribute":null,"filter":{{"args":"Creature","kind":"CardType"}},"kind":{{"Object":{{"kind":"Permanent","zones":["Battlefield"]}}}},"players":null,"slot":0}}]}},"body":{{"instructions":[{}]}}}}}}]}}"#,
        instructions.join(",")
    );
    FaceRec {
        oracle_id: "00000000-0000-0000-0000-000000000000".into(),
        name: "Stub".into(),
        pool: true,
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        face_index: 0,
        printed_pt: "Known".into(),
        meld: None,
        card: json::parse(body.as_bytes()).expect("card json"),
    }
}

/// The spell's lowered effects, or the refusal.
fn effects(instructions: &[String]) -> Result<Vec<Effect>, String> {
    let c = lower::lower(&card(instructions))?;
    match &c.abilities[..] {
        [Ability::Spell(b)] => Ok(b.effects.clone()),
        other => panic!("one spell ability expected, got {other:?}"),
    }
}

/// The colours mask a lowered protection grant on target 0 names.
fn protection_mask(e: &Effect) -> Option<u8> {
    match e {
        Effect::Continuous(x) if x.on == Recipient::Target(0) => match &x.changes[..] {
            [Change::GrantKeyword(Keyword::Protection(m))] => Some(*m),
            _ => None,
        },
        _ => None,
    }
}

/// CR 608.2d, 105.1: five lists, W U B R G, each granting protection from its
/// colour; the scry after the last naming stays outside the choice.
#[test]
fn the_colour_of_your_choice_is_five_lists() {
    let es = effects(&[choose(YOU), protect(CHOSEN), SCRY.to_owned()]).expect("lowers");
    let [Effect::ChooseAmong(lists), after] = &es[..] else {
        panic!("a choice then the scry: {es:?}");
    };
    assert!(
        !matches!(after, Effect::ChooseAmong(_)),
        "the scry is outside"
    );
    let masks: Vec<Option<u8>> = lists
        .iter()
        .map(|l| match &l[..] {
            [e] => protection_mask(e),
            _ => None,
        })
        .collect();
    assert_eq!(
        masks,
        vec![Some(1), Some(2), Some(4), Some(8), Some(16)],
        "one colour per list, in W U B R G order"
    );
}

/// CR 702.16a: a granted protection from a named colour is its mask.
#[test]
fn a_granted_protection_from_red_is_the_red_mask() {
    let es = effects(&[protect(RED)]).expect("lowers");
    assert_eq!(
        es.iter().map(protection_mask).collect::<Vec<_>>(),
        vec![Some(8)]
    );
}

/// CR 608.2d: the controller of the target chooses, of the same five lists.
#[test]
fn another_player_chooses_among_the_same_lists() {
    let es = effects(&[choose(THEIRS), protect(CHOSEN)]).expect("lowers");
    let [Effect::ChooseAmongBy(who, lists)] = &es[..] else {
        panic!("another player's choice: {es:?}");
    };
    assert_eq!(*who, PlayerRef::ControllerOf(ObjRef::Target(0)));
    let masks: Vec<_> = lists.iter().map(|l| protection_mask(&l[0])).collect();
    assert_eq!(
        masks,
        [1, 2, 4, 8, 16].map(Some),
        "one colour per list, in W U B R G order"
    );
}

/// CR 105.2c, 702.16a: "colorless or the colour of your choice" is a sixth list, and its
/// protection names no colour.
#[test]
fn colourless_is_a_sixth_list() {
    let any = choose(YOU).replace(r#""kind":"Color","terms""#, r#""kind":"ColorOrColorless","terms""#);
    let es = effects(&[any, protect(CHOSEN)]).expect("lowers");
    let [Effect::ChooseAmong(lists)] = &es[..] else {
        panic!("one choice: {es:?}");
    };
    assert_eq!(lists.len(), 6);
    assert!(lists[..5].iter().all(|l| {
        protection_mask(&l[0]).is_some_and(|m| m.count_ones() == 1)
    }));
    assert!(lists[..5].iter().all(|l| *l != lists[5]), "colourless is none of the five");
}

/// CR 305.6, 305.7: a basic land type chosen is five lists, each replacing the land types, or
/// adding one "in addition"; a listed two are two.
#[test]
fn the_basic_land_type_of_your_choice_is_five_lists() {
    let any = |kind: &str, options: &str| {
        choose(YOU)
            .replace(r#""kind":"Color","terms""#, &format!(r#""kind":"{kind}","terms""#))
            .replace(ANY_COLOUR, options)
    };
    let change = |mode: &str| {
        becomes("Set", "EndOfTurn").replace(
            r#"{"kind":"ChosenColor","args":{"mode":"Set"}}"#,
            &format!(r#"{{"kind":"ChosenType","args":{{"kind":"LandType","mode":"{mode}"}}}}"#),
        )
    };
    let types = |es: &[Effect]| -> Vec<(Mode, Vec<String>)> {
        let [Effect::ChooseAmong(lists)] = es else {
            panic!("one choice: {es:?}");
        };
        let of = |l: &Vec<Effect>| match &l[..] {
            [Effect::Continuous(x)] => match &x.changes[..] {
                [Change::Cda(c)] => match &c.change {
                    CdaChange::LandTypes { mode, types } => (*mode, types.clone()),
                    other => panic!("land types: {other:?}"),
                },
                other => panic!("one change: {other:?}"),
            },
            other => panic!("one effect: {other:?}"),
        };
        lists.iter().map(of).collect()
    };
    let basics = ["Plains", "Island", "Swamp", "Mountain", "Forest"];
    for (mode, want) in [("Set", Mode::Set), ("Add", Mode::Add)] {
        let es = effects(&[any("BasicLandType", "[]"), change(mode)]).expect("lowers");
        assert_eq!(types(&es), basics.map(|t| (want, vec![t.to_owned()])));
    }
    let option = |t: &str| {
        format!(r#"{{"kind":"Vocabulary","args":{{"family":"LandType","form":"{t}"}}}}"#)
    };
    let two = format!("[{},{}]", option("Plains"), option("Island"));
    let es = effects(&[any("LandType", &two), change("Set")]).expect("lowers");
    assert_eq!(types(&es).len(), 2);
    let same = format!("[{},{}]", option("Plains"), option("Plains"));
    let r = effects(&[any("LandType", &same), change("Set")]);
    assert!(r.is_err(), "one type listed twice refuses: {r:?}");
}

/// The lists of the first choice of a short list under `es`.
fn lists(es: &[Effect]) -> Option<usize> {
    es.iter().find_map(|e| match e {
        Effect::ChooseAmong(l) | Effect::ChooseAmongBy(_, l) => Some(l.len()),
        _ => None,
    })
}

/// Pool cards of each sort of value (CR 608.2d), by Oracle id: how many lists the choice has, and
/// how many effects stay outside them. What reads a card found in a list is in the list.
#[test]
fn the_pool_cards_of_a_short_list_lower() {
    let Some(dir) = ogram::default_dir() else {
        println!("chosen: SKIP: {}", ogram::ABSENT);
        return;
    };
    const CARDS: [(&str, usize, usize); 7] = [
        ("0a11a3a8-ee5f-4caf-bf84-c8248e07c825", 2, 0),
        ("34841228-31ac-48ac-b6d6-486b5e1e07dd", 2, 0),
        ("3d036f68-5f3a-4182-88f0-cdd685817dd0", 6, 1),
        ("9fdd445a-c8e1-4309-9d74-374676fcac1d", 2, 3),
        ("b9f63388-d1ac-4895-84c5-e5b1db187463", 2, 0),
        ("d1720ddc-d6ad-4d78-8dd7-29539bbb73da", 5, 1),
        ("e2375f13-fd45-4087-abd1-c884acc6c736", 6, 0),
    ];
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let schema = Schema::new(&rel.schema).expect("schema");
    let mut seen = 0;
    rel.faces(|f, _| {
        let Some(&(id, n, outside)) = CARDS.iter().find(|c| c.0 == f.oracle_id) else {
            return;
        };
        seen += 1;
        let l = lower::judge(&schema, f).unwrap_or_else(|r| panic!("{id} refuses: {r:?}"));
        let body = l.card.abilities.iter().find_map(|a| match a {
            Ability::Spell(b) => Some(&b.effects),
            _ => None,
        });
        let es = body.expect("a spell");
        assert_eq!((lists(es), es.len()), (Some(n), outside + 1), "{id}");
    })
    .expect("faces decode");
    assert_eq!(seen, CARDS.len(), "every id is one face");
}

/// A choice nothing names keeps the refusal.
#[test]
fn a_choice_nothing_names_refuses() {
    let r = effects(&[choose(YOU), SCRY.to_owned()]);
    assert!(r.is_err(), "refuses: {r:?}");
}

/// Target 0 becomes "the colour of your choice" (`mode`) for `duration`.
fn becomes(mode: &str, duration: &str) -> String {
    format!(
        r#"{{"kind":"Effect","args":{{"result":4294967294,"operation":{{"kind":"CreateContinuousEffect","args":{{"affected":{{"Objects":{{"kind":"One","args":{{"kind":"Target","args":{{"index":0,"slot":0}}}}}}}},"changes":[{{"kind":"ChosenColor","args":{{"mode":"{mode}"}}}}],"duration":"{duration}","evaluation":"Snapshot","source":{{"kind":"Source"}}}}}}}}}}"#
    )
}

/// The colours a lowered "becomes the colour" list sets on target 0.
fn set_colours(l: &[Effect]) -> Option<Vec<Colour>> {
    match l {
        [Effect::Continuous(x)] if x.on == Recipient::Target(0) => match &x.changes[..] {
            [Change::Cda(c)] => match &c.change {
                CdaChange::Colors { colours, .. } => Some(colours.clone()),
                _ => None,
            },
            _ => None,
        },
        _ => None,
    }
}

/// CR 608.2d, 613.1e, 611.2a: the `ChosenColor` change after the choice is
/// five lists, each setting its own colour.
#[test]
fn becomes_the_colour_of_your_choice_is_five_lists() {
    for duration in ["EndOfTurn", "Indefinite"] {
        let es = effects(&[choose(YOU), becomes("Set", duration)]).expect("lowers");
        let [Effect::ChooseAmong(lists)] = &es[..] else {
            panic!("one choice: {es:?}");
        };
        let got: Vec<_> = lists.iter().map(|l| set_colours(l)).collect();
        let want = [Colour::W, Colour::U, Colour::B, Colour::R, Colour::G]
            .map(|c| Some(vec![c]))
            .to_vec();
        assert_eq!(got, want, "one colour per list, in W U B R G order");
    }
}

/// A `ChosenColor` change with no choice before it keeps its refusal.
#[test]
fn a_chosen_colour_with_no_choice_refuses() {
    let r = effects(&[becomes("Set", "EndOfTurn")]);
    assert!(
        r.as_ref().is_err_and(|e| e.contains("ChosenColor")),
        "refuses on the change: {r:?}"
    );
}

/// The pool cards of "becomes the colour of your choice" (a target until end
/// of turn, one with no end, any number of targets) lower, by Oracle id.
#[test]
fn the_three_becomes_cards_lower() {
    let Some(dir) = ogram::default_dir() else {
        println!("chosen: SKIP: {}", ogram::ABSENT);
        return;
    };
    const IDS: [&str; 3] = [
        "9c9579c5-7edf-41ca-8595-713ca9245576",
        "61473d8e-45f1-4753-918d-04918a466031",
        "9a7e2298-8855-43a7-8cb1-4b31e4058c3f",
    ];
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let schema = Schema::new(&rel.schema).expect("schema");
    let mut seen = 0;
    rel.faces(|f, _| {
        if !IDS.contains(&f.oracle_id.as_str()) {
            return;
        }
        seen += 1;
        if let Err(r) = lower::judge(&schema, f) {
            panic!("{} refuses: {r:?}", f.oracle_id);
        }
    })
    .expect("faces decode");
    assert_eq!(seen, 3, "every id is one face");
}

/// The choice of one or more colours: at least one, no options listed.
fn choose_many() -> String {
    choose(YOU)
        .replace(r#""Exactly""#, r#""AtLeast""#)
        .replace(
            ANY_COLOUR,
            "[]",
        )
}

/// The colour mask a "becomes the colours" list sets on target 0.
fn mask(l: &[Effect]) -> Option<u8> {
    set_colours(l).map(|cs| cs.iter().fold(0, |m, c| m | 1 << (*c as u8)))
}

/// CR 105.1, 105.3, 608.2d, 613.1e: "the colour or colours of your choice" is one
/// `ChooseSubset` of the five colours: every non-empty set is exactly one list, list
/// `m - 1` for the set of mask `m`.
#[test]
fn the_colours_of_your_choice_are_the_thirty_one_sets() {
    let es = effects(&[choose_many(), becomes("Set", "Indefinite")]).expect("lowers");
    let [Effect::ChooseSubset(lists)] = &es[..] else {
        panic!("one choice: {es:?}");
    };
    assert_eq!(lists.len(), 31, "2^5 - 1 sets");
    for (i, leaf) in lists.iter().enumerate() {
        let want = u8::try_from(i + 1).expect("5 bits");
        assert_eq!(mask(leaf), Some(want), "list {i}");
    }
}

/// A choice of colours read as one colour keeps the refusal, and so does
/// one with no `ChosenColor` change.
#[test]
fn the_colours_choice_read_as_one_colour_refuses() {
    assert!(effects(&[choose_many(), protect(CHOSEN)]).is_err());
    assert!(effects(&[choose_many(), SCRY.to_owned()]).is_err());
}

/// The pool cards of "the colour or colours of your choice" lower, by Oracle
/// id: seven; the eighth also pays with a player action and keeps its refusal.
#[test]
fn the_colours_of_your_choice_cards_lower() {
    let Some(dir) = ogram::default_dir() else {
        println!("chosen: SKIP: {}", ogram::ABSENT);
        return;
    };
    const IDS: [&str; 7] = [
        "3b0cea17-9baf-43c7-9f01-44f255e9d687",
        "564c785b-c2fb-4857-a5bf-a14ae2cf6c93",
        "77f34281-6f93-4043-a13d-8d83014e7620",
        "7d5126a9-ab81-4de6-817d-3b4b84c7ca5f",
        "988aaf54-2e46-4afc-ae37-b0a01191a1f1",
        "a9a0605d-295a-47e6-9f49-3c82a7ef1e7b",
        "d4a3c9a5-3c91-4135-a19d-98eb5bcf5e00",
    ];
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let schema = Schema::new(&rel.schema).expect("schema");
    let mut seen = 0;
    rel.faces(|f, _| {
        if !IDS.contains(&f.oracle_id.as_str()) {
            return;
        }
        seen += 1;
        if let Err(r) = lower::judge(&schema, f) {
            panic!("{} refuses: {r:?}", f.oracle_id);
        }
    })
    .expect("faces decode");
    assert_eq!(seen, 7, "every id is one face");
}

/// CR 608.2d, 105.3, 205.2a: a listed card-type choice read by `ChosenFilter`
/// and a colour choice read by `SettableColor/TheChosenColor` lower through
/// `lower::chosen`.
#[test]
fn chosen_filter_card_type_and_settable_colour_lower() {
    let Some(dir) = ogram::default_dir() else {
        println!("chosen: SKIP: {}", ogram::ABSENT);
        return;
    };
    const IDS: [&str; 3] = [
        "3ea060d8-449c-4a5e-8883-b45bd7707b5b",
        "6052822d-47a2-4d69-a32d-40cdd600d7a9",
        "f905b72d-734a-44e8-b118-c8de889994a9",
    ];
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let schema = Schema::new(&rel.schema).expect("schema");
    let mut seen = 0;
    rel.faces(|f, _| {
        if !IDS.contains(&f.oracle_id.as_str()) {
            return;
        }
        seen += 1;
        if let Err(r) = lower::judge(&schema, f) {
            panic!("{} refuses: {r:?}", f.oracle_id);
        }
    })
    .expect("faces decode");
    assert_eq!(seen, 3, "every id is one face");
}
