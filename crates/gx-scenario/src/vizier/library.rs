//! `gx-scenario::vizier::library`: cards put back into a library one answer
//! at a time. The engine asks for one card per decision and moves the cards in
//! that order, so the last card named ends outermost and the one left over
//! goes first. The suite names the cards from the outer end inwards, the
//! left-over card innermost (CR 401.4, 401.2): the adapter collects the
//! answers of one loop and gives them to the engine turned round. For the
//! bottom some of its cases name them the other way round, for the same text;
//! those stay different.

use super::Driver;
use crate::dsl::{Arg, Verb};
use crate::run::Refusal as RunRefusal;
use gx_oracle::vizier::Refusal;
use gx_oracle::vizier::case::{Act, PickList, Target};
use gx_state::event::EventKind;
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

/// What a [`Driver`] keeps between the answers of a library ordering.
#[derive(Debug, Default)]
pub(super) struct State {
    /// Single-card answers of a loop collected so far.
    pub(super) order_loop: Option<Loop>,
    /// A game that is being driven to find out where an answer leads: it
    /// asks nothing of its own.
    pub(super) probing: bool,
    /// The answers of [`Driver::stays_in_library`], shared by a game and every fresh one driven from it.
    stays: Stays,
    /// The answers of [`Driver::goes_on_top`], shared the same way.
    tops: Stays,
    /// The answers of [`Driver::go_together`], shared the same way.
    loops: Stays,
}

/// The action, the seat and the whole game state a question was asked in.
type Asked = (usize, usize, Vec<u8>);

type Stays = Rc<RefCell<BTreeMap<Asked, bool>>>;

/// A loop of single-card answers that is being collected.
#[derive(Debug)]
pub(super) struct Loop {
    /// The seat that answers.
    by: usize,
    /// The slots the loop offered.
    offered: Vec<usize>,
    /// The slots named so far, outermost first.
    named: Vec<usize>,
    /// How many answers the suite gives: one less than the cards offered, or
    /// one for each.
    want: usize,
}

impl Driver<'_> {
    /// An answer naming one card at a library ordering decision: `true` when
    /// it was taken (collected, or sent with its loop).
    pub(super) fn library_order_answer(
        &mut self,
        by: usize,
        value: &Target,
    ) -> Result<bool, Refusal> {
        let Some(slot) = self
            .object_slots(std::slice::from_ref(value))
            .first()
            .copied()
        else {
            return Ok(false);
        };
        if self.library.order_loop.is_none() && !self.start_order_loop(by, slot)? {
            return Ok(false);
        }
        let Some(open) = self.library.order_loop.as_mut() else {
            return Ok(false);
        };
        if open.by != by || !open.offered.contains(&slot) || open.named.contains(&slot) {
            self.library.order_loop = None;
            return Ok(false);
        }
        open.named.push(slot);
        if open.named.len() < open.want {
            return Ok(true);
        }
        let done = self.library.order_loop.take().unwrap_or(Loop {
            by,
            offered: Vec::new(),
            named: Vec::new(),
            want: 0,
        });
        self.send_order_loop(&done)?;
        Ok(true)
    }

    /// Opens a loop when the pending decision is a `min = max = 1` library
    /// pick over cards of which the case names all, or all but one, one by one.
    fn start_order_loop(&mut self, by: usize, first: usize) -> Result<bool, Refusal> {
        let Some(p) = self.pending_choice()? else {
            return Ok(false);
        };
        let offered: Vec<usize> = p.choices.iter().map(|&c| c as usize).collect();
        if p.topic != "library"
            || p.required != 1
            || p.done
            || p.mode
            || offered.len() < 2
            || !offered.contains(&first)
        {
            return Ok(false);
        }
        if self.eng.scry_loop_pending().map_err(|e| match e {
            RunRefusal::NotImpl(m) => Refusal::unsupported("engine:not-impl", m),
            RunRefusal::Refused(m) => Refusal::fault(format!("reading the game: {m}")),
        })? {
            return Ok(false);
        }
        let mut named = vec![first];
        let later = self.case.actions.get(self.at + 1..).unwrap_or(&[]);
        for a in later {
            let one = match a {
                Act::Checkpoint | Act::AssertReplay => continue,
                Act::Choose { by: b, value, .. } if *b == by => value,
                _ => break,
            };
            let Some(&s) = self
                .target_slots(std::slice::from_ref(one))
                .as_deref()
                .and_then(|s| s.first())
            else {
                break;
            };
            if !offered.contains(&s) || named.contains(&s) {
                break;
            }
            named.push(s);
        }
        let want = named.len();
        if want + 1 < offered.len() || !self.stays_in_library(by) {
            return Ok(false);
        }
        self.library.order_loop = Some(Loop {
            by,
            offered,
            named: Vec::new(),
            want,
        });
        Ok(true)
    }

    /// Whether the cards of `l` end next to each other in one library, answered as they are named.
    fn go_together(&mut self, l: &Loop) -> bool {
        let Ok(state) = self.blob() else {
            return self.probe_together(l);
        };
        let key = (self.at, l.by, state);
        let known = self.library.loops.borrow().get(&key).copied();
        known.unwrap_or_else(|| {
            let one = self.probe_together(l);
            self.library.loops.borrow_mut().insert(key, one);
            one
        })
    }

    #[cold]
    #[inline(never)]
    fn probe_together(&self, l: &Loop) -> bool {
        let Some(mut probe) = self.replayed() else {
            return true;
        };
        let last = l.offered.len() - 1;
        for &s in l.named.iter().take(last) {
            let arg = vec![Arg::Int(s as i64)];
            if probe.apply(l.by, Verb::Choose, arg).is_err() {
                return true;
            }
        }
        let Ok(read) = probe.read() else {
            return true;
        };
        let mut libraries = read
            .zones
            .iter()
            .filter(|z| z.0 == crate::dsl::Zone::Library);
        libraries.any(|(_, _, os)| {
            os.windows(l.offered.len())
                .any(|w| w.iter().all(|o| l.offered.contains(&o.slot)))
        })
    }

    /// Gives the engine the loop's answers: the card left over, then the
    /// named ones from the innermost out; the outermost is placed alone.
    fn send_order_loop(&mut self, l: &Loop) -> Result<(), Refusal> {
        let left = l.offered.iter().find(|s| !l.named.contains(s)).copied();
        let last = l.offered.len() - 1;
        // Picks that send the cards to several places are no order and are said as they are asked.
        let order: Vec<usize> = if self.go_together(l) {
            left.into_iter()
                .chain(l.named.iter().skip(1).rev().copied())
                .collect()
        } else {
            l.named.iter().copied().take(last).collect()
        };
        for slot in order {
            self.apply(l.by, Verb::Choose, vec![Arg::Int(slot as i64)])?;
        }
        self.note_explicit_slots(&l.named);
        Ok(())
    }
}

