//! The follower's mana window (`--pay-follow`; D13, XPAY2b; design
//! `xpar-payment-design-1204.md` §4.3).
//!
//! When gaussian follows a leader, a mana window pays exactly what the
//! leader's `M` record says: the same sources, in the leader's order, making
//! the same mana, and it then has to reach the leader's locked cost (601.2f)
//! and leave the leader's pool. There is no greedy fallback here — a fallback
//! would bring back the noise this design removes — and every part it cannot
//! follow stops the game with `X follow …`, a real first difference.
//!
//! The window also computes gaussian's own canonical payment
//! (`canon_mana.rs`'s `compute_mana_plan`, without applying it) and counts
//! `pay_policy_diff` when its set of sources differs from the leader's. That
//! is the old G5 noise as a statistic of the run, never a difference.

use gx_core::control::cast::{convoke, delve};
use gx_core::control::{Decision, Outcome, StepError};
use gx_core::legal::operand::{Action, decode};
use gx_oracle::trace::ExceptionClass;
use gx_state::event::{EmitStore, mana as unit};
use gx_state::zone;
use gx_view::ce::part::Program;

use super::CanonSession;
use super::follow::{ability_yield, fits, left_window, pool_counts, pool_delta};
use super::follow_script::{
    Found, MAX_PAY_STEPS, STEP_EXILE, STEP_LIFE, STEP_MANA, STEP_SAC, STEP_TAP, STEP_UNKNOWN,
};
use super::offer::diff;

/// The mana types a pool group counts (CR 106.1), one count per type.
const TYPES: usize = unit::TYPES;

