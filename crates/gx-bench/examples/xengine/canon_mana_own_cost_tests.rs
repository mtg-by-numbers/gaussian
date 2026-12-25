//! What pays the cost of a mana ability (CR 106.6, 601.2g, 605.1a): mana that only abilities of artifacts may use pays an
//! artifact's and not a land's, and the plan finds the source it needs on a long board.

use gx_compile::layout::types;
use gx_core::control::{DecisionKind, Outcome};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Ability, Spell, Timing};
use gx_state::event::{EmitStore, mana as unit};
use gx_state::zone::status;
use gx_view::ce::part::{Face, Program};

use super::super::tests::with_book_cast;

/// Instant `{2}`.
const SPELL_2: u16 = 2;
/// Instant `{W}`.
const SPELL_W: u16 = 3;
/// Land: `{T}`: add `{C}`.
const WASTE: u16 = 4;
/// Creature: `{T}`: add `{U}{U}`, spent only on abilities of artifacts.
const ENGINE: u16 = 5;
/// Artifact: `{1}, {T}`: add `{W}`.
const PRISM: u16 = 6;
/// Land: `{1}, {T}`: add `{W}`.
const GROTTO: u16 = 7;
/// Artifact: `{1}, {T}`: add `{B}`.
const DARK_PRISM: u16 = 8;

/// The class of mana for abilities of artifacts only: no spell use, ability use 3.
const ARTIFACT_ABILITIES: u8 = 3;
const C: [u32; 1] = [unit::word(unit::key(0, 5, unit::GENERIC), 1)];
const W: [u32; 1] = [unit::word(unit::key(0, 0, unit::GENERIC), 1)];
const B: [u32; 1] = [unit::word(unit::key(0, 2, unit::GENERIC), 1)];
const UU: [u32; 1] = [unit::word(
    unit::key(ARTIFACT_ABILITIES, 1, unit::GENERIC),
    2,
)];

struct Book {
    ret: [Op; 1],
    add: [Op; 2],
}

impl Program for Book {
    fn face(&self, c: u16, _: u8) -> Face {
        let types = match c {
            SPELL_2 | SPELL_W => types::INSTANT,
            ENGINE => types::CREATURE,
            PRISM | DARK_PRISM => types::ARTIFACT,
            _ => types::LAND,
        };
        let pt = i16::from(c == ENGINE);
        Face {
            types,
            power: pt,
            toughness: pt,
            name: u32::from(c),
            ..Face::default()
        }
    }
    fn has_restricted_mana(&self) -> bool {
        true
    }
    fn spell(&self, c: u16, _: u8) -> Option<Spell<'_>> {
        let cost = match c {
            SPELL_2 => [0, 0, 0, 0, 0, 0, 0, 2],
            SPELL_W => [1, 0, 0, 0, 0, 0, 0, 0],
            _ => return None,
        };
        Some(Spell {
            cost,
            timing: Timing::Instant,
            ops: &self.ret,
            routine: c,
            ..Spell::EMPTY
        })
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        self.spell(r, 0)
    }
    fn ability(&self, c: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        let (own, consts) = match (c, i) {
            (WASTE, 0) => (0, &C),
            (ENGINE, 0) => (0, &UU),
            (PRISM | GROTTO, 0) => (1, &W),
            (DARK_PRISM, 0) => (1, &B),
            _ => return None,
        };
        Some(Ability {
            cost: [0, 0, 0, 0, 0, 0, 0, own],
            tap: true,
            mana: true,
            effect: Spell {
                ops: &self.add,
                consts,
                timing: Timing::Instant,
                routine: 0x6200 + c,
                ..Spell::EMPTY
            },
            ..Ability::default()
        })
    }
    fn ability_by_routine(&self, r: u16) -> Option<Ability<'_>> {
        self.ability(r.checked_sub(0x6200)?, 0, 0)
    }
}

/// Casts `sp` from `board`: the permanents tapped, or the trace when the plan recorded a stop.
fn cast(sp: u16, board: &[u16]) -> Result<Vec<usize>, String> {
    let (mut ret, mut add) = ([Op::ZERO; 1], [Op::ZERO; 2]);
    assemble("RET", &mut ret).unwrap();
    assemble("ADD_MANA ctx.controller, k0\nRET", &mut add).unwrap();
    let placed: Vec<(u32, u16)> = (300..).zip(board.iter().copied()).collect();
    with_book_cast(
        &Book { ret, add },
        sp,
        &placed,
        (false, true),
        |_, _, _| {},
        |s, mut o, b| {
            let from = s.out.trace.len();
            while let Outcome::Decision(d) = o {
                if s.stopped || d.kind == DecisionKind::Priority {
                    break;
                }
                o = s.handle_decision(d).expect("pay");
            }
            let trace = &s.out.trace[from..];
            if trace.lines().any(|l| l.starts_with('X')) {
                return Err(trace.to_string());
            }
            let slots = EmitStore::regions(s.g).slots;
            let tapped = |i: &usize| slots[usize::from(b.slots[*i])].status & status::TAPPED != 0;
            Ok((0..board.len()).filter(tapped).collect())
        },
    )
}

/// CR 106.6, 605.1a: `{U}{U}` for abilities of artifacts pays `{1}` for each of two artifacts, whose mana pays `{2}`.
#[test]
fn mana_for_artifact_abilities_pays_the_cost_of_an_artifact_that_makes_mana() {
    assert_eq!(cast(SPELL_2, &[ENGINE, PRISM, PRISM]), Ok(vec![0, 1, 2]));
}

/// CR 106.6: the same mana pays neither a land's cost nor the spell, so the land of `{C}` pays and the creature stays.
#[test]
fn mana_for_artifact_abilities_pays_no_cost_of_a_land() {
    assert_eq!(cast(SPELL_W, &[ENGINE, GROTTO, WASTE]), Ok(vec![1, 2]));
    let both = [ENGINE, GROTTO, WASTE, PRISM, WASTE];
    assert_eq!(cast(SPELL_2, &both), Ok(vec![2, 4]));
}

/// CR 601.2g: ten artifacts that make no white come first; the one that does is found though the search over all of them
/// runs out of tries.
#[test]
fn the_one_source_of_a_colour_is_found_behind_many_others_that_cost_mana() {
    let mut board = vec![DARK_PRISM; 10];
    board.extend([WASTE; 6]);
    board.push(PRISM);
    assert_eq!(cast(SPELL_W, &board), Ok(vec![10, 16]));
}

/// CR 601.2g: like lands past those that can matter are left out on a board of 140 too.
#[test]
fn a_board_of_140_like_lands_is_planned() {
    assert_eq!(cast(SPELL_2, &[WASTE; 140]), Ok(vec![0, 1]));
}