impl Driver<'_> {
    /// Whether the single answer at this action leaves its card in the
    /// library: a pick that takes a card away (a search, a look that keeps
    /// one) looks like the first answer of a loop, and the loop it may
    /// precede is a decision of its own. A fresh game is driven to this
    /// action and answers it as it stands.
    ///
    /// A fresh game passes the earlier actions of this one, so without the
    /// kept answers it would ask again at each of them and drive a game for
    /// each: the number of games would double with every such answer.
    #[cold]
    #[inline(never)]
    fn stays_in_library(&mut self, by: usize) -> bool {
        let Ok(state) = self.blob() else {
            return self.probe_stays(by);
        };
        let key = (self.at, by, state);
        let known = self.library.stays.borrow().get(&key).copied();
        known.unwrap_or_else(|| {
            let stays = self.probe_stays(by);
            self.library.stays.borrow_mut().insert(key, stays);
            stays
        })
    }

    fn probe_stays(&mut self, by: usize) -> bool {
        let value = match self.case.actions.get(self.at) {
            Some(Act::Choose { value, .. }) => value,
            Some(Act::ChooseOrdered {
                picks: PickList::Targets(ts),
                ..
            }) if !ts.is_empty() => &ts[0],
            _ => return false,
        };
        let Some(mut probe) = self.replayed() else {
            return false;
        };
        let Ok(v) = probe.target(value) else {
            return false;
        };
        let shuffles = probe.eng.events(EventKind::Shuffle);
        let moves = probe.eng.events(EventKind::ZoneMove);
        if probe.apply(by, Verb::Choose, vec![v]).is_err()
            // A search shuffles after its pick (CR 701.23a), an order does not.
            || probe.eng.events(EventKind::Shuffle) != shuffles
            // Nor does a card that is kept in mind while the next player searches go anywhere yet.
            || probe.eng.events(EventKind::ZoneMove) == moves
        {
            return false;
        }
        let Ok(read) = probe.read() else {
            return false;
        };
        let Target::Object(alias) = value else {
            return false;
        };
        let Some(h) = probe.handles.get(alias.as_str()).cloned() else {
            return false;
        };
        read.zones.iter().any(|(z, _, os)| {
            *z == crate::dsl::Zone::Library && os.iter().any(|o| o.handles.contains(&h))
        })
    }
}