impl<P: Program> CanonSession<'_, P> {
    /// Stops the run with an `X follow` record (design §4.1) and leaves the
    /// posed decision unanswered: the driver's loop sees `stopped` and ends.
    pub(super) fn follow_stop(&mut self, d: Decision, detail: &str) -> Outcome {
        self.stop_with(ExceptionClass::Follow, detail);
        Outcome::Decision(d)
    }

    pub(super) fn handle_mana_window_follow(&mut self, d: Decision) -> Result<Outcome, StepError> {
        let mut buf = [0u32; 1024];
        let n = self.list_codes(&d, &mut buf);
        let codes = &buf[..n];
        if !self.follow.is_open(d.frame)
            && let Some(detail) = self.follow_open(&d, codes)
        {
            return Ok(self.follow_stop(d, &detail));
        }
        self.follow_take_step(d, codes)
    }

    /// Looks up the window's row and checks the three things the close of the
    /// window would otherwise only discover late: the record exists, its
    /// `purpose` is the same cast, and the locked cost is the leader's. Also
    /// counts the policy difference (design §4.3 steps 1, 2 and 5).
    fn follow_open(&mut self, d: &Decision, codes: &[u32]) -> Option<String> {
        let seat = d.seat;
        let game = self.game_idx();
        let k = self.k;
        let life = self.seat_life(seat);
        match self.follow.begin(game, d.frame, k, seat, life) {
            Found::None => return Some(no_script(self.follow.script_len())),
            Found::Purpose(p) => return Some(format!("script-mismatch p{p:016x}")),
            Found::Row(_) => {}
        }
        let ours = self.locked_pips(d);
        let theirs = self.follow.row().map(|r| r.cost);
        if ours != theirs {
            let ours = ours.map_or_else(|| "none".to_owned(), cost_text);
            let theirs = theirs.map_or_else(|| "none".to_owned(), cost_text);
            return Some(format!("cost {ours} vs {theirs}"));
        }
        self.follow_offer_diff(d, codes);
        self.follow_policy_diff(d, codes);
        None
    }

    /// XPAY5: compares the set of sources this window offers with the leader's,
    /// read off the record's `offer` trailer. A difference is a statistic and
    /// one `<trace>.offer.tsv` line, never an `X` (design §2 option (c), §6):
    /// which sources a window offers is the engines' policy surface, and the
    /// lane reports it for a week before it can become a class.
    fn follow_offer_diff(&mut self, d: &Decision, codes: &[u32]) {
        if self.follow.row().is_none_or(|r| r.offer.is_none()) {
            // A record from before the field existed: nothing to compare.
            return;
        }
        let mut ours = self.pay.take_offer_set();
        self.offer_fill(d, codes, &mut ours);
        let theirs = self.follow.row().and_then(|r| r.offer.as_deref());
        if theirs == Some(&ours[..]) {
            self.pay.put_offer_set(ours);
            return;
        }
        let theirs = theirs.map(<[_]>::to_vec).unwrap_or_default();
        let (only_leader, only_follower) = diff(&ours, &theirs);
        self.pay.put_offer_set(ours);
        let (game, k, seat) = (self.game_idx(), self.k, d.seat);
        self.follow
            .note_offer_diff(game, k, seat, &only_leader, &only_follower);
    }

    /// Counts `pay_policy_diff` when gaussian's own canonical payment set is
    /// not the leader's (design §4.3 step 5). A statistic: never an `X`.
    fn follow_policy_diff(&mut self, d: &Decision, codes: &[u32]) {
        self.mana_plan.clear();
        let script_n = {
            let mut refs = [0u16; MAX_PAY_STEPS];
            let n = self.follow.mana_refs(&mut refs);
            let plan_n = match self.compute_mana_plan(d, codes) {
                Ok(()) => {
                    // `store_mana_plan` sorts the plan's refs; the script's
                    // `mana_refs` are sorted the same way.
                    usize::from(self.mana_plan.len)
                }
                // No source is needed: the pool already pays, so the leader's
                // record has no mana step either.
                Err("empty") => 0,
                Err(_) => usize::MAX,
            };
            let mut mine = [0u16; MAX_PAY_STEPS];
            let sorted = plan_n != usize::MAX && plan_n <= MAX_PAY_STEPS;
            if sorted {
                mine[..plan_n].copy_from_slice(&self.mana_plan.refs[..plan_n]);
                mine[..plan_n].sort_unstable();
            }
            if sorted && plan_n == n && mine[..n] == refs[..n] {
                None
            } else {
                Some(n)
            }
        };
        self.mana_plan.clear();
        if script_n.is_some() {
            self.follow.bump_policy();
        }
    }

    /// Takes exactly one step of the script, or closes the window when every
    /// step has been taken (design §4.3 steps 3 and 4).
    fn follow_take_step(&mut self, d: Decision, codes: &[u32]) -> Result<Outcome, StepError> {
        loop {
            let Some(step) = self.follow.next_step() else {
                return self.follow_done(d, codes);
            };
            match step.kind {
                STEP_MANA => return self.follow_mana_step(d, codes, step.arg, step.mana),
                STEP_TAP | STEP_EXILE => {
                    let hit = if step.kind == STEP_TAP {
                        self.convoke_code(codes, step.arg)
                    } else {
                        codes
                            .iter()
                            .position(|&c| delve::is_code(c))
                            .map(|i| (i as u16, true))
                    };
                    if let Some((idx, open)) = hit {
                        if !open {
                            self.follow.advance();
                        }
                        let out = self.apply_native(&d, idx)?;
                        return Ok(self.follow_after_frame(d, d.frame, out));
                    }
                    self.follow.defer();
                }
                STEP_UNKNOWN => {
                    return Ok(self.follow_stop(d, "alt-cost unknown"));
                }
                // `~life`, `~exile`, `~sac`: the engine settles them outside the
                // window, so the close of the window checks their effect.
                _ => self.follow.defer(),
            }
        }
    }

    /// Applies the offered `Action::Mana` that makes the leader's `mana` (in
    /// the leader's order) from the source `aref`.
    fn follow_mana_step(
        &mut self,
        d: Decision,
        codes: &[u32],
        aref: u16,
        mana: [u8; TYPES],
    ) -> Result<Outcome, StepError> {
        let mut offered = false;
        let mut exact = None;
        // A source whose yield is not settled before its ability runs (a branch
        // or a loop over its `ADD_MANA`, which the leader's `M` record still
        // names by the pool gain it saw) is matched by the mana types its words
        // can add; a source with several such abilities needs that, or the
        // follower would activate the wrong one. Anything left is taken as the
        // last resort and the pool check below decides.
        let mut typed = None;
        let mut unsettled = None;
        let mut wanted = 0u8;
        for (t, &n) in mana.iter().enumerate() {
            if n > 0 {
                wanted |= 1 << t;
            }
        }
        for (i, &c) in codes.iter().enumerate() {
            let Action::Mana { slot, ability } = decode(c) else {
                continue;
            };
            if self.refs.ref_of(self.g, slot) != Some(aref) {
                continue;
            }
            offered = true;
            if exact.is_some() {
                continue;
            }
            match ability_yield(self.book, self.g, slot, ability) {
                Some(made) if made == mana => exact = Some((i as u16, slot, ability)),
                Some(_) => {}
                None => {
                    if unsettled.is_none() {
                        unsettled = Some((i as u16, slot, ability));
                    }
                    if typed.is_none() && self.ability_types(slot, ability) & wanted != 0 {
                        typed = Some((i as u16, slot, ability));
                    }
                }
            }
        }
        let pick = exact.or(typed).or(unsettled);
        let Some((idx, slot, ability)) = pick else {
            let detail = format!(
                "{} {aref:04x}",
                if offered { "wrong-mana" } else { "not-offered" }
            );
            return Ok(self.follow_stop(d, &detail));
        };
        let seat = d.seat;
        let before = gx_core::mana::pool(self.g, seat);
        self.follow.advance();
        let out = self.apply_native(&d, idx)?;
        let after = gx_core::mana::pool(self.g, seat);
        let seen = pool_delta(&before, &after);
        // The window usually comes back after the ability, and then the pool
        // difference is what the step made. When the same answer also paid the
        // cost, the difference has the payment in it: read the ability's own
        // words then, the way the leader's `M` record did.
        let made = if left_window(&out, d.frame) {
            match ability_yield(self.book, self.g, slot, ability) {
                Some(m) => Some(m).filter(|m| fits(m, &seen)),
                // The yield is not settled before the ability runs: the step
                // spent at most what the record says it made, and the pool the
                // window leaves is compared with the leader's below.
                None if seen.iter().zip(mana.iter()).all(|(&s, &m)| s <= m) => Some(mana),
                None => None,
            }
        } else {
            Some(seen)
        };
        if made != Some(mana) {
            let detail = format!("wrong-mana {aref:04x}");
            return Ok(self.follow_stop(d, &detail));
        }
        Ok(self.follow_after(d, out))
    }

    /// Every step has been taken: the window must still offer `DONE`, and a
    /// window that closed under the last step is right too. Either way the
    /// close checks the rest of the payment (design §4.3 step 4).
    fn follow_done(&mut self, d: Decision, codes: &[u32]) -> Result<Outcome, StepError> {
        let Some(i) = codes
            .iter()
            .position(|&c| matches!(decode(c), Action::Done))
        else {
            return Ok(self.follow_stop(d, "short"));
        };
        let out = self.apply_native(&d, i as u16)?;
        Ok(self.follow_after(d, out))
    }

    /// After a step: a window that closed with script steps left is
    /// `extra-step`; a window that closed on the last step is paid, so its
    /// pool and its parts are checked.
    fn follow_after(&mut self, d: Decision, out: Outcome) -> Outcome {
        let frame = d.frame;
        self.follow_after_frame(d, frame, out)
    }

    pub(super) fn follow_after_frame(&mut self, d: Decision, frame: u16, out: Outcome) -> Outcome {
        let in_pick = matches!(
            out,
            Outcome::Decision(ref n) if self.altpay_pick_kind(n).is_some_and(|k| k.1 == frame)
        );
        if in_pick || !left_window(&out, frame) {
            return out;
        }
        if self.follow.steps_left() {
            return self.follow_stop(d, "extra-step");
        }
        if let Some(detail) = self.follow_close(&d) {
            return self.follow_stop(d, &detail);
        }
        out
    }

    /// The close of the payment: the parts the window did not pose, then the
    /// pool the leader had left (design §4.3 step 4).
    fn follow_close(&mut self, d: &Decision) -> Option<String> {
        let detail = self.follow_parts(d);
        if detail.is_none() {
            let want = self.follow.row().map(|r| (r.free, r.held));
            if let Some((theirs_free, theirs_held)) = want {
                let pool = gx_core::mana::pool(self.g, d.seat);
                let (free, held) = pool_counts(&pool);
                let total = |a: &[u8; TYPES], b: &[u8; TYPES]| {
                    a.iter().chain(b.iter()).map(|&n| u32::from(n)).sum::<u32>()
                };
                if total(&free, &held) != total(&theirs_free, &theirs_held) {
                    self.follow.clear();
                    return Some("pool".to_owned());
                }
                if free != theirs_free || held != theirs_held {
                    self.follow.clear();
                    return Some("pool-mix".to_owned());
                }
            }
        }
        self.follow.clear();
        detail
    }

    /// The non-mana parts of the payment the window never posed (design §4.3
    /// step 4): a life payment must have cost that much life, a convoke tap
    /// must have tapped its permanent, and a delve exile a sacrifice must have
    /// moved its card. A part that is not there is an `alt-cost` difference.
    fn follow_parts(&mut self, d: &Decision) -> Option<String> {
        let mut steps = [None; MAX_PAY_STEPS];
        let mut n = 0usize;
        for s in self.follow.deferred() {
            if let Some(dst) = steps.get_mut(n) {
                *dst = Some(s);
                n += 1;
            }
        }
        for s in steps[..n].iter().flatten() {
            let ok = match s.kind {
                STEP_LIFE => self.seat_life(d.seat) == self.follow_life0() - i32::from(s.arg),
                STEP_TAP => self.slot_tapped(s.arg),
                STEP_SAC => self.ref_in_zone(s.arg, zone::graveyard(usize::from(d.seat))),
                _ => self.ref_in_zone(s.arg, zone::exile(usize::from(d.seat))),
            };
            if !ok {
                return Some(format!("alt-cost {:04x}", s.arg));
            }
        }
        None
    }

    /// The mana types ability `ability` of `slot` can add, as a bitmask, for a
    /// source whose yield is not settled before it runs (see `may_add`).
    fn ability_types(&mut self, slot: u16, ability: u8) -> u8 {
        let (card, face) = EmitStore::regions(self.g)
            .slots
            .get(usize::from(slot))
            .map_or((0, 0), |s| (s.card, s.face));
        self.book
            .ability(card, face, ability)
            .map_or(0, |ab| super::mana::may_add(&ab))
    }

    /// Whether the offered answers include `convoke::OPEN` (the `#3890` pick
    /// list, returning `(idx, true)`) or a legacy per-object convoke/improvise
    /// tap of `aref` (returning `(idx, false)`) (CR 702.51a, 702.126a).
    fn convoke_code(&mut self, codes: &[u32], aref: u16) -> Option<(u16, bool)> {
        if let Some(i) = codes.iter().position(|&c| convoke::is_code(c)) {
            return Some((i as u16, true));
        }
        for (i, &c) in codes.iter().enumerate() {
            let Action::Choose { n } = decode(c) else {
                continue;
            };
            let (slot, _) = convoke::decode(n);
            if slot != 0 && self.refs.ref_of(self.g, slot) == Some(aref) {
                return Some((i as u16, false));
            }
        }
        None
    }

    fn game_idx(&self) -> u32 {
        self.out.game_idx
    }

    fn seat_life(&mut self, seat: u8) -> i32 {
        EmitStore::regions(self.g)
            .seats
            .get(usize::from(seat))
            .map_or(0, |s| s.life)
    }

    fn follow_life0(&self) -> i32 {
        self.follow.life0()
    }

    fn slot_tapped(&mut self, aref: u16) -> bool {
        let Some(slot) = self.refs.slot_of(self.g, aref) else {
            return false;
        };
        EmitStore::regions(self.g)
            .slots
            .get(usize::from(slot))
            .is_some_and(|s| s.status & zone::status::TAPPED != 0)
    }

    fn ref_in_zone(&mut self, aref: u16, z: u8) -> bool {
        let Some(slot) = self.refs.slot_of(self.g, aref) else {
            return false;
        };
        let r = EmitStore::regions(self.g);
        zone::segment(r.order, r.zones, r.index, z).contains(&slot)
    }
}

/// The `no-script` detail: how many `M` records the script held.
fn no_script(len: usize) -> String {
    if len == 0 {
        "no-script (the trace has no M record)".to_owned()
    } else {
        format!("no-script (no M record for this window, {len} read)")
    }
}

/// A locked cost as the `M` record writes it, `GG/WUBRGC`.
fn cost_text(pips: [u8; 8]) -> String {
    let mut out = format!("{:02x}/", pips[7]);
    for &n in &pips[..TYPES] {
        out.push(char::from_digit(u32::from(n), 16).unwrap_or('?'));
    }
    out
}
