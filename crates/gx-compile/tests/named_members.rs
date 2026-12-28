//! A battlefield set that names its members one by one ("destroy target
//! creature and target land", "return this creature and target creature to
//! their owners' hands": `AllOf([Permanent, AnyOf([SameObject(a),
//! SameObject(b)])])`) compiles as one simultaneous batch of single-object
//! arms (CR 608.2c, 608.2f, 101.4), never as a loop over the battlefield
//! with an identity filter (`engine:filter same object`). The arms share two
//! scratch registers, so four named targets fit the register file.
//!
//! The cards are invented IR: no card text.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_ir::ability::Ability;
use gx_ir::card::Card;
use gx_ir::cost::ManaCost;
use gx_ir::effect::{Body, Destination, Effect, Players, Target, TargetKind};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, Zone};
use gx_prog::op::{Instr, Opcode};

fn target(t: CardType) -> Target {
    Target {
        kind: TargetKind::Object(Zone::Battlefield),
        filter: Filter::Type(t),
        players: Players::All,
    }
}

/// The permanents that are one of `refs`.
fn named(refs: &[ObjRef]) -> ObjSet {
    ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::AllOf(vec![
            Filter::Permanent,
            Filter::AnyOf(refs.iter().map(|o| Filter::SameObject(*o)).collect()),
        ]),
    }
}

fn sorcery(targets: Vec<Target>, effect: Effect) -> Card {
    Card {
        types: vec![CardType::Sorcery],
        cost: Some(ManaCost {
            generic: 1,
            ..ManaCost::default()
        }),
        abilities: vec![Ability::Spell(Body {
            targets,
            effects: vec![effect],
            ..Default::default()
        })],
        ..Card::default()
    }
}

fn codes(card: &Card) -> Vec<Opcode> {
    let row = layout::compile(card, &Subtypes::default()).expect("compiles");
    row.ops
        .iter()
        .map(|o| Instr::decode(*o).expect("valid op").op)
        .collect()
}

fn count(codes: &[Opcode], c: Opcode) -> usize {
    codes.iter().filter(|&&x| x == c).count()
}

/// "Destroy target creature and target land": one batch, two destroys, no
/// battlefield loop.
#[test]
fn two_named_targets_are_destroyed_in_one_batch() {
    let card = sorcery(
        vec![target(CardType::Creature), target(CardType::Land)],
        Effect::Destroy(named(&[ObjRef::Target(0), ObjRef::Target(1)])),
    );
    let c = codes(&card);
    assert_eq!(count(&c, Opcode::BatchOpen), 1, "{c:?}");
    assert_eq!(count(&c, Opcode::BatchClose), 1, "{c:?}");
    assert_eq!(count(&c, Opcode::Destroy), 2, "{c:?}");
    assert_eq!(count(&c, Opcode::ForEachObj), 0, "{c:?}");
}

/// Four named targets ("destroy target artifact, target creature, target
/// enchantment and target land") fit: the arms share their scratch registers.
#[test]
fn four_named_targets_fit_the_registers() {
    let all = [
        CardType::Artifact,
        CardType::Creature,
        CardType::Enchantment,
        CardType::Land,
    ];
    let card = sorcery(
        all.iter().map(|t| target(*t)).collect(),
        Effect::Destroy(named(&[
            ObjRef::Target(0),
            ObjRef::Target(1),
            ObjRef::Target(2),
            ObjRef::Target(3),
        ])),
    );
    assert_eq!(count(&codes(&card), Opcode::Destroy), 4);
}

/// "Return this creature and target creature to their owners' hands": the
/// source is a member as a target is.
#[test]
fn the_source_and_a_target_move_in_one_batch() {
    let card = Card {
        types: vec![CardType::Creature],
        pt: Some((1, 1)),
        abilities: vec![Ability::Activated {
            cost: gx_ir::cost::Cost {
                parts: vec![gx_ir::cost::CostPart::Tap],
            },
            limits: gx_ir::ability::Limits::default(),
            body: Body {
                targets: vec![target(CardType::Creature)],
                effects: vec![Effect::Move(
                    named(&[ObjRef::Target(0), ObjRef::Source]),
                    Destination::Hand,
                )],
                ..Default::default()
            },
        }],
        ..Card::default()
    };
    let row = layout::compile(&card, &Subtypes::default()).expect("compiles");
    let a = &row.abilities[0];
    let c: Vec<Opcode> = a
        .ops
        .iter()
        .map(|o| Instr::decode(*o).expect("valid op").op)
        .collect();
    assert_eq!(count(&c, Opcode::BatchOpen), 1, "{c:?}");
    assert_eq!(count(&c, Opcode::ForEachObj), 0, "{c:?}");
}

