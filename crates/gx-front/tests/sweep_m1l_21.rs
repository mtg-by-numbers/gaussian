//! M1L-21 through the census (`lower::judge`, the path the probe and the bench
//! take): a token created tapped (CR 111.1, 614.1d), and an entering
//! permanent's counters counted from a graveyard (CR 122.6, 614.1c, 614.12).
//!
//! Each fixture is the release's own JSON shape of one card face. A card whose
//! whole face judges clean is listed in `whole_faces_judge`.

gx_alloc::install!();

use gx_front::census::Schema;
use gx_front::json;
use gx_front::lower;
use gx_front::ogram::{self, FaceRec};

/// A 2/2 black Zombie token recipe.
const RECIPE: &str = r#"{"Defined":{"abilities":[],"abilities_of":null,"card_types":["Creature"],"chosen_color":false,"chosen_creature_type":false,"colors":["Black"],"name":"FromSubtypes","power_toughness":[{"args":2,"kind":"Constant"},{"args":2,"kind":"Constant"}],"subtypes":["Zombie"],"supertypes":[]}}"#;

/// "Create `count` 2/2 Zombie tokens", tapped or not, with an entry `extra`.
fn create(count: u32, tapped: bool, counters: &str) -> String {
    format!(
        r#"{{"args":{{"operation":{{"args":{{"entry":{{"controller":null,"counters":{counters},"states":[],"tapped":{tapped}}},"players":{{"args":{{"kind":"AbilityController"}},"kind":"One"}},"tokens":[{{"amount":{{"args":{count},"kind":"Constant"}},"recipe":{RECIPE},"words":"CreatingEffect"}}]}},"kind":"CreateTokens"}},"result":4294967295}},"kind":"Effect"}}"#
    )
}

/// A sorcery whose spell has `instructions`.
fn sorcery(instructions: &[&str]) -> String {
    format!(
        r#"{{"abilities":[{{"args":{{"announcement":{{"modes":null,"targets":[]}},"body":{{"instructions":[{}]}}}},"kind":"Spell"}}],
"characteristics":{{"card_types":["Sorcery"],"color_indicator":[],"defense":null,"loyalty":null,"mana_cost":null,"power_toughness":null,"subtypes":[],"supertypes":[]}}}}"#,
        instructions.join(",")
    )
}

/// The release's shape of "creature enters with a +1/+1 counter for each
/// `subtype` card in your graveyard", then a tapped token on casting a spell
/// of that subtype.
fn counted_creature(amount: &str) -> String {
    format!(
        r#"{{"abilities":[{{"args":{{"active":"SourceEntering","body":{{"instructions":[{{"args":{{"operation":{{"args":{{"change":{{"AddCounters":{{"amount":{amount},"kind":{{"PowerToughness":[1,1]}}}}}}}},"kind":"ModifyEvent"}},"result":4294967295}},"kind":"Effect"}}]}},"event":{{"Enter":{{"objects":{{"args":{{"kind":"Source"}},"kind":"SameObject"}}}}}}}},"kind":"Replacement"}},
{{"args":{{"announcement":{{"modes":null,"targets":[]}},"body":{{"instructions":[{tapped}]}},"event":{{"Spell":{{"event":"Cast","players":{{"args":{{"kind":"AbilityController"}},"kind":"One"}},"spells":{{"args":"Zombie","kind":"Subtype"}}}}}},"intervening_if":null,"limits":{{"per_turn":null,"total":null}}}},"kind":"Triggered"}}],
"characteristics":{{"card_types":["Creature"],"color_indicator":[],"defense":null,"loyalty":null,"mana_cost":null,"power_toughness":[2,2],"subtypes":["Zombie","Giant"],"supertypes":[]}}}}"#,
        tapped = create(1, true, "[]")
    )
}

/// `CountObjects` of the Zombie cards in your graveyard (the release's shape).
const ZOMBIES_IN_YARD: &str = r#"{"args":{"args":{"filter":{"args":"Zombie","kind":"Subtype"},"kind":"Card","scope":{"Players":{"players":{"args":{"kind":"AbilityController"},"kind":"One"},"zone":"Graveyard"}}},"kind":"Zone"},"kind":"CountObjects"}"#;

fn face_rec(card: &str) -> FaceRec {
    FaceRec {
        oracle_id: "00000000-0000-0000-0000-000000000000".into(),
        name: "Stub Card".into(),
        pool: true,
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        face_index: 0,
        printed_pt: "Known".into(),
        meld: None,
        card: json::parse(card.as_bytes()).expect("sample JSON parses"),
    }
}

