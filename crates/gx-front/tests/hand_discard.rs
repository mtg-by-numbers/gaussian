//! Lowering of `Reveal`/`LookAt(Zone(Hand))` + `ChooseObjects` + `DiscardObjects`
//! (`gx_front::lower::lanes::hand_discard`; CR 608.2d, 609.3, 701.9a, 701.20a, 701.20e).

gx_alloc::install!();

use gx_front::fields;
use gx_front::ir::ability::Ability;
use gx_front::ir::discard::Discard;
use gx_front::ir::effect::Effect;
use gx_front::ir::filter::{CardType, Filter, ObjSet, PlayerRef};
use gx_front::ir::value::Value as Num;
use gx_front::json::{Value, parse};
use gx_front::lower::ability;
use gx_front::lower::index::Index;
use gx_front::ogram::{self, Release};

const TARGET0: &str = r#"{"args":{"index":0,"slot":0},"kind":"Target"}"#;
const YOU: &str = r#"{"kind":"AbilityController"}"#;
const ONE: &str = r#"{"AsManyAsCan":{"args":1,"kind":"Constant"}}"#;

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

fn triple(rev: bool, from: &str, ch: &str, cnt: &str, flt: &str, o: i64, s: i64) -> Value {
    let hand = format!(
        r#"{{"args":{{"filter":{{"kind":"Any"}},"kind":"Card","scope":{{"Players":{{"players":{{"args":{from},"kind":"One"}},"zone":"Hand"}}}}}},"kind":"Zone"}}"#
    );
    let head = if rev {
        format!(r#"{{"args":{{"objects":{hand}}},"kind":"Reveal"}}"#)
    } else {
        format!(r#"{{"args":{{"objects":{hand},"player":{YOU}}},"kind":"LookAt"}}"#)
    };
    json(&format!(
        r#"{{"instructions":[
            {{"args":{{"operation":{head},"result":0}},"kind":"Effect"}},
            {{"args":{{"operation":{{"args":{{"constraints":[],"count":{cnt},"objects":{{"args":{{"filter":{flt},"objects":{{"args":{{"objects":{{"args":{o},"kind":"Observed"}},"zone":"Hand"}},"kind":"InZone"}}}},"kind":"Matching"}},"player":{ch}}},"kind":"ChooseObjects"}},"result":1}},"kind":"Effect"}},
            {{"args":{{"operation":{{"args":{{"objects":{{"args":{s},"kind":"Selected"}}}},"kind":"DiscardObjects"}},"result":4294967295}},"kind":"Effect"}}
        ]}}"#
    ))
}

fn chosen(filter: Filter, count: u8, reveal: bool) -> Effect {
    Effect::Discard(Box::new(Discard::ChosenFromHand {
        chooser: PlayerRef::You,
        from: PlayerRef::Target(0),
        filter,
        count,
        reveal,
    }))
}

