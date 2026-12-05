//! Lowering of the look-and-arrange chains (`gx_front::lower::lanes::m1p_look`,
//! CR 701.20a, 701.20e, 401.4, 701.23a): look at the top card and keep the
//! rest on top, reveal the top X and put any number onto the battlefield with
//! the rest to the graveyard, and put a searched-for card on top of the library.
//!
//! The release trees are read from the pinned card data and named by Oracle id
//! only; the refusal samples are hand-written JSON literals in the parser's
//! shape.

gx_alloc::install!();

use gx_front::census::Schema;
use gx_front::ir::ability::Ability;
use gx_front::ir::effect::{Destination, Effect};
use gx_front::ir::filter::{Filter, PlayerRef};
use gx_front::ir::library::{Dest, Library, Rest, Take};
use gx_front::ir::value::Value as Num;
use gx_front::json::{self, Value};
use gx_front::lower::{self, ability};
use gx_front::ogram::{self, FaceRec};

const TOP_CARD: &str = "c02c5547-b9c9-4b2d-9d12-e87bfba8f2d2";
const FOUND_ON_TOP: &str = "5b8e0913-47e9-4d56-971d-abd91b0f7587";
const DIG: &str = "e2487868-f386-438e-a73f-b494f6d35fac";
const MANDATORY: &str = "07a0cba9-8768-4fd9-a3d5-b0f83b4bf8e8";

const YOU: &str = r#"{"kind":"AbilityController"}"#;

fn json(s: &str) -> Value {
    json::parse(s.as_bytes()).expect("sample JSON parses")
}

/// Every effect of every body of a lowered face, nested `May` bodies flattened.
fn effects(abilities: &[Ability]) -> Vec<Effect> {
    fn flat(e: &Effect, out: &mut Vec<Effect>) {
        if let Effect::May(inner) = e {
            inner.iter().for_each(|x| flat(x, out));
        } else {
            out.push(e.clone());
        }
    }
    let mut out = Vec::new();
    for a in abilities {
        match a {
            Ability::Spell(b) | Ability::Triggered { body: b, .. } => {
                b.effects.iter().for_each(|e| flat(e, &mut out));
            }
            _ => {}
        }
    }
    out
}

fn lib(l: Library) -> Effect {
    Effect::Library(Box::new(l))
}

/// The lowering of each named face of the pinned release: `(id, judge result)`.
type Verdict = (String, Result<Vec<Effect>, Vec<String>>);

