//! Compiling `Effect::CreateEmblem` (M1P-9; CR 114.1, 114.2, 114.3): one
//! `CREATE_EMBLEM #J, ctx.controller` op, J numbering the routine's token and
//! emblem faces together in effect order; the emblem is a face of its own kind
//! with no types, cost, size or name; a shape the link cannot make refuses by
//! name.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_compile::routine::{self, assemble_text};
use gx_ir::ability::{Ability, TriggerEvent};
use gx_ir::card::Card;
use gx_ir::change::{Amount, Change};
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{CardType, Filter, PlayerRef, PlayerSet};
use gx_ir::keyword::Keyword;
use gx_ir::statics::{Scope, StaticAbility};
use gx_ir::tokens::{CreateTokens, TokenFace};
use gx_ir::value::Value;

/// A static emblem ability: its maker's `Scope::This` is the emblem itself.
fn static_ability() -> Ability {
    Ability::Static(StaticAbility {
        scope: Scope::This,
        changes: vec![Change::Pump {
            power: Amount::Fixed(1),
            toughness: Amount::Fixed(1),
        }],
        cond: None,
    })
}

fn body(effects: Vec<Effect>) -> Body {
    Body {
        effects,
        ..Default::default()
    }
}

fn emblem(a: Ability) -> Effect {
    Effect::CreateEmblem(Box::new(a))
}

fn token() -> Effect {
    Effect::CreateTokens(Box::new(CreateTokens {
        count: Value::Fixed(1),
        who: PlayerRef::You,
        face: TokenFace {
            types: vec![CardType::Artifact],
            subtypes: vec!["Husk".into()],
            ..TokenFace::default()
        },
    }))
}

fn sorcery(effects: Vec<Effect>) -> Card {
    Card {
        types: vec![CardType::Sorcery],
        abilities: vec![Ability::Spell(body(effects))],
        ..Card::default()
    }
}

fn text(t: &str) -> String {
    format!("{:?}", assemble_text(t).expect("expected text assembles"))
}

fn ops(b: &Body) -> String {
    let got = routine::compile(b, &Subtypes::default()).expect("compiles");
    format!("{:?}", got.ops)
}

/// CR 114.1, 114.2: the controller gets the emblem.
#[test]
fn an_emblem_is_one_create_emblem_for_the_controller() {
    let b = body(vec![emblem(static_ability())]);
    assert_eq!(ops(&b), text("CREATE_EMBLEM #0, ctx.controller\nRET"));
}

/// CR 114.1: a token before it takes #0, the emblem is the routine's next face.
#[test]
fn an_emblem_after_a_token_is_the_next_face() {
    let b = body(vec![token(), emblem(static_ability())]);
    let want = text("CREATE_TOKEN r0, #0, ctx.controller\nCREATE_EMBLEM #1, ctx.controller\nRET");
    assert_eq!(ops(&b), want);
}

/// CR 114.1: two emblems are two placeholders, each its own face.
#[test]
fn two_emblems_are_two_faces() {
    let b = body(vec![emblem(static_ability()), emblem(static_ability())]);
    let want = text("CREATE_EMBLEM #0, ctx.controller\nCREATE_EMBLEM #1, ctx.controller\nRET");
    assert_eq!(ops(&b), want);
}

/// CR 114.3, 114.4: the face is a row of the one ability, flagged an emblem,
/// with no name, no types, no colour and no cost.
#[test]
fn the_face_is_a_nameless_typeless_row() {
    let row = layout::compile(&sorcery(vec![emblem(static_ability())]), &Subtypes::default())
        .expect("compiles");
    let faces = &row.tokens.spell;
    assert_eq!(faces.len(), 1);
    let f = &faces[0];
    assert!(f.emblem);
    assert!(f.name.is_empty());
    assert_eq!((f.row.types, f.row.supertypes, f.row.colours), (0, 0, 0));
    assert!(!f.tapped && f.back.is_none());
}

/// CR 603.1, 113.6: a triggered emblem ability compiles as a face too.
#[test]
fn a_triggered_emblem_ability_compiles() {
    let t = Ability::Triggered {
        event: TriggerEvent::ZoneChange {
            from: None,
            to: gx_ir::filter::Zone::Graveyard,
            objects: Filter::Any,
        },
        body: body(vec![Effect::GainLife(PlayerSet::One(PlayerRef::You), Value::Fixed(1))]),
    };
    let row = layout::compile(&sorcery(vec![emblem(t)]), &Subtypes::default()).expect("compiles");
    assert_eq!(row.tokens.spell.len(), 1);
    assert_eq!(row.tokens.spell[0].row.triggers.len(), 1);
}

/// CR 113.6: an ability that is not static, triggered or activated has no
/// place on an emblem.
#[test]
fn a_keyword_ability_refuses() {
    let got = layout::compile(
        &sorcery(vec![emblem(Ability::Keyword(Keyword::Flying))]),
        &Subtypes::default(),
    )
    .err();
    assert_eq!(got.as_deref(), Some("engine:emblem ability"));
}

/// CR 114.4: an emblem's ability can make tokens; the face it makes is listed on the emblem's
/// own row, for the program's link.
#[test]
fn an_emblem_that_makes_tokens_lists_their_faces() {
    let t = Ability::Triggered {
        event: TriggerEvent::ZoneChange {
            from: None,
            to: gx_ir::filter::Zone::Graveyard,
            objects: Filter::Any,
        },
        body: body(vec![token()]),
    };
    let row = layout::compile(&sorcery(vec![emblem(t)]), &Subtypes::default()).expect("compiles");
    let [face] = row.tokens.spell.as_slice() else {
        panic!("one emblem face");
    };
    assert_eq!(face.row.tokens.triggers.iter().map(Vec::len).collect::<Vec<_>>(), [1]);
}