impl Driver<'_> {
    /// Refuses a `choose` that orders cards just put into one graveyard
    /// together (CR 404.3): the engine asks for no such order, so the answer
    /// has no decision to meet. Only an answer with no `Choose` decision
    /// pending, naming cards that are all in a graveyard, is refused.
    pub(super) fn graveyard_order(&mut self, picks: &[Target]) -> Result<(), Refusal> {
        if picks.is_empty() || self.pending_choice()?.is_some() {
            return Ok(());
        }
        let mut handles = Vec::with_capacity(picks.len());
        for t in picks {
            let Target::Object(alias) = t else {
                return Ok(());
            };
            let Some(h) = self.handles.get(alias.as_str()).cloned() else {
                return Ok(());
            };
            handles.push(h);
        }
        if !handles.iter().all(|h| {
            self.eng
                .handle_slot(h)
                .is_some_and(|s| self.eng.put_into_graveyard(s))
        }) {
            return Ok(());
        }
        // Only cards that began the game in a library were put there from it.
        let start = self.fresh()?.read()?;
        let from_library = handles.iter().all(|h| {
            start.zones.iter().any(|(z, _, os)| {
                *z == crate::dsl::Zone::Library && os.iter().any(|o| o.handles.contains(h))
            })
        });
        if !from_library {
            return Ok(());
        }
        let read = self.read()?;
        let all_there = handles.iter().all(|h| {
            read.zones.iter().any(|(z, _, os)| {
                *z == crate::dsl::Zone::Graveyard && os.iter().any(|o| o.handles.contains(h))
            })
        });
        if all_there {
            return Err(Refusal::unsupported(
                "engine:graveyard-order",
                "the engine does not ask the order of cards put into one graveyard together",
            ));
        }
        Ok(())
    }
}

impl Driver<'_> {
    /// [`Self::graveyard_order`] for a pick list.
    pub(super) fn graveyard_order_of(&mut self, picks: &PickList) -> Result<(), Refusal> {
        match picks {
            PickList::Targets(ts) => self.graveyard_order(ts),
            PickList::Ordinals(_) => Ok(()),
        }
    }
}

