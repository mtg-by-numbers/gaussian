//! Lowering of "that has <keyword family>" (CR 702.51a, 702.147, 702.164;
//! #4398): `ObjectFilter::HasKeywordFamily` is the signature bit where the
//! family has one (decayed, toxic), one fact of the face for convoke, flashback,
//! unearth, morph and suspend, and a refusal by name for every other family.

gx_alloc::install!();

use gx_front::fields;
use gx_front::json::{Value, parse};
use gx_front::lower::filter::filter;
use gx_front::lower::index::Index;
use gx_front::ogram::{self, Release};
use gx_ir::filter::{Filter, KeywordFamily};
use gx_ir::keyword::Keyword;

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

fn family(name: &str) -> String {
    format!(r#"{{"kind":"HasKeywordFamily","args":"{name}"}}"#)
}

/// A family with a bit, or a face fact, lowers to its own leaf and reads every field.
#[test]
fn mapped_families_lower_and_read_every_field() {
    let cases = [
        ("Decayed", Filter::Keyword(Keyword::Decayed)),
        ("Toxic", Filter::Keyword(Keyword::Toxic(0))),
        ("Convoke", Filter::HasFamily(KeywordFamily::Convoke)),
        ("Flashback", Filter::HasFamily(KeywordFamily::Flashback)),
        ("Unearth", Filter::HasFamily(KeywordFamily::Unearth)),
        ("Morph", Filter::HasFamily(KeywordFamily::Morph)),
        ("Disguise", Filter::HasFamily(KeywordFamily::Disguise)),
        ("Suspend", Filter::HasFamily(KeywordFamily::Suspend)),
        ("Kicker", Filter::HasFamily(KeywordFamily::Kicker)),
        ("Warp", Filter::HasFamily(KeywordFamily::Warp)),
        ("Disturb", Filter::HasFamily(KeywordFamily::Disturb)),
        ("Cascade", Filter::Keyword(Keyword::Cascade)),
        ("Protection", Filter::Keyword(Keyword::Protection(0))),
        ("Hexproof", Filter::HasFamily(KeywordFamily::AnyHexproof)),
        ("DoctorsCompanion", Filter::HasFamily(KeywordFamily::DoctorsCompanion)),
        ("Partner", Filter::HasFamily(KeywordFamily::Partner)),
        ("Freerunning", Filter::HasFamily(KeywordFamily::Freerunning)),
        ("Awaken", Filter::HasFamily(KeywordFamily::Awaken)),
        ("Fading", Filter::HasFamily(KeywordFamily::Fading)),
        ("LevelUp", Filter::HasFamily(KeywordFamily::LevelUp)),
        ("Modular", Filter::HasFamily(KeywordFamily::Modular)),
        ("Rampage", Filter::HasFamily(KeywordFamily::Rampage)),
    ];
    for (name, want) in cases {
        let v = json(&family(name));
        let (res, ledger) = fields::armed(&v, || filter(&v));
        assert_eq!(res.expect("the family lowers"), want, "{name}");
        let unread = ledger.unread(&v);
        assert!(unread.is_empty(), "unread fields for {name}: {unread:?}");
    }
}

/// "With islandwalk" is a word, and every other landwalk keeps its refusal, named.
#[test]
fn of_the_landwalks_islandwalk_alone_is_asked_for() {
    let walk = |land: &str| {
        let land = format!(r#"{{"kind":"Subtype","args":"{land}"}}"#);
        json(&format!(r#"{{"kind":"HasKeyword","args":{{"kind":"Landwalk","args":{land}}}}}"#))
    };
    let island = filter(&walk("Island")).expect("islandwalk lowers");
    assert_eq!(island, Filter::HasFamily(KeywordFamily::Islandwalk));
    assert_eq!(filter(&walk("Swamp")).expect_err("refused"), "Keyword::Landwalk");
}

/// The negation lowers around the leaf.
#[test]
fn a_negated_family_lowers() {
    let v = json(&format!(r#"{{"kind":"Not","args":{}}}"#, family("Convoke")));
    assert_eq!(
        filter(&v).expect("lowers"),
        Filter::Not(Box::new(Filter::HasFamily(KeywordFamily::Convoke)))
    );
}

/// A family with no bit and no fact keeps its refusal, named.
#[test]
fn other_families_refuse_by_name() {
    for name in ["Foretell", "Madness"] {
        let err = filter(&json(&family(name))).expect_err("refused");
        assert_eq!(err, format!("KeywordFamily::{name}"));
    }
}

/// "With an activated ability" of a kind is a family, "with a mana ability" one that a triggered
/// ability has too (CR 605.1); a kind the reader does not know refuses.
#[test]
fn the_kinds_of_activated_ability_are_families() {
    let of = |k: &str| filter(&json(&format!(r#"{{"kind":"HasActivatedAbility","args":{k}}}"#)));
    for (k, family) in [
        (r#""Cycling""#, KeywordFamily::Cycling),
        (r#""Any""#, KeywordFamily::Activated),
        (r#""Mana""#, KeywordFamily::ManaAbility),
        (r#"{"Not":"Mana"}"#, KeywordFamily::ActivatedNotMana),
    ] {
        assert_eq!(of(k), Ok(Filter::HasFamily(family)), "{k}");
    }
    for k in [r#"{"Not":"Cycling"}"#, r#"{"Is":"TapSymbolInCost"}"#, r#""Loyalty""#] {
        assert_eq!(of(k), Err("ObjectFilter::HasActivatedAbility".to_owned()), "{k}");
    }
}

/// "With no abilities" is the negation of having any (CR 113.1a), and "double-faced" a family.
#[test]
fn no_abilities_and_double_faced_are_families() {
    let of = |k: &str| filter(&json(&format!(r#"{{"kind":"State","args":"{k}"}}"#)));
    let any = Filter::HasFamily(KeywordFamily::AnyAbility);
    assert_eq!(of("NoAbilities"), Ok(Filter::Not(Box::new(any))));
    assert_eq!(of("DoubleFaced"), Ok(Filter::HasFamily(KeywordFamily::DoubleFaced)));
}

/// Real pool cards whose only reason was the family now lower, and the ones
/// with another reason keep that one.
#[test]
fn release_family_cards() {
    let Some(dir) = ogram::default_dir() else {
        println!("keyword_family_filter: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = Release::open(&dir).expect("the pinned release checks");
    let ix = Index::open(&rel).expect("lowered cache index");
    let lowers = [
        ("b2d4ce3c-00b1-4a72-b652-4c129475080f", "HasFamily(Convoke)"),
        ("06d219ff-0083-4c2a-b5b3-2b84bb58f57e", "Toxic"),
        ("1c832491-6b78-49c6-baf2-63f17847f5f5", "Toxic"),
        ("4c11bda3-903f-4b7c-9e5e-f6c5c91977cf", "Toxic"),
        // "exiles all cards with flashback" and "cards with flashback you own in exile".
        ("37feb05b-1f69-4d0d-837c-592461a431e0", "HasFamily(Flashback)"),
        ("d3455e93-3a05-42db-945d-c4c85f4ac827", "HasFamily(Flashback)"),
        // "If it's a double-faced card, you may transform it" of a card put onto battlefield.
        ("62916107-14c0-4516-9fed-a032b1a80e5d", "HasFamily(DoubleFaced)"),
    ];
    for (id, needle) in lowers {
        let lowered = ix
            .lower_one(id)
            .unwrap_or_else(|e| panic!("lower_one({id}) failed: {e:?}"))
            .unwrap_or_else(|| panic!("{id} should lower"));
        let dbg = format!("{:?}", lowered.card.abilities);
        assert!(dbg.contains(needle), "{id}: expected {needle} in {dbg}");
    }
    // Another reason keeps this one out of the lowered index: a "protected
    // by" filter.
    let id = "39867856-c1f3-442a-abe9-53f8f73777d0";
    let got = ix.lower_one(id).expect("the index answers");
    assert!(got.is_none(), "{id} still refuses for its other reason");
}
