//! One search of several zones (CR 701.23a, 701.23b, 701.24a): the question about the library,
//! the header word that names the zones, and "if you search your library this way".

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::routine::{Compiled, compile};
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{CardType, Filter, PlayerRef, PlayerSet};
use gx_ir::flow::Cond;
use gx_ir::library::{Library, SearchZones};
use gx_prog::op::Opcode;

const LIBRARY: u32 = 1 << 12;
const GRAVEYARD: u32 = 1 << 13;
const HAND: u32 = 1 << 14;
const PUBLIC: u32 = 1 << 15;

fn zones(asked: bool, graveyard: bool, hand: bool) -> SearchZones {
    SearchZones {
        searcher: PlayerRef::You,
        owner: PlayerRef::You,
        asked,
        graveyard,
        hand,
        filters: vec![Filter::Type(CardType::Land)],
        max: 1,
        every: false,
        into: 0,
    }
}

/// The search, then a shuffle if the library was searched.
fn body(z: SearchZones) -> Body {
    let lib = |l| Effect::Library(Box::new(l));
    Body {
        targets: Vec::new(),
        effects: vec![
            lib(Library::SearchZones(Box::new(z))),
            Effect::If {
                cond: Cond::LibrarySearched,
                then: vec![lib(Library::Shuffle(PlayerSet::One(PlayerRef::You)))],
                otherwise: Vec::new(),
            },
        ],
        ..Default::default()
    }
}

fn compiled(z: SearchZones) -> Compiled {
    compile(&body(z), &Subtypes::default()).expect("compiles")
}

/// The zone bits of each header word, in the order of the searches.
fn heads(c: &Compiled) -> Vec<u32> {
    c.words
        .iter()
        .filter(|w| **w & 0xFF == 0xFF && **w & (LIBRARY | GRAVEYARD | HAND) != 0)
        .map(|w| w & !0xFF)
        .collect()
}

fn count(c: &Compiled, code: Opcode) -> usize {
    c.ops.iter().filter(|o| o.code() == code as u16).count()
}

/// "And/or" asks once and has a search for each answer. After "no" a public match has to be
/// found, unless a hand is searched too; after "yes" nothing has to be.
#[test]
fn and_or_asks_and_searches_once() {
    let c = compiled(zones(true, true, false));
    assert_eq!(count(&c, Opcode::ChooseMay), 1);
    assert_eq!(count(&c, Opcode::Search), 2);
    assert_eq!(heads(&c), [GRAVEYARD | PUBLIC, GRAVEYARD | LIBRARY]);
    let c = compiled(zones(true, true, true));
    assert_eq!(heads(&c), [GRAVEYARD | HAND, GRAVEYARD | HAND | LIBRARY]);
    let c = compiled(zones(true, false, true));
    assert_eq!(heads(&c), [HAND, HAND | LIBRARY]);
}

/// "And" searches every zone with no question.
#[test]
fn and_does_not_ask() {
    let c = compiled(zones(false, true, true));
    assert_eq!(count(&c, Opcode::ChooseMay), 0);
    assert_eq!(count(&c, Opcode::Search), 1);
    assert_eq!(heads(&c), [GRAVEYARD | HAND | LIBRARY | PUBLIC]);
}

/// You search another player's zones with their seat in the op; every card of a name in the public
/// graveyard is found with no choice (CR 701.23a, 701.23b, 400.2).
#[test]
fn another_players_zones_and_every_card() {
    const OTHER: u32 = 1 << 16;
    let theirs = SearchZones {
        owner: PlayerRef::ActivePlayer,
        max: u8::MAX,
        ..zones(false, true, true)
    };
    let c = compiled(theirs.clone());
    assert_eq!(heads(&c), [GRAVEYARD | HAND | LIBRARY | OTHER]);
    assert_eq!(count(&c, Opcode::ForEachObj), 0);
    let c = compiled(SearchZones {
        every: true,
        ..theirs
    });
    assert_eq!(heads(&c), [HAND | LIBRARY | OTHER]);
    assert_eq!(count(&c, Opcode::ForEachObj), 1);
    assert_eq!(count(&c, Opcode::SetAdd), 1);
}

/// A question about another player's library or beside "all cards", another player who searches a
/// library not their own, and a test with no search before it refuse by name.
#[test]
fn the_forms_it_leaves_refuse_by_name() {
    let no = |b: Body| compile(&b, &Subtypes::default()).unwrap_err();
    let every = SearchZones {
        every: true,
        ..zones(true, true, true)
    };
    assert_eq!(no(body(every)), "engine:search of zones asked");
    let other = SearchZones {
        owner: PlayerRef::ActivePlayer,
        ..zones(true, true, true)
    };
    assert_eq!(no(body(other)), "engine:search of zones asked");
    let stranger = SearchZones {
        searcher: PlayerRef::ActivePlayer,
        ..zones(false, true, true)
    };
    assert_eq!(no(body(stranger)), "engine:search another library");
    let mut alone = body(zones(true, true, false));
    alone.effects.remove(0);
    assert_eq!(no(alone), "compile:library searched without search");
}
