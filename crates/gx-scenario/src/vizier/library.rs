//! `gx-scenario::vizier::library`: cards put back into a library one answer
//! at a time. The engine asks for one card per decision and moves the cards in
//! that order, so the last card named ends outermost and the one left over
//! goes first. The suite names the cards from the outer end inwards, the
//! left-over card innermost (CR 401.4, 401.2): the adapter collects the
//! answers of one loop and gives them to the engine turned round.

use super::Driver;
use crate::dsl::{Arg, Verb};
use crate::run::Refusal as RunRefusal;
use gx_oracle::vizier::Refusal;
use gx_oracle::vizier::case::{Act, PickList, Target};

/// What a [`Driver`] keeps between the answers of a library ordering.
#[derive(Debug, Default)]
pub(super) struct State {
    /// Single-card answers of a loop collected so far.
    pub(super) order_loop: Option<Loop>,
    /// A game that is being driven to find out where an answer leads: it
    /// asks nothing of its own.
    pub(super) probing: bool,
}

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
                Act::Choose { by: b, value } if *b == by => value,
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

    /// Gives the engine the loop's answers: the card left over, then the
    /// named ones from the innermost out; the outermost is placed alone.
    fn send_order_loop(&mut self, l: &Loop) -> Result<(), Refusal> {
        let left = l.offered.iter().find(|s| !l.named.contains(s)).copied();
        let order = left
            .into_iter()
            .chain(l.named.iter().skip(1).rev().copied());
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
    #[cold]
    #[inline(never)]
    fn stays_in_library(&mut self, by: usize) -> bool {
        let Some(Act::Choose { value, .. }) = self.case.actions.get(self.at) else {
            return false;
        };
        let Ok(mut probe) = Driver::new(self.case, self.salt) else {
            return false;
        };
        for (i, a) in self.case.actions[..self.at].iter().enumerate() {
            if probe.act(i, a).is_err() {
                return false;
            }
        }
        probe.at = self.at;
        let Ok(v) = probe.target(value) else {
            return false;
        };
        if probe.apply(by, Verb::Choose, vec![v]).is_err() {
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
        let start = Driver::new(self.case, self.salt)?.read()?;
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
    /// `choose ordered [...]` at a library ordering loop: the list names the
    /// cards from the top down, and the engine puts the last one answered
    /// outermost, so a list for the top of the library is given reversed
    /// (CR 401.4). A list for the bottom, and a scry's or a surveil's, goes
    /// as written. The end is told by answering a fresh game as written and
    /// reading where the cards land.
    pub(super) fn choose_ordered_library(
        &mut self,
        by: usize,
        picks: &PickList,
    ) -> Result<(), Refusal> {
        self.graveyard_order_of(picks)?;
        if let PickList::Targets(ts) = picks
            && !self.library.probing
            && ts.len() >= 2
            && self.order_list_for_top(by, ts)?
        {
            let turned = PickList::Targets(ts.iter().rev().cloned().collect());
            return self.choose_one_order(by, &turned);
        }
        self.choose_one_order(by, picks)
    }

    /// `choose ordered [...]`, answered card by card: the library's order
    /// changes once (CR 401.4).
    fn choose_one_order(&mut self, by: usize, picks: &PickList) -> Result<(), Refusal> {
        self.eng.one_put(true);
        let done = self.choose_ordered(by, picks);
        self.eng.one_put(false);
        done
    }

    /// Whether the pending decision is a library ordering loop over exactly
    /// the cards of `ts` whose cards go to the top of the library.
    fn order_list_for_top(&mut self, by: usize, ts: &[Target]) -> Result<bool, Refusal> {
        let Some(p) = self.pending_choice()? else {
            return Ok(false);
        };
        if p.topic != "library"
            || p.required != 1
            || p.done
            || p.mode
            || p.choices.len() != ts.len()
            || self.eng.scry_loop_pending().map_err(|e| match e {
                RunRefusal::NotImpl(m) => Refusal::unsupported("engine:not-impl", m),
                RunRefusal::Refused(m) => Refusal::fault(format!("reading the game: {m}")),
            })?
        {
            return Ok(false);
        }
        Ok(self.lands_on_top(by, ts))
    }

    /// Whether, answered as written, the cards of `ts` end on top of their
    /// library: a prefix of it. When they are the whole library the end is
    /// not told, and the top is taken.
    #[cold]
    #[inline(never)]
    fn lands_on_top(&mut self, by: usize, ts: &[Target]) -> bool {
        let Ok(mut probe) = Driver::new(self.case, self.salt) else {
            return false;
        };
        for (i, a) in self.case.actions[..self.at].iter().enumerate() {
            if probe.act(i, a).is_err() {
                return false;
            }
        }
        probe.library.probing = true;
        probe.at = self.at;
        if probe
            .choose_ordered(by, &PickList::Targets(ts.to_vec()))
            .is_err()
        {
            return false;
        }
        let Ok(read) = probe.read() else {
            return false;
        };
        let handles: Vec<String> = ts
            .iter()
            .filter_map(|t| match t {
                Target::Object(a) => probe.handles.get(a.as_str()).cloned(),
                Target::Player(_) => None,
            })
            .collect();
        read.zones.iter().any(|(z, _, os)| {
            *z == crate::dsl::Zone::Library
                && handles.len() == ts.len()
                && os.len() >= ts.len()
                && os
                    .iter()
                    .take(ts.len())
                    .all(|o| handles.iter().any(|h| o.handles.contains(h)))
        })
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
