//! Lowering of two-instruction `ChooseObjects(DamageSources)` +
//! `CreateReplacement(NextOccurrence)` prevention shields
//! (`gx_front::lower::replace_made`; CR 608.2d, 615.1, 615.6, 615.9).

gx_alloc::install!();

use gx_front::fields;
use gx_front::ir::ability::Ability;
use gx_front::ir::effect::{Effect, Recipient};
use gx_front::ir::filter::{CardType, Colour, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet};
use gx_front::ir::shield::{DamageClass, MadeEvent, NextSource, NextThen, NextTime, RedirectTo};
use gx_front::json::{Value, parse};
use gx_front::lower::ability;
use gx_front::lower::index::Index;
use gx_front::ogram::{self, Release};

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

fn chosen(sources: Filter, to: Option<Recipient>) -> Effect {
    Effect::PreventNextFromChosenSource { sources, to }
}

fn next(from: NextSource, to: Option<Recipient>, then: NextThen) -> Effect {
    Effect::NextTimeFrom(Box::new(NextTime { from, to, then }))
}

fn any() -> NextSource {
    NextSource::Chosen(Filter::Any)
}

fn on(o: ObjRef) -> NextSource {
    NextSource::Object(o)
}

const PREVENT: &str = r#"{"args":{"change":{"PreventDamage":"All"}},"kind":"ModifyEvent"}"#;
const ANY_SRC: &str = r#"{"kind":"Any"}"#;
const YOU_REC: &str = r#"{"Players":{"args":{"kind":"AbilityController"},"kind":"One"}}"#;
const TARGET_REC: &str = r#"{"Target":{"index":0,"slot":0}}"#;
const SAME_TARGET: &str =
    r#"{"Objects":{"args":{"args":{"index":0,"slot":0},"kind":"Target"},"kind":"SameObject"}}"#;
const ATTACHED_LKI: &str = r#"{"Objects":{"args":{"args":{"kind":"Source"},"kind":"AttachedToCurrentOrLastKnown"},"kind":"SameObject"}}"#;

#[allow(clippy::too_many_arguments)]
fn pair_body(
    res: i64,
    src: &str,
    rec: &str,
    ref_res: i64,
    lim: &str,
    dur: &str,
    dmg: &str,
    ops: &[&str],
) -> Value {
    let body: Vec<String> = ops
        .iter()
        .map(|op| format!(r#"{{"args":{{"operation":{op},"result":4294967295}},"kind":"Effect"}}"#))
        .collect();
    json(&format!(
        r#"{{"instructions":[
            {{"args":{{"operation":{{"args":{{"constraints":[],"count":{{"Exactly":{{"args":1,"kind":"Constant"}}}},
            "objects":{{"args":{src},"kind":"DamageSources"}},
            "player":{{"kind":"AbilityController"}}}},"kind":"ChooseObjects"}},"result":{res}}},"kind":"Effect"}},
            {{"args":{{"operation":{{"args":{{"body":{{"instructions":[{}]}},"duration":{dur:?},
            "event":{{"Damage":{{"grouping":"SourceRecipient","kind":{dmg:?},"recipients":{rec},"source_kind":"Any",
            "sources":{{"args":{{"args":{{"index":0,"phase":"Before","result":{ref_res}}},"kind":"Result"}},"kind":"SameObject"}},
            "subject":"Recipient"}}}},"limit":{lim}}},"kind":"CreateReplacement"}},"result":4294967294}},"kind":"Effect"}}
        ]}}"#,
        body.join(",")
    ))
}

