//! `legal::operand` decodes every class's operand as its enumerator encodes
//! it (04 "the legal list"): play land (slot, face; CR 305.1, 712.9) and
//! cast (slot, face, cast-as mode; CR 601.2a, 712.8b), mana and activate
//! (slot, ability; CR 602, 605), attack (slot, seat or permanent; CR 508.1)
//! and block (slot, attacker row; CR 509.1), and the seat/object split of a
//! target answer (CR 601.2c).

gx_alloc::install!();

use gx_core::control::kind::topic_of;
use gx_core::control::{FrameKind, Topic, activate, cast, choose, combat, land};
use gx_core::legal::operand::{Action, CHOOSE_BASE, OBJECT_BASE, Ref, decode, object_base, target};
use gx_core::legal::{class, code};
use gx_view::sba_cand::obj;

#[test]
fn every_class_decodes_as_encoded() {
    let armed = gx_alloc::check::arm();
    assert_eq!(decode(code(class::PASS, 0)), Action::Pass);
    assert_eq!(
        decode(code(class::SPECIAL, land::operand(300, 0))),
        Action::PlayLand {
            slot: 300,
            face: 0,
            permit: 0
        }
    );
    // The same land by the third of the permissions that cover it, its back face up (CR 601.3, 712.12).
    assert_eq!(
        decode(code(
            class::SPECIAL,
            land::operand(300, land::with_use(1, 2))
        )),
        Action::PlayLand {
            slot: 300,
            face: 1,
            permit: 2
        }
    );
    assert_eq!(
        decode(code(class::SPECIAL, land::operand(1279, 1))),
        Action::PlayLand {
            slot: 1279,
            face: 1,
            permit: 0
        }
    );
    assert_eq!(
        decode(code(
            class::SPECIAL,
            land::operand(42, land::action::TURN_FACE_UP as u8)
        )),
        Action::TurnFaceUp { slot: 42 }
    );
    assert_eq!(
        decode(code(class::CAST, cast::operand(1023, 0, 0))),
        Action::Cast {
            slot: 1023,
            face: 0,
            mode: 0
        }
    );
    // The largest layout's last slot, face 2, mode 1 (a split half): every
    // field survives, and the slot is the high bits (canonical order).
    assert_eq!(
        decode(code(class::CAST, cast::operand(1279, 2, 1))),
        Action::Cast {
            slot: 1279,
            face: 2,
            mode: 1
        }
    );
    assert!(cast::operand(5, 15, 15) < cast::operand(6, 0, 0));
    assert!(land::operand(5, 1) < land::operand(6, 0));
    assert_eq!(
        decode(code(class::MANA, activate::operand(700, 2))),
        Action::Mana {
            slot: 700,
            ability: 2
        }
    );
    assert_eq!(
        decode(code(class::ACTIVATE, activate::operand(5, 1))),
        Action::Activate {
            slot: 5,
            ability: 1
        }
    );
    assert_eq!(
        decode(code(class::ATTACK, combat::operand(40, 3))),
        Action::Attack {
            slot: 40,
            target: Ref::Seat(3)
        }
    );
    assert_eq!(
        decode(code(class::ATTACK, combat::operand(40, OBJECT_BASE + 9))),
        Action::Attack {
            slot: 40,
            target: Ref::Object(9)
        }
    );
    assert_eq!(
        decode(code(class::BLOCK, combat::operand(41, 2))),
        Action::Block {
            slot: 41,
            attacker_row: 2
        }
    );
    assert_eq!(decode(code(class::CHOOSE, 7)), Action::Choose { n: 7 });
    assert_eq!(decode(code(class::ORDER, 1)), Action::Order { row: 1 });
    assert_eq!(decode(code(class::DONE, 0)), Action::Done);
    assert_eq!(decode(code(class::DONE, 1)), Action::Abandon);
    assert_eq!(target(OBJECT_BASE - 1), Ref::Seat(15));
    assert_eq!(target(OBJECT_BASE + 400), Ref::Object(400));
    assert_eq!(combat::TARGET_OBJ, OBJECT_BASE);
    assert_eq!(armed.disarm(), 0);
}

/// `CHOOSE_OBJ` (`Choose` kind `OBJECT`, `control/choose/object.rs`) picks
/// battlefield permanents, so it is the permanent topic (CR 701.21, 101.4):
/// the topic `object_base` decodes its `CHOOSE | OBJECT_BASE + slot` operands
/// by, with or without the APNAP bit (CR 101.4).
#[test]
fn choose_object_maps_to_permanent_topic_and_object_base() {
    let armed = gx_alloc::check::arm();
    for ckind in [choose::kind::OBJECT, choose::kind::OBJECT | choose::APNAP] {
        assert_eq!(
            topic_of(FrameKind::Choose, 0, ckind),
            Topic::Permanent,
            "ckind {ckind:#x}"
        );
    }
    assert_eq!(
        object_base(
            topic_of(FrameKind::Choose, 0, choose::kind::OBJECT),
            FrameKind::Choose,
            0,
            0
        ),
        Some(OBJECT_BASE)
    );
    assert_eq!(armed.disarm(), 0);
}

#[test]
fn object_base_is_the_frames_convention() {
    let armed = gx_alloc::check::arm();
    assert_eq!(CHOOSE_BASE, OBJECT_BASE);
    assert_eq!(
        object_base(Topic::Hand, FrameKind::Choose, 0, 0),
        Some(OBJECT_BASE)
    );
    assert_eq!(
        object_base(Topic::Permanent, FrameKind::Choose, 0, 0),
        Some(OBJECT_BASE)
    );
    assert_eq!(
        object_base(
            Topic::Permanent,
            FrameKind::Activate,
            activate::stage::COSTS,
            0
        ),
        Some(OBJECT_BASE)
    );
    assert_eq!(
        object_base(
            Topic::Permanent,
            FrameKind::Activate,
            activate::stage::TARGETS,
            0
        ),
        None
    );
    assert_eq!(
        object_base(Topic::StateBased, FrameKind::Sba, 0, obj::LEGEND as u8),
        Some(OBJECT_BASE)
    );
    assert_eq!(
        object_base(
            Topic::StateBased,
            FrameKind::Sba,
            0,
            obj::COMMANDER_RETURN as u8
        ),
        None
    );
    assert_eq!(object_base(Topic::Target, FrameKind::Choose, 0, 0), None);
    assert_eq!(object_base(Topic::Library, FrameKind::Choose, 0, 0), None);
    assert_eq!(armed.disarm(), 0);
}

/// CR 601.2h: a cast's cost stage (`cast::costs`: an alternative cost's tap,
/// a kick's sacrifice) picks permanents the caster controls by `slot + 16`, so
/// it is the permanent topic with the object base, as an activation's is;
/// the cast's other stages keep theirs.
#[test]
fn a_casts_cost_stage_is_a_permanent_pick() {
    let armed = gx_alloc::check::arm();
    assert_eq!(
        topic_of(FrameKind::Cast, cast::stage::COSTS, 0),
        Topic::Permanent
    );
    assert_eq!(
        object_base(Topic::Permanent, FrameKind::Cast, cast::stage::COSTS, 0),
        Some(OBJECT_BASE)
    );
    assert_eq!(
        topic_of(FrameKind::Cast, cast::stage::COMMIT, 0),
        Topic::Plain
    );
    assert_eq!(
        object_base(Topic::Permanent, FrameKind::Cast, cast::stage::PAY, 0),
        None
    );
    assert_eq!(armed.disarm(), 0);
}
