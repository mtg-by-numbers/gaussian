//! A priority root whose only move that is no mana ability is the pass: it has
//! one candidate whatever the base answers ([`sole`]), so there is nothing to
//! search and no world to deal. Kept in a child module of `select` so that
//! file stays under the line cap.

use gx_core::control::{Decision, DecisionKind};
use gx_core::legal::{class, class_of};
use gx_policy::Policy;
use gx_policy::seed::{self, tag};
use gx_state::event::EmitStore;
use gx_state::play::scratch::Scratch;

use super::{Outcome, Searcher};
use crate::clair::Sight;
use crate::determinise::{Dv, St};
use crate::sim::MAX_CANDIDATES;
use crate::sim::walk::{self, Parts};
use crate::sim::{Config, SEATS, SearchCtx};
use crate::tree::key::{Cands, candidates, sole};

impl<P: Policy + Clone> Searcher<'_, P> {
    /// The answer [`Searcher::run`] gives at a root it does not search
    /// because the pass is the only candidate, with no seat root and no world
    /// made: the base policy and the repeat guard read the position through
    /// the deciding seat's view, which shows the same at the live position and
    /// in any world dealt from it. `None` at any other root (and for a
    /// clairvoyant sight, whose policy sees past the view): `run` it.
    pub fn answer_sole(
        &mut self,
        (g, d, x): (&mut St, &mut Dv, &mut Scratch),
        dec: &Decision,
        codes: &[u32],
        cx: &SearchCtx,
        cfg: &Config,
    ) -> Option<Outcome> {
        let seat = usize::from(dec.answerer);
        let pass = sole(codes).and_then(|i| codes.get(usize::from(i)));
        if dec.kind != DecisionKind::Priority
            || codes.len() <= 1
            || seat >= SEATS
            || cfg.cand_random
            || self.redeal.sight() != Sight::Masked
            || self.oracle.is_some()
            || pass.is_none_or(|&c| class_of(c) != class::PASS)
        {
            return None;
        }
        let seed0 = seed::stream(cx.seed, tag::SIMULATION, 0);
        let pol = &mut self.pols[seat];
        pol.fork_from(&self.pol);
        pol.reset(seed0, dec.answerer);
        let pcx = super::PolCtx {
            seed: seed0,
            seat: dec.answerer,
            ordinal: 0,
            turn: EmitStore::regions(g).turn_plan.turn_no,
        };
        let mut parts = Parts { g, d, x };
        let mut base = walk::ask_parts(parts.lend(), self.program, pol, dec, codes, &pcx);
        self.root_seen = None;
        if self.guard {
            let hist = &mut self.repeat[seat];
            if let Some(rk) = walk::RootKey::observe_in(parts.lend(), self.program, hist, dec) {
                base = rk.lead(hist, codes, base);
                rk.record(hist, codes, base);
                self.root_seen = Some(rk);
            }
        }
        // The one candidate `run` would list, with the counters it keeps: the
        // pass has the same key in the live position as in a world.
        let cap = usize::from(cfg.candidates.clamp(1, MAX_CANDIDATES as u8));
        let rc = candidates(
            &*parts.g,
            dec,
            dec.answerer,
            codes,
            base,
            cap,
            cfg.edge_state,
        );
        let mut out = Outcome {
            base,
            choice: base,
            ..Outcome::default()
        };
        note_cands(&mut out, &rc);
        Some(out)
    }
}

/// What a root's candidate list `rc` leaves in the outcome: the keys it left
/// out or raw-keyed, how many candidates, their keys and codes, the variant.
pub(super) fn note_cands(out: &mut Outcome, rc: &Cands) {
    out.raw_keyed += u32::from(rc.raw);
    out.cut += u32::from(rc.cut);
    out.root_n = rc.n;
    let slots = out.root_keys.iter_mut().zip(out.root_codes.iter_mut());
    for ((k, code), c) in slots.zip(rc.as_slice()) {
        (*k, *code) = (c.key, c.code);
    }
    out.variant = rc.c[0].variant;
}
