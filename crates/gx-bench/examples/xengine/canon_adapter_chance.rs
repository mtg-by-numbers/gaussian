//! The leader's chance check (`CanonSession::check_chance`): post-deal
//! shuffles become `R` records for the follower (`crate::canon_chance`), or
//! take the partner's order when gaussian follows one
//! (`crate::canon_shuffle_follow`), and so do random bottom orders, while
//! random discards and coin flips are followed inside the step
//! (`canon_chance_step.rs`); any other random result excludes the game.

use gx_bench::transition::n4::St;
use gx_core::control::{Ctx, Decision, Env, control_generation};
use gx_core::legal;
use gx_oracle::canon::REF_NONE;
use gx_oracle::trace::ExceptionClass;
use gx_state::event::emit::set_decision;
use gx_state::event::{EmitStore, Event, EventKind, SourceFlag, emit};
use gx_state::journal::NoJournal;
use gx_state::zone;
use gx_view::ce::part::Program;

use super::CanonSession;
use crate::canon_chance::{BottomRec, ShuffleRec, r_bottom_line, r_line};
use crate::canon_shuffle_follow::{Supplied, bottom_order, partner_library, tokens_below};
use crate::canon_state::CountingRng;

/// The largest library of which the partner writes every change whole (its
/// glue's constant of the same name).
const SMALL_LIBRARY: usize = 12;

