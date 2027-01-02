//! `Effect::MayCast` (CR 608.2g, 608.2d): the count of spells cast is read before and after the
//! cast; the steps of the cast run on a rise, the second list on none. Invented effects only.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::routine;
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{Filter, ObjSet, PlayerRef, PlayerSet, Zone};
use gx_ir::play::PlayCards;
use gx_ir::value::Value;

fn asm(effects: Vec<Effect>) -> Vec<String> {
    let b = Body {
        effects,
        ..Body::default()
    };
    let c = routine::compile(&b, &Subtypes::default()).unwrap();
    let mut s = String::new();
    gx_prog::op::disassemble(&c.ops, &mut s).unwrap();
    s.lines().map(str::to_owned).collect()
}

fn at(l: &[String], word: &str) -> usize {
    l.iter()
        .position(|x| x.contains(word))
        .unwrap_or_else(|| panic!("no {word}: {l:#?}"))
}

fn to(line: &str) -> usize {
    line.rsplit('#')
        .next()
        .and_then(|n| n.trim().parse().ok())
        .unwrap_or_else(|| panic!("{line}"))
}

fn you() -> PlayerSet {
    PlayerSet::One(PlayerRef::You)
}

fn hand_cast(free: bool) -> Effect {
    let set = ObjSet::Zone {
        zone: Zone::Hand,
        players: Some(you()),
        filter: Filter::Any,
    };
    Effect::PlayCards(Box::new(PlayCards {
        copies: None,
        by: gx_ir::filter::PlayerRef::You,
        set,
        free,
        instead: None,
        count: 1,
        into_exile: None,
        plays: false,
        any_mana_type: false,
        spell_filter: None,
    }))
}

/// A pick list (no `CHOOSE_MAY`) between two reads of the count; a rise runs the steps and jumps
/// past the second list, none lands on it. A cast at its cost has no free bit.
#[test]
fn the_count_before_and_after_decides_the_two_lists() {
    let draw = Effect::Draw(you(), Value::Fixed(1));
    let gain = Effect::GainLife(you(), Value::Fixed(2));
    let s = asm(vec![Effect::MayCast(Box::new([
        vec![hand_cast(true), draw.clone()],
        vec![gain.clone()],
    ]))]);
    assert!(!s.iter().any(|l| l.contains("CHOOSE_MAY")), "{s:#?}");
    let tallies: Vec<usize> = (0..s.len())
        .filter(|&i| s[i].contains("GET_TALLY"))
        .collect();
    let (cast, no, done, over, other) = (
        at(&s, "CAST "),
        at(&s, "JUMP_IF_NOT"),
        at(&s, "DRAW"),
        at(&s, "JUMP #"),
        at(&s, "GAIN_LIFE"),
    );
    assert!(
        tallies.len() == 2 && tallies[0] < cast && cast < tallies[1] && tallies[1] < no,
        "{s:#?}"
    );
    assert!(no < done && done < over && over < other, "{s:#?}");
    assert_eq!(
        to(&s[no]),
        over + 1,
        "a none lands on the second list: {s:#?}"
    );
    assert!(to(&s[over]) > other, "{s:#?}");
    let paid = asm(vec![Effect::MayCast(Box::new([
        vec![hand_cast(false)],
        vec![gain],
    ]))]);
    assert_ne!(s[cast], paid[at(&paid, "CAST ")]);
}

/// The hidden card: a yes or no first, `HIDDEN` on a yes (a no skips to the read), then the count test.
#[test]
fn the_hidden_card_asks_then_plays_then_reads_the_count() {
    let e = Effect::MayCast(Box::new([vec![Effect::PlayHidden { link: 0 }], vec![]]));
    let s = asm(vec![e]);
    let after = s.iter().rposition(|l| l.contains("GET_TALLY")).unwrap();
    let (before, ask, hidden) = (at(&s, "GET_TALLY"), at(&s, "CHOOSE_MAY"), at(&s, "HIDDEN"));
    assert!(before < ask && ask < hidden && hidden < after, "{s:#?}");
    assert_eq!(to(&s[ask + 1]), after, "{s:#?}");
    // CR 305.9: this one casts (bit 8), the same step alone plays, so only that takes a land.
    assert!(s[hidden].contains("HIDDEN #256"), "{s:#?}");
    let play = asm(vec![Effect::May(vec![Effect::PlayHidden { link: 0 }])]);
    assert!(play[at(&play, "HIDDEN")].contains("HIDDEN #0"), "{play:#?}");
}
