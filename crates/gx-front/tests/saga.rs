//! `Layout::saga` lowering (CR 715.2, 715.3): a Saga face lowers as a plain
//! `Layout::Normal` face whose `Ability::Saga` chapters become one triggered
//! ability each on `TriggerEvent::Chapter(n)`, in printed order. Read ahead
//! (CR 702.155a) lowers to `Keyword::ReadAhead`.

gx_alloc::install!();

use gx_front::census::Schema;
use gx_front::ir::ability::{Ability, TriggerEvent};
use gx_front::ir::card::Layout;
use gx_front::ir::keyword::Keyword;
use gx_front::ogram::{self, FaceRec};

const THREE: &str = "1ae54fe7-b1d3-4c13-a8ef-f502cf3eb1a0";
const FOUR: &str = "58934f6d-1aa2-414c-85c6-955a1e26d675";
const CREATURE: &str = "0d054301-8465-4a4c-91e7-9a28dda92e57";

/// Calls `each` on every face of the pinned release `pick` selects; `false`
/// when the release is absent.
fn visit(pick: impl Fn(&FaceRec) -> bool, mut each: impl FnMut(&Schema, &FaceRec)) -> bool {
    let Some(dir) = ogram::default_dir() else {
        println!("saga: SKIP: {}", ogram::ABSENT);
        return false;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let schema = Schema::new(&rel.schema).expect("schema types");
    rel.faces(|f, _| {
        if pick(f) {
            each(&schema, f);
        }
    })
    .expect("faces read");
    true
}

/// The chapter numbers of a lowered Saga, in ability order.
fn chapters(id: &str) -> Option<Vec<u8>> {
    let mut out = None;
    visit(
        |f| f.oracle_id == id,
        |schema, f| {
            let l = gx_front::lower::judge(schema, f).expect("the Saga lowers");
            assert_eq!(l.layout, Layout::Normal, "a Saga is one plain face");
            out = Some(
                l.card
                    .abilities
                    .iter()
                    .filter_map(|a| match a {
                        Ability::Triggered {
                            event: TriggerEvent::Chapter(n),
                            ..
                        } => Some(*n),
                        _ => None,
                    })
                    .collect(),
            );
        },
    );
    out
}

/// CR 715.2a: each chapter is its own triggered ability, in printed order.
#[test]
fn three_and_four_chapter_sagas_lower_in_order() {
    if let Some(c) = chapters(THREE) {
        assert_eq!(c, [1, 2, 3]);
    }
    if let Some(c) = chapters(FOUR) {
        assert_eq!(c, [1, 2, 3, 4]);
    }
}

/// CR 715.2a, 205.2a: a Saga that is also a creature lowers the same way.
#[test]
fn creature_saga_lowers_chapters() {
    if let Some(c) = chapters(CREATURE) {
        assert!(c.len() >= 2 && c.windows(2).all(|w| w[0] < w[1]), "{c:?}");
    }
}

/// CR 702.155a: a Saga with read ahead lowers its `Mechanic` to
/// `Keyword::ReadAhead` (a second instance is redundant, CR 702.155c); it may
/// still refuse on another kind, but never on read ahead.
#[test]
fn read_ahead_saga_lowers_the_keyword() {
    let (mut seen, mut lowered) = (0, 0);
    let ran = visit(
        |f| f.layout == "saga" && format!("{:?}", f.card).contains("ReadAhead"),
        |schema, f| {
            seen += 1;
            match gx_front::lower::judge(schema, f) {
                Ok(l) => {
                    lowered += 1;
                    let n = l
                        .card
                        .abilities
                        .iter()
                        .filter(|a| matches!(a, Ability::Keyword(Keyword::ReadAhead)))
                        .count();
                    assert_eq!(n, 1, "one read ahead, never two (CR 702.155c)");
                }
                Err(kinds) => assert!(kinds.iter().all(|k| !k.contains("ReadAhead")), "{kinds:?}"),
            }
        },
    );
    assert!(!ran || seen > 0, "the release has read-ahead Sagas");
    println!("saga: {seen} read-ahead Sagas, {lowered} lower in full");
}

/// CR 702.155a: the `ReadAhead` mechanic lowers to the unit keyword.
#[test]
fn read_ahead_mechanic_lowers_to_the_keyword() {
    use gx_front::json;
    use gx_front::lower::mech;
    let node = json::parse(
        br#"{"kind":"Mechanic","args":{"amount":null,"cost":null,"filter":null,"mechanic":"ReadAhead"}}"#,
    )
    .expect("json parses");
    let lowered = mech::ability(&node).expect("a mechanic").expect("lowers");
    assert_eq!(lowered, Ability::Keyword(Keyword::ReadAhead));
    assert!(mech::MECHANICS.contains(&"ReadAhead"));
}