impl Driver<'_> {
    /// `choose ordered [...]` at a library ordering loop. The engine puts the last card
    /// answered outermost, so a list that begins with the outermost card is given reversed
    /// (CR 401.4). A scry's or a surveil's list goes as written.
    pub(super) fn choose_ordered_library(
        &mut self,
        by: usize,
        picks: &PickList,
    ) -> Result<(), Refusal> {
        self.graveyard_order_of(picks)?;
        if let PickList::Targets(ts) = picks
            && !self.library.probing
            && self.order_list_short(by, ts.len())?
        {
            return Err(super::never_asked("an order that leaves out a card"));
        }
        if let PickList::Targets(ts) = picks
            && !self.library.probing
            && ts.len() >= 2
            && self.orders_library(ts.len())?
            && self.outermost_first(by, ts)?
        {
            let turned = PickList::Targets(ts.iter().rev().cloned().collect());
            return self.choose_ordered(by, &turned);
        }
        if let PickList::Targets(ts) = picks
            && !self.library.probing
            && ts.len() >= 2
            && self.lands_reversed(by, picks, ts)
        {
            let turned = PickList::Targets(ts.iter().rev().cloned().collect());
            return self.choose_ordered(by, &turned);
        }
        self.choose_ordered(by, picks)
    }

    /// Whether the list `ts`, answered as written, leaves its cards on top of their library in
    /// the reverse order. A scry's or a surveil's answers count from the top, but not those of
    /// a look that may exile and exiled nothing, though its loop reads the same (CR 401.4): a
    /// fresh game tells them apart.
    #[cold]
    #[inline(never)]
    fn lands_reversed(&mut self, by: usize, picks: &PickList, ts: &[Target]) -> bool {
        if !matches!(self.eng.scry_loop_pending(), Ok(true)) {
            return false;
        }
        let slots = self.object_slots(ts);
        let Some(mut probe) = self.replayed() else {
            return false;
        };
        if probe.choose_ordered(by, picks).is_err() {
            return false;
        }
        let Ok(read) = probe.read() else {
            return false;
        };
        read.zones.iter().any(|(z, _, os)| {
            *z == crate::dsl::Zone::Library
                && os.len() >= slots.len()
                && os
                    .iter()
                    .map(|o| o.slot)
                    .take(slots.len())
                    .eq(slots.iter().rev().copied())
        })
    }

    /// Whether the pending decision orders more cards of a library than the `n` a list names,
    /// and every one of them stays there (CR 401.4).
    fn order_list_short(&mut self, by: usize, n: usize) -> Result<bool, Refusal> {
        let Some(p) = self.pending_choice()? else {
            return Ok(false);
        };
        Ok(p.topic == "library"
            && p.required == 1
            && !p.done
            && !p.mode
            && n < p.choices.len()
            && !self.eng.scry_loop_pending().map_err(|e| match e {
                RunRefusal::NotImpl(m) => Refusal::unsupported("engine:not-impl", m),
                RunRefusal::Refused(m) => Refusal::fault(format!("reading the game: {m}")),
            })?
            && self.stays_in_library(by))
    }

    /// Whether a list of the cards `ts` begins with the outermost one: a list for the top of
    /// the library names them from the top down, and so does one that puts cards looked at in
    /// it on the bottom, but one that puts cards of another zone there begins with the bottom
    /// card.
    fn outermost_first(&mut self, by: usize, ts: &[Target]) -> Result<bool, Refusal> {
        let slots = self.object_slots(ts);
        let looked_at = slots.iter().all(|&s| !self.eng.put_into_library(s));
        Ok(!looked_at || self.goes_on_top(by, &slots))
    }

    /// Whether the pending decision is a library ordering loop over exactly `n` cards.
    fn orders_library(&mut self, n: usize) -> Result<bool, Refusal> {
        let Some(p) = self.pending_choice()? else {
            return Ok(false);
        };
        Ok(p.topic == "library"
            && p.required == 1
            && !p.done
            && !p.mode
            && p.choices.len() == n
            && !self.eng.scry_loop_pending().map_err(|e| match e {
                RunRefusal::NotImpl(m) => Refusal::unsupported("engine:not-impl", m),
                RunRefusal::Refused(m) => Refusal::fault(format!("reading the game: {m}")),
            })?)
    }

    /// Whether the ordering loop at this action puts the cards of `slots` on the top of their
    /// library: a fresh game answers it, and they are its first cards. When they are the
    /// whole library the end is not told, and the top is taken.
    fn goes_on_top(&mut self, by: usize, slots: &[usize]) -> bool {
        let Ok(state) = self.blob() else {
            return self.probe_top(by, slots);
        };
        let key = (self.at, by, state);
        let known = self.library.tops.borrow().get(&key).copied();
        known.unwrap_or_else(|| {
            let top = self.probe_top(by, slots);
            self.library.tops.borrow_mut().insert(key, top);
            top
        })
    }

    #[cold]
    #[inline(never)]
    fn probe_top(&mut self, by: usize, slots: &[usize]) -> bool {
        let Some(mut probe) = self.replayed() else {
            return false;
        };
        for &s in slots.iter().take(slots.len().saturating_sub(1)) {
            let arg = vec![Arg::Int(s as i64)];
            if probe.apply(by, Verb::Choose, arg).is_err() {
                return false;
            }
        }
        let Ok(read) = probe.read() else {
            return false;
        };
        read.zones.iter().any(|(z, _, os)| {
            *z == crate::dsl::Zone::Library
                && os.len() >= slots.len()
                && os.iter().take(slots.len()).all(|o| slots.contains(&o.slot))
        })
    }

    /// A fresh game driven to this action.
    pub(super) fn replayed(&self) -> Option<Self> {
        let mut probe = self.fresh().ok()?;
        // The actions of a loop that is being collected have not been sent.
        for (i, a) in self.case.actions[..self.at].iter().enumerate() {
            probe.act(i, a).ok()?;
        }
        probe.library.probing = true;
        probe.at = self.at;
        Some(probe)
    }
}

impl Driver<'_> {
    /// `choose for $x choice 0 = $card`: a card put back into a library one
    /// answer at a time is collected with the rest of its loop.
    pub(super) fn library_choose(&mut self, by: usize, value: &Target) -> Result<(), Refusal> {
        self.graveyard_order(std::slice::from_ref(value))?;
        if self.library_order_answer(by, value)? {
            return Ok(());
        }
        let one = std::slice::from_ref(value);
        let shown = match self.pending_choice()? {
            Some(p) => (self.object_slots(one).iter()).any(|&s| super::ordinals::offers(&p, s)),
            None => true,
        };
        if !shown && self.pick_by_kinds(self.at, by, one)? {
            return Ok(());
        }
        self.choose_one(by, value)
    }

    /// `choose for $x choice 0 = [...]`, after the graveyard check.
    pub(super) fn library_choose_many(
        &mut self,
        at: usize,
        by: usize,
        picks: &PickList,
    ) -> Result<(), Refusal> {
        self.graveyard_order_of(picks)?;
        if self.answer_exert(at, by, picks)? {
            return Ok(());
        }
        self.choose_many(at, by, picks)
    }
}

impl Driver<'_> {
    /// A new game of this case, which keeps what was already found out about
    /// its actions.
    pub(super) fn fresh(&self) -> Result<Self, Refusal> {
        let mut d = Driver::new(self.case, self.salt)?;
        d.library.stays = Rc::clone(&self.library.stays);
        d.library.tops = Rc::clone(&self.library.tops);
        d.library.loops = Rc::clone(&self.library.loops);
        Ok(d)
    }
}