/// The census verdict of the card `json`, `None` with no release.
fn judge_card(json: &str) -> Option<Result<lower::Lowered, Vec<String>>> {
    let Some(dir) = ogram::default_dir() else {
        println!("sweep_m1l_21: SKIP: {}", ogram::ABSENT);
        return None;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let schema = Schema::new(&rel.schema).expect("schema");
    Some(lower::judge(&schema, &face_rec(json)))
}

fn shown(l: &lower::Lowered) -> String {
    format!("{:?}", l.card.abilities)
}

/// CR 111.1, 614.1d: a token created tapped lowers to `CreateTokensTapped`.
#[test]
fn a_tapped_token_lowers_to_the_tapped_creation() {
    let Some(r) = judge_card(&sorcery(&[&create(13, true, "[]")])) else {
        return;
    };
    let l = r.expect("a tapped creation lowers through the census");
    let s = shown(&l);
    assert!(s.contains("CreateTokensTapped"), "{s}");
}

/// An untapped creation stays `CreateTokens`.
#[test]
fn an_untapped_token_stays_untapped() {
    let Some(r) = judge_card(&sorcery(&[&create(2, false, "[]")])) else {
        return;
    };
    let s = shown(&r.expect("lowers"));
    assert!(!s.contains("CreateTokensTapped"), "{s}");
}

/// A tapped creation with another entry change (counters) still refuses by
/// name: only the tapped bit is built.
#[test]
fn a_tapped_token_with_counters_refuses_the_entry() {
    let counters = r#"[{"amount":{"args":1,"kind":"Constant"},"kind":{"PowerToughness":[1,1]}}]"#;
    let Some(r) = judge_card(&sorcery(&[&create(1, true, counters)])) else {
        return;
    };
    let why = r.expect_err("counters on a created token are not built");
    assert!(why.iter().any(|w| w == "engine:token entry"), "{why:?}");
}

/// CR 122.6, 614.1c: "enters with a +1/+1 counter for each Zombie card in
/// your graveyard" lowers to a counted entry.
#[test]
fn a_counted_entry_lowers() {
    let Some(r) = judge_card(&counted_creature(ZOMBIES_IN_YARD)) else {
        return;
    };
    let l = r.expect("the counted entry and its tapped token lower");
    let s = shown(&l);
    assert!(s.contains("Count(Zone"), "{s}");
    assert!(s.contains("Graveyard"), "{s}");
}

/// A card count in hands lowers too (CR 122.6, 614.12); a count in exile,
/// where a card may be face down, keeps its refusal.
#[test]
fn a_count_of_another_zone_refuses() {
    let hand = ZOMBIES_IN_YARD.replace("Graveyard", "Hand");
    let Some(r) = judge_card(&counted_creature(&hand)) else {
        return;
    };
    let s = shown(&r.expect("a hand count lowers"));
    assert!(s.contains("Count(Zone") && s.contains("Hand"), "{s}");
    let exile = ZOMBIES_IN_YARD.replace("Graveyard", "Exile");
    let Some(r) = judge_card(&counted_creature(&exile)) else {
        return;
    };
    let why = r.expect_err("an exile count is not built");
    assert!(
        why.iter().any(|w| w == "shape:enter counter amount"),
        "{why:?}"
    );
}

/// The release's shape of "each player sacrifices `n` creatures" (`choose`
/// as given: `null` or an `AsManyAsCan` count).
fn sacrifice_creatures(choose: &str) -> String {
    format!(
        r#"{{"args":{{"operation":{{"args":{{"choose":{choose},"objects":{{"args":{{"filter":{{"args":"Creature","kind":"CardType"}},"kind":"Permanent","scope":{{"Shared":"Battlefield"}}}},"kind":"Zone"}},"players":{{"kind":"All"}}}},"kind":"Sacrifice"}},"result":4294967295}},"kind":"Effect"}}"#
    )
}

fn as_many(n: u32) -> String {
    format!(r#"{{"AsManyAsCan":{{"args":{n},"kind":"Constant"}}}}"#)
}

/// CR 701.21a, 101.4: "each player sacrifices six creatures, then you create
/// six tapped tokens" (the card's whole face) lowers to `SacrificeN` and the
/// tapped creation, and its whole face judges clean.
#[test]
fn each_player_sacrifices_n_lowers() {
    let face = sorcery(&[&sacrifice_creatures(&as_many(6)), &create(6, true, "[]")]);
    let Some(r) = judge_card(&face) else {
        return;
    };
    let s = shown(&r.expect("the whole face judges clean"));
    assert!(s.contains("SacrificeN"), "{s}");
    assert!(s.contains("count: 6"), "{s}");
    assert!(s.contains("CreateTokensTapped"), "{s}");
}

/// One pick stays `Sacrifice { one: true }`, no choice stays all of them.
#[test]
fn a_count_of_one_or_none_keeps_its_effect() {
    for (choose, one) in [(as_many(1), "one: true"), ("null".into(), "one: false")] {
        let Some(r) = judge_card(&sorcery(&[&sacrifice_creatures(&choose)])) else {
            return;
        };
        let s = shown(&r.expect("lowers"));
        assert!(!s.contains("SacrificeN") && s.contains(one), "{s}");
    }
}

/// A count of zero or one the compile cannot carry keeps the refusal.
#[test]
fn an_unbuilt_sacrifice_count_refuses() {
    for n in [0, 128] {
        let Some(r) = judge_card(&sorcery(&[&sacrifice_creatures(&as_many(n))])) else {
            return;
        };
        let why = r.expect_err("not built");
        assert!(why.iter().any(|w| w == "shape:sacrifice count"), "{why:?}");
    }
}