impl<P: Program> CanonSession<'_, P> {
    /// Every seat's library slots, top first.
    pub(super) fn library_slots(&mut self) -> Vec<Vec<u16>> {
        let r = EmitStore::regions(self.g);
        (0..r.n)
            .map(|s| zone::segment(r.order, r.zones, r.index, zone::library(s)).to_vec())
            .collect()
    }

    /// The shuffles of `rec`'s library since the last check, the last of them
    /// `rec`, under the partner's records for them (`lines`, from `--shuffles`;
    /// `crate::canon_shuffle_follow`): re-orders the library with a `Tape`
    /// shuffle row into the one the partner ended with, and takes the partner's
    /// refs for its positions. `first` is the library as the first of the
    /// shuffles found it, `libs` the store's now; `sound` says the log followed
    /// every move in between. Leaves the order the library ends in in `rec`.
    /// Records that do not fit keep gaussian's draw and exclude the game.
    fn follow_shuffle(
        &mut self,
        rec: &mut ShuffleRec,
        lines: &[Supplied],
        first: Option<&[u16]>,
        libs: &[Vec<u16>],
        sound: bool,
    ) -> bool {
        let done = sound && self.apply_partner(rec, lines, first, libs).is_some();
        if !done && !self.chance_noted {
            self.chance_noted = true;
            let msg = "random result after the deal (a followed shuffle does not fit the library)";
            self.out.exception(self.k, ExceptionClass::Chance, msg);
        }
        done
    }

    fn apply_partner(
        &mut self,
        rec: &mut ShuffleRec,
        lines: &[Supplied],
        first: Option<&[u16]>,
        libs: &[Vec<u16>],
    ) -> Option<()> {
        let slots = libs.get(usize::from(rec.seat))?;
        let stood: Vec<u16> = slots
            .iter()
            .map(|&s| self.out.chance.origins.of(s))
            .collect();
        // By the slot each card was dealt to or last named for: the card may
        // have left that slot for one a token stood in.
        let name = |s: u16| Some((self.refs.dealt_ref(s)?, s));
        let named: Vec<(u16, u16)> = stood.iter().copied().filter_map(name).collect();
        let (mut want, labels) = partner_library(lines, &named, first)?;
        // A token that has not ceased to exist yet (CR 111.7, 704.5d) is in no library of the partner.
        tokens_below(&mut want, &stood, |s| self.refs.dealt_ref(s).is_none());
        let c = self.out.chance.origins.correction(slots, &want)?;
        if let Some(mut labels) = labels {
            // A token shuffled in has ceased to exist (CR 111.7, 704.5d), and
            // the slot it ended in is empty: its ref goes to the token's own.
            let r = EmitStore::regions(self.g);
            let ended = |s: &&u16| {
                !slots.contains(s) && r.slots.get(usize::from(**s)).is_some_and(|o| o.card == 0)
            };
            let was = rec.before.iter().flatten().filter(ended);
            let all: Vec<u16> = slots.iter().chain(was).copied().collect();
            labels.resize(all.len(), REF_NONE);
            if !self.refs.relabel(&all, &labels) {
                return None;
            }
        }
        let ev = Event::shuffle(0, rec.seat, 0, SourceFlag::Tape);
        emit::<NoJournal, (), St>(self.g, self.d, &mut (), &ev, &c).ok()?;
        let before = rec.before.as_ref()?;
        let order = c
            .iter()
            .map(|&i| before.iter().position(|&b| b == slots[usize::from(i)]))
            .map(|i| i.map(|i| rec.order[i]))
            .collect::<Option<Vec<u16>>>();
        if let Some(order) = order.filter(|o| o.len() == rec.order.len()) {
            rec.order.copy_from_slice(&order);
        }
        Some(())
    }

    /// Puts the cards of `rec`, at the bottom of its seat's library in a random
    /// order, in the order the partner's record gives them (CR 401.4), if it has
    /// one; else gaussian's draw stands. A card keeps its ref.
    pub(super) fn follow_bottom(&mut self, rec: &BottomRec) -> Option<()> {
        self.out.chance.follow.as_ref()?;
        let slots = self.library_slots().get(usize::from(rec.seat))?.clone();
        let library: Vec<u16> = slots
            .iter()
            .map(|&s| self.refs.ref_of(self.g, s))
            .collect::<Option<_>>()?;
        let top = slots.len().checked_sub(rec.order.len())?;
        // Only the last thing that moved this bottom can still be re-ordered.
        if slots[top..] != rec.order[..] {
            return None;
        }
        let lay = rec.before.iter().map(|&s| self.refs.ref_of(self.g, s));
        let lay = lay.collect::<Option<Vec<u16>>>()?;
        let follow = self.out.chance.follow.as_ref()?;
        let c = match follow.bottom(rec.seat, self.k, &lay) {
            Some(theirs) => bottom_order(&library, &theirs)?,
            // All of a small library, and no record: the partner's lies as before.
            None if top == 0 && slots.len() <= SMALL_LIBRARY => {
                let was = |s: &u16| slots.iter().position(|x| x == s);
                let same = rec.before.iter().map(|s| u16::try_from(was(s)?).ok());
                same.collect::<Option<Vec<u16>>>()?
            }
            None => return None,
        };
        let ev = Event::shuffle(0, rec.seat, 0, SourceFlag::Tape);
        emit::<NoJournal, (), St>(self.g, self.d, &mut (), &ev, &c).ok()?;
        // The row moves the cards between the slots, so the refs go with them.
        let named: Vec<u16> = c.iter().map(|&i| library[usize::from(i)]).collect();
        self.refs.relabel(&slots, &named).then_some(())
    }

    /// Writes the shuffles since the last call as `R` records and excludes
    /// the game on any random result they do not explain: a non-shuffle
    /// `Chance` row, or a draw from the chance source that no shuffle row
    /// accounts for (CR 701.24a: a shuffle's order is shared, the rest is not).
    /// `true` when a library now lies in the partner's order: what the pending
    /// decision lists may have changed with it ([`Self::pose_again`]).
    pub(super) fn check_chance(&mut self) -> bool {
        let mut reordered = false;
        // A shuffle staged under an open mark may still roll back.
        if self.out.chance.share && EmitStore::regions(self.g).mb.open_marks() == 0 {
            let mut recs = self.out.chance.take_shuffles();
            let libs = self.library_slots();
            // The followed moves must end where the store is, or the
            // pre-shuffle orders they gave are not to be trusted.
            let sound = self.out.chance.followed() == libs.as_slice();
            let mut lines: Vec<(u8, Supplied)> = Vec::new();
            let mut first: Vec<(u8, Option<Vec<u16>>)> = Vec::new();
            for i in 0..recs.len() {
                let mut rec = std::mem::take(&mut recs[i]);
                let refs = rec.before.as_ref().filter(|_| sound).and_then(|slots| {
                    slots
                        .iter()
                        .map(|&s| self.refs.dealt_ref(s))
                        .collect::<Option<Vec<u16>>>()
                });
                let settled = &mut self.out.chance.settled;
                if let Some(i) = settled.iter().position(|t| t.0 == rec.seat) {
                    // The step itself took the partner's order.
                    let (_, line) = settled.remove(i);
                    self.out.pay_line(&line);
                    continue;
                }
                let follow = self.out.chance.follow.as_mut();
                let line = follow.and_then(|f| f.take(rec.seat, self.k));
                lines.extend(line.map(|l| (rec.seat, l)));
                if !first.iter().any(|f| f.0 == rec.seat) {
                    first.push((rec.seat, rec.before.clone()));
                }
                // Only the order the step ends with is shared: at the seat's last shuffle.
                let last = !recs[i + 1..].iter().any(|r| r.seat == rec.seat);
                if last && lines.iter().any(|l| l.0 == rec.seat) {
                    let of_seat = |l: &(u8, Supplied)| (l.0 == rec.seat).then(|| l.1.clone());
                    let theirs: Vec<Supplied> = lines.iter().filter_map(of_seat).collect();
                    let found = first.iter().find(|f| f.0 == rec.seat);
                    let found = found.and_then(|f| f.1.as_deref());
                    reordered |= self.follow_shuffle(&mut rec, &theirs, found, &libs, sound);
                }
                let line = r_line(self.out.game_idx, self.k, &rec, refs.as_deref());
                self.out.pay_line(&line);
                self.out.chance.recycle_order(rec.order);
            }
            let mut unnamed = false;
            for rec in self.out.chance.take_bottoms() {
                reordered |= self.follow_bottom(&rec).is_some();
                let refs = rec
                    .before
                    .iter()
                    .map(|&s| self.refs.ref_of(self.g, s))
                    .collect::<Option<Vec<u16>>>();
                match refs.and_then(|r| r_bottom_line(self.out.game_idx, self.k, &rec, &r)) {
                    Some(line) => self.out.pay_line(&line),
                    None => unnamed = true,
                }
            }
            self.out.chance.set_baseline(libs);
            if unnamed && !self.chance_noted {
                self.chance_noted = true;
                let msg = "random result after the deal (a bottom order's cards have no ref)";
                self.out.exception(self.k, ExceptionClass::Chance, msg);
            }
        }
        if self.chance_noted {
            return reordered;
        }
        let why = self.unshared_result();
        if let Some(why) = why {
            self.chance_noted = true;
            let msg = format!(
                "random result after the deal ({why}; draws={}, shuffles={})",
                self.rng.draws,
                self.out.chance.shuffles()
            );
            self.out.exception(self.k, ExceptionClass::Chance, &msg);
        }
        reordered
    }

    /// Why the game's random results so far are not all shared, if they are not.
    fn unshared_result(&mut self) -> Option<&'static str> {
        let cur_rng = EmitStore::regions(self.g).header.rng;
        // A pick among one card moves the generator and is no random result: the
        // state after it is the one a later move with no row is seen against. One
        // under an open mark may still roll back, so it waits.
        let picked_one = self.out.chance.picked_one();
        if picked_one && self.out.chance.share && EmitStore::regions(self.g).mb.open_marks() == 0 {
            self.rng_seen = cur_rng;
            self.out.chance.forget_ones();
        }
        if !self.out.chance.share {
            // Shuffles are not shared: any random result excludes the game.
            (self.rng.draws > 0 || cur_rng != self.rng_seen).then_some("shuffles not shared")
        } else if self.out.chance.chances() > 0 {
            Some("non-shuffle random result")
        } else if self.rng.draws > self.out.chance.explained() + self.out.chance.one_draws {
            Some("random draw not explained by a shuffle")
        } else if self.out.chance.explained() == 0 && !picked_one && cur_rng != self.rng_seen {
            Some("random state moved with no shuffle")
        } else {
            None
        }
    }

    /// The pending decision `d` as it is after a library took the partner's
    /// order. The engine fills a decision's list as it poses it, so a list that
    /// reads a library (a permission to cast its top card, CR 601.3b) is from
    /// the order before; one that differs now is posed again. So is one whose
    /// tag the shuffle's own row made stale, as it does in mid-resolution
    /// (a card revealed after its library was shuffled, CR 701.24a).
    pub(super) fn pose_again(&mut self, d: Decision) -> Decision {
        let (mut old, mut new) = ([0u32; legal::LIST], [0u32; legal::LIST]);
        let n = self.list_codes(&d, &mut old);
        let mut env = Env::new(&mut self.rng, self.book, &mut *self.x);
        let mut log = ();
        let mut cx = Ctx::<NoJournal, (), St, CountingRng>::new(self.g, self.d, &mut log, &mut env);
        let Some(f) = cx.frame(d.frame) else { return d };
        let mut sink = legal::Sink::all(&mut new);
        legal::enumerate(&mut cx, f, d.kind, &mut sink);
        let m = sink.count() as usize;
        let Ok(count) = u16::try_from(m) else {
            return d;
        };
        let live = control_generation(cx.d) == d.tag;
        if m > new.len() || (live && old[..n] == new[..m]) {
            return d;
        }
        let (a, b) = set_decision(d.seat, d.answerer, d.kind as u8, 0, d.frame, count);
        let ev = Event::new(EventKind::SetDecision, 0).with_a(a).with_b(b);
        legal::clear_tag(cx.env.legal_tag);
        match cx.emit_with(&ev, &[]).and_then(|_| cx.decision()) {
            Ok(Some(d)) => d,
            _ => d,
        }
    }
}
