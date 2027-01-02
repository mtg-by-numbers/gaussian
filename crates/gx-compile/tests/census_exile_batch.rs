//! Guard for #7901 (CR 101.4, 608.2e): exiling cards from each player's library simultaneously is
//! one event however many cards they are (`gx-core::exec::sets`, `move_rest`): the cards one batch has
//! no room for go in further batches with its id.
//!
//! No compiled card counts such events today, so no board shows that a "whenever one or more" ability
//! triggers once for an exile of several batches. Either watched Oracle id below is the first that
//! could. Before it is turned on it needs two boards: it triggers once, and what it counts is all the
//! cards, not those of the first batch. Then drop the id here.
//!
//! `d97553bf-6763-4a7b-8d82-1b438a22aa62` is in the pinned release's `faces.jsonl.gz` (this test
//! checks that it is seen so the guard cannot silently stop matching).
//! `4e7d4fdb-ff80-4192-a78c-78c8bce8c955` is currently in `oracle-source.jsonl.gz` only, not in
//! `faces.jsonl.gz`; if it enters the release and compiles, this test catches it too.
//!
//! Without the release it skips (unless `GX_ORACLE_REQUIRE=1`).

gx_alloc::install!();
use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_front::{lower, ogram};

/// Oracle ids tracked by #7901 whose trigger counts an exile from several libraries as one event.
const WATCHED: &[&str] = &[
    "d97553bf-6763-4a7b-8d82-1b438a22aa62",
    "4e7d4fdb-ff80-4192-a78c-78c8bce8c955",
];

/// Oracle id that must be present in the pinned release's `faces.jsonl.gz`.
const MUST_SEE: &str = "d97553bf-6763-4a7b-8d82-1b438a22aa62";

/// A compiled card the same loop must find: without it an empty result could mean the loop sees
/// nothing.
const CONTROL: &str = "ad0db433-a406-4ef0-8ffa-416af610c4e7";

/// Returns the failure message if any watched id compiled, naming #7901 and CR 101.4.
fn refusal_message(compiled: &[String]) -> Option<String> {
    if compiled.is_empty() {
        return None;
    }
    Some(format!(
        "#7901 (CR 101.4, 608.2e): watched card(s) compiled: {compiled:?}; before such a card \
         is turned on, add two boards where more cards are exiled from libraries than one batch holds: one that \
         shows it triggers once, and one that shows it counts all the cards, not those of the first batch. Then \
         drop the id here"
    ))
}

#[test]
fn watched_cards_for_7901_do_not_compile() {
    let Some(dir) = ogram::default_dir() else {
        println!("census: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let mut must_seen = false;
    rel.faces(|f, _| {
        if f.oracle_id == MUST_SEE {
            must_seen = true;
        }
    })
    .expect("the faces decode");
    assert!(
        must_seen,
        "#7901 guard: expected {MUST_SEE} in the pinned release faces"
    );

    let run = lower::census_with_tokens_shared(&rel).expect("the faces decode");
    let st = Subtypes::default();
    let mut lowered_watched = Vec::new();
    let mut control = false;
    let mut compiled = Vec::new();
    for l in run.cards.iter() {
        st.next_judged();
        let watched = WATCHED.contains(&l.oracle_id.as_str());
        if !watched && l.oracle_id != CONTROL {
            continue;
        }
        let faces: Vec<&gx_ir::card::Card> = std::iter::once(&l.card).chain(&l.faces).collect();
        let levels: Vec<gx_compile::class::ClassBar> = l
            .levels
            .iter()
            .map(|lv| gx_compile::class::ClassBar {
                cost: lv.cost,
                first: lv.first,
            })
            .collect();
        let case = l.case.map(|m| gx_compile::case::CaseBar {
            to_solve: m.to_solve,
            solved_first: m.solved_first,
        });
        let ok = layout::compile_lowered(&faces, l.layout, &levels, case, &st).is_ok();
        if !watched {
            control |= ok;
            continue;
        }
        lowered_watched.push(l.oracle_id.clone());
        if ok {
            compiled.push(l.oracle_id.clone());
        }
    }
    assert!(
        control,
        "#7901 guard: the loop does not find {CONTROL}, which compiles"
    );
    println!("census: #7901 watched lowered {lowered_watched:?}, compiled {compiled:?}");
    if let Some(msg) = refusal_message(&compiled) {
        panic!("{msg}");
    }
}

#[test]
fn refusal_message_names_issue_7901_and_ids() {
    assert_eq!(refusal_message(&[]), None);
    let ids = vec![
        "d97553bf-6763-4a7b-8d82-1b438a22aa62".to_string(),
        "4e7d4fdb-ff80-4192-a78c-78c8bce8c955".to_string(),
    ];
    let msg = refusal_message(&ids).expect("non-empty list must produce refusal");
    assert!(msg.contains("#7901"), "{msg}");
    assert!(msg.contains("CR 101.4"), "{msg}");
    for id in &ids {
        assert!(msg.contains(id), "{msg}");
    }
}
