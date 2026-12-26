//! Exhaustive 0..=255 table proof for static ability condition codes (CR 611.3a):
//! pins `zones`, `active`, `gx_compile::statics::cond::negatable`, and `gx-view`'s
//! walk-time negation (`Walk::turned`) across every code with and without `NOT`.

gx_alloc::install!();

use gx_compile::layout::types;
use gx_compile::statics::cond as compile_cond;
use gx_state::event::{Event, emit};
use gx_state::journal::NoJournal;
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4::{Derived as Dv, N, Store as St};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Static, layer, static_cond, zone_bit};
use gx_view::chars;
use gx_view::derive::Buffer;

const SRC_CARD: u16 = 1;
const ONE_STATIC: [Static; 1] = [Static {
    routine: 1,
    parts: 1,
    zones: zone_bit::BATTLEFIELD,
}];

struct OneGate {
    code: u8,
    arg: (u16, u8),
}

impl Program for OneGate {
    fn face(&self, card: u16, _face: u8) -> Face {
        Face {
            types: types::CREATURE,
            power: 1,
            toughness: 1,
            name: u32::from(card),
            ..Face::default()
        }
    }

    fn statics(&self, card: u16, face: u8) -> &[Static] {
        if card == SRC_CARD && face == 0 {
            &ONE_STATIC
        } else {
            &[]
        }
    }

    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        (routine == 1 && i == 0).then_some(Part {
            ext: 0,
            layer: layer::L7C,
            op: Op::ModPt,
            arg: 0,
            p: 2,
            t: 2,
            from_regs: false,
            cda: false,
            filter: Filter::SELF,
        })
    }

    fn has_static_conds(&self) -> bool {
        true
    }

    fn has_dynamic_static_conds(&self) -> bool {
        true
    }

    fn static_cond(&self, card: u16, face: u8, i: u8) -> u8 {
        if card == SRC_CARD && face == 0 && i == 0 {
            self.code
        } else {
            static_cond::NONE
        }
    }

    fn static_cond_arg(&self, card: u16, face: u8, i: u8) -> (u16, u8) {
        if card == SRC_CARD && face == 0 && i == 0 {
            self.arg
        } else {
            (0, 0)
        }
    }

    fn tally_reads(&self) -> u64 {
        u64::MAX
    }
}

fn power_with(code: u8, arg: (u16, u8)) -> i16 {
    let mut st = Box::new(St::EMPTY);
    let mut dv = Box::new(Dv::ZERO);
    let mut sc = Box::new(Scratch::ZERO);
    let create = Event::zone_move(
        0,
        0,
        pack_dest(zone::battlefield(N), Pos::Top),
        Cause::Create,
    )
    .with_b(u32::from(SRC_CARD));
    emit::<NoJournal, (), St>(&mut st, &mut dv, &mut (), &create, &[]).expect("create");
    let prog = OneGate { code, arg };
    chars::pull(&*st, &mut *dv, &prog, &mut *sc).expect("chars");
    chars::get(&dv.view(), 0).expect("slot 0").power
}

const fn expected_zones(code: u8) -> u8 {
    use static_cond as sc;
    use zone_bit as z;
    match code {
        sc::SOURCE_UNTAPPED
        | sc::SOURCE_ATTACKING
        | sc::SOURCE_MATCHES
        | sc::HOST_MATCHES
        | sc::HOST_CONTROLLER_MONARCH
        | sc::HOST_CONTROLLER_NOT_MONARCH
        | sc::CONTROLS_AT_LEAST
        | sc::DEVOTION_AT_LEAST
        | sc::CONTROLS_COMMANDER
        | sc::LIFE_AT_LEAST
        | sc::LIFE_OVER_START
        | sc::DURING_YOUR_TURN
        | sc::MAX_SPEED
        | sc::OPPONENT_SEAT_COUNTERS
        | sc::LINKED_CREATURE_CARD => 0,
        sc::YARD_AT_LEAST | sc::YARD_TYPES_AT_LEAST | sc::YARD_SUBTYPE_AT_LEAST => z::GRAVEYARD,
        sc::HAND_AT_LEAST => z::HAND,
        sc::TURN_HISTORY => z::ALL & !z::STACK,
        _ => z::ALL,
    }
}

const fn expected_negatable(code: u8) -> bool {
    use static_cond as sc;
    matches!(
        code,
        sc::CITYS_BLESSING
            | sc::CONTROLS_AT_LEAST
            | sc::LIFE_AT_LEAST
            | sc::LIFE_OVER_START
            | sc::DURING_YOUR_TURN
            | sc::YARD_AT_LEAST
            | sc::TURN_HISTORY
            | sc::SOURCE_MATCHES
            | sc::YARD_TYPES_AT_LEAST
            | sc::HAND_AT_LEAST
            | sc::YARD_SUBTYPE_AT_LEAST
            | sc::DEVOTION_AT_LEAST
    )
}

#[test]
fn every_code_zones_active_and_negation_match_table() {
    for code in 0..=u8::MAX {
        assert_eq!(static_cond::zones(code), expected_zones(code), "zones({code})");
        assert_eq!(
            compile_cond::negatable(code),
            expected_negatable(code),
            "compile negatable({code})"
        );
        for monarch in [false, true] {
            for blessed in [false, true] {
                let want = match code {
                    static_cond::MONARCH => monarch,
                    static_cond::TEN_PERMANENTS => false,
                    static_cond::CITYS_BLESSING => blessed,
                    _ => true,
                };
                assert_eq!(
                    static_cond::active(code, monarch, blessed),
                    want,
                    "active({code}, {monarch}, {blessed})"
                );
            }
        }
        let plain = power_with(code, (0, 0));
        let negated = power_with(code, (0, static_cond::NOT));
        assert_eq!(
            plain != negated,
            expected_negatable(code),
            "view turned({code}): plain={plain}, negated={negated}"
        );
    }
}
