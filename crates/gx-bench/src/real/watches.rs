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
//! attackers by what may change: never a wrap. A watch of earlier turns ([`Kept`], CR 500.1) links to
//! the watch of the same events in one turn and to one of [`MAX_KEPT`] rows after the watches. [`link`] rewrites too the condition of a permission a
//! routine gives (`Row::permits`, CR 611.2a), an activation condition's leg (CR 602.5b) and the
//! tally of a cost modifier of the nth
//! spell of a turn (`CostMod::tally`, CR 601.2f), and with it the condition of a rule about the first
//! one (`Row::repl_conds`, CR 601.3e).
//! A combat check that asks what a player did in their own last turn names a kept count too ([`patch_combat`]).
//! Pass-through of card data (D-M2). Same shape as [`super::copyex::link`].

use gx_compile::layout::Row;
use gx_compile::statics::StaticRow;
use gx_compile::statics::cond::TURN_HISTORY;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::op::{Arg, Instr, Opcode};
use gx_prog::side::Permit;
use gx_prog::spell::Cond;
use gx_prog::spell::tally::{
    self, Clamp, KEPT_FROM, Kept, MAX_ANOTHER, MAX_CHANGING_ATTACKS, MAX_KEPT, MAX_SUMS,
    MAX_WATCHES, WATCH_FROM, WATCH_LOCAL, Watch, changing_attack, edge, span,
};
use gx_prog::spell::{Leg, ModeWhen};

/// The program's watched filters, by watch index, and what its seats keep of earlier turns.
#[derive(Default)]
pub struct Watches(Vec<Watch>, Vec<Kept>);

impl Watches {
    /// The watches, watch `k` counting in tally id `WATCH_FROM + k`.
    pub fn all(&self) -> &[Watch] {
        &self.0
    }

    /// The rows kept of earlier turns, row `k` in tally id `KEPT_FROM + k`.
    pub fn kept(&self) -> &[Kept] {
        &self.1
    }

    /// The row that keeps `w`'s count of earlier turns, as an index from `WATCH_FROM`, and the
    /// count of one turn it reads (CR 500.1).
    fn keep(&mut self, w: Watch) -> Result<u8, String> {
        let of = if w.edge & edge::TALLY != 0 {
            u16::from(w.edge & !edge::TALLY)
        } else {
            let one_turn = Watch {
                span: span::THIS_TURN,
                ..w
            };
            WATCH_FROM + u16::from(self.id(one_turn)?)
        };
        let row = Kept { span: w.span, of };
        let k = match self.1.iter().position(|x| *x == row) {
            Some(k) => k,
            None if self.1.len() < MAX_KEPT => {
                self.1.push(row);
                self.1.len() - 1
            }
            None => {
                return Err(format!(
                    "more than {MAX_KEPT} different things kept of earlier turns \
                     (\"if you lost life last turn\") in one program: \
                     the seat's history row has {MAX_KEPT} ids for them"
                ));
            }
        };
        Ok((KEPT_FROM - WATCH_FROM) as u8 + k as u8)
    }

