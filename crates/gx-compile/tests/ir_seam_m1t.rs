//! The seam's ten appended IR variants are reachable and refused by name
//! (D-LABEL): each one compiles a hand-built body and asserts the exact
//! `engine:` refusal, so a lane that fills the variant in starts from a
//! red-first proof that the variant is wired to its own stub.
//!
//! One test per variant: the six `Effect` appends (briefs M1T-7, -8, -10, -12,
//! -15), the `Filter`, `ObjRef` and `Relation` appends (M1T-8, -15, -16) and
//! the `Library` append (M1T-10).

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::routine::compile;
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Relation, Zone};
use gx_ir::library::Library;
use gx_ir::shield::CreatedShield;

/// The refusal compiling `effect` alone produces.
fn refusal(effect: Effect) -> String {
    let body = Body {
        targets: Vec::new(),
        effects: vec![effect],
    };
    compile(&body, &Subtypes::default()).expect_err("the seam's stub refuses")
}

/// A battlefield set filtered by `filter`.
fn battlefield(filter: Filter) -> ObjSet {
    ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter,
    }
}

#[test]
fn may_cast_this_turn_refuses() {
    assert_eq!(
        refusal(Effect::MayCastThisTurn(ObjRef::Source)),
        "engine:may cast this turn not built"
    );
}

#[test]
fn create_shield_refuses() {
    assert_eq!(
        refusal(Effect::CreateShield(Box::new(CreatedShield {
            sources: Filter::Any,
            combat_only: true,
        }))),
        "engine:create shield not built"
    );
}

#[test]
fn play_hidden_refuses() {
    assert_eq!(
        refusal(Effect::PlayHidden { link: 0 }),
        "engine:play hidden not built"
    );
}

#[test]
fn reflexive_refuses() {
    assert_eq!(
        refusal(Effect::Reflexive {
            after: 0,
            body: Box::new(Body::default()),
        }),
        "engine:reflexive not built"
    );
}

#[test]
fn sacrifice_any_refuses() {
    assert_eq!(
        refusal(Effect::SacrificeAny {
            players: PlayerSet::One(PlayerRef::You),
            set: battlefield(Filter::Any),
        }),
        "engine:sacrifice any not built"
    );
}

#[test]
fn put_from_hand_refuses() {
    assert_eq!(
        refusal(Effect::PutFromHand {
            filter: Filter::Any,
            upto: 2,
            tapped: false,
        }),
        "engine:put from hand not built"
    );
}

#[test]
fn an_attacking_player_filter_refuses() {
    assert_eq!(
        refusal(Effect::Destroy(battlefield(Filter::AttackingPlayer(
            Relation::You
        )))),
        "engine:attacking player not built"
    );
}

#[test]
fn the_last_known_attachment_refuses() {
    assert_eq!(
        refusal(Effect::Tap(ObjSet::One(ObjRef::AttachedToSourceLki))),
        "engine:attached to source lki not built"
    );
}

#[test]
fn a_relation_to_a_target_player_refuses() {
    assert_eq!(
        refusal(Effect::Destroy(battlefield(Filter::Controller(
            Relation::TargetPlayer(0)
        )))),
        "engine:target player not built"
    );
}

#[test]
fn hideaway_refuses() {
    assert_eq!(
        refusal(Effect::Library(Box::new(Library::Hideaway {
            n: 4,
            link: 0
        }))),
        "engine:hideaway not built"
    );
}
