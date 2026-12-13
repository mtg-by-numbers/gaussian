//! `CardFacts` over the four fixed policy decks (HB1b): the table a policy
//! reads says what the compiled program prints, and the seat view hands it
//! out only for an object the seat knows (CR 400.2, 708.5).
//!
//! The decks are `crates/gx-policy/tests/fixtures/policy_decks.tsv`, the four
//! lists the default-policy port plays, so a compiler change is measured on
//! the cards a bot actually sees. The release must be present: a missing one
//! fails the test with the reason, it never skips.
//!
//! Four checks, each over every card face the linked program holds:
//!
//! - `mv` is the face's own mana value (CR 202.3), and the pips of a cost are
//!   the cost's coloured lanes;
//! - every creature carries [`kind::CREATURE`] and its printed P/T (CR 208.1);
//! - every basic land produces its own colour (CR 305.6, the land's basic
//!   land type to the mana type of the same name);
//! - the census prints one line per [`kind`] bit and per produced type, and
//!   fails when the four decks hold no removal spell and no mana ability at
//!   all — a table that classifies nothing proves nothing. The four fixed
//!   lists are mono-coloured creature decks and hold no counter spell, so the
//!   `COUNTER` bit is proven on a hand-built program instead
//!   (`facts`'s `a_counter_is_a_counter`).
//!
//! Then the fence: `facts_of` is `None` for a card the viewer does not know,
//! the shape an opponent's hand card has in a seat view.

gx_alloc::install!();

use gx_bench::real::{Missing, RealBook};
use gx_bench::real_cmdr::link::{self, List};
use gx_core::control::{Decision, DecisionKind, Topic};
use gx_encode::facts::{self, CardFacts};
use gx_encode::view::{Board, Object, Pending, Place, SeatView};
use gx_front::ogram;
use gx_prog::subtype_kinds::ty;
use gx_state::store::n4;
use gx_view::ce::part::Program;

type St = n4::Store;

/// The four deck lists the default-policy port plays.
const POLICY_DECKS: &str = include_str!("../../gx-policy/tests/fixtures/policy_decks.tsv");

const N: usize = 4;

/// The four fixed lists, linked into one program, or the reason none was.
fn program() -> (RealBook, Vec<String>) {
    let pool = match link::Pool::load() {
        Ok(p) => p,
        Err(Missing::Absent) => panic!(
            "the policy decks need the card data: run `bash tools/cards/fetch.sh` ({})",
            ogram::ABSENT
        ),
        Err(Missing::Broken(e)) => panic!("{e}"),
    };
    match link::link(&pool, &lists()) {
        Ok(l) => (l.book, l.names),
        Err(r) => panic!("the policy decks do not link: {:?}", r.by_reason),
    }
}

/// The fixture's lines as [`List`]s, one per deck: `<deck> <C|M> <count>
/// <Oracle id>`.
fn lists() -> [List; N] {
    let mut out: [List; N] = Default::default();
    for (at, raw) in (1u32..).zip(POLICY_DECKS.lines()) {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut f = line.split('\t');
        let deck: usize = f
            .next()
            .and_then(|s| s.trim().parse().ok())
            .unwrap_or(usize::MAX);
        let section = f.next().map(str::trim).unwrap_or("");
        let count: u32 = f.next().and_then(|s| s.trim().parse().ok()).unwrap_or(0);
        let id = f.next().map(str::trim).unwrap_or("");
        assert!(!id.is_empty(), "line {at}: no Oracle id");
        let list = out
            .get_mut(deck)
            .unwrap_or_else(|| panic!("line {at}: no deck {deck}"));
        match (section, count) {
            ("C", 1) => list.commanders.push(id.to_owned()),
            ("M", n) if n > 0 => list.main.push((id.to_owned(), n)),
            _ => panic!("line {at}: expected `C 1` or `M <count>`, got `{section} {count}`"),
        }
    }
    out
}

/// What the census counted, so the test can say the table saw a real program.
#[derive(Default, Debug)]
struct Census {
    faces: u32,
    spells: u32,
    creatures: u32,
    lands: u32,
    basics: u32,
    mana_abilities: u32,
    ability_rows: u32,
    more: u32,
}

/// Checks one face's stored facts against the program's own reads.
fn check_face(p: &dyn Program, f: &CardFacts, basics: &[u16; 5], card: u16, census: &mut Census) {
    let Some(row) = f.get(card, 0) else {
        return;
    };
    census.faces += 1;
    let face = p.face(card, 0);
    // CR 202.3: the printed mana value is the face's.
    assert_eq!(row.mv, face.mana_value, "card {card}: mana value");
    // CR 208.1: a creature prints its own power and toughness.
    if face.types & ty::CREATURE != 0 {
        census.creatures += 1;
        assert!(row.has(facts::kind::CREATURE), "card {card}: a creature");
        assert_eq!(
            (row.power, row.toughness),
            (face.power, face.toughness),
            "card {card}: printed P/T"
        );
    }
    if face.types & ty::LAND != 0 {
        census.lands += 1;
    }
    if face.supertypes & gx_view::sba_cand::ty::BASIC != 0 {
        census.basics += 1;
        // CR 305.6: a basic land's mana ability adds the mana of its type.
        let subtypes = p.subtypes(card, 0);
        let want = (0..5)
            .find(|&k| basics[k] != 0 && subtypes.iter().any(|&s| s != 0 && s == basics[k]))
            .unwrap_or_else(|| panic!("card {card}: not one of the five basic land types"));
        assert_eq!(
            row.produces,
            1 << want,
            "card {card}: a basic land produces exactly its own colour"
        );
    }
    if let Some(s) = p.spell(card, 0) {
        census.spells += 1;
        assert_eq!(
            row.x,
            u8::from(s.x != 0),
            "card {card}: the X of the printed cost (CR 107.3)"
        );
        for (lane, n) in row.pips.iter().enumerate() {
            assert!(
                *n >= s.cost[lane],
                "card {card}: pip lane {lane} covers the printed cost"
            );
        }
    }
    census.ability_rows += u32::from(row.n_abilities);
    census.mana_abilities += row
        .abilities
        .iter()
        .take(usize::from(row.n_abilities))
        .filter(|a| a.mana)
        .count() as u32;
    census.more += u32::from(row.more);
}

