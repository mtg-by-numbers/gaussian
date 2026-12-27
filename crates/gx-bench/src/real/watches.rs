//! `gx-bench::real::watches`: the watched filters of the real-card program
//! (#4400, CR 603.4, 608.2h, 700.4).
//!
//! A compiled routine lists the watches its reads use ("a [filter] died under
//! your control this turn") and names each by an id local to that routine
//! (`tally::watch_local`: the flag [`WATCH_LOCAL`] and `WATCH_FROM + index`):
//! in its `GET_TALLY` ops and in its trigger row's condition. [`link`] builds
//! one deduplicated table for the program, rewrites every such id to the
//! program's (`WATCH_FROM + position`) and the routine's loop-fingerprint caps
//! with it, and empties the local lists; `Program::history_watches` serves the
//! table. An id not in its routine's list is an error at build time, and so
//! are more than [`MAX_WATCHES`] distinct watches, or [`MAX_CHANGING_ATTACKS`] that count
//! attackers by what may change: never a wrap. A held
//! permission's `IMPULSE_EXILE` window names its watch in the field
//! `gx_prog::spell::impulse_bits::window::WATCH` (bits 8 to 12), which [`link`]
//! rewrites too, and so is an activation condition's leg (CR 602.5b) and the tally of a cost modifier of the nth
//! spell of a turn (`CostMod::tally`, CR 601.2f).
//! Pass-through of card data (D-M2). Same shape as [`super::copyex::link`].

use gx_compile::layout::Row;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::op::{Arg, Instr, Opcode};
use gx_prog::spell::Cond;
use gx_prog::spell::Leg;
use gx_prog::spell::impulse_bits::window;
use gx_prog::spell::tally::{ACT_HISTORY, history_filter, history_of};
use gx_prog::spell::tally::{
    Clamp, MAX_CHANGING_ATTACKS, MAX_WATCHES, WATCH_FROM, WATCH_LOCAL, Watch, changing_attack,
};

/// The program's watched filters, by watch index.
#[derive(Default)]
pub struct Watches(Vec<Watch>);

impl Watches {
    /// The watches, watch `k` counting in tally id `WATCH_FROM + k`.
    pub fn all(&self) -> &[Watch] {
        &self.0
    }

    fn id(&mut self, w: Watch) -> Result<u8, String> {
        if let Some(k) = self.0.iter().position(|x| *x == w) {
            return Ok(k as u8);
        }
        if self.0.len() >= MAX_WATCHES {
            return Err(format!(
                "more than {MAX_WATCHES} distinct watched filters in one program \
                 (\"a [filter] entered or died under your control this turn\"): \
                 the seat's history row has {MAX_WATCHES} ids for them"
            ));
        }
        let changing = self.0.iter().filter(|x| changing_attack(x)).count();
        if changing_attack(&w) && changing >= MAX_CHANGING_ATTACKS {
            return Err(format!(
                "more than {MAX_CHANGING_ATTACKS} watched filters of attackers that may change \
                 in a turn (\"you attacked with a [filter] this turn\") in one program: \
                 an attacker's mark has {MAX_CHANGING_ATTACKS} flags for them"
            ));
        }
        self.0.push(w);
        Ok((self.0.len() - 1) as u8)
    }
}

/// The program id of local id `id`, `None` when it is no local watch id.
fn rewrite(id: u16, map: &[u8]) -> Result<Option<u16>, String> {
    if id & WATCH_LOCAL == 0 {
        return Ok(None);
    }
    let k = usize::from(id & 0xFF)
        .checked_sub(usize::from(WATCH_FROM))
        .and_then(|k| map.get(k))
        .ok_or_else(|| format!("watch id {id:#x} is not in its routine's list"))?;
    Ok(Some(
        (id & !WATCH_LOCAL & !0xFF) | (WATCH_FROM + u16::from(*k)),
    ))
}