/// A set that names members and also filters is not a list of members: it is a
/// filtered loop over the targets that are legal still (CR 608.2b), not a batch of
/// single objects and no scan of the battlefield.
#[test]
fn a_named_member_with_another_test_is_a_filtered_loop() {
    let set = ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::AllOf(vec![
            Filter::Type(CardType::Creature),
            Filter::AnyOf(vec![
                Filter::SameObject(ObjRef::Target(0)),
                Filter::SameObject(ObjRef::Target(1)),
            ]),
        ]),
    };
    let card = sorcery(
        vec![target(CardType::Creature), target(CardType::Land)],
        Effect::Destroy(set),
    );
    let row = layout::compile(&card, &Subtypes::default()).expect("compiles");
    let c: Vec<Opcode> = row
        .ops
        .iter()
        .map(|o| Instr::decode(*o).expect("valid op").op)
        .collect();
    let ops = [Opcode::SetAdd, Opcode::ForEachIn, Opcode::ForEachObj];
    assert_eq!(ops.map(|o| count(&c, o)), [2, 1, 0], "{c:?}");
}

/// CR 115.3, 608.2b, 608.2c: inside a multi-target union batch, deduplicating a
/// later target against an earlier one must jump past the op only on live
/// equality (`JUMP_IF`), never through `JUMP_IF_NOT` + `JUMP`: when an earlier
/// target is illegal at resolution (dead register), `EQ` kills the comparison
/// register, so `JUMP_IF` falls through and the remaining legal target is still
/// acted on.
#[test]
fn union_batch_dedup_uses_jump_if_so_dead_earlier_target_does_not_skip() {
    let card = sorcery(
        vec![target(CardType::Creature), target(CardType::Land)],
        Effect::Destroy(named(&[ObjRef::Target(0), ObjRef::Target(1)])),
    );
    let row = layout::compile(&card, &Subtypes::default()).expect("compiles");
    let insns: Vec<Instr> = row
        .ops
        .iter()
        .map(|o| Instr::decode(*o).expect("valid op"))
        .collect();
    let ops: Vec<Opcode> = insns.iter().map(|i| i.op).collect();
    assert_eq!(count(&ops, Opcode::JumpIfNot), 0, "{ops:?}");
    assert_eq!(count(&ops, Opcode::Jump), 0, "{ops:?}");
    let eq_at = ops.iter().position(|&o| o == Opcode::Eq).expect("dedup EQ");
    let skip = insns[eq_at + 1];
    assert_eq!(skip.op, Opcode::JumpIf, "{insns:?}");
    assert_eq!(skip.args[0], insns[eq_at].args[0], "{insns:?}");
    let after = match skip.args[1] {
        gx_prog::op::Arg::Imm(pc) => usize::from(pc),
        other => panic!("expected imm target for JUMP_IF, got {other:?}"),
    };
    assert_eq!(ops[after - 1], Opcode::Destroy, "{ops:?}");
    assert_eq!(ops[after], Opcode::BatchClose, "{ops:?}");
}

/// Three targets in an `ObjSet::Union` move batch emit one `EQ` + `JUMP_IF`
/// for the second target and two for the third, each jumping past that arm's
/// `LOAD` + `MOVE`, with no `JUMP_IF_NOT` or unconditional `JUMP` (CR 608.2b).
#[test]
fn three_target_union_move_dedups_with_jump_if_past_load_and_move() {
    let union = ObjSet::Union(vec![
        ObjSet::One(ObjRef::Target(0)),
        ObjSet::One(ObjRef::Target(1)),
        ObjSet::One(ObjRef::Target(2)),
    ]);
    let card = sorcery(
        vec![
            target(CardType::Creature),
            target(CardType::Creature),
            target(CardType::Creature),
        ],
        Effect::Move(union, Destination::Hand),
    );
    let row = layout::compile(&card, &Subtypes::default()).expect("compiles");
    let insns: Vec<Instr> = row
        .ops
        .iter()
        .map(|o| Instr::decode(*o).expect("valid op"))
        .collect();
    let ops: Vec<Opcode> = insns.iter().map(|i| i.op).collect();
    assert_eq!(count(&ops, Opcode::Eq), 3, "{ops:?}");
    assert_eq!(count(&ops, Opcode::JumpIf), 3, "{ops:?}");
    assert_eq!(count(&ops, Opcode::JumpIfNot), 0, "{ops:?}");
    assert_eq!(count(&ops, Opcode::Jump), 0, "{ops:?}");
    for (pc, ins) in insns.iter().enumerate() {
        if ins.op == Opcode::Eq {
            let skip = insns[pc + 1];
            assert_eq!(skip.op, Opcode::JumpIf, "pc {pc}: {insns:?}");
            assert_eq!(skip.args[0], ins.args[0], "pc {pc}: {insns:?}");
            let after = match skip.args[1] {
                gx_prog::op::Arg::Imm(dst) => usize::from(dst),
                other => panic!("expected imm target for JUMP_IF, got {other:?}"),
            };
            assert_eq!(ops[after - 1], Opcode::Move, "pc {pc}: {ops:?}");
        }
    }
}