fn plain(src: &str, rec: &str) -> Value {
    pair_body(0, src, rec, 0, r#""NextOccurrence""#, "EndOfTurn", "Any", &[PREVENT])
}

/// CR 608.2d, 615.1, 615.6, 615.9: source filters (`Any`, `Color`, `CardType`,
/// `AnyOf`, `Chosen(Color)`) and recipients (`You`, `AttachedToSourceLki`,
/// `Target`, `Objects(SameObject(Target))`, `Any`) lower with zero unread fields.
#[test]
fn shapes_lower_and_read_all_fields() {
    let you = || Some(Recipient::Players(PlayerSet::One(PlayerRef::You)));
    let br = Filter::AnyOf(vec![Filter::Colour(Colour::B), Filter::Colour(Colour::R)]);
    let br_json =
        r#"{"args":[{"args":"Black","kind":"Color"},{"args":"Red","kind":"Color"}],"kind":"AnyOf"}"#;
    let cases = [
        (plain(ANY_SRC, YOU_REC), chosen(Filter::Any, you())),
        (plain(r#"{"args":"Red","kind":"Color"}"#, YOU_REC), chosen(Filter::Colour(Colour::R), you())),
        (plain(r#"{"args":"Artifact","kind":"CardType"}"#, YOU_REC), chosen(Filter::Type(CardType::Artifact), you())),
        (plain(br_json, r#""Any""#), chosen(br, None)),
        (plain(r#"{"args":"Color","kind":"Chosen"}"#, YOU_REC), chosen(Filter::ChosenColour, you())),
        (plain(ANY_SRC, ATTACHED_LKI), chosen(Filter::Any, Some(Recipient::Objects(ObjSet::One(ObjRef::AttachedToSourceLki))))),
        (plain(ANY_SRC, TARGET_REC), chosen(Filter::Any, Some(Recipient::Target(0)))),
        (plain(ANY_SRC, SAME_TARGET), chosen(Filter::Any, Some(Recipient::Objects(ObjSet::One(ObjRef::Target(0)))))),
    ];
    for (body, want) in cases {
        let (res, ledger) = fields::armed(&body, || ability::body(Some(&body), Vec::new()));
        assert_eq!(res.expect("pair lowers").effects, vec![want]);
        let unread = ledger.unread(&body);
        assert!(unread.is_empty(), "unread fields: {unread:?}");
    }
}

/// Damage from the chosen source dealt to a target instead is a made replacement that keeps the
/// source (CR 609.7a), and so are one that lasts (never silently lowered to `ONCE`), a combat-only one
/// and one for `Players(All)`. Out-of-scope shapes stay refused: extra body instructions that name no
/// result, non-`EndOfTurn` and a mismatched `Result` id. (A source filter the row can't check again is refused
/// by the compiler.)
#[test]
fn out_of_scope_shapes_stay_refused() {
    let redirect = r#"{"args":{"change":{"RedirectDamage":{"amount":"All","recipients":{"args":{"args":{"args":{"index":0,"slot":1},"kind":"Target"},"kind":"One"},"kind":"Objects"}}}},"kind":"ModifyEvent"}"#;
    let redirect_you = r#"{"args":{"change":{"RedirectDamage":{"amount":"All","recipients":{"args":{"args":{"kind":"AbilityController"},"kind":"One"},"kind":"Players"}}}},"kind":"ModifyEvent"}"#;
    let gain_life = r#"{"args":{"amount":{"args":1,"kind":"Performed"},"players":{"args":{"kind":"AbilityController"},"kind":"One"}},"kind":"GainLife"}"#;
    let moved = pair_body(0, ANY_SRC, YOU_REC, 0, r#""NextOccurrence""#, "EndOfTurn", "Any", &[redirect]);
    let made = ability::body(Some(&moved), Vec::new()).expect("lowers").effects;
    assert!(
        matches!(made.as_slice(), [Effect::MakeReplacement(m)] if m.once && m.chosen == Some(Filter::Any)),
        "{made:?}"
    );
    // What the shield of a chosen source keeps of its text: that it lasts, combat alone, and whom it is for.
    let kept = |body: &Value| {
        let made = ability::body(Some(body), Vec::new()).expect("lowers").effects;
        let [Effect::MakeReplacement(m)] = made.as_slice() else {
            panic!("{made:?}")
        };
        assert_eq!(m.chosen, Some(Filter::Any));
        let MadeEvent::Damage { kind, to, .. } = &m.event;
        (m.once, *kind, format!("{to:?}").contains("Some(All)"))
    };
    let lasts = pair_body(0, ANY_SRC, YOU_REC, 0, r#""UntilExpired""#, "EndOfTurn", "Any", &[redirect_you]);
    assert_eq!(kept(&lasts), (false, DamageClass::Any, false));
    let combat = pair_body(0, ANY_SRC, YOU_REC, 0, r#""NextOccurrence""#, "EndOfTurn", "Combat", &[PREVENT]);
    assert_eq!(kept(&combat), (true, DamageClass::Combat, false));
    let all = pair_body(0, ANY_SRC, r#"{"Players":{"kind":"All"}}"#, 0, r#""NextOccurrence""#, "EndOfTurn", "Any", &[PREVENT]);
    assert_eq!(kept(&all), (true, DamageClass::Any, true));
    let refused = [
        pair_body(0, ANY_SRC, YOU_REC, 0, r#""NextOccurrence""#, "EndOfTurn", "Any", &[PREVENT, gain_life]),
        pair_body(0, ANY_SRC, YOU_REC, 0, r#""NextOccurrence""#, "Indefinite", "Any", &[PREVENT]),
        pair_body(0, ANY_SRC, YOU_REC, 1, r#""NextOccurrence""#, "EndOfTurn", "Any", &[PREVENT]),
    ];
    for body in &refused {
        let err = ability::body(Some(body), Vec::new()).expect_err("must refuse");
        // The pick alone lowers (`pick_set`), so a near miss may stop at its read.
        let stops = ["ChooseObjects", "shape:pick"];
        assert!(stops.iter().any(|k| err.contains(k)), "{err}");
    }
    let all_turn = pair_body(0, ANY_SRC, YOU_REC, 0, r#""UntilExpired""#, "EndOfTurn", "Any", &[PREVENT]);
    let got = ability::body(Some(&all_turn), Vec::new()).expect("all-turn chosen source lowers");
    let you = Some(Recipient::Players(PlayerSet::One(PlayerRef::You)));
    assert_eq!(got.effects, vec![next(any(), you, NextThen::AllThisTurn)]);
}

/// CR 615.5: the life gained is the damage this shield prevented and goes to its
/// controller; a gain by another player or of another number refuses.
#[test]
fn a_prevention_followed_by_its_life_lowers() {
    let you = || Some(Recipient::Players(PlayerSet::One(PlayerRef::You)));
    let body = |performed: u32, who: &str| {
        let text = format!(
            r#"{{"instructions":[
            {{"args":{{"operation":{{"args":{{"constraints":[],"count":{{"Exactly":{{"args":1,"kind":"Constant"}}}},
            "objects":{{"args":{ANY_SRC},"kind":"DamageSources"}},
            "player":{{"kind":"AbilityController"}}}},"kind":"ChooseObjects"}},"result":0}},"kind":"Effect"}},
            {{"args":{{"operation":{{"args":{{"body":{{"instructions":[
            {{"args":{{"operation":{PREVENT},"result":1}},"kind":"Effect"}},
            {{"args":{{"operation":{{"args":{{"amount":{{"args":{performed},"kind":"Performed"}},
            "players":{who}}},"kind":"GainLife"}},"result":4294967295}},"kind":"Effect"}}]}},
            "duration":"EndOfTurn","event":{{"Damage":{{"grouping":"SourceRecipient","kind":"Any",
            "recipients":{YOU_REC},"source_kind":"Any",
            "sources":{{"args":{{"args":{{"index":0,"phase":"Before","result":0}},"kind":"Result"}},"kind":"SameObject"}},
            "subject":"Recipient"}}}},"limit":"NextOccurrence"}},"kind":"CreateReplacement"}},"result":4294967294}},"kind":"Effect"}}
            ]}}"#
        );
        let body = json(&text);
        let (res, ledger) = fields::armed(&body, || ability::body(Some(&body), Vec::new()));
        res.map(|b| (b.effects, ledger.unread(&body).len()))
    };
    let you_gain = r#"{"args":{"kind":"AbilityController"},"kind":"One"}"#;
    let want = next(any(), you(), NextThen::GainLife);
    assert_eq!(body(1, you_gain), Ok((vec![want], 0)));
    assert!(body(0, you_gain).is_err(), "the choice is no amount");
    let all = body(1, r#"{"kind":"All"}"#).expect("lowers").0;
    let [Effect::MakeReplacement(m)] = all.as_slice() else {
        panic!("{all:?}")
    };
    let text = format!("{:?}", m.then.as_ref().expect("a text that follows").text.effects);
    assert!(text.contains("GainLife") && text.contains("All"), "everyone gains: {text}");
}

/// CR 608.2d, 615.1, 615.6, 615.9: real release cards lower whole through
/// `Index::open`, while a half-damage card stays refused.
#[test]
fn release_chosen_source_cards_lower() {
    let Some(dir) = ogram::default_dir() else {
        println!("prevent_source: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = Release::open(&dir).expect("the pinned release checks");
    let ix = Index::open(&rel).expect("lowered cache index");
    let you = || Some(Recipient::Players(PlayerSet::One(PlayerRef::You)));
    let br = Filter::AnyOf(vec![Filter::Colour(Colour::B), Filter::Colour(Colour::R)]);
    let cases = [
        ("35e2730e-b3aa-4080-aae8-7b3ad1e59848", chosen(Filter::Any, Some(Recipient::Objects(ObjSet::One(ObjRef::AttachedToSourceLki))))),
        ("df2738fe-9cd1-4347-8808-105fcfde1190", chosen(Filter::Colour(Colour::R), you())),
        ("092dd5be-da62-4198-b7fa-0813f075047c", chosen(Filter::Colour(Colour::U), you())),
        ("2e61e9c0-a2b9-4a24-8cb0-5160accce183", chosen(Filter::Type(CardType::Artifact), you())),
        ("605dd1b5-8946-4bd0-b31b-e99bf63a1bc4", chosen(Filter::Type(CardType::Land), you())),
        ("b03eb0c4-89a4-420d-8a23-1a868a07d9cf", chosen(br, you())),
        ("e2f73743-95e7-4f03-9b98-5ab5ebc4b724", chosen(Filter::Colour(Colour::B), None)),
        ("4ad57fbf-69f3-4367-b061-ed8e0b83b9af", chosen(Filter::Any, Some(Recipient::Target(0)))),
        ("c425fe26-0027-4319-80a9-a053925651cb", chosen(Filter::Any, Some(Recipient::Objects(ObjSet::One(ObjRef::Target(0)))))),
        ("2c964157-d414-4d4e-822b-12ce61e882ff", chosen(Filter::Any, you())),
        ("022dae2e-7fc3-486e-9168-59652d9ab21c", chosen(Filter::ChosenColour, you())),
        // CR 615.5, 614.9: what follows the next damage of a chosen source, of a target
        // and of the permanent itself.
        ("1e1d4d81-4a45-41b5-a781-ae2227b4f4c0", next(any(), you(), NextThen::GainLife)),
        ("ddfc7dac-f921-4529-935c-6c588890c522", next(any(), you(), NextThen::ExileTop)),
        ("21565b0d-f814-49ca-8613-f40040c4ba6c", next(any(), None, NextThen::ToItsController)),
        ("994bcde3-4a76-403d-a6e1-88609a13a99c", next(on(ObjRef::Target(0)), None, NextThen::GainLife)),
        ("44db1ff5-7082-4da4-8f4f-4a2d2e3d7666", next(on(ObjRef::Target(0)), None, NextThen::Prevented)),
        ("9d96671c-7a98-48ec-b479-bc451e18264d", next(on(ObjRef::Source), you(), NextThen::Prevented)),
        // CR 614.9: the next damage a chosen source would deal to the target is dealt to you.
        (
            "1e105ab7-fb10-4cfd-ac2f-5e11488cf1b0",
            Effect::RedirectNext {
                shield: Box::new(chosen(Filter::Any, Some(Recipient::Objects(ObjSet::One(ObjRef::Target(0)))))),
                dest: RedirectTo::Controller,
            },
        ),
    ];
    for (id, want) in cases {
        let lowered = ix
            .lower_one(id)
            .unwrap_or_else(|e| panic!("lower_one({id}) failed: {e:?}"))
            .unwrap_or_else(|| panic!("{id} should lower"));
        let has = lowered.card.abilities.iter().any(|a| match a {
            Ability::Spell(b)
            | Ability::Activated { body: b, .. }
            | Ability::Triggered { body: b, .. } => b.effects.contains(&want),
            _ => false,
        });
        assert!(has, "{id}: expected {want:?} in {:?}", lowered.card.abilities);
    }
}
