//! The hybrid and Phyrexian announce (`CanonSession::handle_choose`'s flex
//! branch): the split is settled by the payment, not by the policy
//! (D13, XPAY2b; design `xpar-payment-design-1204.md` §4.3 step 5).
//!
//! Split out of `canon_decisions.rs` to keep that file inside its line budget.

use std::mem::offset_of;

use gx_core::control::{Decision, FrameKind, FrameRef, Topic, cast};
use gx_core::legal::operand::{Action, decode};
use gx_oracle::canon::{act, pack, seat_ref};
use gx_oracle::trace::ExceptionClass;
use gx_state::event::EmitStore;
use gx_state::store::ObjRef;
use gx_state::store::d05_cast_resolve::CastFrame;
use gx_view::ce::part::Program;

use super::{Cand, CanonSession};

impl<P: Program> CanonSession<'_, P> {
    /// The pending hybrid or Phyrexian pip of a cast (CR 601.2b, 107.4e,
    /// 107.4f), answered by the payment rather than by the policy.
    ///
    /// A leader answers the first option the listing offers, and the `M` record
    /// it writes carries the locked cost that split gives. A follower answers
    /// the split that cost implies: the first option whose pips fit inside the
    /// leader's per-type counts, so a pip the leader paid with life (CR 107.4f)
    /// is the only one left when its colour is not in the cost. No option
    /// fitting at all is `X follow cost` (design §4.3 step 5).
    ///
    /// `None` when this is not a flex announce (a mode, X, kick or gift ask, or
    /// a run that is neither leading nor following): the ordinary path runs.
    pub(super) fn flex_announce(
        &mut self,
        d: &Decision,
        codes: &[u32],
        purpose: u64,
    ) -> Option<Result<u16, String>> {
        if d.topic != Topic::Announce {
            return None;
        }
        let f = self.frame_ref(d.frame)?;
        if f.kind != FrameKind::Cast || f.pc != cast::stage::ANNOUNCE {
            return None;
        }
        let part = {
            let r = EmitStore::regions(self.g);
            *r.frames
                .get(usize::from(f.at) + offset_of!(CastFrame, part))?
        };
        if part != 0 || !self.book.has_flex_pips() {
            return None;
        }
        let (card, face, base) = self.cast_face(f)?;
        let spell = self.book.spell(card, face)?;
        let kicked =
            self.book.has_casting() && self.book.casting(card, face).iter().any(|c| c.is_kick());
        if spell.modes > 0 || spell.x || spell.gift || kicked {
            return None;
        }
        let key = u32::from(card) << 8 | u32::from(face);
        let pips = self.book.flex_pips(card, face);
        let mut idx = usize::from(self.follow.flex_next(d.frame, key, base));
        if idx >= pips.len() {
            // Every pip of the last flex cast is settled, so this ask is a
            // later cast on the same frame slot: start its pips over.
            self.follow.flex_restart();
            idx = usize::from(self.follow.flex_next(d.frame, key, base));
        }
        let pip = *pips.get(idx)?;
        let opts = pip.options();
        if codes.len() > usize::from(opts)
            || codes
                .iter()
                .any(|&c| !matches!(decode(c), Action::Choose { n } if n < u32::from(opts)))
        {
            return None;
        }
        // Only the ways the caster can pay are listed (one way is listed
        // alone), so each side picks among the listed options, never `0..opts`.
        let listed = |o: u8| {
            codes
                .iter()
                .any(|&c| matches!(decode(c), Action::Choose { n } if n == u32::from(o)))
        };
        let opt = if self.follow.on() {
            let Some(want) = self.follow.cost_for(self.out.game_idx, d.seat, purpose) else {
                return Some(Err(format!("no-script p{purpose:016x}")));
            };
            let acc = self.follow.flex_pips();
            let mut picked = None;
            for opt in (0..opts).filter(|&o| listed(o)) {
                let mut pips = acc;
                let mut life = 0u16;
                pip.apply(opt, &mut pips, &mut life);
                if pips.iter().zip(want.iter()).all(|(&a, &b)| a <= b) {
                    picked = Some(opt);
                    break;
                }
            }
            match picked {
                Some(o) => o,
                None => return Some(Err("cost flex-split".to_owned())),
            }
        } else {
            (0..opts).find(|&o| listed(o))?
        };
        self.follow.flex_take(pip, opt);
        let i = codes
            .iter()
            .position(|&c| matches!(decode(c), Action::Choose { n } if n == u32::from(opt)))?;
        Some(Ok(i as u16))
    }

    /// The gift promise of a cast (CR 601.2b, 702.174a): `CHOOSE 0` promises
    /// nothing and `CHOOSE seat + 1` promises that opponent. The reference
    /// engine poses the same list as a decline and one option per opponent, so
    /// both sides encode it as DECLINE and one TARGET of the opponent's seat.
    pub(super) fn encode_gift(&mut self, codes: &[u32]) -> Option<()> {
        self.cands.clear();
        for (i, &c) in codes.iter().enumerate() {
            let code = match decode(c) {
                Action::Choose { n: 0 } => pack(act::DECLINE, 0, 0, 0, 0),
                Action::Choose { n } if (1..=8).contains(&n) => {
                    pack(act::TARGET, 0, seat_ref(n as u8 - 1), 0, 0)
                }
                _ => {
                    self.stop_with(ExceptionClass::Unencodable, "non-seat in the gift ask");
                    return None;
                }
            };
            self.cands.push(Cand {
                code,
                native_idx: i as u16,
                native_code: c,
            });
        }
        Some(())
    }

    /// The card, face and printed cost of the cast frame `f` (CR 601.2a).
    pub(super) fn cast_face(&mut self, f: FrameRef) -> Option<(u16, u8, [u8; 8])> {
        let r = EmitStore::regions(self.g);
        let at = usize::from(f.at);
        let off = at + offset_of!(CastFrame, obj);
        let ob = r.frames.get(off..off + 4)?;
        let o = ObjRef::from_u32(u32::from_le_bytes([ob[0], ob[1], ob[2], ob[3]]));
        let sl = r.slots.get(usize::from(o.slot))?;
        let (card, face) = (sl.card, sl.face);
        let sp = self.book.spell(card, face)?;
        Some((card, face, sp.cost))
    }
}
