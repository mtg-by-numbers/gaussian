//! The canonical split of the prevention shields two or more sources contend
//! for (CR 615.7), for `CanonSession` (`canon.rs` "Replacement order").
//!
//! The engine asks, row by row of the damage batch in its own order, how much
//! of that row each shield prevents (`entry | amount << 16`, or `DECLINE |
//! entry` for none; `control::replace::enumerate`), beside the other effects
//! on the row. The contract asks first how the shields' amount is shared among
//! the sources, one `NUMBER` decision each in ascending source ref (`a` the
//! source and `x` how much of its damage is prevented, a lone value elided),
//! and then, source by source, which effect applies next (`REPLACE`), where
//! there is more than one. The first row asked poses all of it
//! (`canon_shield_plan.rs`); each row (that one and the later ones) is
//! answered from the plan kept in `shield_plan`.

use gx_core::control::{Decision, FrameKind, FrameRef, Topic, replace};
use gx_core::legal::operand::{Action, decode};
use gx_core::replace::{Affected, DECLINE, MAX_ROWS, SHIELD_ALL, affected, probe, source};
use gx_oracle::canon::{act, kind, owner_flag, pack, unpack};
use gx_oracle::trace::ExceptionClass;
use gx_state::event::emit::DEALT_UNPREVENTABLE;
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::store::ObjRef;
use gx_state::store::d07_replacement::{ReplEntry, Shield};
use gx_view::ce::part::Program;
use gx_view::derive::Buffer;
use gx_view::repl_index::{self, Bits, NIL, ReplIndex, flags, routine};

use super::{Cand, CanonSession};

#[path = "canon_shield_plan.rs"]
mod plan;
use plan::{Ask, Hit, Op, Pool};

/// The plan for the damage of one batch to one player or permanent.
pub(super) struct ShieldPlan {
    batch: u16,
    to: Affected,
    /// The effects the plan names by number.
    effects: Vec<ReplEntry>,
    /// Each source's object and what applies to its damage, in order.
    rows: Vec<(u32, Vec<Op>)>,
}

/// The one replacement entry every code of `codes` answers, when at least one
/// of them is an amount: a contested shield's split and nothing else.
fn split_entry(codes: &[u32]) -> Option<u16> {
    let mut entry = None;
    let mut amount = false;
    for &c in codes {
        let Action::Choose { n } = decode(c) else {
            return None;
        };
        let e = (n & 0x7FFF) as u16;
        if *entry.get_or_insert(e) != e {
            return None;
        }
        amount |= n >> 16 != 0;
    }
    entry.filter(|_| amount)
}

/// Whether `ev` is damage dealt to `to` that can be prevented.
fn meets(ev: &Event, to: Affected) -> bool {
    ev.event_kind() == Some(K::DamageDealt)
        && ev.flags() & DEALT_UNPREVENTABLE == 0
        && affected(ev) == to
}

/// Whether `a` and `b` are shields of one ability that differ at most in what
/// is left of them.
fn kin(rows: &[Shield], a: &ReplEntry, b: &ReplEntry) -> bool {
    let row = |e: &ReplEntry| {
        let r = rows.get(usize::from(e.shield))?;
        Some(Shield { remaining: 0, ..*r })
    };
    let as_b = ReplEntry {
        shield: b.shield,
        ..*a
    };
    row(a) == row(b) && as_b == *b
}

/// What earlier rows of the batch have used of shield row `shield`.
fn used(rows: &[Event], shield: u16) -> u32 {
    let of = |r: &&Event| r.event_kind() == Some(K::ShieldUse) && r.c() == u32::from(shield);
    rows.iter().filter(of).map(|r| r.b).sum()
}

/// The damage of one batch to one player or permanent, as the plan reads it.
struct Board {
    hits: Vec<Hit>,
    /// Each hit's source object and its owner.
    sources: Vec<(u32, Option<u8>)>,
    pools: Vec<Pool>,
    /// The shields, in the order of `pools`, then the other effects.
    effects: Vec<ReplEntry>,
}

/// A row of the batch, whether the shields apply to it, and the other effects that do.
type Read<'r> = (&'r Event, bool, Vec<ReplEntry>);

