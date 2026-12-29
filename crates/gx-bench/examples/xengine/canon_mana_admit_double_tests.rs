//! Restricted double-land and spell-property payment tests for `canon_mana_admit.rs`.

use gx_compile::layout::types;
use gx_core::control::{DecisionKind, Outcome, Topic};
use gx_prog::filter::Filter;
use gx_prog::mana_only::Row;
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Ability, Leg, Spell, Timing, leg};
use gx_state::event::{EmitStore, mana as unit};
use gx_state::zone::status;
use gx_view::ce::part::{Face, Program, features::Features};

use super::super::tests::{EdgeBoard, with_book_cast};
use super::CanonSession;

const LAND_BASIC: u16 = 1;
const LAND_SEVEN: u16 = 2;
const SP_C2: u16 = 3;
const SP_C1: u16 = 4;
const SP_1W: u16 = 5;
const SP_C7: u16 = 6;
const SP_FD: u16 = 8;
const FILLER: u16 = 7;

/// colourless-spell restriction entry at index 0 -> class 64 (CR 106.6).
const COLOURLESS: Row = Row::spells(colourless());
const CLASS_COLOURLESS: u8 = 64;

const fn mw(c: u8, t: u8, n: u8) -> u32 {
    unit::word(unit::key(c, t, unit::GENERIC), n)
}

const fn land_filter() -> Filter {
    let bits = (types::LAND as u128) << gx_prog::filter::sig::TYPES;
    let mut f = Filter::ANY;
    f.clauses[0].mask = bits;
    f.clauses[0].want = bits;
    f.n = 1;
    f.with_needs()
}

/// CR 105.2c: none of the five colour bits.
const fn colourless() -> Filter {
    let mut f = Filter::ANY;
    f.clauses[0].mask = 0x1f << gx_prog::filter::sig::COLOURS;
    f.n = 1;
    f
}

const SEVEN_LANDS: &[Leg] = &[Leg {
    kind: leg::REQUIRES_CONTROL,
    n: 7,
    filter: land_filter(),
}];

struct PropBook {
    ret: [Op; 1],
    add: [Op; 2],
}

impl PropBook {
    fn new() -> Self {
        let (mut ret, mut add) = ([Op::ZERO; 1], [Op::ZERO; 2]);
        assemble("RET", &mut ret).unwrap();
        assemble("ADD_MANA ctx.controller, k0\nRET", &mut add).unwrap();
        Self { ret, add }
    }

    fn mana_ab<'a>(&'a self, consts: &'a [u32], costs: &'static [Leg], r: u16) -> Ability<'a> {
        Ability {
            tap: true,
            mana: true,
            costs,
            effect: Spell {
                ops: &self.add,
                consts,
                timing: Timing::Instant,
                routine: r,
                ..Spell::EMPTY
            },
            ..Ability::default()
        }
    }
}

impl Program for PropBook {
    fn face(&self, c: u16, _: u8) -> Face {
        let (types, colours) = match c {
            SP_C2 | SP_C1 | SP_C7 => (types::INSTANT, 0),
            SP_1W => (types::INSTANT, 1),
            SP_FD => (types::CREATURE, 1),
            FILLER => (types::ARTIFACT, 0),
            _ => (types::LAND, 0),
        };
        Face {
            types,
            colours,
            name: u32::from(c),
            ..Face::default()
        }
    }
    fn mana_only(&self) -> &[Row] {
        &[COLOURLESS]
    }
    fn features(&self) -> Features {
        Features {
            faces: true,
            ..Features::NONE
        }
    }
    fn has_face_down_cast(&self, c: u16) -> bool {
        c == SP_FD
    }
    fn has_restricted_mana(&self) -> bool {
        true
    }
    fn spell(&self, c: u16, _: u8) -> Option<Spell<'_>> {
        let (cost, timing) = match c {
            SP_C2 => ([0, 0, 0, 0, 0, 0, 0, 2], Timing::Instant),
            SP_C1 => ([0, 0, 0, 0, 0, 0, 0, 1], Timing::Instant),
            SP_1W => ([1, 0, 0, 0, 0, 0, 0, 1], Timing::Instant),
            SP_C7 => ([0, 0, 0, 0, 0, 0, 0, 7], Timing::Instant),
            SP_FD => ([0, 0, 0, 0, 0, 0, 0, 10], Timing::Sorcery),
            _ => return None,
        };
        Some(Spell {
            cost,
            timing,
            ops: &self.ret,
            routine: c,
            ..Spell::EMPTY
        })
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        self.spell(r, 0)
    }
    fn ability(&self, c: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        let r = 0x6400 + 4 * c + u16::from(i);
        Some(match (c, i) {
            (LAND_BASIC, 0) => self.mana_ab(const { &[mw(0, 0, 1)] }, &[], r),
            (LAND_SEVEN, 0) => self.mana_ab(const { &[mw(0, 5, 1)] }, &[], r),
            (LAND_SEVEN, 1) => {
                self.mana_ab(const { &[mw(CLASS_COLOURLESS, 5, 2)] }, SEVEN_LANDS, r)
            }
            _ => return None,
        })
    }
    fn ability_by_routine(&self, r: u16) -> Option<Ability<'_>> {
        let d = r.checked_sub(0x6400)?;
        self.ability(d / 4, 0, (d % 4) as u8)
    }
}

