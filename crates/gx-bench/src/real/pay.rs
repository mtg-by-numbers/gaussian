//! `gx-bench::real::pay`: the real-card program's synthetic cost abilities (CR 118.1, 118.12)
//! as `Program::cost_ability` of [`super::RealBook`] reads them.
//!
//! A payment an instruction makes (`PAY_COST`) carries its cost in its
//! routine's constant pool (`gx-compile` `routine::pay` writes the words).
//! Built once with the program, [`CostAbilities::of`] reads every ask op of
//! every routine of every row, in order, and keeps each payment's entry: a
//! cost ability with no effect (one `RET`), never listed on a face. Its key
//! is the resolving routine's id with the payment's number `j` (0 or 1, the
//! op's `index` low bit) in bit 15: `routine | j << 15`, which is what the
//! engine (`gx-core` `exec::pay`) asks for. Routine ids are the real book's
//! (a spell's is its card id, an ability's `ABILITIES + card * 8 + i`, a
//! trigger's `TRIGGERS + card * 8 + i`), all below `0x8000`.
//!
//! Cost: built once with the program; a read is one binary search.

use gx_compile::layout::Row;
use gx_prog::op::{Arg, Instr, Opcode, d02_ir_program_filters::Op};
use gx_prog::spell::{Ability, Leg, Pips, Spell, Timing};

/// One payment's entry.
struct Entry {
    key: u16,
    cost: Pips,
    legs: Vec<Leg>,
    ops: Vec<Op>,
}

/// The synthetic cost abilities of the program, by key (see the module docs).
pub struct CostAbilities {
    entries: Vec<Entry>,
}

/// The bit of an entry key that holds the payment's number.
const J: u16 = 1 << 15;
/// The ask op's "unless you pay" mark in its `index` (`gx-compile`
/// `routine::pay::PAY_UNLESS`, CR 118.12): not part of the payment's number.
const PAY_UNLESS: u16 = 64;

/// Reads the entry at `at` in `words`: legs, pips and legs' filters
/// (`gx-compile` `routine::pay`'s layout).
fn decode(words: &[u32]) -> Option<(Pips, Vec<Leg>)> {
    let n = *words.first()? as usize;
    let mut pips: Pips = [0; 8];
    for (i, h) in [*words.get(1)?, *words.get(2)?].into_iter().enumerate() {
        for (k, b) in h.to_le_bytes().into_iter().enumerate() {
            *pips.get_mut(i * 4 + k)? = b;
        }
    }
    let mut at = 3;
    let mut legs = Vec::new();
    for _ in 0..n {
        let head = *words.get(at)?;
        let f = gx_prog::filter::Filter::decode(words.get(at + 1..)?)?;
        let len = f.words();
        legs.push(Leg {
            kind: head as u8,
            n: (head >> 16) as u16,
            filter: f.with_reads(),
        });
        at += 1 + len;
    }
    Some((pips, legs))
}

/// The entries of one routine `routine` (ops, adds count, raw words).
fn routine(out: &mut Vec<Entry>, id: u16, ops: &[Op], adds: usize, words: &[u32]) {
    if id >= J {
        return;
    }
    let mut j = 0u16;
    for op in ops {
        let Ok(Instr {
            op: Opcode::PayCost,
            args: [Arg::Reg(_), Arg::Imm(ix), Arg::Imm(off)],
        }) = Instr::decode(*op)
        else {
            continue;
        };
        // The ask op of a payment (the pay op repeats its offset). The
        // ask's "unless" mark (`PAY_UNLESS`, CR 118.12) is not part of the
        // number: an unless payment still has its cost entry.
        if ix & !PAY_UNLESS >= 16 {
            continue;
        }
        let Some(w) = usize::from(off)
            .checked_sub(adds)
            .and_then(|o| words.get(o..))
        else {
            continue;
        };
        let Some((cost, legs)) = decode(w) else {
            continue;
        };
        out.push(Entry {
            key: id | if j == 0 { 0 } else { J },
            cost,
            legs,
            ops: once_ret(),
        });
        j += 1;
    }
}

/// A routine of one `RET`.
fn once_ret() -> Vec<Op> {
    gx_compile::routine::assemble_text("RET").unwrap_or_default()
}

impl CostAbilities {
    /// The cost abilities of `rows` (card id = index + 1): one per payment.
    pub fn of(rows: &[Row]) -> Self {
        let mut entries = Vec::new();
        for (k, r) in rows.iter().enumerate() {
            let Ok(card) = u16::try_from(k + 1) else {
                break;
            };
            routine(&mut entries, card, &r.ops, r.adds.len(), &r.words);
            for (i, a) in r.abilities.iter().enumerate() {
                let id = card
                    .checked_mul(8)
                    .and_then(|c| c.checked_add(super::ABILITIES + i as u16));
                if let Some(id) = id {
                    routine(&mut entries, id, &a.ops, a.adds.len(), &a.words);
                }
            }
            for (i, t) in r.triggers.iter().enumerate() {
                let id = card
                    .checked_mul(8)
                    .and_then(|c| c.checked_add(super::TRIGGERS + i as u16));
                if let Some(id) = id {
                    routine(&mut entries, id, &t.ops, t.adds.len(), &t.words);
                }
            }
        }
        entries.sort_by_key(|e| e.key);
        Self { entries }
    }

    /// The cost ability whose key is `routine` (`Program::cost_ability`).
    pub fn of_routine(&self, routine: u16) -> Option<Ability<'_>> {
        let i = self
            .entries
            .binary_search_by_key(&routine, |e| e.key)
            .ok()?;
        let e = self.entries.get(i)?;
        Some(Ability {
            cost: e.cost,
            tap: false,
            mana: false,
            effect: Spell {
                ops: &e.ops,
                timing: Timing::Instant,
                regs: 1,
                routine,
                ..Spell::EMPTY
            },
            costs: &e.legs,
            identity: 0,
            zone: 0,
        })
    }
}
