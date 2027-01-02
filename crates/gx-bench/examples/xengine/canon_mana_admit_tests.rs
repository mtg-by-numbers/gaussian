//! A cast paid with mana limited to a class of spell (CR 106.6): the plan reads
//! the spell's restriction mask as `gx-core` does for the listing, so a cast the
//! engine lists is a cast the plan pays.

use gx_compile::layout::types;
use gx_core::chosen::CHOSEN_TYPE_LINK;
use gx_core::control::{Ctx, DecisionKind, Env, Outcome, Topic};
use gx_core::legal::operand::{Action, decode};
use gx_prog::mana_only::Row;
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Ability, Spell, Timing};
use gx_state::event::{EmitStore, Event, EventKind, mana as unit};
use gx_state::journal::NoJournal;
use gx_state::store::ObjRef;
use gx_state::zone::status;
use gx_view::ce::part::{Face, Program, features::Features};

use super::super::tests::with_book_cast;
use crate::canon_adapter::St;
use crate::canon_state::CountingRng;

/// Instant `{3}` of no colour (CR 105.2b).
const SPELL_3: u16 = 2;
/// Land: `{T}`: add `{C}{C}`, spent only on colourless spells.
const VAULT: u16 = 4;
/// Land: `{T}`: add `{C}`.
const WASTE: u16 = 5;
/// Creature `{U}` of subtype `SUB_ALPHA` (rank 1, matching the `OF_TYPE` placeholder).
const CREATURE_ALPHA: u16 = 6;
/// Creature `{U}` of subtype `SUB_BETA` (rank 2).
const CREATURE_BETA: u16 = 7;
/// Creature of subtype `SUB_ALPHA` with activated ability `{U}: nothing`.
const PUMP_ALPHA: u16 = 8;
/// Land: `{T}`: `{C}`, or one mana of any colour for creature spells or abilities
/// of the chosen type (`OF_TYPE | OF_TYPE_ABILITY`, placeholder class 1; CR 106.6).
const CHOSEN_LAND: u16 = 9;
/// Basic land: `{T}`: add `{U}`.
const BASIC_U: u16 = 10;
/// Instant `{0}`: "you may pay {1}" as it resolves (CR 118.12).
const TOLL: u16 = 13;
/// Land: `{T}`: add `{C}` that can't be spent on some spells (`BARRED`).
const BARRED_LAND: u16 = 14;
/// Creature `{U}{U}` of subtype `SUB_ALPHA`.
const BIG_ALPHA: u16 = 15;
/// Creature of subtype `SUB_BETA`: `{1}, {T}`: add `{U}`.
const FILTER_BETA: u16 = 16;
const SUB_ALPHA: u16 = 11;
const SUB_BETA: u16 = 12;
/// Mana for colourless spells.
const COLOURLESS_ONLY: Row = Row::spells(colourless());
/// The second entry: a prohibition, which bars only spells (CR 106.6).
const BARRED: Row = Row::all_but(Some(gx_prog::filter::Filter::ANY));

/// CR 105.2c: none of the five colour bits.
const fn colourless() -> gx_prog::filter::Filter {
    let mut f = gx_prog::filter::Filter::ANY;
    f.clauses[0].mask = 0x1f << gx_prog::filter::sig::COLOURS;
    f.n = 1;
    f
}
/// The class of the restricted units: bit `64 + k` of the mask for entry `k`.
const CLASS: u8 = 64;

const VAULT_UNITS: [u32; 1] = [unit::word(unit::key(CLASS, 5, unit::GENERIC), 2)];
const BARRED_UNITS: [u32; 1] = [unit::word(unit::key(CLASS + 1, 5, unit::GENERIC), 1)];
const WASTE_UNITS: [u32; 1] = [unit::word(unit::key(0, 5, unit::GENERIC), 1)];
const BASIC_U_UNITS: [u32; 1] = [unit::word(unit::key(0, 1, unit::GENERIC), 1)];
const CHOSEN_ATTR: u8 = unit::GENERIC | unit::OF_TYPE | unit::OF_TYPE_ABILITY;
const CHOSEN_W: [u32; 1] = [unit::word(unit::key(1, 0, CHOSEN_ATTR), 1)];
const CHOSEN_U: [u32; 1] = [unit::word(unit::key(1, 1, CHOSEN_ATTR), 1)];
const CHOSEN_B: [u32; 1] = [unit::word(unit::key(1, 2, CHOSEN_ATTR), 1)];
const CHOSEN_R: [u32; 1] = [unit::word(unit::key(1, 3, CHOSEN_ATTR), 1)];
const CHOSEN_G: [u32; 1] = [unit::word(unit::key(1, 4, CHOSEN_ATTR), 1)];