fn pay_case(spell: u16, cards: &[u16]) -> (Vec<bool>, u32, u32) {
    let board: Vec<(u32, u16)> = cards
        .iter()
        .enumerate()
        .map(|(i, &c)| (300 + i as u32, c))
        .collect();
    with_book_cast(
        &PropBook::new(),
        spell,
        &board,
        (false, true),
        |_, _, _| {},
        |s: &mut CanonSession<'_, PropBook>, mut out: Outcome, b: &EdgeBoard| {
            let armed = gx_alloc::check::arm();
            while let Outcome::Decision(d) = out {
                if d.kind != DecisionKind::Choose || d.topic != Topic::Mana {
                    break;
                }
                out = s.handle_mana_window(d).expect("mana step");
                if s.stopped {
                    break;
                }
            }
            let allocs = armed.disarm();
            assert!(
                !s.stopped && !s.out.trace.contains("mana plan fallback"),
                "unexpected stop or fallback:\n{}",
                s.out.trace
            );
            let r = EmitStore::regions(s.g);
            let tapped = b
                .slots
                .iter()
                .map(|&sl| r.slots[usize::from(sl)].status & status::TAPPED != 0)
                .collect();
            let floating: u32 = gx_core::mana::pool(s.g, 0)
                .iter()
                .map(|&c| u32::from(unit::count(c)))
                .sum();
            (tapped, floating, allocs)
        },
    )
}

/// CR 106.6, 601.2g-h, 605.3a; grain rule 2(b): with seven lands including
/// one with plain `{T}: {C}` and restricted `{T}: {C}{C}` (colourless
/// spells only, seven or more lands), a `{2}` colourless spell taps only
/// that land, and a `{7}` colourless spell taps six lands rather than seven.
#[test]
fn restricted_double_land_taps_alone_for_colourless_two_with_seven_lands() {
    let seven = [
        LAND_SEVEN, LAND_BASIC, LAND_BASIC, LAND_BASIC, LAND_BASIC, LAND_BASIC, LAND_BASIC,
    ];
    let (tapped, floating, allocs) = pay_case(SP_C2, &seven);
    assert_eq!(
        tapped,
        [true, false, false, false, false, false, false],
        "expected restricted double land alone to pay {{2}} colourless spell"
    );
    assert_eq!(floating, 0);
    assert_eq!(allocs, 0);

    let (tapped7, floating7, allocs7) = pay_case(SP_C7, &seven);
    assert_eq!(
        tapped7,
        [true, true, true, true, true, true, false],
        "expected restricted double land plus five basics to pay {{7}} colourless spell"
    );
    assert_eq!(floating7, 0);
    assert_eq!(allocs7, 0);
}

/// CR 106.6, 602.5b, 708.2a; grain rule 2: the restricted `{C}{C}` ability
/// is ignored below seven lands and for coloured spells, admits face-down
/// spells (colourless), and ties on `{1}` go to the first printed `{C}`.
#[test]
fn restricted_double_land_respects_land_count_colour_face_down_and_tie_order() {
    let six = [
        LAND_SEVEN, LAND_BASIC, LAND_BASIC, LAND_BASIC, LAND_BASIC, LAND_BASIC,
    ];
    let (tapped_six, _, _) = pay_case(SP_C2, &six);
    assert_eq!(
        tapped_six,
        [true, true, false, false, false, false],
        "below seven lands only plain {{C}} is active"
    );

    let seven = [
        LAND_SEVEN, LAND_BASIC, LAND_BASIC, LAND_BASIC, LAND_BASIC, LAND_BASIC, LAND_BASIC,
    ];
    let (tapped_w, _, _) = pay_case(SP_1W, &seven);
    assert_eq!(
        tapped_w,
        [true, true, false, false, false, false, false],
        "coloured spell cannot use colourless-only {{C}}{{C}}"
    );

    let (tapped_one, floating_one, _) = pay_case(SP_C1, &seven);
    assert_eq!(tapped_one, [true, false, false, false, false, false, false]);
    assert_eq!(
        floating_one, 0,
        "tie on {{1}} picks first printed {{C}}, leaving no floating mana"
    );

    let (tapped_fd, floating_fd, _) = pay_case(SP_FD, &seven);
    assert_eq!(
        tapped_fd,
        [true, true, false, false, false, false, false],
        "face-down {{3}} spell is colourless (CR 708.2a), paid by {{C}}{{C}} + one basic"
    );
    assert_eq!(floating_fd, 0);
}
