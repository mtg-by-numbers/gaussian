//! `legal::operand` decodes every class's operand as its enumerator encodes
//! it (04 "the legal list"): play land and cast (slot), mana and activate
//! (slot, ability; CR 602, 605), attack (slot, seat or permanent; CR 508.1)
//! and block (slot, attacker row; CR 509.1), and the seat/object split of a
//! target answer (CR 601.2c).

gx_alloc::install!();

use gx_core::control::{activate, combat};
use gx_core::legal::operand::{Action, OBJECT_BASE, Ref, decode, target};
use gx_core::legal::{class, code};

#[test]
fn every_class_decodes_as_encoded() {
    let armed = gx_alloc::check::arm();
    assert_eq!(decode(code(class::PASS, 0)), Action::Pass);
    assert_eq!(
        decode(code(class::SPECIAL, 300)),
        Action::PlayLand { slot: 300 }
    );
    assert_eq!(decode(code(class::CAST, 1023)), Action::Cast { slot: 1023 });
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