fn judged(ids: &[&str]) -> Option<Vec<Verdict>> {
    let Some(dir) = ogram::default_dir() else {
        println!("look_arrange: SKIP: {}", ogram::ABSENT);
        return None;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let schema = Schema::new(&rel.schema).expect("schema");
    let mut out = Vec::new();
    rel.faces(|f, _| {
        if ids.contains(&f.oracle_id.as_str()) {
            let r = lower::judge(&schema, f).map(|l| effects(&l.card.abilities));
            out.push((f.oracle_id.clone(), r));
        }
    })
    .expect("faces decode");
    Some(out)
}

/// CR 701.20e, 701.20a, 401.4: look at the top card, may put it into your hand
/// when it passes the filter, the rest stays on top.
#[test]
fn look_top_card_keep_rest_on_top_lowers() {
    let Some(got) = judged(&[TOP_CARD]) else {
        return;
    };
    let [(_, Ok(fx))] = got.as_slice() else {
        panic!("the look-at-the-top card must lower: {got:?}");
    };
    let [Effect::Library(l)] = fx.as_slice() else {
        panic!("one look effect, no `May` around it: {fx:?}");
    };
    let Library::LookArrange {
        player,
        n,
        take,
        reveal,
        to,
        tapped,
        rest,
        ..
    } = &**l
    else {
        panic!("expected LookArrange: {l:?}");
    };
    assert_eq!(*player, PlayerRef::You);
    assert_eq!(*n, Num::Fixed(1));
    assert_eq!(*take, Take::UpTo(1));
    assert!(*reveal);
    assert_eq!(*to, Dest::Zone(Destination::Hand));
    assert!(!*tapped);
    assert_eq!(*rest, Rest::Top);
}

/// CR 701.23a, 401.4: a searched-for card is revealed, the library shuffled,
/// the card put on top.
#[test]
fn search_then_put_on_top_lowers() {
    let Some(got) = judged(&[FOUND_ON_TOP]) else {
        return;
    };
    let [(_, Ok(fx))] = got.as_slice() else {
        panic!("the search-to-top card must lower: {got:?}");
    };
    let [search, reveal, shuffle, top] = fx.as_slice() else {
        panic!("search, reveal, shuffle, put on top: {fx:?}");
    };
    assert!(matches!(
        search,
        Effect::Library(l) if matches!(**l, Library::Search { .. })
    ));
    assert_eq!(*reveal, lib(Library::RevealFound(0)));
    assert!(matches!(
        shuffle,
        Effect::Library(l) if matches!(**l, Library::Shuffle(_))
    ));
    assert_eq!(*top, lib(Library::PutFoundOnTop(0)));
}

/// CR 701.20a: reveal the top X cards, any number of the permanents onto the
/// battlefield, the rest to the graveyard.
#[test]
fn reveal_top_x_any_number_rest_to_graveyard_lowers() {
    let Some(got) = judged(&[DIG]) else {
        return;
    };
    let [(_, Ok(fx))] = got.as_slice() else {
        panic!("the reveal-the-top-X card must lower: {got:?}");
    };
    let [Effect::Library(l)] = fx.as_slice() else {
        panic!("one effect: {fx:?}");
    };
    let Library::LookArrange {
        n,
        pick,
        take,
        reveal,
        to,
        tapped,
        rest,
        ..
    } = &**l
    else {
        panic!("expected LookArrange: {l:?}");
    };
    assert_eq!(*n, Num::X);
    assert!(matches!(pick, Filter::AllOf(_)), "{pick:?}");
    assert_eq!(*take, Take::Any);
    assert!(*reveal);
    assert_eq!(*to, Dest::Battlefield);
    assert!(!*tapped);
    assert_eq!(*rest, Rest::Graveyard);
}

/// The reveal-the-top-card-of-another-library chain is mandatory and has no
/// "exactly" take: it still refuses.
#[test]
fn mandatory_top_card_to_battlefield_still_refuses() {
    let Some(got) = judged(&[MANDATORY]) else {
        return;
    };
    let [(_, Err(why))] = got.as_slice() else {
        panic!("must refuse: {got:?}");
    };
    assert!(!why.is_empty());
}

fn spell(instructions: &str) -> Value {
    json(&format!(
        r#"{{"kind":"Spell","args":{{"announcement":{{"modes":null,"targets":[]}},"body":{{"instructions":[{instructions}]}}}}}}"#
    ))
}

fn look_at(n: u8) -> String {
    format!(
        r#"{{"kind":"Effect","args":{{"result":4294967295,"operation":{{"kind":"LookAt","args":{{
            "player":{YOU},
            "objects":{{"kind":"Take","args":{{
                "count":{{"kind":"Constant","args":{n}}},"from":"Top",
                "objects":{{"kind":"Zone","args":{{"filter":{{"kind":"Any"}},"kind":"Card",
                    "scope":{{"Players":{{"players":{{"kind":"One","args":{YOU}}},"zone":"Library"}}}}}}}}
            }}}}
        }}}}}}}}"#
    )
}

fn optional_top_to_hand() -> String {
    format!(
        r#"{{"kind":"Optional","args":{{"decider":{YOU},"body":{{"instructions":[
            {{"kind":"Effect","args":{{"result":4294967294,"operation":{{"kind":"MoveTopCard","args":{{
                "actor":{{"kind":"One","args":{YOU}}},
                "cards":{{"kind":"CardType","args":"Creature"}},
                "destination":{{"OwnersHand":{{"counters":[],"states":[]}}}},
                "reveal":true}}}}}}}}
        ]}}}}}}"#
    )
}

