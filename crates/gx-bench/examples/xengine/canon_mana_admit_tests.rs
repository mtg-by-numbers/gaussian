//! A cast paid with mana limited to a class of spell (CR 106.6): the plan reads
//! the spell's restriction mask as `gx-core` does for the listing, so a cast the
//! engine lists is a cast the plan pays.

use gx_compile::layout::types;
use gx_core::control::{DecisionKind, Outcome};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Ability, MANA_SUB_PAIR, MANA_SUB_PROP, Spell, Timing};
use gx_state::event::{EmitStore, mana as unit};
use gx_state::zone::status;
use gx_view::ce::part::{Face, Program, features::Features};

use super::super::tests::with_book_cast;

/// Instant `{3}` of no colour (CR 105.2b).
const SPELL_3: u16 = 2;
/// Land: `{T}`: add `{C}{C}`, spent only on colourless spells.
const VAULT: u16 = 4;
/// Land: `{T}`: add `{C}`.
const WASTE: u16 = 5;
/// The one property entry of `mana_subtypes`: "colourless spells" (property 1).
const COLOURLESS_ONLY: u16 = MANA_SUB_PAIR | MANA_SUB_PROP | 1;
/// The class of the restricted units: bit `64 + k` of the mask for entry `k`.
const CLASS: u8 = 64;

const VAULT_UNITS: [u32; 1] = [unit::word(unit::key(CLASS, 5, unit::GENERIC), 2)];
const WASTE_UNITS: [u32; 1] = [unit::word(unit::key(0, 5, unit::GENERIC), 1)];

struct Book {
    ret: [Op; 1],
    add: [Op; 2],
}

impl Book {
    fn new() -> Self {
        let (mut ret, mut add) = ([Op::ZERO; 1], [Op::ZERO; 2]);
        assemble("RET", &mut ret).unwrap();
        assemble("ADD_MANA ctx.controller, k0\nRET", &mut add).unwrap();
        Self { ret, add }
    }
}

impl Program for Book {
    fn face(&self, c: u16, _: u8) -> Face {
        Face {
            types: match c {
                SPELL_3 => types::INSTANT,
                _ => types::LAND,
            },
            name: u32::from(c),
            ..Face::default()
        }
    }
    fn features(&self) -> Features {
        Features {
            faces: true,
            ..Features::NONE
        }
    }
    fn has_restricted_mana(&self) -> bool {
        true
    }
    fn mana_subtypes(&self) -> &[u16] {
        &[COLOURLESS_ONLY]
    }
    fn spell(&self, c: u16, _: u8) -> Option<Spell<'_>> {
        (c == SPELL_3).then_some(Spell {
            cost: [0, 0, 0, 0, 0, 0, 0, 3],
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
        let consts: &[u32] = match (c, i) {
            (VAULT, 0) => &VAULT_UNITS,
            (WASTE, 0) => &WASTE_UNITS,
            _ => return None,
        };
        Some(Ability {
            tap: true,
            mana: true,
            effect: Spell {
                ops: &self.add,
                consts,
                timing: Timing::Instant,
                routine: 0x6200 + 4 * c + u16::from(i),
                ..Spell::EMPTY
            },
            ..Ability::default()
        })
    }
    fn ability_by_routine(&self, r: u16) -> Option<Ability<'_>> {
        let k = r.checked_sub(0x6200)?;
        self.ability(k / 4, 0, (k % 4) as u8)
    }
}

/// Casts `sp` from `board`: the permanents tapped, or the trace when the plan
/// recorded a stop.
fn cast(sp: u16, board: &[u16]) -> Result<Vec<usize>, String> {
    let placed: Vec<(u32, u16)> = (300..).zip(board.iter().copied()).collect();
    with_book_cast(
        &Book::new(),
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

/// `{3}` of no colour from a land of `{C}{C}` for colourless spells and a land
/// of `{C}`: the restricted land pays two units (CR 106.6, 601.2h).
#[test]
fn colourless_only_mana_pays_a_colourless_spell() {
    assert_eq!(cast(SPELL_3, &[VAULT, WASTE]), Ok(vec![0, 1]));
}