#[test]
fn the_four_policy_decks_read_their_printed_facts() {
    let (book, _) = program();
    let cards = u16::try_from(book.len()).expect("a program of cards");
    assert!(cards > 100, "the four decks hold a program, not a stub");
    let f = CardFacts::build(&book, cards);
    assert_eq!(f.cards(), cards);
    assert!(!f.is_empty());
    let basics = book.basic_land_subtypes();
    let mut census = Census::default();
    for card in 1..=cards {
        check_face(&book, &f, &basics, card, &mut census);
    }
    let counters = (1..=cards)
        .filter(|&c| f.get(c, 0).is_some_and(|r| r.has(facts::kind::COUNTER)))
        .count();
    let removals = (1..=cards)
        .filter(|&c| f.get(c, 0).is_some_and(|r| r.has(facts::kind::REMOVAL)))
        .count();
    let tricks = (1..=cards)
        .filter(|&c| f.get(c, 0).is_some_and(|r| r.has(facts::kind::TRICK)))
        .count();
    let mut produced = [0u32; 6];
    for card in 1..=cards {
        if let Some(r) = f.get(card, 0) {
            for (k, n) in produced.iter_mut().enumerate() {
                *n += u32::from(r.produces & (1 << k) != 0);
            }
        }
    }
    println!(
        "census over {cards} cards of the four policy decks ({census:?}): \
         counter {counters}, removal {removals}, trick {tricks}, \
         produces W {} U {} B {} R {} G {} C {}",
        produced[0], produced[1], produced[2], produced[3], produced[4], produced[5]
    );
    assert!(census.creatures > 0, "creatures were classified");
    assert!(census.basics > 0, "basic lands were classified");
    // The four fixed decks hold no counter spell (the census above prints 0):
    // the four lists are mono-coloured creature decks, and a counter is not in
    // one. [`facts`]' own unit tests prove the `COUNTER` bit on a hand-built
    // program (`a_counter_is_a_counter`), so the class is proven, and this
    // test does not pretend the decks prove it.
    assert_eq!(counters, 0, "the fixed decks hold no counter spell");
    assert!(removals > 0, "at least one removal spell was classified");
    assert!(
        census.mana_abilities > 0,
        "at least one mana ability was classified"
    );
}

/// The asked-for decision of the fence: a `Pending` with the table on it.
fn pending_with<'a>(facts: &'a CardFacts, codes: &'a [u32]) -> Pending<'a> {
    let d = Decision {
        seat: 0,
        answerer: 0,
        kind: DecisionKind::Priority,
        topic: Topic::Plain,
        frame: 0,
        count: 0,
        tag: 0,
    };
    Pending::of(&d, codes).with_facts(facts)
}

/// The shape a card in an opponent's hand has in seat 0's view (CR 400.2): a
/// hand object with no card id, because the seat does not know it.
fn hidden_hand_card() -> Object {
    Object {
        at: 0,
        place: Place::Hand,
        zone_seat: Some(1),
        card: 0,
        known: false,
        owner: 1,
        controller: 1,
        status: 0,
        damage: 0,
        counters: [(0, 0); 3],
        more_counters: false,
        attached: None,
        commander: false,
        types: 0,
        keywords: 0,
        colours: 0,
        power: 0,
        toughness: 0,
        mana_value: 0,
        by_toughness: false,
    }
}

#[test]
fn the_facts_of_a_card_the_seat_does_not_know_are_unreachable() {
    let (book, _) = program();
    let cards = u16::try_from(book.len()).expect("a program of cards");
    let f = CardFacts::build(&book, cards);
    let mut g = Box::new(St::EMPTY);
    let v = SeatView::new(Board::new(&mut *g, None), 0);
    let codes: [u32; 0] = [];
    let p = pending_with(&f, &codes);
    let hidden = hidden_hand_card();
    assert!(
        v.facts_of(&hidden, &p).is_none(),
        "the fence: an unknown card's facts are unreachable"
    );
    // The same object, known: the table answers, so the fence is the test of
    // the object's identity and not of an empty table.
    let known = Object {
        known: true,
        card: 1,
        ..hidden
    };
    let row = v.facts_of(&known, &p).expect("a known card has facts");
    assert_eq!(row, f.get(1, 0).expect("card 1 has a row"));
    // And with no table on the decision, nothing is reachable at all.
    let none = Pending::of(
        &Decision {
            seat: 0,
            answerer: 0,
            kind: DecisionKind::Priority,
            topic: Topic::Plain,
            frame: 0,
            count: 0,
            tag: 0,
        },
        &codes,
    );
    assert!(v.facts_of(&known, &none).is_none());
}
