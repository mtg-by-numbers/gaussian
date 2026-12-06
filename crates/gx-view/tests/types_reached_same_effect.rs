//! #1457 item 16 (CR 613.8a, 613.1d): `ce::delta::types_reached` must not treat
//! two layer-4 parts of the same effect (`ex.effect == ey.effect`) as a
//! dependency pair; a lone 2-part effect (`AddTypes(CREATURE)` +
//! `AddSubtypes(ZOMBIE)`) leaves `ce::head::special::TYPES_REACHED` clear,
//! while two distinct effects (`ex.effect != ey.effect`) still set it.

gx_alloc::install!();

use gx_compile::layout::types::{ARTIFACT, CREATURE, ENCHANTMENT};
use gx_state::event::{Event, emit};
use gx_state::journal::NoJournal;
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4::{Derived as Dv, N, Store as St};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Rel, Static, layer};
use gx_view::derive::{self, Buffer, ViewId};

/// `ce_orders` header `SPECIAL` offset and `TYPES_REACHED` bit (`ce::head::special::TYPES_REACHED`).
const SPECIAL_AT: usize = 8;
const SP_TYPES_REACHED: u32 = 128;

/// Subtype id for the creature subtype added at layer 4.
const SUBTYPE_ZOMBIE: u16 = 7;

/// Invented card ids (no card-type words in names).
const CARD_STONE: u16 = 1; // Artifact with no statics.
const CARD_TWO_PART: u16 = 2; // Enchantment with one 2-part L4 static (AddTypes + AddSubtypes).
const CARD_SHAPER: u16 = 3; // Enchantment with 1-part L4 static (AddTypes).
const CARD_HERALD: u16 = 4; // Enchantment with 1-part L4 static (AddSubtypes).

const ALL_ARTIFACTS: Filter = Filter {
    self_only: false,
    types_any: ARTIFACT,
    ctl: Rel::Any,
    other: false,
    attached: false,
};

const S_TWO_PART: [Static; 1] = [Static {
    routine: 10,
    parts: 2,
    zones: 0,
}];
const S_SHAPER: [Static; 1] = [Static {
    routine: 11,
    parts: 1,
    zones: 0,
}];
const S_HERALD: [Static; 1] = [Static {
    routine: 12,
    parts: 1,
    zones: 0,
}];

struct Prog;

impl Program for Prog {
    fn face(&self, card: u16, _face: u8) -> Face {
        Face {
            types: if card == CARD_STONE {
                ARTIFACT
            } else {
                ENCHANTMENT
            },
            name: u32::from(card),
            ..Face::default()
        }
    }

    fn subtype_types(&self, id: u16) -> u16 {
        if id == SUBTYPE_ZOMBIE {
            gx_prog::subtype_kinds::ty::CREATURE
        } else {
            0
        }
    }

    fn statics(&self, card: u16, face: u8) -> &[Static] {
        if face != 0 {
            return &[];
        }
        match card {
            CARD_TWO_PART => &S_TWO_PART,
            CARD_SHAPER => &S_SHAPER,
            CARD_HERALD => &S_HERALD,
            _ => &[],
        }
    }

    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        let mk = |op: Op, arg: u64| Part {
            ext: 0,
            layer: layer::L4,
            op,
            arg,
            p: 0,
            t: 0,
            from_regs: false,
            cda: false,
            filter: ALL_ARTIFACTS,
        };
        match (routine, i) {
            (10, 0) | (11, 0) => Some(mk(Op::AddTypes, u64::from(CREATURE))),
            (10, 1) | (12, 0) => Some(mk(Op::AddSubtypes, u64::from(SUBTYPE_ZOMBIE))),
            _ => None,
        }
    }
}

fn special(d: &Dv) -> u32 {
    u32::from_le_bytes([
        d.ce_orders[SPECIAL_AT],
        d.ce_orders[SPECIAL_AT + 1],
        d.ce_orders[SPECIAL_AT + 2],
        d.ce_orders[SPECIAL_AT + 3],
    ])
}

fn create_bf(g: &mut St, d: &mut Dv, slot: u32, card: u16, seat: u8) {
    let ev = Event::zone_move(
        0,
        slot,
        pack_dest(zone::battlefield(N), Pos::Bottom),
        Cause::Create,
    )
    .with_b(u32::from(card) | (u32::from(seat) << 24));
    emit::<NoJournal, (), St>(g, d, &mut (), &ev, &[]).expect("create");
}

#[test]
fn two_parts_of_one_layer4_effect_do_not_set_types_reached() {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut w = Box::new(Scratch::ZERO);
    create_bf(&mut g, &mut d, 0, CARD_STONE, 0);
    create_bf(&mut g, &mut d, 1, CARD_TWO_PART, 0);

    let armed = gx_alloc::check::arm();
    derive::pull(&*g, &mut *d, &Prog, &mut *w, ViewId::Ce).expect("pull ce");
    assert_eq!(armed.disarm(), 0);

    let entries: Vec<_> = gx_view::ce::entries(&d.view()).collect();
    assert_eq!(entries.len(), 2, "2-part static produces two L4 entries");
    assert_eq!(
        entries[0].effect, entries[1].effect,
        "both parts share one effect id"
    );
    assert_eq!(
        special(&d) & SP_TYPES_REACHED,
        0,
        "CR 613.8a: two parts of the same effect must not set TYPES_REACHED"
    );
}

#[test]
fn two_distinct_layer4_effects_still_set_types_reached() {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut w = Box::new(Scratch::ZERO);
    create_bf(&mut g, &mut d, 0, CARD_STONE, 0);
    create_bf(&mut g, &mut d, 1, CARD_SHAPER, 0);
    create_bf(&mut g, &mut d, 2, CARD_HERALD, 0);

    let armed = gx_alloc::check::arm();
    derive::pull(&*g, &mut *d, &Prog, &mut *w, ViewId::Ce).expect("pull ce");
    assert_eq!(armed.disarm(), 0);

    let entries: Vec<_> = gx_view::ce::entries(&d.view()).collect();
    assert_eq!(
        entries.len(),
        2,
        "two 1-part statics produce two L4 entries"
    );
    assert_ne!(
        entries[0].effect, entries[1].effect,
        "the two entries belong to distinct effects"
    );
    assert_ne!(
        special(&d) & SP_TYPES_REACHED,
        0,
        "CR 613.8a: two distinct L4 effects with write/read overlap must set TYPES_REACHED"
    );
}