#[test]
fn reveal_choose_discard_lowers_and_reads_all_fields() {
    let own = format!(r#"{{"args":{{"args":{TARGET0},"kind":"One"}},"kind":"OwnedBy"}}"#);
    let nl = format!(r#"{{"args":[{{"args":{{"args":"Land","kind":"CardType"}},"kind":"Not"}},{own}],"kind":"AllOf"}}"#);
    let two = r#"{"Exactly":{"args":2,"kind":"Constant"}}"#;
    let cases = [
        (triple(true, TARGET0, YOU, ONE, &nl, 0, 1), chosen(Filter::Not(Box::new(Filter::Type(CardType::Land))), 1, true)),
        (triple(false, TARGET0, YOU, two, &own, 0, 1), chosen(Filter::Any, 2, false)),
    ];
    for (body, want) in cases {
        let (res, ledger) = fields::armed(&body, || ability::body(Some(&body), Vec::new()));
        assert_eq!(res.expect("triple lowers").effects, vec![want]);
        let unread = ledger.unread(&body);
        assert!(unread.is_empty(), "unread fields: {unread:?}");
    }
}

/// A choice that may take fewer, or takes X, is `ChosenFromShown` of the whole hand
/// (`lanes::shown_discard`; CR 608.2d); a fixed, compulsory count never is.
#[test]
fn a_choice_the_fixed_count_cannot_say_lowers_and_reads_all_fields() {
    let own = format!(r#"{{"args":{{"args":{TARGET0},"kind":"One"}},"kind":"OwnedBy"}}"#);
    let cases = [
        (r#"{"UpTo":{"args":1,"kind":"Constant"}}"#, Num::Fixed(1), true),
        (r#"{"AsManyAsCan":{"kind":"AnnouncedX"}}"#, Num::X, false),
    ];
    for (text, count, upto) in cases {
        for reveal in [true, false] {
            let body = triple(reveal, TARGET0, YOU, text, &own, 0, 1);
            let (res, ledger) = fields::armed(&body, || ability::body(Some(&body), Vec::new()));
            let want = Effect::Discard(Box::new(Discard::ChosenFromShown {
                chooser: PlayerRef::You,
                from: PlayerRef::Target(0),
                shown: None,
                filter: Filter::Any,
                count: count.clone(),
                upto,
                reveal,
            }));
            assert_eq!(res.expect("the triple lowers").effects, vec![want]);
            let unread = ledger.unread(&body);
            assert!(unread.is_empty(), "unread fields: {unread:?}");
        }
    }
    // A count the parser may have written for "up to" is refused by name.
    let n = r#"{"AsManyAsCan":{"kind":"CountCounters","args":{}}}"#;
    let body = triple(false, TARGET0, YOU, n, &own, 0, 1);
    let err = ability::body(Some(&body), Vec::new()).expect_err("must refuse");
    assert!(err.contains("count of shown cards"), "{err}");
}

#[test]
fn out_of_scope_shapes_stay_refused() {
    let own = format!(r#"{{"args":{{"args":{TARGET0},"kind":"One"}},"kind":"OwnedBy"}}"#);
    for body in [
        triple(true, TARGET0, YOU, ONE, &own, 2, 1),
        triple(true, TARGET0, YOU, ONE, &own, 0, 2),
    ] {
        let err = ability::body(Some(&body), Vec::new()).expect_err("must refuse");
        // A hand look alone lowers (`look_at`), so a near miss of the triple may stop at its pick.
        let stops = ["Reveal", "LookAt", "ChooseObjects", "ObjectSet::Matching"];
        assert!(stops.iter().any(|k| err.contains(k)), "{err}");
    }
}

/// CR 701.9b, 608.2c: a player whose hand is looked at picks one of their own cards, then discards that card.
#[test]
fn a_player_picks_from_their_own_hand_that_was_looked_at() {
    let own = format!(r#"{{"args":{{"args":{TARGET0},"kind":"One"}},"kind":"OwnedBy"}}"#);
    let body = triple(false, TARGET0, TARGET0, ONE, &own, 0, 1);
    let got = ability::body(Some(&body), Vec::new()).expect("lowers").effects;
    let [Effect::LookAtHand(PlayerRef::Target(0)), Effect::Pick(p), Effect::Discard(d)] = got.as_slice() else {
        panic!("{got:?}");
    };
    assert_eq!((p.by, p.up_to, p.at_random), (PlayerRef::Target(0), false, false));
    assert!(matches!(&**d, Discard::Objects(ObjSet::Moved(_))), "{d:?}");
}

#[test]
fn release_hand_discard_cards_lower() {
    let Some(dir) = ogram::default_dir() else {
        println!("hand_discard: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = Release::open(&dir).expect("pinned release");
    let ix = Index::open(&rel).expect("lowered index");
    let nl = Filter::Not(Box::new(Filter::Type(CardType::Land)));
    let ncl = Filter::AllOf(vec![Filter::Not(Box::new(Filter::Type(CardType::Creature))), nl.clone()]);
    for (id, want) in [
        ("33d405ea-7a9a-4970-b70f-9c05d90dd6f0", chosen(ncl, 1, true)),
        ("7bb1b48b-aa6b-4064-9355-c43b0f509388", chosen(nl, 1, true)),
        ("68413337-ddb9-46f8-8c8e-f3d2d672c652", chosen(Filter::Any, 1, true)),
        ("ead5a2bf-f48a-43a2-89bb-df3cc587c843", chosen(Filter::Any, 1, false)),
    ] {
        let lowered = ix
            .lower_one(id)
            .unwrap_or_else(|e| panic!("lower_one({id}) failed: {e:?}"))
            .unwrap_or_else(|| panic!("{id} should lower"));
        let has = lowered.card.abilities.iter().any(|a| match a {
            Ability::Spell(b) | Ability::Activated { body: b, .. } | Ability::Triggered { body: b, .. } => {
                b.effects.contains(&want)
            }
            _ => false,
        });
        assert!(has, "{id}: expected {want:?} in {:?}", lowered.card.abilities);
    }
}
