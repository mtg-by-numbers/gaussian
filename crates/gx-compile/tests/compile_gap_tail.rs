//! The compile-gap tail (CR 604.3, 603.6a, 603.10a, 111.10): a counted
//! characteristic-defining ability past the count codes refuses by the shape
//! it names, a "put into a graveyard from a library" trigger compiles to the
//! graveyard bucket tested on the card's zone before the move, and a token
//! whose own ability makes tokens lists their faces. Hand-built IR.

gx_alloc::install!();

use gx_compile::cda;
use gx_compile::filter::{self, Site, Subtypes};
use gx_compile::layout;
use gx_compile::statics::Scope;
use gx_compile::tokens;
use gx_ir::ability::{Ability, TriggerEvent};
use gx_ir::card::Card;
use gx_ir::cda::{Cda, CdaChange};
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{CardType, Colour, Filter, ObjSet, PlayerRef, PlayerSet, Relation, Zone};
use gx_ir::tokens::{CreateTokens, TokenFace};
use gx_ir::value::Value;
use gx_prog::spell::On;

fn counted(set: ObjSet) -> Cda {
    Cda {
        change: CdaChange::SetBasePtCount(Value::Count(Box::new(set))),
        cda: true,
    }
}

fn own() -> Scope {
    Scope {
        self_only: true,
        ..Scope::default()
    }
}

fn refusal(x: &Cda) -> String {
    cda::part(x, &own(), &Subtypes::default()).expect_err("a count past the count codes refuses")
}

fn battlefield(filter: Filter) -> ObjSet {
    ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter,
    }
}

fn graveyards(filter: Filter) -> ObjSet {
    ObjSet::Zone {
        zone: Zone::Graveyard,
        players: None,
        filter,
    }
}

/// CR 604.3a: a count of cards in graveyards of a colour shape the count's `ext` word cannot carry
/// ("multicoloured", two colours at once; one colour is a bit of it) refuses by
/// the colour it reads.
#[test]
fn a_colour_count_refuses_by_name() {
    let multi = Filter::AllOf(vec![
        Filter::Card,
        Filter::Multicoloured,
    ]);
    assert_eq!(
        refusal(&counted(graveyards(multi))),
        "engine:cda count colour"
    );
    let white_blue = Filter::AllOf(vec![
        Filter::Card,
        Filter::AllOf(vec![Filter::Colour(Colour::W), Filter::Colour(Colour::U)]),
    ]);
    assert_eq!(
        refusal(&counted(graveyards(white_blue))),
        "engine:cda count colour"
    );
}

/// CR 105.3, 402.1, 604.3a, 607.2d: "permanents of the chosen color your
/// opponents control" and "cards in all players' hands" now compile as counted
/// CDA parts, by the filter beside the static and by `COUNT_HAND_ALL`.
#[test]
fn a_count_of_chosen_colour_or_every_hand_compiles() {
    let chosen = Filter::AllOf(vec![
        Filter::Permanent,
        Filter::AllOf(vec![
            Filter::ChosenColour,
            Filter::Controller(Relation::Opponent),
        ]),
    ]);
    let sc = Scope {
        self_only: true,
        ..Scope::default()
    };
    assert!(cda::part(&counted(battlefield(chosen)), &sc, &Subtypes::default()).is_ok());
    let all_hands = ObjSet::Zone {
        zone: Zone::Hand,
        players: Some(PlayerSet::All),
        filter: Filter::Card,
    };
    assert!(cda::part(&counted(all_hands), &sc, &Subtypes::default()).is_ok());
}

fn from_library_event(batch: bool) -> TriggerEvent {
    let inner = TriggerEvent::ZoneChange {
        from: Some(Zone::Library),
        to: Zone::Graveyard,
        objects: Filter::AllOf(vec![
            Filter::Type(CardType::Land),
            Filter::Owner(Relation::You),
        ]),
    };
    if batch {
        TriggerEvent::Batch(Box::new(inner))
    } else {
        inner
    }
}

