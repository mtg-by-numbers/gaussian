//! The canonical split of a prevention shield two or more sources contend for
//! (CR 615.7), for `CanonSession` (`canon.rs` "Replacement order").
//!
//! The engine asks, row by row of the damage batch in its own order, how much
//! of that row the shield prevents (`entry | amount << 16`, or `DECLINE |
//! entry` for none; `control::replace::enumerate`). The contract asks it per
//! source in ascending source ref: one `NUMBER` decision each, `a` the source
//! and `x` how much of its damage the shield prevents, every `x` the later
//! sources still leave possible, a lone one elided. The first row asked poses
//! every source; each row (that one and the later ones) is answered from the
//! plan in `shield_plan`: the shield row, the batch, then each source's
//! object and what the plan has left to prevent of its damage.

use gx_core::control::{Decision, FrameKind, Topic, replace};
use gx_core::legal::operand::{Action, decode};
use gx_core::replace::{DECLINE, MAX_ROWS, affected, source};
use gx_oracle::canon::{act, kind, owner_flag, pack, unpack};
use gx_oracle::trace::ExceptionClass;
use gx_state::event::emit::DEALT_UNPREVENTABLE;
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::store::ObjRef;
use gx_view::ce::part::Program;
use gx_view::repl_index;

use super::{Cand, CanonSession};

/// Plan layout in `shield_plan`: shield row, batch, then (source, left) pairs.
const HEAD: usize = 2;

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

/// What the shield may prevent of one source dealing `dealt`, `need` (at most
/// all the damage) left to prevent and `later` dealt by the sources after it.
fn split_range(need: u32, later: u32, dealt: u32) -> std::ops::RangeInclusive<u32> {
    need.saturating_sub(later)..=dealt.min(need)
}

impl<P: Program> CanonSession<'_, P> {
    /// The native index answering a contested shield's split (CR 615.7);
    /// `None` when `codes` is none, `Some(None)` once the game stopped.
    pub(super) fn shield_split(&mut self, d: &Decision, codes: &[u32]) -> Option<Option<u16>> {
        if d.topic != Topic::Replacement {
            return None;
        }
        let entry = split_entry(codes)?;
        let f = self
            .frame_ref(d.frame)
            .filter(|f| f.kind == FrameKind::Replace)?;
        let mut rows = [Event::ZERO; MAX_ROWS];
        let Some((cursor, n)) = replace::batch_rows(self.g, f, &mut rows) else {
            self.stop_with(ExceptionClass::Unencodable, "shield split: rows");
            return Some(None);
        };
        let rows = &rows[..n];
        let ev = rows[cursor];
        let shield = self.shield_of(entry)?;
        if !self.plan_holds(shield, ev.batch, source(&ev))
            && self.plan_shield(d, shield, rows, cursor).is_none()
        {
            return Some(None);
        }
        let amount = self.planned_amount(source(&ev), ev.c());
        let want = if amount == 0 {
            u32::from(DECLINE | entry)
        } else {
            u32::from(entry) | amount << 16
        };
        let found = codes
            .iter()
            .position(|&c| matches!(decode(c), Action::Choose { n } if n == want));
        if found.is_none() {
            self.stop_with(
                ExceptionClass::Unencodable,
                "shield split: planned amount not offered",
            );
        }
        Some(found.map(|i| i as u16))
    }

    /// The shield row of replacement entry `entry`.
    fn shield_of(&mut self, entry: u16) -> Option<u16> {
        let idx = repl_index::pull(&*self.g, &mut *self.d, self.book, &mut *self.x).ok()?;
        let e = idx.entry(usize::from(entry));
        (e.shield != repl_index::NIL).then_some(e.shield)
    }

    /// Whether the stored plan is this shield's in this batch and names `src`.
    fn plan_holds(&self, shield: u16, batch: u16, src: Option<u32>) -> bool {
        let p = &self.shield_plan;
        p.len() > HEAD
            && p[0] == u32::from(shield)
            && p[1] == u32::from(batch)
            && src.is_some_and(|s| p[HEAD..].chunks(2).any(|w| w[0] == s))
    }

    /// What the plan prevents of a row of `src` dealing `here`, taken from it.
    fn planned_amount(&mut self, src: Option<u32>, here: u32) -> u32 {
        let Some(s) = src else { return 0 };
        let Some(w) = self.shield_plan[HEAD..].chunks_mut(2).find(|w| w[0] == s) else {
            return 0;
        };
        let a = here.min(w[1]);
        w[1] -= a;
        a
    }

    /// Poses one `NUMBER` per source of the damage the shield meets in this
    /// batch, in ascending source ref, and stores what each one chose.
    fn plan_shield(
        &mut self,
        d: &Decision,
        shield: u16,
        rows: &[Event],
        cursor: usize,
    ) -> Option<()> {
        let to = affected(&rows[cursor]);
        let used: u32 = rows
            .iter()
            .filter(|r| r.event_kind() == Some(K::ShieldUse) && r.c() == u32::from(shield))
            .map(|r| r.b)
            .sum();
        let r = EmitStore::regions(self.g);
        let left = r
            .shields
            .get(usize::from(shield))
            .map_or(0, |s| u32::from(s.remaining));
        let mut need = left.saturating_sub(used);
        // (ref, owner, source object, damage) of each source, by ref.
        let mut src: Vec<(u16, Option<u8>, u32, u32)> = Vec::new();
        for r in &rows[cursor..] {
            let hit = r.event_kind() == Some(K::DamageDealt)
                && r.flags() & DEALT_UNPREVENTABLE == 0
                && affected(r) == to;
            let Some(s) = source(r).filter(|_| hit) else {
                continue;
            };
            if let Some(e) = src.iter_mut().find(|e| e.2 == s) {
                e.3 += r.c();
                continue;
            }
            let Some((a, owner)) = self
                .refs
                .ref_and_owner_of_objref(self.g, ObjRef::from_u32(s))
            else {
                self.stop_with(ExceptionClass::Unencodable, "shield split: source ref");
                return None;
            };
            src.push((a, owner, s, r.c()));
        }
        src.sort_unstable_by_key(|e| e.0);
        need = need.min(src.iter().map(|e| e.3).sum());
        self.shield_plan.clear();
        self.shield_plan
            .extend([u32::from(shield), u32::from(rows[cursor].batch)]);
        for (i, &(a, owner, s, dealt)) in src.iter().enumerate() {
            let later: u32 = src[i + 1..].iter().map(|e| e.3).sum();
            self.cands.clear();
            for x in split_range(need, later, dealt) {
                let code = pack(act::NUMBER, a, 0, x as u16, owner_flag(owner));
                self.cands.push(Cand {
                    code,
                    native_idx: 0,
                    native_code: 0,
                });
            }
            let x = u32::from(unpack(self.pose_canon(d.answerer, kind::CHOOSE, 0)?.code).x);
            need -= x;
            self.shield_plan.extend([s, x]);
        }
        Some(())
    }
}

#[cfg(test)]
mod tests {
    use gx_core::legal::{class, code};

    use super::{DECLINE, split_entry, split_range};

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

    /// CR 615.7: shield 3, sources dealing 2 and 2: the first may take 1 or
    /// 2 and the second then the rest; a shield that covers all asks nothing.
    #[test]
    fn split_range_spends_the_whole_shield() {
        assert_eq!(split_range(3, 2, 2), 1..=2);
        assert_eq!(split_range(1, 2, 2), 0..=1);
        assert_eq!(
            split_range(2, 0, 4),
            2..=2,
            "the last source takes the rest"
        );
        assert_eq!(split_range(4, 2, 2), 2..=2, "covered: one value, elided");
    }
}