/// CR 701.20e: looking at two cards then moving only the top one is not "look
/// at the top and arrange": it refuses.
#[test]
fn look_of_two_cards_keeps_its_refusal() {
    let ok = ability::ability(&spell(&format!(
        "{},{}",
        look_at(1),
        optional_top_to_hand()
    )));
    assert!(
        matches!(&ok, Ok(Ability::Spell(b)) if matches!(&b.effects[..], [Effect::Library(_)])),
        "{ok:?}"
    );
    let two = ability::ability(&spell(&format!(
        "{},{}",
        look_at(2),
        optional_top_to_hand()
    )));
    assert!(two.is_err(), "{two:?}");
}

fn search(result: u8) -> String {
    format!(
        r#"{{"kind":"Effect","args":{{"result":{result},"operation":{{"kind":"Search","args":{{
            "also":[],"choices":[{{"constraints":[],"count":{{"UpTo":{{"kind":"Constant","args":1}}}},"filter":{{"kind":"CardType","args":"Land"}}}}],
            "either":false,"library_owner":{YOU},"outside":false,"searcher":{YOU},"top":null}}}}}}}}"#
    )
}

fn shuffle_excluding(id: u8) -> String {
    format!(
        r#"{{"kind":"Effect","args":{{"result":4294967294,"operation":{{"kind":"Shuffle","args":{{
            "excluding":{{"kind":"Selected","args":{id}}},"players":{{"kind":"One","args":{YOU}}}}}}}}}}}"#
    )
}

fn reorder(end: &str, order: &str, id: u8) -> String {
    format!(
        r#"{{"kind":"Effect","args":{{"result":4294967293,"operation":{{"kind":"ReorderLibrary","args":{{
            "chooser":{YOU},"end":"{end}","library_owner":{YOU},"order":"{order}",
            "objects":{{"kind":"Selected","args":{id}}}}}}}}}}}"#
    )
}

/// CR 701.23a, 401.4: a shuffle excluding the found card lowers only when that
/// card is put on top next; any other order, end or card keeps the refusal.
#[test]
fn shuffle_excluding_lowers_only_before_put_on_top() {
    let good = ability::ability(&spell(&format!(
        "{},{},{}",
        search(0),
        shuffle_excluding(0),
        reorder("Top", "Chosen", 0)
    )));
    let Ok(Ability::Spell(b)) = &good else {
        panic!("{good:?}");
    };
    assert_eq!(b.effects.last(), Some(&lib(Library::PutFoundOnTop(0))));
    let bad = [
        format!("{},{}", search(0), shuffle_excluding(0)),
        format!(
            "{},{},{}",
            search(0),
            shuffle_excluding(0),
            reorder("Bottom", "Chosen", 0)
        ),
        format!(
            "{},{},{}",
            search(0),
            shuffle_excluding(0),
            reorder("Top", "Random", 0)
        ),
        format!(
            "{},{},{}",
            search(0),
            shuffle_excluding(1),
            reorder("Top", "Chosen", 1)
        ),
        format!("{},{}", shuffle_excluding(0), reorder("Top", "Chosen", 0)),
    ];
    for b in &bad {
        let r = ability::ability(&spell(b));
        assert!(r.is_err(), "must refuse: {b} -> {r:?}");
    }
}

/// The chain kinds are exempt only inside an ability holding a matched chain:
/// a lone reorder keeps its refusal kinds in `judge`.
#[test]
fn chain_kinds_are_not_lowered_elsewhere() {
    let Some(dir) = ogram::default_dir() else {
        println!("look_arrange: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let schema = Schema::new(&rel.schema).expect("schema");
    let card = json(&format!(
        r#"{{"characteristics":{{"card_types":["Sorcery"],"supertypes":[],"subtypes":[],"mana_cost":[{{"Generic":2}}],"color_indicator":[]}},
        "abilities":[{{"kind":"Spell","args":{{"announcement":{{"modes":null,"targets":[]}},"body":{{"instructions":[{}]}}}}}}]}}"#,
        reorder("Top", "Chosen", 0)
    ));
    let face = FaceRec {
        oracle_id: "test-look-arrange".into(),
        face_index: 0,
        name: "Standin Reorder".into(),
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        printed_pt: "NotCreature".into(),
        pool: true,
        card,
    };
    let why = lower::judge(&schema, &face).expect_err("a lone reorder refuses");
    assert!(
        why.iter().any(|k| k == "Operation::ReorderLibrary"),
        "{why:?}"
    );
}
