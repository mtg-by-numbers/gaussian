//! M1L-21 compile: a token created tapped (CR 111.1, 614.1d) and an entering
//! permanent's counters counted from a graveyard (CR 122.6, 614.1c, 614.12).

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_compile::routine;
use gx_compile::tokens;
use gx_ir::ability::Ability;
use gx_ir::card::Card;
use gx_ir::effect::{Body, Counter, Effect};
use gx_ir::enter::Entry;
use gx_ir::filter::{CardType, Colour, Filter, ObjSet, PlayerRef, PlayerSet, Zone};
use gx_ir::tokens::{CreateTokens, TokenFace};
use gx_ir::value::Value;
use gx_prog::enter::flags;

/// A 2/2 black Zombie token recipe.
fn zombie() -> TokenFace {
    TokenFace {
        types: vec![CardType::Creature],
        subtypes: vec!["Zombie".into()],
        colours: vec![Colour::B],
        pt: Some((2, 2)),
        ..TokenFace::default()
    }
}

fn make(count: i32) -> Box<CreateTokens> {
    Box::new(CreateTokens {
        count: Value::Fixed(count),
        who: PlayerRef::You,
        face: zombie(),
    })
}

/// So many, made tapped.
fn tapped(count: i32) -> Effect {
    let mut k = make(count);
    k.face.tapped = true;
    Effect::CreateTokens(k)
}

/// A sorcery whose spell is `effects`.
fn sorcery(effects: Vec<Effect>) -> Card {
    Card {
        types: vec![CardType::Sorcery],
        abilities: vec![Ability::Spell(Body {
            targets: Vec::new(),
            effects,
            ..Default::default()
        })],
        ..Card::default()
    }
}

/// CR 111.3, 110.5b: a tapped creation's token face is marked made tapped; the face
/// itself has no "enters tapped", which a copy of the token would copy (CR 707.2).
#[test]
fn a_tapped_creation_makes_a_tapped_face() {
    let card = sorcery(vec![tapped(13)]);
    let faces = tokens::rows(&card, &Subtypes::default()).expect("the tapped creation compiles");
    let [face] = faces.spell.as_slice() else {
        panic!("one face, got {}", faces.spell.len());
    };
    assert!(face.tapped);
    assert!(face.row.enter.entry().made_tapped);
    assert_eq!(face.row.enter.entry().flags & flags::TAPPED, 0);
    layout::compile(&card, &Subtypes::default()).expect("the whole card compiles");
}

/// An untapped creation of the same recipe has no entry: the two are two faces.
#[test]
fn a_tapped_and_an_untapped_creation_are_two_faces() {
    let card = sorcery(vec![Effect::CreateTokens(make(1)), tapped(1)]);
    let faces = tokens::rows(&card, &Subtypes::default()).expect("compiles");
    let [plain, tapped] = faces.spell.as_slice() else {
        panic!("two faces, got {}", faces.spell.len());
    };
    assert_ne!(plain.key, tapped.key);
    assert!(!plain.tapped && tapped.tapped);
    assert!(!plain.row.enter.entry().made_tapped);
    assert!(tapped.row.enter.entry().made_tapped);
}

/// A count of 0 makes no token and no face, tapped or not.
#[test]
fn a_tapped_creation_of_none_has_no_face() {
    let card = sorcery(vec![tapped(0)]);
    let faces = tokens::rows(&card, &Subtypes::default()).expect("compiles");
    assert!(faces.spell.is_empty());
}

/// "Enters with a +1/+1 counter for each Zombie card in your graveyard".
fn counted() -> Card {
    let yard = ObjSet::Zone {
        zone: Zone::Graveyard,
        players: Some(PlayerSet::One(PlayerRef::You)),
        filter: Filter::Subtype("Zombie".into()),
    };
    Card {
        types: vec![CardType::Creature],
        subtypes: vec!["Zombie".into()],
        pt: Some((2, 2)),
        abilities: vec![Ability::Enter(Box::new(Entry {
            counters: vec![(Counter::PlusOne, Value::Count(Box::new(yard)))],
            ..Entry::default()
        }))],
        ..Card::default()
    }
}

/// CR 122.6, 614.1c: the counted entry compiles to a counted pair 0.
#[test]
fn a_counted_entry_compiles() {
    let row = layout::compile(&counted(), &Subtypes::default()).expect("compiles");
    let e = row.enter.entry();
    assert!(e.counted().is_some(), "{e:?}");
    assert!(e.any());
}

/// Every graveyard and hand is counted (CR 122.6, 614.12); exile, where a card
/// may be face down, and the library keep a refusal by name.
#[test]
fn a_count_of_another_zone_refuses() {
    for (zone, players) in [
        (Zone::Exile, None),
        (Zone::Exile, Some(PlayerSet::One(PlayerRef::You))),
        (Zone::Library, Some(PlayerSet::One(PlayerRef::You))),
    ] {
        let set = ObjSet::Zone {
            zone,
            players,
            filter: Filter::Any,
        };
        let mut card = counted();
        card.abilities = vec![Ability::Enter(Box::new(Entry {
            counters: vec![(Counter::PlusOne, Value::Count(Box::new(set)))],
            ..Entry::default()
        }))];
        let why = layout::compile(&card, &Subtypes::default()).expect_err("refuses");
        assert_eq!(why, "engine:enter counted set");
    }
}

/// "Each player sacrifices `count` creatures" as a body.
fn sacrifice_n(players: PlayerSet, count: u8) -> Body {
    Body {
        targets: Vec::new(),
        effects: vec![Effect::SacrificeN {
            players,
            set: ObjSet::Zone {
                zone: Zone::Battlefield,
                players: None,
                filter: Filter::Type(CardType::Creature),
            },
            count,
        }],
        ..Default::default()
    }
}

/// CR 701.21a, 101.4: each player picks `count` (carried in the seat
/// operand's high byte) and all the picks are sacrificed at once.
#[test]
fn a_sacrifice_of_n_packs_the_count_in_the_seat_operand() {
    let st = Subtypes::default();
    let got = routine::compile(&sacrifice_n(PlayerSet::All, 6), &st).expect("compiles");
    let want = routine::assemble_text(&format!(
        "LOAD r0, #{}\nCHOOSE_OBJ r0, #0, r0\nMOVE_SET s0, #3, #2\nRET",
        255 | 6 << 8
    ))
    .expect("assembles");
    assert_eq!(format!("{:?}", got.ops), format!("{want:?}"));
}

/// A count beyond the `i16` immediate refuses by name; a counted choice of
/// one seat compiles (`sacrifice_players.rs`).
#[test]
fn a_sacrifice_of_too_many_refuses() {
    let st = Subtypes::default();
    let why = routine::compile(&sacrifice_n(PlayerSet::All, 128), &st).expect_err("refuses");
    assert_eq!(why, "engine:sacrifice players");
}

/// The whole face (a sacrifice of six, then six tapped tokens) compiles.
#[test]
fn the_whole_face_compiles() {
    let mut body = sacrifice_n(PlayerSet::All, 6);
    body.effects.push(tapped(6));
    let card = sorcery(body.effects);
    layout::compile(&card, &Subtypes::default()).expect("the whole card compiles");
}