struct Book {
    ret: [Op; 1],
    add: [Op; 2],
    toll: [Op; 3],
}

impl Book {
    fn new() -> Self {
        let (mut ret, mut add) = ([Op::ZERO; 1], [Op::ZERO; 2]);
        assemble("RET", &mut ret).unwrap();
        assemble("ADD_MANA ctx.controller, k0\nRET", &mut add).unwrap();
        let mut toll = [Op::ZERO; 3];
        assemble("PAY_COST r0, #0, #0\nPAY_COST r0, #16, #0\nRET", &mut toll).unwrap();
        Self { ret, add, toll }
    }
}

impl Program for Book {
    fn face(&self, c: u16, _: u8) -> Face {
        let (types, pt) = match c {
            SPELL_3 | TOLL => (types::INSTANT, 0),
            CREATURE_ALPHA | CREATURE_BETA | PUMP_ALPHA | BIG_ALPHA | FILTER_BETA => {
                (types::CREATURE, 1)
            }
            _ => (types::LAND, 0),
        };
        Face {
            types,
            power: pt,
            toughness: pt,
            name: u32::from(c),
            ..Face::default()
        }
    }
    fn subtypes(&self, c: u16, _: u8) -> gx_prog::filter::Subtypes {
        match c {
            CREATURE_ALPHA | PUMP_ALPHA | BIG_ALPHA => [SUB_ALPHA, 0, 0, 0, 0, 0],
            CREATURE_BETA | FILTER_BETA => [SUB_BETA, 0, 0, 0, 0, 0],
            _ => [0; gx_prog::filter::SUBTYPE_CELLS],
        }
    }
    fn subtype_types(&self, id: u16) -> u16 {
        if matches!(id, SUB_ALPHA | SUB_BETA) {
            types::CREATURE
        } else {
            0
        }
    }
    fn chosen_type_mana(&self) -> bool {
        true
    }
    fn creature_rank(&self, id: u16) -> u8 {
        match id {
            SUB_ALPHA => 1,
            SUB_BETA => 2,
            _ => 0,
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
    fn mana_only(&self) -> &[Row] {
        &[COLOURLESS_ONLY, BARRED]
    }
    fn spell(&self, c: u16, _: u8) -> Option<Spell<'_>> {
        let cost = match c {
            SPELL_3 => [0, 0, 0, 0, 0, 0, 0, 3],
            TOLL => [0; 8],
            CREATURE_ALPHA | CREATURE_BETA => [0, 1, 0, 0, 0, 0, 0, 0],
            BIG_ALPHA => [0, 2, 0, 0, 0, 0, 0, 0],
            _ => return None,
        };
        Some(Spell {
            cost,
            timing: Timing::Instant,
            ops: if c == TOLL { &self.toll } else { &self.ret },
            regs: u8::from(c == TOLL),
            routine: c,
            ..Spell::EMPTY
        })
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        self.spell(r, 0)
    }
    fn ability(&self, c: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        if (c, i) == (PUMP_ALPHA, 0) {
            return Some(Ability {
                cost: [0, 1, 0, 0, 0, 0, 0, 0],
                tap: false,
                mana: false,
                effect: Spell {
                    ops: &self.ret,
                    consts: &[],
                    timing: Timing::Instant,
                    routine: 0x6200 + 8 * c + u16::from(i),
                    ..Spell::EMPTY
                },
                ..Ability::default()
            });
        }
        let consts: &[u32] = match (c, i) {
            (VAULT, 0) => &VAULT_UNITS,
            (BARRED_LAND, 0) => &BARRED_UNITS,
            (WASTE, 0) | (CHOSEN_LAND, 0) => &WASTE_UNITS,
            (BASIC_U | FILTER_BETA, 0) => &BASIC_U_UNITS,
            (CHOSEN_LAND, 1) => &CHOSEN_W,
            (CHOSEN_LAND, 2) => &CHOSEN_U,
            (CHOSEN_LAND, 3) => &CHOSEN_B,
            (CHOSEN_LAND, 4) => &CHOSEN_R,
            (CHOSEN_LAND, 5) => &CHOSEN_G,
            _ => return None,
        };
        Some(Ability {
            cost: [0, 0, 0, 0, 0, 0, 0, u8::from(c == FILTER_BETA)],
            tap: true,
            mana: true,
            effect: Spell {
                ops: &self.add,
                consts,
                timing: Timing::Instant,
                routine: 0x6200 + 8 * c + u16::from(i),
                ..Spell::EMPTY
            },
            ..Ability::default()
        })
    }
    /// What `TOLL` asks for: `{1}`.
    fn cost_ability(&self, r: u16) -> Option<Ability<'_>> {
        (r == TOLL).then_some(Ability {
            cost: [0, 0, 0, 0, 0, 0, 0, 1],
            tap: false,
            mana: false,
            effect: Spell {
                ops: &self.ret,
                regs: 1,
                routine: r,
                ..Spell::EMPTY
            },
            ..Ability::default()
        })
    }
    fn ability_by_routine(&self, r: u16) -> Option<Ability<'_>> {
        let k = r.checked_sub(0x6200)?;
        self.ability(k / 8, 0, (k % 8) as u8)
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

/// Runs a cast (`act == false`) or activation of `board[0]` (`act == true`),
/// optionally setting a `CHOSEN_TYPE_LINK` mark on `board[mark.0]` to `mark.1`,
/// returning `(tapped indices, floating mana unit count)`.
fn pay_with_chosen(
    sp: u16,
    board: &[u16],
    act: bool,
    mark: Option<(usize, u16)>,
) -> Result<(Vec<usize>, u32), String> {
    let placed: Vec<(u32, u16)> = (300..).zip(board.iter().copied()).collect();
    with_book_cast(
        &Book::new(),
        sp,
        &placed,
        (act, true),
        |s, _, b| {
            if let Some((idx, sub)) = mark {
                let sl = b.slots[idx];
                let inc = EmitStore::regions(s.g).slots[usize::from(sl)].incarnation;
                let obj = ObjRef {
                    slot: sl,
                    incarnation: inc,
                };
                let (mut env, mut log) = (Env::new(&mut s.rng, s.book, &mut *s.x), ());
                let mut cx =
                    Ctx::<NoJournal, (), St, CountingRng>::new(s.g, s.d, &mut log, &mut env);
                let batch = cx.batch().unwrap();
                let ev = Event::new(EventKind::LinkSet, batch)
                    .with_a(obj.to_u32())
                    .with_b(u32::from(CHOSEN_TYPE_LINK) | (u32::from(sub) << 16));
                cx.emit_with(&ev, &[]).unwrap();
            }
        },
        |s, mut o, b| {
            let from = s.out.trace.len();
            let armed = gx_alloc::check::arm();
            while let Outcome::Decision(d) = o {
                if s.stopped || d.kind == DecisionKind::Priority {
                    break;
                }
                o = s.handle_decision(d).expect("pay");
            }
            assert_eq!(armed.disarm(), 0, "zero alloc");
            let trace = &s.out.trace[from..];
            if trace.lines().any(|l| l.starts_with('X')) {
                return Err(trace.to_string());
            }
            let floating: u32 = gx_core::mana::pool(s.g, 0)
                .iter()
                .map(|&c| u32::from(unit::count(c)))
                .sum();
            let slots = EmitStore::regions(s.g).slots;
            let tapped = |i: &usize| slots[usize::from(b.slots[*i])].status & status::TAPPED != 0;
            Ok(((0..board.len()).filter(tapped).collect(), floating))
        },
    )
}

/// CR 106.5, 106.6, 205.3m, 601.2g, 601.2h, 602.2b, 607.2d: a restricted
/// any-colour source whose chosen type does not match the spell or ability's
/// creature type (even when the spell/ability has rank 1, the `OF_TYPE`
/// placeholder) is not tapped and leaves no mana floating; when its chosen
/// type matches (at a non-1 rank), it pays without fallback; with no chosen
/// type it adds nothing and stays untapped.
#[test]
fn chosen_type_source_follows_its_chosen_rank_without_tapping_extra() {
    // Cast of rank-1 creature with land naming rank 2: basic alone taps, pool empty.
    assert_eq!(
        pay_with_chosen(
            CREATURE_ALPHA,
            &[CHOSEN_LAND, BASIC_U],
            false,
            Some((0, SUB_BETA))
        ),
        Ok((vec![1], 0)),
        "mismatching chosen-type land must stay untapped for cast"
    );
    // Activation of rank-1 creature with land naming rank 2: basic alone taps, pool empty.
    assert_eq!(
        pay_with_chosen(
            SPELL_3,
            &[PUMP_ALPHA, CHOSEN_LAND, BASIC_U],
            true,
            Some((1, SUB_BETA))
        ),
        Ok((vec![2], 0)),
        "mismatching chosen-type land must stay untapped for activation"
    );
    // Cast of rank-2 creature with land naming rank 2 (lower ref): chosen land pays alone.
    assert_eq!(
        pay_with_chosen(
            CREATURE_BETA,
            &[CHOSEN_LAND, BASIC_U],
            false,
            Some((0, SUB_BETA))
        ),
        Ok((vec![0], 0)),
        "matching chosen-type land at non-1 rank must pay alone"
    );
    // Land with no chosen type (CR 106.5): adds nothing, basic alone taps, pool empty.
    assert_eq!(
        pay_with_chosen(CREATURE_ALPHA, &[CHOSEN_LAND, BASIC_U], false, None),
        Ok((vec![1], 0)),
        "chosen-type land with no chosen type must stay untapped"
    );
}

/// CR 106.6, 205.3m: mana for one creature type pays that spell beside a creature of another type whose mana ability costs
/// mana.
#[test]
fn mana_for_a_creature_type_pays_beside_another_types_costed_ability() {
    // The second filter lets the spell be offered before the land names a type.
    let board = [CHOSEN_LAND, WASTE, FILTER_BETA, WASTE, FILTER_BETA];
    assert_eq!(
        pay_with_chosen(BIG_ALPHA, &board, false, Some((0, SUB_ALPHA))),
        Ok((vec![0, 1, 2], 0))
    );
}

/// CR 118.12, 106.6: mana that can't be spent on some spells pays the cost an instruction asks for, and mana that only
/// colourless spells may spend does not.
#[test]
fn barred_mana_pays_a_cost_an_instruction_asks_for() {
    let placed = [(300, VAULT), (301, BARRED_LAND)];
    let tapped = with_book_cast(
        &Book::new(),
        TOLL,
        &placed,
        (false, true),
        |_, _, _| {},
        |s, mut o, b| {
            let land = |s: &mut crate::canon_adapter::CanonSession<'_, Book>, i: usize| {
                let slot = EmitStore::regions(s.g).slots[usize::from(b.slots[i])];
                slot.status & status::TAPPED != 0
            };
            for _ in 0..20 {
                let Outcome::Decision(d) = o else { break };
                let mut buf = [0u32; 1024];
                o = if d.topic == Topic::YesNo {
                    let n = s.list_codes(&d, &mut buf);
                    let is_yes = |&c: &u32| matches!(decode(c), Action::Choose { n: 1 });
                    let yes = buf[..n].iter().position(is_yes);
                    s.apply_native(&d, yes.expect("yes") as u16).expect("ask")
                } else {
                    s.handle_decision(d).expect("pay")
                };
                if s.stopped || land(s, 0) || land(s, 1) {
                    break;
                }
            }
            assert!(!s.stopped, "{}", s.out.trace);
            [land(s, 0), land(s, 1)]
        },
    );
    assert_eq!(tapped, [false, true]);
}
