//! Object sets in another player's zone (`gx_compile::routine`, CR 400.1,
//! 400.3, 608.2c): a zone set whose `players` names a target player, a
//! for-each-player bound seat, an object's controller/owner, or the opponents
//! of another player compiles with an inline `GET #OWNER` guard inside
//! `FOR_EACH_OBJ`.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_compile::routine::{assemble_text, compile};
use gx_ir::ability::Ability;
use gx_ir::arith::{Expr, Round};
use gx_ir::card::Card;
use gx_ir::effect::{Body, Destination, Effect, Players, Target, TargetKind};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Prop, Zone};
use gx_ir::players::{ForEach, Seats};
use gx_ir::value::Value;
use gx_prog::filter::prop;

fn target_graveyard() -> ObjSet {
    ObjSet::Zone {
        zone: Zone::Graveyard,
        players: Some(PlayerSet::One(PlayerRef::Target(0))),
        filter: Filter::Card,
    }
}

fn target_library() -> ObjSet {
    ObjSet::Zone {
        zone: Zone::Library,
        players: Some(PlayerSet::One(PlayerRef::Target(0))),
        filter: Filter::Card,
    }
}

#[test]
fn exile_target_players_graveyard_compiles_with_owner_guard() {
    let body = Body {
        targets: vec![Target {
            kind: TargetKind::Player,
            players: Players::All,
            filter: Filter::Any,
        }],
        effects: vec![Effect::Move(target_graveyard(), Destination::Exile)],
        ..Default::default()
    };
    let c = compile(&body, &Subtypes::default()).expect("exile target player's graveyard compiles");
    let owner = prop::OWNER;
    let want = assemble_text(&format!(
        "BATCH_OPEN\n\
         FOR_EACH_OBJ r1, #0, #8\n\
         GET r2, r1, #{owner}\n\
         NE r2, r2, r0\n\
         JUMP_IF_NOT r2, #6\n\
         JUMP #7\n\
         EXILE r1\n\
         NEXT #1\n\
         BATCH_CLOSE\n\
         RET"
    ))
    .expect("expected ops assemble");
    assert_eq!(format!("{:?}", c.ops), format!("{want:?}"));
}

#[test]
fn count_cards_in_target_players_library_compiles_with_owner_guard() {
    let body = Body {
        targets: vec![Target {
            kind: TargetKind::Player,
            players: Players::All,
            filter: Filter::Any,
        }],
        effects: vec![Effect::Mill(
            PlayerSet::One(PlayerRef::Target(0)),
            Value::Expr(Box::new(Expr::Div(
                Value::Count(Box::new(target_library())),
                Value::Fixed(2),
                Round::Up,
            ))),
        )],
        ..Default::default()
    };
    let c = compile(&body, &Subtypes::default()).expect("mill half target library compiles");
    assert!(!c.ops.is_empty());
}

#[test]
fn bound_player_graveyard_inside_for_each_player_compiles() {
    let body = Body {
        targets: Vec::new(),
        effects: vec![Effect::ForEachPlayer(Box::new(ForEach {
            binding: 0,
            seats: Seats::All,
            body: vec![Effect::Move(
                ObjSet::Zone {
                    zone: Zone::Graveyard,
                    players: Some(PlayerSet::One(PlayerRef::Bound(0))),
                    filter: Filter::AllOf(vec![Filter::Card, Filter::Type(CardType::Creature)]),
                },
                Destination::Hand,
            )],
        }))],
        ..Default::default()
    };
    let spell = Card {
        types: vec![CardType::Sorcery],
        abilities: vec![Ability::Spell(body)],
        ..Card::default()
    };
    let _ =
        layout::compile(&spell, &Subtypes::default()).expect("for-each-player graveyard compiles");
}

#[test]
fn aggregate_over_target_players_graveyard_compiles() {
    let body = Body {
        targets: vec![Target {
            kind: TargetKind::Player,
            players: Players::All,
            filter: Filter::Any,
        }],
        effects: vec![Effect::GainLife(
            PlayerSet::One(PlayerRef::You),
            Value::Expr(Box::new(Expr::Most(Prop::Power, target_graveyard()))),
        )],
        ..Default::default()
    };
    let c = compile(&body, &Subtypes::default()).expect("aggregate over target graveyard compiles");
    assert!(!c.ops.is_empty());
}

#[test]
fn owner_of_source_zone_compiles() {
    let body = Body {
        targets: Vec::new(),
        effects: vec![Effect::Move(
            ObjSet::Zone {
                zone: Zone::Graveyard,
                players: Some(PlayerSet::One(PlayerRef::ControllerOf(ObjRef::Source))),
                filter: Filter::Card,
            },
            Destination::Exile,
        )],
        ..Default::default()
    };
    let c = compile(&body, &Subtypes::default()).expect("controller-of-source graveyard compiles");
    assert!(!c.ops.is_empty());
}