fn card_of(event: TriggerEvent) -> Card {
    Card {
        types: vec![CardType::Enchantment],
        abilities: vec![Ability::Triggered {
            event,
            body: Body {
                targets: Vec::new(),
                effects: vec![Effect::Draw(
                    PlayerSet::One(PlayerRef::You),
                    Value::Fixed(1),
                )],
                ..Default::default()
            },
        }],
        ..Card::default()
    }
}

/// CR 603.10a, 701.17a: a card put into a graveyard from a library (milled) is
/// a move to the graveyard whose subject was in the library before it; the row
/// listens to the graveyard bucket and tests the zone the card left.
#[test]
fn a_move_from_a_library_to_a_graveyard_tests_the_zone_it_left() {
    let st = Subtypes::default();
    for batch in [false, true] {
        let ev = from_library_event(batch);
        let row = layout::compile(&card_of(ev), &st).expect("a mill trigger compiles");
        let t = &row.triggers[0];
        assert_eq!(t.on, On::ToGraveyard);
        assert_eq!(t.batch, batch);
        let want = filter::compile(
            &Filter::AllOf(vec![
                Filter::Zone(Zone::Library),
                Filter::AllOf(vec![
                    Filter::Type(CardType::Land),
                    Filter::Owner(Relation::You),
                ]),
            ]),
            Site::Other,
            &st,
        )
        .expect("the expected filter compiles");
        assert_eq!(t.filter, want);
    }
    // The "from anywhere" row has no zone test: the library test is the difference.
    let anywhere = TriggerEvent::ZoneChange {
        from: None,
        to: Zone::Graveyard,
        objects: Filter::AllOf(vec![
            Filter::Type(CardType::Land),
            Filter::Owner(Relation::You),
        ]),
    };
    let any_row = layout::compile(&card_of(anywhere), &st).expect("compiles");
    let lib_row = layout::compile(&card_of(from_library_event(false)), &st).expect("compiles");
    assert_ne!(any_row.triggers[0].filter, lib_row.triggers[0].filter);
}

/// A move into a library from one named zone has no event word (only "from anywhere" has, CR 603.6c), and a
/// move out of a library to anywhere but a graveyard has none either: each refuses by the side it names.
#[test]
fn library_moves_the_engine_has_no_event_for_refuse_by_name() {
    let st = Subtypes::default();
    let into = TriggerEvent::Batch(Box::new(TriggerEvent::ZoneChange {
        from: Some(Zone::Graveyard),
        to: Zone::Library,
        objects: Filter::Any,
    }));
    assert_eq!(
        layout::compile(&card_of(into), &st).expect_err("refuses"),
        "engine:zone change trigger to library"
    );
    let out = TriggerEvent::ZoneChange {
        from: Some(Zone::Library),
        to: Zone::Hand,
        objects: Filter::Any,
    };
    assert_eq!(
        layout::compile(&card_of(out), &st).expect_err("refuses"),
        "engine:zone change trigger from library"
    );
}

fn token(abilities: Vec<Ability>) -> TokenFace {
    TokenFace {
        types: vec![CardType::Creature],
        subtypes: vec!["Stub".into()],
        pt: Some((1, 1)),
        abilities,
        ..TokenFace::default()
    }
}

/// CR 111.3, 603.6c: a token that makes a token when it dies lists that face on its own row, which
/// the program build (`gx-bench` `real::tokens::link`) numbers after the faces the cards make.
#[test]
fn a_token_whose_ability_makes_tokens_lists_the_inner_face() {
    let inner = token(Vec::new());
    let outer = token(vec![Ability::Triggered {
        event: TriggerEvent::ZoneChange {
            from: Some(Zone::Battlefield),
            to: Zone::Graveyard,
            objects: Filter::SameObject(gx_ir::filter::ObjRef::Source),
        },
        body: Body {
            targets: Vec::new(),
            effects: vec![Effect::CreateTokens(Box::new(CreateTokens {
                count: Value::Fixed(1),
                who: PlayerRef::You,
                face: inner,
            }))],
            ..Default::default()
        },
    }]);
    let face = tokens::face(&outer, &Subtypes::default()).expect("compiles");
    let inside: Vec<usize> = face.row.tokens.triggers.iter().map(Vec::len).collect();
    assert_eq!(inside, [1]);
}
