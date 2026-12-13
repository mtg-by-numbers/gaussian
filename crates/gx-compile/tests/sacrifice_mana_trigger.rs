//! A "whenever you sacrifice ..." trigger that could add mana compiles as a
//! triggered mana ability (CR 605.1b): its `On::Sacrifice` row is marked
//! `this::FOR_MANA`, so the engine runs it at once when the sacrifice is a cost
//! or an effect of a mana ability (CR 605.4a); a row that could not be one keeps
//! the ordinary stack path.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::compile;
use gx_front::lower::index::Index;
use gx_front::ogram::{self, Release};
use gx_prog::spell::{On, this};

/// Real creature: "Whenever you sacrifice an artifact, put a +1/+1 counter on
/// this creature and add {R}."
const ARTIFACT_COUNTER: &str = "5996b1d0-7fe3-4fec-8730-9db901d887b1";
/// Real artifact: "Whenever you sacrifice a Food, create a tapped Treasure token."
const FOOD_TOKEN: &str = "6cfb03e5-aca6-4fe2-a3f1-93e1f0cbf9e1";
/// Real creature: "Whenever you sacrifice a nontoken permanent, create a 0/1 ...
/// Eldrazi Spawn creature token".
const SPAWN: &str = "7b1519b1-665c-47b8-8f96-0027410ed81c";

fn sacrifice_rows(id: &str) -> Option<Vec<(On, u8)>> {
    let dir = ogram::default_dir()?;
    let rel = Release::open(&dir).expect("pinned release opens");
    let ix = Index::open(&rel).expect("lowered index opens");
    let lowered = ix.lower_one(id).expect("lower_one succeeds");
    let lowered = lowered.expect("the face lowers");
    let row = compile(&lowered.card, &Subtypes::default()).expect("the face compiles");
    Some(
        row.triggers
            .iter()
            .filter(|t| t.on == On::Sacrifice)
            .map(|t| (t.on, t.this))
            .collect(),
    )
}

/// CR 605.1b: no target, no limit, and a straight-line routine that adds
/// mana: marked, with its other effect (the counter) kept.
#[test]
fn a_sacrifice_trigger_that_adds_mana_is_marked() {
    let Some(rows) = sacrifice_rows(ARTIFACT_COUNTER) else {
        println!("sacrifice mana trigger: SKIP: {}", ogram::ABSENT);
        return;
    };
    assert_eq!(rows.len(), 1, "one sacrifice row");
    assert_eq!(
        rows[0].1 & this::FOR_MANA,
        this::FOR_MANA,
        "a triggered mana ability"
    );
}

/// CR 605.1b: a sacrifice trigger that adds no mana is no mana ability, so it
/// stays an ordinary trigger on the stack (CR 603.3).
#[test]
fn a_sacrifice_trigger_that_adds_no_mana_stays_on_the_stack() {
    for id in [FOOD_TOKEN, SPAWN] {
        let Some(rows) = sacrifice_rows(id) else {
            println!("sacrifice mana trigger: SKIP: {}", ogram::ABSENT);
            return;
        };
        assert_eq!(rows.len(), 1, "{id}: one sacrifice row");
        assert_eq!(rows[0].1 & this::FOR_MANA, 0, "{id}: stays ordinary");
    }
}
