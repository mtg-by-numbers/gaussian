//! Which cards can put something on a player that stays there (CR 702.5d, 303.4a): the program's flag
//! `gx_prog::side::PLAYER_AURA` stands on [`Row::enchants_player`], and a game without the flag never looks for
//! an Aura on a player with protection (CR 702.16c). So it is held against the rules text of every
//! card of the pinned release that compiles. Without the release it skips.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::{self, Row};
use gx_compile::tokens::Face;
use gx_front::{lower, ogram};
use std::collections::BTreeSet;

/// Whether the face, or a token it makes, enchants a player.
fn enchants(row: &Row) -> bool {
    let made = &row.tokens;
    let lists = made.abilities.iter().chain(&made.triggers).flatten();
    row.enchants_player() || (made.spell.iter().chain(lists).chain(&made.repl)).any(face)
}

fn face(f: &Face) -> bool {
    enchants(&f.row) || f.back.as_deref().is_some_and(face)
}

/// Whether some "enchant ..." of a rules text, printed, gained or a token's, names a player or an opponent
/// and not what one controls.
fn says(text: &str) -> bool {
    text.to_lowercase().split("enchant ").skip(1).any(|rest| {
        let what = rest.split(['\n', '(', '.', ',', '"', '\u{201d}']).next().unwrap_or("");
        let named = |w: &str| what.split(' ').any(|x| x == w);
        (named("player") || named("opponent")) && !named("controls") && !named("control")
    })
}

#[test]
fn every_card_whose_text_enchants_a_player_is_one_and_no_other() {
    let Some(dir) = ogram::default_dir() else {
        println!("census: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let run = lower::census_with_tokens_shared(&rel).expect("the faces decode");
    let texts = rel.rules_text_shared().expect("the rules texts");
    let st = Subtypes::default();
    let (mut read, mut said) = (BTreeSet::new(), BTreeSet::new());
    for l in run.cards.iter() {
        st.next_judged();
        let faces: Vec<&gx_ir::card::Card> = std::iter::once(&l.card).chain(&l.faces).collect();
        let Ok(rows) = layout::compile_lowered(&faces, l.layout, &[], None, &st) else {
            continue;
        };
        if rows.iter().any(enchants) {
            read.insert(&l.oracle_id);
        }
        if texts.get(&l.oracle_id).is_some_and(|t| says(t)) {
            said.insert(&l.oracle_id);
        }
    }
    println!("census: cards that enchant a player {}, by their text {}", read.len(), said.len());
    assert_eq!(read, said);
    assert!(read.len() >= 20, "only {} cards enchant a player", read.len());
}

#[test]
fn the_text_names_a_player_and_not_what_a_player_controls() {
    assert!(says("Enchant player\nAt the beginning"));
    assert!(says("Enchant opponent"));
    assert!(says("Enchant creature or player (Target one.)"));
    assert!(says("It becomes an Aura with \"enchant player.\""));
    assert!(!says("Enchant creature an opponent controls"));
    assert!(!says("Enchanted player can't gain life."));
}