/// The shields and the other effects on the rows of `sets`, and what applies to each row. `known` goes
/// where an effect is there that the plan doesn't know.
fn sort_effects<'r>(
    idx: &ReplIndex<'_>,
    stored: &[Shield],
    sets: &[(&'r Event, Bits)],
    known: &mut bool,
) -> (Vec<ReplEntry>, Vec<ReplEntry>, Vec<Read<'r>>) {
    let amount = |e: &ReplEntry| {
        let form = routine::form(e.routine);
        let row = stored
            .get(usize::from(e.shield))
            .filter(|_| e.shield != NIL);
        row.filter(|_| matches!(form, routine::SHIELD | routine::SHIELD_GAIN))
            .map(|s| s.remaining)
    };
    let mut shields: Vec<ReplEntry> = Vec::new();
    let mut others: Vec<ReplEntry> = Vec::new();
    let mut read = Vec::new();
    for (r, set) in sets {
        let (mut own, mut rest, mut m) = (Vec::new(), Vec::new(), *set);
        while let Some(i) = repl_index::first(&m) {
            repl_index::remove(&mut m, i);
            let e = idx.entry(i);
            match amount(&e) {
                Some(left) if left != SHIELD_ALL => own.push(e),
                left => {
                    let all = routine::form(e.routine) == routine::PREVENT
                        && routine::arg(e.routine) == routine::ALL;
                    *known &= (left.is_some() || all) && e.flags() & flags::OPTIONAL == 0;
                    rest.push(e);
                }
            }
        }
        *known &= own.is_empty() || shields.is_empty() || own == shields;
        if shields.is_empty() {
            shields.clone_from(&own);
        }
        for e in &rest {
            if !others.contains(e) {
                others.push(*e);
            }
        }
        read.push((*r, !own.is_empty(), rest));
    }
    (shields, others, read)
}

impl<P: Program> CanonSession<'_, P> {
    /// The native index answering a contested shield's split (CR 615.7);
    /// `None` when `codes` is none, `Some(None)` once the game stopped.
    pub(super) fn shield_split(&mut self, d: &Decision, codes: &[u32]) -> Option<Option<u16>> {
        if d.topic != Topic::Replacement || EmitStore::regions(self.g).shields.is_empty() {
            return None;
        }
        let f = self
            .frame_ref(d.frame)
            .filter(|f| f.kind == FrameKind::Replace)?;
        let mut rows = [Event::ZERO; MAX_ROWS];
        let Some((cursor, n)) = replace::batch_rows(self.g, f, &mut rows) else {
            split_entry(codes)?;
            self.stop_with(ExceptionClass::Unencodable, "shield split: rows");
            return Some(None);
        };
        let (rows, ev) = (&rows[..n], rows[cursor]);
        let to = affected(&ev);
        if !meets(&ev, to) {
            return None;
        }
        let holds = |p: &ShieldPlan| {
            p.batch == ev.batch && p.to == to && p.rows.iter().any(|r| Some(r.0) == source(&ev))
        };
        if !self.shield_plan.iter().any(holds) {
            let b = self.shield_board(f, codes, rows, cursor)?;
            let all: Vec<usize> = (0..b.hits.len()).collect();
            let split = |&c: &u32| matches!(decode(c), Action::Choose { n } if n >> 16 != 0);
            if !plan::contested(&b.hits, &all, &b.pools) && !codes.iter().any(split) {
                return None;
            }
            let Some(planned) = self.pose_shields(d, f, b, (ev.batch, to)) else {
                return Some(None);
            };
            self.shield_plan.retain(|p| p.batch == ev.batch);
            self.shield_plan.push(planned);
        }
        let at = self.shield_plan.iter().position(holds)?;
        let mut p = self.shield_plan.swap_remove(at);
        let found = self.planned_code(&mut p, codes, (rows, &ev));
        self.shield_plan.push(p);
        if found.is_none() {
            self.stop_with(
                ExceptionClass::Unencodable,
                "shield split: planned amount not offered",
            );
        }
        Some(found)
    }

    /// Reads the damage of the batch to the cursor row's player or permanent
    /// and what applies to it. `None` where an effect is there that the plan
    /// doesn't know: the row's own order is asked then.
    fn shield_board(
        &mut self,
        f: FrameRef,
        codes: &[u32],
        rows: &[Event],
        cursor: usize,
    ) -> Option<Board> {
        let mut known = !self.protection_first(f);
        let sets = self.shield_sets(f, rows, cursor)?;
        let lone = split_entry(codes);
        let idx = repl_index::pull(&*self.g, &mut *self.d, self.book, &mut *self.x).ok()?;
        let stored = EmitStore::regions(self.g).shields;
        let (mut shields, mut others, mut read) = sort_effects(&idx, stored, &sets, &mut known);
        if !known {
            // One shield's split alone is asked as before.
            shields = vec![idx.entry(usize::from(lone?))];
            others.clear();
            for r in &mut read {
                (r.1, r.2) = (true, Vec::new());
            }
        }
        let pools = shields.iter().enumerate().map(|(k, e)| Pool {
            left: stored
                .get(usize::from(e.shield))
                .map_or(0, |s| u32::from(s.remaining))
                .saturating_sub(used(rows, e.shield)),
            kind: (0..k).find(|&j| kin(stored, &shields[j], e)).unwrap_or(k),
        });
        let mut b = Board {
            hits: Vec::new(),
            sources: Vec::new(),
            pools: pools.collect(),
            effects: shields,
        };
        self.shield_hits(&mut b, read, &others)?;
        b.effects.append(&mut others);
        Some(b)
    }

    /// Each row the batch still deals to the cursor row's player or permanent, with its candidate
    /// effects.
    fn shield_sets<'r>(
        &mut self,
        f: FrameRef,
        rows: &'r [Event],
        cursor: usize,
    ) -> Option<Vec<(&'r Event, Bits)>> {
        let to = affected(&rows[cursor]);
        let mut sets = Vec::new();
        for (i, r) in rows.iter().enumerate().skip(cursor) {
            if !meets(r, to) || r.c() == 0 {
                continue;
            }
            let set = if i == cursor {
                replace::choices(self.g, f)
            } else {
                let idx = repl_index::read(&*self.d).ok()?;
                let none = repl_index::EMPTY;
                probe(
                    &mut *self.g,
                    self.book,
                    &idx,
                    &self.d.view(),
                    r,
                    &none,
                    rows,
                )
            };
            sets.push((r, set));
        }
        Some(sets)
    }

    /// Adds the hit of each source of the rows `read` to `b`, whose effects are the shields so far;
    /// `others` get the numbers after them. `None` once the game stopped.
    fn shield_hits(
        &mut self,
        b: &mut Board,
        read: Vec<Read<'_>>,
        others: &[ReplEntry],
    ) -> Option<()> {
        for (r, shielded, rest) in read {
            let s = source(r)?;
            if let Some(i) = b.sources.iter().position(|x| x.0 == s) {
                b.hits[i].dealt += r.c();
                continue;
            }
            let Some((at, owner)) = self
                .refs
                .ref_and_owner_of_objref(self.g, ObjRef::from_u32(s))
            else {
                self.stop_with(ExceptionClass::Unencodable, "shield split: source ref");
                return None;
            };
            let first = b.effects.len();
            let number = |e| others.iter().position(|o| o == e).map(|i| first + i);
            b.sources.push((s, owner));
            b.hits.push(Hit {
                at,
                dealt: r.c(),
                shielded,
                others: rest.iter().filter_map(number).collect(),
            });
        }
        Some(())
    }

    /// Asks the affected player the split and the orders of board `b`.
    /// `None` once the game stopped.
    fn pose_shields(
        &mut self,
        d: &Decision,
        f: FrameRef,
        mut b: Board,
        (batch, to): (u16, Affected),
    ) -> Option<ShieldPlan> {
        let effects = b.effects;
        let hits = b.hits;
        let sources = b.sources;
        let planned = plan::plan(&hits, &mut b.pools, &mut |q| {
            self.cands.clear();
            match q {
                Ask::Share(i, r) => {
                    let owner = owner_flag(sources[i].1);
                    for x in r {
                        self.cands.push(Cand {
                            code: pack(act::NUMBER, hits[i].at, 0, x as u16, owner),
                            native_idx: 0,
                            native_code: 0,
                        });
                    }
                    let c = self.pose_canon(d.answerer, kind::CHOOSE, 0)?;
                    Some(u32::from(unpack(c.code).x))
                }
                Ask::Next(ops) => {
                    let to = self.affected_ref(f)?;
                    for (i, op) in ops.iter().enumerate() {
                        let (Op::Shield(k, _) | Op::Other(k)) = *op;
                        let s = self.named_source(&effects[k]);
                        let Some((a, owner)) = self.refs.ref_and_owner_of_objref(self.g, s) else {
                            self.stop_with(
                                ExceptionClass::Unencodable,
                                "replacement order: source ref",
                            );
                            return None;
                        };
                        self.cands.push(Cand {
                            code: pack(act::REPLACE, a, to, 0, owner_flag(owner)),
                            native_idx: i as u16,
                            native_code: 0,
                        });
                    }
                    let twice =
                        |c: &Cand| self.cands.iter().filter(|x| x.code == c.code).count() > 1;
                    if self.cands.iter().any(twice) {
                        self.stop_with(
                            ExceptionClass::Unencodable,
                            "replacement order: one source twice",
                        );
                        return None;
                    }
                    let c = self.pose_canon(d.answerer, kind::REPLACE, 0)?;
                    Some(u32::from(c.native_idx))
                }
            }
        })?;
        Some(ShieldPlan {
            batch,
            to,
            effects,
            rows: sources.iter().map(|s| s.0).zip(planned).collect(),
        })
    }

    /// The code of `codes` that does what plan `p` has next for damage row
    /// `ev`, taken from the plan.
    fn planned_code(
        &mut self,
        p: &mut ShieldPlan,
        codes: &[u32],
        (rows, ev): (&[Event], &Event),
    ) -> Option<u16> {
        let ops = &mut p.rows.iter_mut().find(|r| Some(r.0) == source(ev))?.1;
        let idx = repl_index::pull(&*self.g, &mut *self.d, self.book, &mut *self.x).ok()?;
        let stored = EmitStore::regions(self.g).shields;
        let is = |n: u32, e: &ReplEntry| idx.entry((n & 0x7FFF) as usize) == *e;
        let decline = |n: u32| n >> 16 == 0 && n & u32::from(DECLINE) != 0;
        let apply =
            |n: u32, x: u32, whole: bool| !decline(n) && (n >> 16 == x || (n >> 16 == 0 && whole));
        let code = |want: &dyn Fn(u32) -> bool| {
            let at = |&c: &u32| matches!(decode(c), Action::Choose { n } if want(n));
            codes.iter().position(at).map(|i| i as u16)
        };
        // The engine applied what it didn't ask about.
        let named = |op: &Op| {
            let (Op::Shield(k, _) | Op::Other(k)) = *op;
            let of = |&c: &u32| matches!(decode(c), Action::Choose { n } if is(n, &p.effects[k]));
            codes.iter().any(of)
        };
        while ops.first().is_some_and(|op| !named(op)) {
            ops.remove(0);
        }
        let Some(op) = ops.first_mut() else {
            return code(&decline);
        };
        match op {
            Op::Other(k) => code(&|n| is(n, &p.effects[*k]) && apply(n, 0, true)),
            Op::Shield(k, left) => {
                let e = p.effects[*k];
                let x = (*left).min(ev.c());
                let row = stored.get(usize::from(e.shield))?;
                let most = u32::from(row.remaining).saturating_sub(used(rows, e.shield));
                let found = code(&|n| is(n, &e) && apply(n, x, x == most.min(ev.c())))?;
                *left -= x;
                if *left == 0 {
                    ops.remove(0);
                }
                Some(found)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use gx_core::legal::{class, code};

    use super::{DECLINE, split_entry};

    /// A split is the amounts (and the decline) of one shield entry only.
    #[test]
    fn split_entry_reads_one_shield() {
        let amt = |i: u32, a: u32| code(class::CHOOSE, i | a << 16);
        let decline = code(class::CHOOSE, u32::from(DECLINE | 3));
        assert_eq!(split_entry(&[decline, amt(3, 1), amt(3, 2)]), Some(3));
        assert_eq!(split_entry(&[amt(3, 1), amt(4, 1)]), None, "two entries");
        assert_eq!(split_entry(&[decline]), None, "no amount: a plain decline");
        assert_eq!(
            split_entry(&[code(class::CHOOSE, 3), code(class::CHOOSE, 4)]),
            None
        );
    }
}
