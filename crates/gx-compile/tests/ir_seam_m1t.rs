//! The seam's ten appended IR variants are reachable (D-LABEL): each one
//! compiles a hand-built body. A variant whose lane has not landed asserts
//! the exact `engine:` refusal of its stub, so a lane that fills one in
//! starts from a red-first proof that the variant is wired to its own stub;
//! M1T-7's `MayCastThisTurn`, M1T-8's `Effect::CreateShield`, and M1T-10's
//! `PlayHidden` and `Library::Hideaway` now compile, and M1T-15's
//! `PutFromHand` compiles for one card.
//!
//! One test per variant: the six `Effect` appends (briefs M1T-7, -8, -10, -12,
//! -15), the `Filter`, `ObjRef` and `Relation` appends (M1T-8, -15, -16) and
//! the `Library` append (M1T-10).

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::routine::compile;
use gx_ir::change::{Amount, Change};
use gx_ir::continuous::{Continuous, Duration};
use gx_ir::effect::{Body, Effect, Recipient};
use gx_ir::filter::{Filter, ObjRef, ObjSet, PlayerSet, Relation, Zone};
use gx_ir::library::Library;
use gx_ir::shield::CreatedShield;
use gx_prog::op::{Instr, Opcode};

/// The refusal compiling `effect` alone produces.
fn refusal(effect: Effect) -> String {
    let body = Body {
        targets: Vec::new(),
        effects: vec![effect],
        ..Default::default()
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
fn may_cast_this_turn_compiles() {
    // M1T-7 fills the stub: the permission is one `MAY_CAST` of the card.
    let body = Body {
        targets: Vec::new(),
        effects: vec![Effect::MayCastThisTurn(ObjRef::Target(0))],
        ..Default::default()
    };
    let c = compile(&body, &Subtypes::default()).expect("MayCastThisTurn compiles");
    assert!(
        c.ops
            .iter()
            .any(|&w| { Instr::decode(w).is_ok_and(|i| i.op == Opcode::MayCast) }),
        "MayCastThisTurn compiles to MAY_CAST"
    );
}

/// M1T-8 filled this one in: the seam's body-row op compiles (its definition
/// is the face's, `tests/created_shield.rs`), so the stub no longer refuses.
#[test]
fn create_shield_compiles() {
    let body = Body {
        targets: Vec::new(),
        effects: vec![Effect::CreateShield(Box::new(CreatedShield {
            sources: Filter::Any,
            combat_only: true,
            gain_prevented: false,
        }))],
        ..Default::default()
    };
    compile(&body, &Subtypes::default()).expect("the shield compiles");
}

#[test]
fn play_hidden_compiles() {
    // M1T-10 fills the stub: the hidden card's play is one `HIDDEN` op.
    let body = Body {
        targets: Vec::new(),
        effects: vec![Effect::PlayHidden { link: 0 }],
        ..Default::default()
    };
    let c = compile(&body, &Subtypes::default()).expect("PlayHidden compiles");
    assert!(
        c.ops
            .iter()
            .any(|&w| { Instr::decode(w).is_ok_and(|i| i.op == Opcode::Hidden) }),
        "PlayHidden compiles to HIDDEN"
    );
}

#[test]
fn reflexive_refuses_with_no_instruction_before_it() {
    // A reflexive trigger names the instruction right before it (CR 603.12).
    assert_eq!(
        refusal(Effect::Reflexive {
            after: 0,
            body: Box::new(Body::default()),
        }),
        "compile:reflexive index"
    );
}

#[test]
fn reflexive_after_a_payment_compiles_to_a_guarded_reflex() {
    // Cards chunk 12: "you may pay 2 life. When you do, ..." puts the trigger
    // only when the payment's register says it was paid (CR 603.12, 118.12).
    let pay = gx_ir::pay::Pay {
        cost: gx_ir::cost::Cost {
            parts: vec![gx_ir::cost::CostPart::PayLife(gx_ir::value::Value::Fixed(
                2,
            ))],
        },
    };
    let body = Body {
        targets: Vec::new(),
        effects: vec![Effect::May(vec![
            Effect::PayMust(Box::new(pay)),
            Effect::Reflexive {
                after: 0,
                body: Box::new(Body::default()),
            },
        ])],
        ..Default::default()
    };
    let c = compile(&body, &Subtypes::default()).expect("the reflexive trigger compiles");
    let ops: Vec<Opcode> = c
        .ops
        .iter()
        .filter_map(|&w| Instr::decode(w).ok().map(|i| i.op))
        .collect();
    let at = ops
        .iter()
        .position(|&o| o == Opcode::Reflex)
        .expect("REFLEX");
    assert_eq!(ops.get(at - 2), Some(&Opcode::JumpIf), "{ops:?}");
    assert_eq!(ops.get(at - 1), Some(&Opcode::Jump), "{ops:?}");
}

#[test]
fn sacrifice_any_refuses_another_chooser() {
    // M1T-15 built the controller's own; any other chooser refuses by name.
    assert_eq!(
        refusal(Effect::SacrificeAny {
            players: PlayerSet::All,
            set: battlefield(Filter::Any),
        }),
        "engine:sacrifice any players"
    );
}

/// M1T-15 filled `PutFromHand` in for one card; a count past one still
/// refuses by name (CR 608.2d).
#[test]
fn put_from_hand_refuses_a_count_past_one() {
    assert_eq!(
        refusal(Effect::PutFromHand {
            filter: Filter::Any,
            upto: 2,
            tapped: false,
        }),
        "engine:put from hand count"
    );
}

/// M1T-8 filled the filter in too: "destroy each creature attacking you"
/// compiles, its atom reading the candidate's combat-table defender.
#[test]
fn an_attacking_player_filter_compiles() {
    let body = Body {
        targets: Vec::new(),
        effects: vec![Effect::Destroy(battlefield(Filter::AttackingPlayer(
            Relation::You,
        )))],
        ..Default::default()
    };
    compile(&body, &Subtypes::default()).expect("the filter compiles");
}

/// A target player's seat is no [`gx_prog::filter::defender`] code, so that
/// relation keeps a refusal, by name.
#[test]
fn an_attacking_target_player_refuses() {
    assert_eq!(
        refusal(Effect::Destroy(battlefield(Filter::AttackingPlayer(
            Relation::TargetPlayer(0)
        )))),
        "engine:attacking player relation"
    );
}

/// "Attacking you or a planeswalker you control" compiles to its own atom
/// (CR 508.1b, 506.4c), for `Relation::You` and `Relation::Opponent`; any other
/// relation refuses by name.
#[test]
fn an_attacking_player_or_walker_filter_compiles_for_you_and_opponents() {
    let body = Body {
        targets: Vec::new(),
        effects: vec![Effect::Destroy(battlefield(Filter::AttackingPlayerOrWalker(
            Relation::You,
        )))],
        ..Default::default()
    };
    compile(&body, &Subtypes::default()).expect("the filter compiles");
    let opp = Body {
        targets: Vec::new(),
        effects: vec![Effect::Destroy(battlefield(Filter::AttackingPlayerOrWalker(
            Relation::Opponent,
        )))],
        ..Default::default()
    };
    compile(&opp, &Subtypes::default()).expect("the opponents' filter compiles");
    assert_eq!(
        refusal(Effect::Destroy(battlefield(
            Filter::AttackingPlayerOrWalker(Relation::TargetPlayer(0))
        ))),
        "engine:attacking player or planeswalker relation"
    );
}

#[test]
fn the_last_known_attachment_is_an_operand() {
    // CR 608.2h, 303.4: the host now, or the one the source last had, read
    // with a `GET` of its attachment as the routine resolves.
    let body = Body {
        targets: Vec::new(),
        effects: vec![Effect::Untap(ObjSet::One(ObjRef::AttachedToSourceLki))],
        ..Default::default()
    };
    assert!(compile(&body, &Subtypes::default()).is_ok());
}

#[test]
fn a_relation_to_a_target_player_compiles_at_a_routine_site() {
    // M1T-16: a routine's loop compares each object's controller with the
    // target player's seat (CR 115.1, 109.5).
    let body = Body {
        targets: Vec::new(),
        effects: vec![Effect::Destroy(battlefield(Filter::Controller(
            Relation::TargetPlayer(0),
        )))],
        ..Default::default()
    };
    let c = compile(&body, &Subtypes::default()).expect("a routine site compiles");
    let ops: Vec<Opcode> = c
        .ops
        .iter()
        .filter_map(|&w| Instr::decode(w).ok().map(|i| i.op))
        .collect();
    for want in [Opcode::ForEachObj, Opcode::Get, Opcode::Eq, Opcode::Destroy] {
        assert!(ops.contains(&want), "{want:?} in {ops:?}");
    }
}

/// A lasting effect on "creatures target player controls" loops the set with
/// the same seat guard a destroy has (CR 115.1, 109.5, 611.2c), so a pump
/// reaches only that player's objects.
#[test]
fn a_lasting_effect_on_a_target_players_objects_compiles() {
    let body = Body {
        targets: Vec::new(),
        effects: vec![Effect::Continuous(Continuous {
            duration: Duration::EndOfTurn,
            changes: vec![Change::Pump {
                power: Amount::Fixed(-2),
                toughness: Amount::Fixed(-2),
            }],
            on: Recipient::Objects(battlefield(Filter::Controller(Relation::TargetPlayer(0)))),
        })],
        ..Default::default()
    };
    let c = compile(&body, &Subtypes::default()).expect("a lasting effect compiles");
    let ops: Vec<Opcode> = c
        .ops
        .iter()
        .filter_map(|&w| Instr::decode(w).ok().map(|i| i.op))
        .collect();
    for want in [
        Opcode::ForEachObj,
        Opcode::Get,
        Opcode::Eq,
        Opcode::AddEffect,
    ] {
        assert!(ops.contains(&want), "{want:?} in {ops:?}");
    }
}

#[test]
fn a_nested_relation_to_a_target_player_compiles() {
    // A negated relation is the atom's `NE` (CR 109.4, 115.1): no refusal.
    let body = Body {
        targets: Vec::new(),
        effects: vec![Effect::Destroy(battlefield(Filter::Not(Box::new(
            Filter::Controller(Relation::TargetPlayer(0)),
        ))))],
        ..Default::default()
    };
    assert!(compile(&body, &Subtypes::default()).is_ok());
}

#[test]
fn hideaway_compiles() {
    // M1T-10 fills the stub: the look's forced pick, the exile and link, and
    // the random bottom.
    let body = Body {
        targets: Vec::new(),
        effects: vec![Effect::Library(Box::new(Library::Hideaway {
            n: 4,
            link: 0,
        }))],
        ..Default::default()
    };
    let c = compile(&body, &Subtypes::default()).expect("Hideaway compiles");
    let ops: Vec<Opcode> = c
        .ops
        .iter()
        .filter_map(|&w| Instr::decode(w).ok().map(|i| i.op))
        .collect();
    for want in [
        Opcode::TakeTop,
        Opcode::Search,
        Opcode::Hideaway,
        Opcode::MoveSet,
    ] {
        assert!(ops.contains(&want), "Hideaway compiles to {want:?}");
    }
    assert!(c.library, "a hideaway moves library cards");
}