    fn id(&mut self, w: Watch) -> Result<u8, String> {
        if w.span != span::THIS_TURN {
            return self.keep(w);
        }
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
        let another = |x: &Watch| x.edge == edge::ANOTHER_ENTERED;
        if another(&w) && self.0.iter().filter(|x| another(x)).count() >= MAX_ANOTHER {
            return Err(format!(
                "more than {MAX_ANOTHER} watched filters of another permanent's entry \
                 (\"another [filter] entered this turn\") in one program: \
                 a permanent's mark has {MAX_ANOTHER} flags for them"
            ));
        }
        let sum = |x: &Watch| edge::is_sum(x.edge);
        if sum(&w) && self.0.iter().filter(|x| sum(x)).count() >= MAX_SUMS {
            return Err(format!(
                "more than {MAX_SUMS} sums of the damage dealt to or by one object this turn in one \
                 program: an object has {MAX_SUMS} marks for them"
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
        // The count of one turn that a kept row reads is counted, and is part of the position.
        for &k in &map {
            let row = usize::from(k).checked_sub(usize::from(KEPT_FROM - WATCH_FROM));
            if let Some(row) = row.and_then(|k| t.1.get(k)) {
                clamp.compares(row.of, 0);
            }
        }
    }
    Ok(map)
}

/// A trigger row's condition, or a member of a compound one, names its watch as its routine's
/// ops do: the same rewrite.
fn patch_cond(c: &mut Cond, map: &[u8]) -> Result<(), String> {
    // A mana-spent row's word is a query of the payment, whose flags are not a watch's.
    if c.kind != gx_prog::spell::cond::MANA_SPENT
        && let Some(id) = c.tally_id()
        && let Some(g) = rewrite(id, map)?
    {
        c.filter.clauses[0].want = u128::from(g);
    }
    Ok(())
}

/// The conditions of the permissions a routine gives.
fn patch_permits(permits: &mut [Permit], map: &[u8]) -> Result<(), String> {
    (permits.iter_mut()).try_for_each(|p| patch_cond(&mut p.cond, map))
}

/// The condition that says how many modes are chosen, or by whom.
fn patch_modes(w: Option<&mut ModeWhen>, map: &[u8]) -> Result<(), String> {
    w.map_or(Ok(()), |w| patch_cond(&mut w.cond, map))
}

/// An activated ability's activation condition legs (`tally::ACT_HISTORY`,
/// CR 602.5b) name their watch as its routine's ops do: the same rewrite.
fn patch_legs(legs: &mut [Leg], map: &[u8]) -> Result<(), String> {
    legs.iter_mut()
        .try_for_each(|l| tally::rename(l, |id| rewrite(id, map)))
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

/// The players that a combat check asks for by what they did in their own last turn (CR 508.6, 500.1): the count
/// its quality names is kept of that turn, and is named as it is kept.
fn patch_combat(r: &mut Row, t: &mut Watches) -> Result<(), String> {
    use gx_prog::filter::atom::{SEAT_QUALITY, seat_quality as q};
    let filters = r.combat.iter_mut().flat_map(|c| [&mut c.who, &mut c.by]);
    for a in filters.flat_map(|f| f.atoms.iter_mut().take(usize::from(f.atoms_n))) {
        if a.kind != SEAT_QUALITY || a.value & q::WHAT != q::KEPT {
            continue;
        }
        let of = q::lead(a.value) as u16;
        let k = t.id(Watch {
            edge: edge::tally(of),
            filter: gx_prog::filter::Filter::ANY,
            batches: false,
            span: span::OWN_LAST_TURN,
        })?;
        r.tally.unbounded(of);
        a.value = q::KEPT | q::with_lead((WATCH_FROM + u16::from(k)) as i8);
    }
    Ok(())
}

/// The watches a static's condition counts, or a leaf of its tree (CR 611.3a): the same rewrite.
fn patch_static(s: &mut StaticRow, t: &mut Watches) -> Result<(), String> {
    if s.watches.is_empty() {
        return Ok(());
    }
    let map = patch(&mut [], None, &mut Clamp::default(), &mut s.watches, t)?;
    let leaves = s.cond_tree.iter_mut().flat_map(|t| &mut t.leaves);
    let rows = leaves.map(|l| (l.code, &mut l.arg));
    for (code, arg) in rows.chain([(s.cond, &mut s.arg)]) {
        if code == TURN_HISTORY {
            arg.0 = rewrite(arg.0, &map)?.unwrap_or(arg.0);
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
        patch_permits(&mut r.permits, &map)?;
        patch_modes(r.mode_when.as_mut(), &map)?;
        let list = &mut r.cost_mods.watches;
        let map = patch(&mut [], None, &mut Clamp::default(), list, &mut t)?;
        for m in r.cost_mods.mods.iter_mut().filter(|m| m.nth != 0) {
            m.tally = rewrite(m.tally, &map)?.unwrap_or(m.tally);
        }
        // CR 601.3e: "the first creature spell each turn" as though it had flash counts as they do.
        for (c, _) in &mut r.repl_conds {
            patch_cond(c, &map)?;
        }
        for s in &mut r.statics {
            patch_static(s, &mut t)?;
        }
        patch_combat(r, &mut t)?;
        // CR 614.1c: an entry's counted amounts name theirs as a value.
        let list = &mut r.enter.watches;
        let map = patch(&mut [], None, &mut Clamp::default(), list, &mut t)?;
        for c in r.enter.counts_mut() {
            c.value = rewrite(c.value as u16, &map)?.map_or(c.value, |id| id as i16);
        }
        for a in &mut r.abilities {
            let map = patch(&mut a.ops, None, &mut a.tally, &mut a.watches, &mut t)?;
            patch_legs(&mut a.legs, &map)?;
            patch_permits(&mut a.permits, &map)?;
        }
        for tr in &mut r.triggers {
            let map = patch(
                &mut tr.ops,
                Some(&mut tr.cond),
                &mut tr.tally,
                &mut tr.watches,
                &mut t,
            )?;
            patch_permits(&mut tr.permits, &map)?;
            patch_modes(tr.mode_when.as_mut(), &map)?;
            for m in &mut tr.members {
                patch_cond(m, &map)?;
            }
        }
    }
    Ok(t)
}
