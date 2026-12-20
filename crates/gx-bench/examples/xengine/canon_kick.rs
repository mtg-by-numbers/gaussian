//! The kicker as part of the cast option, for `CanonSession` (CR 601.2b,
//! 702.33a).
//!
//! gorge lists "cast with kicker" as a cast option of its own; gaussian picks
//! the spell and then asks YES / NO to pay the kicker. The contract is gorge's
//! shape (`gx_oracle::canon::FLAG_KICKED`): a kicked cast is a second `CAST`
//! code, the plain code with the kicked bit, listed only where gaussian would
//! offer YES, and choosing it answers the kicker ask without posing it.
//!
//! Whether YES is offered is the engine's own rule (the kicker's mana beside
//! the cast's total, a sacrifice leg's permanents, a kicked-only target), so
//! # Gate
//!
//! The listing is on unless `XENGINE_KICKED_CASTS` is `0` or `off`. gorge's own
//! one-click payment planner plans only the plain cast, an alternate face and a
//! may-play or flashback cast (the additional-cost families, kicked among them,
//! "stay with the manual walk"), so the gorge follower plans the kicked cast
//! itself: its overlay offers each kicked cast the potential-cast walk prices as
//! a payment action of its own (`canon_kick.go`, same env switch). Off, a kicker
//! ask is answered "no" and no kicked code is listed, the stopgap both sides
//! agree on.
//!
//! A kicked cast is listed only for a cast from a hand (`cast_from_hand`): the follower
//! prices the kicked mode of a hand card alone, and its may-play and flashback modes carry no
//! kicker, so a cast from exile or a graveyard has no kicked twin.
//!
//! The listing asks the engine: it forks the store, begins the cast there and
//! reads the kicker ask it poses. The live game is not touched.

use std::mem::offset_of;

use gx_bench::transition::n4::{Dv, St};
use gx_core::control::{
    Ctx, Decision, Env, FrameKind, Outcome, StepError, Topic, apply, cast, frame_at,
};
use gx_core::legal::operand::{Action, decode};
use gx_core::legal::{self};
use gx_oracle::canon::{FLAG_KICKED, act, unpack};
use gx_state::event::EmitStore;
use gx_state::fork::n4 as fork;
use gx_state::journal::{Full, NoJournal};
use gx_state::scratch::n4::Scratch;
use gx_state::store::d05_cast_resolve::CastFrame;
use gx_view::ce::part::Program;

use super::{Cand, CanonSession};
use crate::canon_chance::ChanceLog;
use crate::canon_state::CountingRng;

/// A second store the listing probes a cast in.
pub(super) struct Probe {
    pub(super) g: Box<St>,
    pub(super) d: Box<Dv>,
    pub(super) x: Box<Scratch>,
}

/// The kicker fold's state.
#[derive(Default)]
pub(super) struct KickState {
    /// List the kicked casts (on unless `XENGINE_KICKED_CASTS` is `0` or `off`; see
    /// the module comment, "Gate"). Off, a kicker ask is answered "no" and nothing is listed.
    pub(super) on: bool,
    probe: Option<Box<Probe>>,
    /// The cast the leader just chose is the kicked one: answer the kicker ask YES.
    pub(super) cast: bool,
}

impl KickState {
    /// The state a game starts with: the listing on unless `XENGINE_KICKED_CASTS` is `0` or `off`.
    pub(super) fn from_env() -> Self {
        Self {
            on: !matches!(
                std::env::var("XENGINE_KICKED_CASTS").as_deref(),
                Ok("0" | "off")
            ),
            ..Self::default()
        }
    }
}

/// What `codes` is, when it is a single kicker's YES / NO ask of `d` (a cast
/// frame's first announce part, CR 601.2b): `Some(whether YES is offered)`.
pub(super) fn ask_shape(g: &mut St, d: &Decision, codes: &[u32]) -> Option<(bool, bool)> {
    if d.topic != Topic::Announce || codes.is_empty() || codes.len() > 2 {
        return None;
    }
    let r = EmitStore::regions(g);
    let f = frame_at(r.frames, r.control.used, d.frame)?;
    if f.kind != FrameKind::Cast || f.pc == cast::stage::DIVIDE {
        return None;
    }
    let part = *r
        .frames
        .get(usize::from(f.at) + offset_of!(CastFrame, part))?;
    let n_of = |c: u32| match decode(c) {
        Action::Choose { n } if n <= 1 => Some(n != 0),
        _ => None,
    };
    let no = codes.iter().any(|&c| n_of(c) == Some(false));
    let yes = codes.iter().any(|&c| n_of(c) == Some(true));
    (part == 0 && (no || yes) && codes.iter().all(|&c| n_of(c).is_some())).then_some((no, yes))
}