/// One routine: its ops, its condition row if any, its caps, its local list;
/// the map of its local watches to the program's.
fn patch(
    ops: &mut [Op],
    cond: Option<&mut Cond>,
    clamp: &mut Clamp,
    local: &mut Vec<Watch>,
    t: &mut Watches,
) -> Result<Vec<u8>, String> {
    let list = core::mem::take(local);
    let map = list
        .iter()
        .map(|w| t.id(*w))
        .collect::<Result<Vec<u8>, String>>()?;
    for op in ops.iter_mut() {
        let Ok(mut ins) = Instr::decode(*op) else {
            continue;
        };
        // #4402: a held permission's window carries its watch's routine-local
        // index plus one in the window's watch field.
        if ins.op == Opcode::ImpulseExile {
            if let Some(Arg::Imm(win)) = ins.args.get(2).copied()
                && window::WATCH.get(win) != 0
            {
                let k = usize::from(window::WATCH.get(win)) - 1;
                let g = *map
                    .get(k)
                    .ok_or_else(|| format!("impulse watch {k} is not in its routine's list"))?;
                if let Some(a) = ins.args.get_mut(2) {
                    *a =
                        Arg::Imm(win & !window::WATCH.mask() | window::WATCH.put(u16::from(g) + 1));
                }
                *op = ins.encode().map_err(|e| format!("{e:?}"))?;
            }
            continue;
        }
        if ins.op != Opcode::GetTally {
            continue;
        }
        let Some(Arg::Imm(id)) = ins.args.get(2).copied() else {
            continue;
        };
        if let Some(g) = rewrite(id, &map)?
            && let Some(a) = ins.args.get_mut(2)
        {
            *a = Arg::Imm(g);
            *op = ins.encode().map_err(|e| format!("{e:?}"))?;
        }
    }
    if let Some(c) = cond {
        patch_cond(c, &map)?;
    }
    if !map.is_empty() {
        clamp.remap_watches(&map);
    }
    Ok(map)
}

/// A trigger row's condition, or a member of a compound one, names its watch as its routine's
/// ops do: the same rewrite.
fn patch_cond(c: &mut Cond, map: &[u8]) -> Result<(), String> {
    if let Some(id) = c.tally_id()
        && let Some(g) = rewrite(id, map)?
    {
        c.filter.clauses[0].want = u128::from(g);
    }
    Ok(())
}

/// An activated ability's activation condition legs (`tally::ACT_HISTORY`,
/// CR 602.5b) name their watch as its routine's ops do: the same rewrite.
fn patch_legs(legs: &mut [Leg], map: &[u8]) -> Result<(), String> {
    for l in legs.iter_mut().filter(|l| l.n & ACT_HISTORY != 0) {
        if let Some((id, op)) = history_of(&l.filter)
            && let Some(g) = rewrite(id, map)?
        {
            l.filter = history_filter(g, op);
        }
    }
    Ok(())
}

/// A face's casting records (`flag::TALLY`) may name a routine-local watch
/// from `r.watches`: rewrite them to the program's watch ids.
fn patch_casting(recs: &mut [gx_prog::casting::Casting], map: &[u8]) -> Result<(), String> {
    for c in recs.iter_mut().filter(|c| c.tally()) {
        if let Some(g) = rewrite(c.subtype, map)? {
            c.subtype = g;
        }
    }
    Ok(())
}

/// Links the watches of `rows` and `backs` (every row, token and back face,
/// so after [`super::tokens::link`]): one table, each routine's ids rewritten
/// to it, the local lists emptied.
pub fn link(rows: &mut [Row], backs: &mut [Row]) -> Result<Watches, String> {
    let mut t = Watches::default();
    for r in rows.iter_mut().chain(backs.iter_mut()) {
        let map = patch(&mut r.ops, None, &mut r.tally, &mut r.watches, &mut t)?;
        patch_casting(&mut r.casting.records, &map)?;
        let list = &mut r.cost_mods.watches;
        let map = patch(&mut [], None, &mut Clamp::default(), list, &mut t)?;
        for m in r.cost_mods.mods.iter_mut().filter(|m| m.nth != 0) {
            m.tally = rewrite(m.tally, &map)?.unwrap_or(m.tally);
        }
        // CR 611.3a: a static's condition counts one watch, its own.
        for s in &mut r.statics {
            if let Some(w) = s.watch.take() {
                s.arg.0 = WATCH_FROM + u16::from(t.id(w)?);
            }
        }
        for a in &mut r.abilities {
            let map = patch(&mut a.ops, None, &mut a.tally, &mut a.watches, &mut t)?;
            patch_legs(&mut a.legs, &map)?;
        }
        for tr in &mut r.triggers {
            let map = patch(
                &mut tr.ops,
                Some(&mut tr.cond),
                &mut tr.tally,
                &mut tr.watches,
                &mut t,
            )?;
            for m in &mut tr.members {
                patch_cond(m, &map)?;
            }
        }
    }
    Ok(t)
}