impl<P: Program> CanonSession<'_, P> {
    /// Adds the kicked casts to the priority candidates in `self.cands`: one
    /// beside each plain cast of a face with exactly one kicker whose kicker
    /// ask the engine would offer YES in.
    pub(super) fn add_kicked_casts(&mut self, d: &Decision) {
        if !self.kick.on || !self.book.has_casting() {
            return;
        }
        for i in 0..self.cands.len() {
            let c = self.cands[i];
            let u = unpack(c.code);
            if u.act != act::CAST || u.x != 0 {
                continue;
            }
            let Action::Cast { slot, face, .. } = decode(c.native_code) else {
                continue;
            };
            if self.cast_from_hand(slot) && self.single_kicker(slot, face) {
                match self.kick_ask_shape(d, c.native_idx) {
                    Some((true, true)) => self.cands.push(Cand {
                        code: c.code | u64::from(FLAG_KICKED),
                        ..c
                    }),
                    Some((false, true)) => self.cands[i].code |= u64::from(FLAG_KICKED),
                    _ => {}
                }
            }
        }
    }

    /// Whether the card in `slot` is in a hand. A kicked cast is listed only for a cast from
    /// a hand: the follower's mode is one string, so a cast from exile or a graveyard under a
    /// permission (a may-play, a flashback) has no kicked twin there, though the engine would
    /// offer the kicker (CR 601.2b, 702.33a allow it from any zone).
    pub(super) fn cast_from_hand(&mut self, slot: u16) -> bool {
        let r = EmitStore::regions(self.g);
        r.slots
            .get(usize::from(slot))
            .is_some_and(|s| gx_state::zone::kind(s.zone, r.n) == gx_state::zone::ZoneKind::Hand)
    }

    /// Whether the face has one kicker record and no multikicker.
    pub(super) fn single_kicker(&mut self, slot: u16, face: u8) -> bool {
        let card = EmitStore::regions(self.g)
            .slots
            .get(usize::from(slot))
            .map_or(0, |s| s.card);
        let mut kicks = self.book.casting(card, face).iter().filter(|c| c.is_kick());
        matches!((kicks.next(), kicks.next()), (Some(k), None) if k.kicker())
    }

    /// Forks the live store into the reusable probe buffer, applies `d`'s
    /// native option `idx` there, and passes the result to `inspect` without
    /// touching the live game.
    pub(super) fn probe_apply<R>(
        &mut self,
        d: &Decision,
        idx: u16,
        inspect: impl FnOnce(&mut Probe, &P, &mut CountingRng, Result<Outcome, StepError>) -> R,
    ) -> R {
        let mut p = self.kick.probe.take().unwrap_or_else(|| {
            Box::new(Probe {
                g: Box::new(St::EMPTY),
                d: Box::new(Dv::ZERO),
                x: Box::new(Scratch::ZERO),
            })
        });
        fork::fork(self.g, self.d, &mut p.g, &mut p.d);
        *p.x = *self.x;
        let mut rng = CountingRng::new(0);
        let out = probe_step(&mut p, self.book, &mut rng, d, idx);
        let res = inspect(&mut p, self.book, &mut rng, out);
        self.kick.probe = Some(p);
        res
    }

    /// Whether beginning the cast of `d`'s option `idx` poses a kicker ask
    /// that lists YES (the engine's own affordability rule).
    pub(super) fn kick_ask_shape(&mut self, d: &Decision, idx: u16) -> Option<(bool, bool)> {
        self.probe_apply(d, idx, |p, book, rng, out| match out {
            Ok(Outcome::Decision(d2)) => {
                let mut buf = [0u32; 1024];
                let n = probe_codes(p, book, rng, &d2, &mut buf);
                ask_shape(&mut p.g, &d2, &buf[..n])
            }
            _ => None,
        })
    }

    #[cfg(test)]
    pub(super) fn kick_offered(&mut self, d: &Decision, idx: u16) -> bool {
        matches!(self.kick_ask_shape(d, idx), Some((_, true)))
    }
}

/// Applies option `idx` of `d` on the probe store.
pub(super) fn probe_step<P: Program>(
    p: &mut Probe,
    book: &P,
    rng: &mut CountingRng,
    d: &Decision,
    idx: u16,
) -> Result<Outcome, StepError> {
    let mut log = ChanceLog::default();
    let mut env = Env::new(rng, book, &mut *p.x);
    apply::<Full, ChanceLog, St, CountingRng>(&mut p.g, &mut p.d, &mut log, &mut env, d.tag, idx)
}

/// The codes the probe store lists for `d` (the live `list_codes`, on the probe).
pub(super) fn probe_codes<P: Program>(
    p: &mut Probe,
    book: &P,
    rng: &mut CountingRng,
    d: &Decision,
    out: &mut [u32; 1024],
) -> usize {
    if let Some(codes) = legal::posed(&*p.x, &*p.g, d)
        && let Some(dst) = out.get_mut(..codes.len())
    {
        dst.copy_from_slice(codes);
        return codes.len();
    }
    let mut env = Env::new(rng, book, &mut *p.x);
    let mut log = ();
    let mut cx = Ctx::<NoJournal, (), St, CountingRng>::new(&mut p.g, &mut p.d, &mut log, &mut env);
    let Some(f) = cx.frame(d.frame) else { return 0 };
    let n = usize::from(d.count).min(out.len());
    let mut sink = legal::Sink::all(&mut out[..n]);
    legal::enumerate(&mut cx, f, d.kind, &mut sink);
    n
}
