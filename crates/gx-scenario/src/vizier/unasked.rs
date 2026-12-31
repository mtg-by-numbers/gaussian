//! `gx-scenario::vizier::unasked`: answers to questions the engine does not
//! ask, because only one answer is possible
//! ([docs/compliance.md](../../../../docs/compliance.md#driving)).

use super::Driver;
use super::pay_pick::chooser;
use super::sole::answers;
use crate::dsl::{Arg, Verb, Zone};
use crate::run::engine::{Aim, EntryAsk, GameRead, ObjectRead, Options};
use gx_oracle::vizier::Refusal;
use gx_oracle::vizier::case::{Act, PickList, Target};

/// The objects on the battlefield.
fn battlefield(read: &GameRead) -> impl Iterator<Item = &ObjectRead> {
    (read.zones.iter())
        .filter(|z| z.0 == Zone::Battlefield)
        .flat_map(|z| &z.2)
}

/// The loyalty counters on `o`.
pub(super) fn loyalty(o: &ObjectRead) -> u32 {
    let of = |(k, n): &(String, u32)| k.eq_ignore_ascii_case("loyalty").then_some(*n);
    o.counters.iter().find_map(of).unwrap_or(0)
}

/// The planeswalker bit of `ObjectRead::types` (CR 300.1).
const PLANESWALKER: u16 = 1 << 11;

/// A spell or ability that resolved with a "may" in its text.
pub(super) struct Resolved {
    slot: usize,
    source: usize,
    /// For a copy of a spell, its place among the copies then on the stack, from 1: the number
    /// of its `$created_copy_N`, which names nothing once it has resolved (CR 707.10a).
    copy: Option<usize>,
    /// The player its "may" is said of: its controller, or the one its target tells.
    asked: usize,
    /// The case or the engine's own question has answered it.
    answered: bool,
}

/// The offers a case may still decline though the engine made none.
#[derive(Default)]
pub(super) struct Offers {
    /// Spells and abilities that had resolved before the last action that is no
    /// answer.
    pub(super) resolved: u32,
    may: Vec<Resolved>,
    /// Counter kinds named since then that the engine asked no question for.
    pub(super) kinds: u32,
    /// The counter kinds something held then: one that came with the resolution is not a kind
    /// the player was asked to choose among (CR 608.2d).
    held: Vec<String>,
    /// By slot, the kinds of counters each permanent held then, and how many.
    counters: Vec<(usize, Vec<(String, u32)>)>,
    /// The slots of the tokens there were then.
    tokens: Vec<usize>,
    /// The length of the event log then, and the coins called since.
    pub(super) log: u64,
    /// By engine handle, each object's slot at `log` (before a shuffle permutes library slots).
    pub(super) slots: Vec<(String, usize)>,
    called: usize,
    /// Each seat's venture marker then: its dungeon and room (CR 309.4a).
    markers: Vec<(u16, u8)>,
    /// Whether any answer of the case called a coin.
    pub(super) coin_called: bool,
}

impl Driver<'_> {
    pub(super) fn snapshot_offers(&mut self) {
        let (log, resolved) = self.eng.auto_choice_log().unwrap_or((0, 0));
        let read = self.read().ok();
        let held = read.as_ref().map_or_else(Vec::new, |r| kinds_held(r).0);
        let markers =
            (read.as_ref()).map_or_else(Vec::new, |r| r.seats.iter().map(|s| s.marker).collect());
        let on = |o: &ObjectRead| (!o.counters.is_empty()).then(|| (o.slot, o.counters.clone()));
        let counters =
            (read.as_ref()).map_or_else(Vec::new, |r| battlefield(r).filter_map(on).collect());
        let slots = read.as_ref().map_or_else(Vec::new, |r| {
            r.zones
                .iter()
                .flat_map(|z| &z.2)
                .flat_map(|o| o.handles.iter().map(move |h| (h.clone(), o.slot)))
                .collect()
        });
        let token = |o: &ObjectRead| o.token().then_some(o.slot);
        let tokens = read.map_or_else(Vec::new, |r| battlefield(&r).filter_map(token).collect());
        self.auto_choice.offers = Offers {
            held,
            counters,
            tokens,
            resolved,
            log,
            slots,
            markers,
            coin_called: self.auto_choice.offers.coin_called,
            ..Offers::default()
        };
    }

    /// The cards of its opening hand `by` acts with, one after another (CR 103.6): the engine asks for one
    /// or none until it takes none. `false` once the first turn has begun.
    pub(super) fn act_with_hand(&mut self, by: usize, picks: &PickList) -> Result<bool, Refusal> {
        if !self.case.opening || !self.eng.before_first_turn() {
            return Ok(false);
        }
        let first = self.pending_choice()?;
        let mut take = Vec::new();
        match picks {
            PickList::Targets(ts) => {
                for t in ts {
                    take.push(self.target(t)?);
                }
            }
            PickList::Ordinals(ns) => {
                let offered = first.as_ref().and_then(|p| self.suite_order(p));
                let offered = offered.unwrap_or_default();
                for &n in ns {
                    let slot = (n as usize).checked_sub(1).and_then(|i| offered.get(i));
                    let at = |h: &String| self.eng.handle_slot(h) == slot.map(|s| *s as usize);
                    let named = self.handles.values().cloned().collect::<Vec<_>>();
                    let named = named.into_iter().find(at);
                    take.push(Arg::Handle(named.ok_or_else(|| {
                        Refusal::illegal("no such card to act with in the opening hand")
                    })?));
                }
            }
        }
        for card in take {
            self.apply(by, Verb::Choose, vec![card])?;
        }
        let asked = matches!(self.read()?.decision, Some((s, "choose")) if usize::from(s) == by);
        if asked && self.eng.before_first_turn() {
            self.apply(by, Verb::Choose, vec![Arg::Word("done".into())])?;
        }
        Ok(true)
    }

    /// Whether `by` went on to the only next room of its dungeon since the last action that is no answer, with no
    /// question asked: number 0, the first (CR 701.49b). Once for each such move.
    pub(super) fn sole_room(&mut self, by: usize) -> Result<bool, Refusal> {
        if (self.pending_choice()?).is_some_and(|p| p.options == Some(Options::Venture)) {
            return Ok(false);
        }
        let now = self.read()?.seats.get(by).map(|s| s.marker);
        Ok(match (now, self.auto_choice.offers.markers.get_mut(by)) {
            (Some(now), Some(then)) if then.0 != 0 && now.0 == then.0 && now.1 > then.1 => {
                *then = now;
                true
            }
            _ => false,
        })
    }

    /// Whether an empty list of `by`'s answers a question that had nothing to choose and was not asked (CR 601.2c,
    /// 603.3d): the open one has to be answered with something, and the case's next action does that.
    pub(super) fn nothing_was_asked(&mut self, by: usize) -> Result<bool, Refusal> {
        let Some(p) = self.pending_choice()? else {
            return Ok(false);
        };
        let must = !p.done && matches!(p.topic, "target" | "announce");
        let seat = self.read()?.decision.map(|d| usize::from(d.0));
        Ok(must && seat == Some(by) && self.next_chooses(by))
    }

    /// Answers whether to reveal the card just drawn, asked for its own miracle and for each permanent that lets
    /// its owner reveal it: yes for each object in `named`, no for the others (CR 121.2, 702.94a). `false` where
    /// nothing asks so.
    pub(super) fn reveal_for(&mut self, by: usize, named: &[usize]) -> Result<bool, Refusal> {
        let mut said = Vec::new();
        for _ in 0..16 {
            let Some(asker) = self.eng.reveal_asker() else {
                break;
            };
            let yes = named.contains(&asker);
            if yes {
                said.push(asker);
            }
            let word = if yes { "yes" } else { "no" };
            self.apply(by, Verb::Choose, vec![Arg::Word(word.into())])?;
            if named.iter().all(|s| said.contains(s)) && self.eng.reveal_asker().is_none() {
                return Ok(true);
            }
        }
        if said.is_empty() {
            return Ok(false);
        }
        Err(Refusal::illegal("the object does not ask for a reveal"))
    }

    /// Answers the open question with a later answer of the case, where the one that comes now, `a`, cannot be for
    /// it: the suite and the engine ask what one instruction leaves to several players, or for several things, each
    /// in an order of its own (CR 101.4, 608.2c). The first answer in the row that the question takes is its own.
    pub(super) fn answer_what_is_asked(&mut self, at: usize, a: &Act) -> Result<(), Refusal> {
        if !answers(a) || self.said.contains(&at) {
            return Ok(());
        }
        // A player whose cards were picked unasked in the open round answers for those.
        if let Some(by) = chooser(a)
            && self.apnap_hand_picked(by)?.is_some()
        {
            return Ok(());
        }
        let case = self.case;
        for _ in 0..16 {
            if self.fits(a)? != Some(false) {
                return Ok(());
            }
            let row = (case.actions.iter().enumerate().skip(at + 1))
                .take_while(|(_, b)| answers(b) || matches!(b, Act::Checkpoint));
            let mut next = None;
            for (j, b) in row {
                if !self.said.contains(&j) && self.fits(b)? == Some(true) {
                    next = Some((j, b));
                    break;
                }
            }
            let Some((j, b)) = next else {
                return Ok(());
            };
            match b {
                Act::Choose { by, value, .. } => self.library_choose(*by, value),
                Act::ChooseMany { by, picks } => self.library_choose_many(at, *by, picks),
                Act::ChooseWord { by, of, word } => self.choose_word(at, *by, (of, word)),
                _ => Ok(()),
            }?;
            self.said.push(j);
        }
        Ok(())
    }

    /// Whether `a` can be the answer to the open question; `None` where that cannot be told.
    fn fits(&mut self, a: &Act) -> Result<Option<bool>, Refusal> {
        let (Some(p), Some((seat, _))) = (self.pending_choice()?, self.read()?.decision) else {
            return Ok(None);
        };
        let own = chooser(a) == Some(usize::from(seat));
        // The object that asks, named in its own answer, ends a pick.
        if matches!(a, Act::Choose { of, value: Target::Object(x), .. } if x == of) {
            return Ok(None);
        }
        let named = match a {
            Act::Choose { value, .. } => std::slice::from_ref(value),
            Act::ChooseMany {
                picks: PickList::Targets(ts),
                ..
            } if !ts.is_empty() => ts.as_slice(),
            Act::ChooseWord { word, .. } => {
                let answer = matches!(word.as_str(), "true" | "false");
                let fits = match p.entry {
                    Some(EntryAsk::Price) => answer,
                    Some(EntryAsk::BasicLand) => !answer,
                    _ if p.words.is_empty() => return Ok((!own).then_some(false)),
                    _ => p.words.iter().any(|w| w.eq_ignore_ascii_case(word)),
                };
                return Ok(Some(own && fits));
            }
            _ => return Ok((!own).then_some(false)),
        };
        if !matches!(p.topic, "permanent" | "hand" | "library") {
            return Ok((!own).then_some(false));
        }
        let slots = self.object_slots(named);
        let all =
            slots.len() == named.len() && slots.iter().all(|&s| super::ordinals::offers(&p, s));
        Ok(Some(own && all))
    }

    /// The dungeon `by` ventures into, by its name (CR 701.49a): one of those the engine offers, or
    /// the one it entered since the last action that is no answer, with no other on offer
    /// (CR 701.49d).
    pub(super) fn choose_dungeon(&mut self, by: usize, name: &str) -> Result<(), Refusal> {
        let marker = self.read()?.seats.get(by).map(|s| s.marker);
        let begins = self.eng.dungeon_begins(by as u8, name);
        if self
            .pending_choice()?
            .is_some_and(|p| p.options == Some(Options::Venture))
        {
            let place = begins.and_then(|(_, place)| place);
            let place = place.ok_or_else(|| Refusal::illegal("the dungeon is not offered"))?;
            return self.apply(by, Verb::Choose, vec![Arg::Int(i64::from(place))]);
        }
        let entered = begins.is_some_and(|(card, _)| marker == Some((card + 1, 0)));
        match (marker, self.auto_choice.offers.markers.get_mut(by)) {
            (Some(now), Some(then)) if entered && *then != now => {
                *then = now;
                Ok(())
            }
            _ => Err(Refusal::illegal("no dungeon is chosen there")),
        }
    }

    fn resolved(&self) -> u32 {
        self.eng.auto_choice_log().map_or(0, |(_, r)| r)
    }

    /// Notes an ability of `$x` that was put on the stack with no question, the case saying
    /// it has no target, before the case says which counter it would have put.
    pub(super) fn note_no_target(&mut self, at: usize, a: &Act) -> Result<(), Refusal> {
        let none = |p: &PickList| matches!(p, PickList::Targets(t) if t.is_empty());
        let (by, empty) = match a {
            Act::Pass(_) | Act::ChooseNumber { .. } => return Ok(()),
            Act::ChooseMany { by, picks } | Act::ChooseOrdered { by, picks } => (*by, none(picks)),
            _ => (0, false),
        };
        self.auto_choice.no_target = None;
        let rest = self.case.actions.get(at + 1..).unwrap_or_default();
        let next = rest.iter().find(|a| !matches!(a, Act::Pass(_)));
        let Some(Act::ChooseNumber {
            by: b,
            of,
            n: 1 | 2,
        }) = next
        else {
            return Ok(());
        };
        if !empty || *b != by || self.pending_choice()?.is_some() {
            return Ok(());
        }
        let read = self.read()?;
        let mut stack = read.zones.iter().filter(|z| z.0 == Zone::Stack);
        let top = stack.next().and_then(|z| z.2.first()).map(|o| o.slot);
        let of_slot = self.handles.get(of).and_then(|h| self.eng.handle_slot(h));
        if of_slot.is_some() && top.and_then(|s| self.eng.ability_source(s)) == of_slot {
            self.auto_choice.no_target = Some(of.clone());
        }
        Ok(())
    }

    /// Whether the number for `of` is the kind of counter for an ability that had no target
    /// (CR 608.2d): the engine asks nothing where nothing could be put, and it has resolved.
    pub(super) fn counter_for_no_target(&mut self, of: &str) -> Result<bool, Refusal> {
        if self.auto_choice.no_target.as_deref() != Some(of) || self.pending_choice()?.is_some() {
            return Ok(false);
        }
        let read = self.read()?;
        let resolved = read
            .zones
            .iter()
            .all(|z| z.0 != Zone::Stack || z.2.is_empty());
        if resolved {
            self.auto_choice.no_target = None;
            eprintln!("passed over: ${of}'s counter kind, not asked with no target (CR 608.2d)");
        }
        Ok(resolved)
    }

    /// Whether `word` is the call of a coin `by` flipped, heads or tails (CR 705.2):
    /// the engine flips and asks nothing, the same chance. Once for each coin. The
    /// flip is a random draw, so a case whose result hangs on it is not judged
    /// (`rng:sha256-case-id`).
    pub(super) fn calls_a_coin(&mut self, by: usize, word: &str) -> bool {
        let offers = &mut self.auto_choice.offers;
        let boolean = word.eq_ignore_ascii_case("true") || word.eq_ignore_ascii_case("false");
        if !boolean || offers.called >= self.eng.coins_since(offers.log, by as u8) {
            return false;
        }
        offers.called += 1;
        offers.coin_called = true;
        true
    }

    /// What is on the stack before an action that may resolve it: what each spell or
    /// ability there may let its controller take.
    pub(super) fn offers_on_stack(&mut self) -> Result<Vec<Resolved>, Refusal> {
        let read = self.read()?;
        let stack = read.zones.iter().find(|z| z.0 == Zone::Stack);
        let mut out = Vec::new();
        let mut copies: Vec<usize> = (stack.into_iter().flat_map(|z| &z.2))
            .filter(|o| o.copy() && !o.stack_ability)
            .map(|o| o.slot)
            .collect();
        copies.sort_unstable();
        for o in stack.into_iter().flat_map(|z| &z.2) {
            // A permanent spell does nothing as it resolves but arrive (CR 608.3).
            if (o.stack_ability || o.types & gx_view::sba_cand::ty::PERMANENT == 0)
                && let Some((source, offer)) = self.eng.offer_of(o.slot)
                && offer.may
                && offer.choice
            {
                let by = usize::from(o.controller);
                let aimed = offer.aim.and_then(|aim| match aim {
                    Aim::Seat(s) => Some(usize::from(s)),
                    Aim::Slot(at) => (read.zones.iter().flat_map(|z| &z.2))
                        .find(|x| x.slot == at)
                        .map(|x| usize::from(x.controller)),
                });
                let asked = aimed.filter(|_| offer.told).unwrap_or(by);
                // Another's "may" whose player no target tells is nobody's to answer.
                if offer.other && !(offer.told && aimed.is_some()) {
                    continue;
                }
                out.push(Resolved {
                    slot: o.slot,
                    source,
                    copy: copies.iter().position(|&s| s == o.slot).map(|i| i + 1),
                    asked,
                    answered: false,
                });
            }
        }
        Ok(out)
    }

    /// Keeps those of `stack` that resolved since the log's row `since`. One that left the
    /// stack on an answer of its controller (`answered`) asked its question, so no other
    /// answer is its.
    pub(super) fn note_resolved(
        &mut self,
        stack: Vec<Resolved>,
        since: u64,
        answered: Option<usize>,
    ) {
        if stack.is_empty() {
            return;
        }
        let gone = self.eng.resolved_since(since);
        let resolved = stack
            .into_iter()
            .filter(|r| gone.iter().any(|&s| usize::from(s) == r.slot))
            .map(|r| Resolved {
                answered: answered == Some(r.asked),
                ..r
            });
        self.auto_choice.offers.may.extend(resolved);
    }

    /// Whether `word` answers a "you may" of `of` there was nothing to take for:
    /// the engine asks nothing (CR 608.2d), and the case says it was accepted or
    /// declined, which leaves the same game. Once for each resolution of an ability,
    /// instant or sorcery of `of` whose "may" is said of `by`: its controller, or,
    /// where the text says it of the player its target tells, that one.
    pub(super) fn declines_no_offer(
        &mut self,
        by: usize,
        of: &str,
        word: &str,
    ) -> Result<bool, Refusal> {
        let yes = word.eq_ignore_ascii_case("true");
        if !yes && !word.eq_ignore_ascii_case("false") {
            return Ok(false);
        }
        if self.pending_choice()?.is_some() {
            return Ok(false);
        }
        let h = self.handles.get(of).cloned();
        let gone_copy = (of.strip_prefix("created_copy_")).and_then(|n| n.parse::<usize>().ok());
        let gone_copy = gone_copy.filter(|_| h.is_none());
        if h.is_none() && gone_copy.is_none() {
            return Ok(false);
        }
        let slot = h.as_ref().and_then(|h| self.eng.handle_slot(h));
        let read = self.read()?;
        let held = |r: &Resolved| {
            gone_copy.is_some() && r.copy == gone_copy
                || slot == Some(r.source)
                || h.as_ref().is_some_and(|h| {
                    (read.zones.iter().flat_map(|z| &z.2))
                        .any(|o| o.slot == r.source && o.handles.contains(h))
                })
        };
        let found = self
            .auto_choice
            .offers
            .may
            .iter_mut()
            .find(|r| !r.answered && r.asked == by && held(r));
        let Some(found) = found else {
            return Ok(false);
        };
        found.answered = true;
        self.at_priority()
    }

    /// Whether `n` is the last of the three answers to `of`'s "you may forage", neither way, where neither
    /// is possible and the engine asks nothing (CR 608.2d, 701.61a).
    pub(super) fn forages_not(&mut self, by: usize, of: &str, n: i64) -> Result<bool, Refusal> {
        let forages = n == 3
            && self.handles.get(of).is_some_and(|h| self.eng.forages(h))
            && self.pending_choice()?.is_none();
        Ok(forages && self.declines_no_offer(by, of, "false")?)
    }

    /// Whether `word` names a kind of counter where the engine asks no question because one
    /// kind is all it could be (CR 122.1, 608.2d): something holds that kind, and no permanent
    /// and no player holds two, or a permanent that held only that kind has more or fewer of it now. Once for
    /// each spell or ability that resolved. A "you may" that waits is another question.
    pub(super) fn names_an_unasked_counter_kind(&mut self, word: &str) -> Result<bool, Refusal> {
        let resolved = self.resolved();
        let offers = &self.auto_choice.offers;
        if offers.kinds >= resolved.saturating_sub(offers.resolved)
            || self.pending_choice()?.is_some_and(|p| p.topic != "yesno")
        {
            return Ok(false);
        }
        let is = |k: &String| k.eq_ignore_ascii_case(word);
        let read = self.read()?;
        let (now, two) = kinds_held(&read);
        let offers = &self.auto_choice.offers;
        let changed = |(slot, on): &(usize, Vec<(String, u32)>)| {
            let now = battlefield(&read).find(|o| o.slot == *slot);
            matches!(on.as_slice(), [(k, _)] if is(k)) && now.is_some_and(|o| o.counters != *on)
        };
        let held = !two && now.iter().any(is) && offers.held.iter().any(is)
            || offers.counters.iter().any(changed);
        if held {
            self.auto_choice.offers.kinds += 1;
        }
        Ok(held)
    }

    /// The token an instruction made or added loyalty to, named by the case where
    /// the engine asks nothing: the one something became attached to as it was
    /// created (CR 701.3a), or the only planeswalker token of `by`'s, with more
    /// loyalty than before the action.
    pub(super) fn consume_sole_token(&mut self, by: usize, read: &GameRead, alias: &str) -> bool {
        let Some(handle) = self.handles.get(alias).cloned() else {
            return false;
        };
        let mine = |o: &&ObjectRead| o.token() && usize::from(o.controller) == by;
        let Some(o) = battlefield(read)
            .filter(mine)
            .find(|o| o.handles.contains(&handle))
        else {
            return false;
        };
        let before = self.auto_choice.loyalty.get(&handle).copied();
        let walker = |o: &&ObjectRead| o.types & PLANESWALKER != 0;
        let grew = walker(&o)
            && battlefield(read).filter(mine).filter(walker).count() == 1
            && loyalty(o) > before.unwrap_or(0);
        let made =
            |o: &&ObjectRead| !(o.handles.iter()).any(|h| self.auto_choice.loyalty.contains_key(h));
        let host = before.is_none() && self.eng.has_attached(o.slot);
        if host && battlefield(read).filter(mine).filter(made).count() != 1 {
            return false;
        }
        let taken = &mut self.auto_choice.consumed_slots;
        if !(grew || host) || taken.contains(&o.slot) {
            return false;
        }
        taken.push(o.slot);
        true
    }

    /// Whether number `n` is the first, and only, token `by` got since the last action that is no answer,
    /// with something attached to it as it was made: the engine asks nothing (CR 701.3a). Once.
    pub(super) fn numbers_sole_token(&mut self, by: usize, n: i64) -> Result<bool, Refusal> {
        if n != 1 || !self.at_priority()? {
            return Ok(false);
        }
        let read = self.read()?;
        let known = &mut self.auto_choice.offers.tokens;
        let new = |o: &&ObjectRead| {
            o.token() && usize::from(o.controller) == by && !known.contains(&o.slot)
        };
        let made: Vec<usize> = battlefield(&read).filter(new).map(|o| o.slot).collect();
        known.extend(&made);
        Ok(matches!(made.as_slice(), &[one] if self.eng.has_attached(one)))
    }

    /// The permanent `by` played or cast last, when nothing was answered since: whether something
    /// may be paid as it enters, and the subtypes of the cards it may be shown (CR 614.12).
    fn asks_as_it_enters(&mut self, by: usize) -> Option<(bool, Vec<String>)> {
        let before = self.case.actions[..self.at]
            .iter()
            .rfind(|a| !matches!(a, Act::Checkpoint | Act::AssertReplay | Act::Payment { .. }));
        let Some(Act::Play { by: p, card, .. } | Act::Cast { by: p, card, .. }) = before else {
            return None;
        };
        let handle = self.handles.get(card)?.clone();
        let shown = self.eng.shown_to_enter(&handle);
        let priced = self.eng.priced_entry(&handle);
        (*p == by && (priced || !shown.is_empty())).then_some((priced, shown))
    }

    /// Whether answer 1, "none", to the "you may reveal a card" of a permanent just played or
    /// cast, or to what else may be paid as it enters, is what happened: there is nothing to
    /// pay with, so the engine asks nothing (CR 614.12). Another choice that entry asks may be open already; the case then
    /// answers it next.
    pub(super) fn showed_no_card(&mut self, by: usize, n: i64) -> Result<bool, Refusal> {
        if n != 1 || !(self.at_priority()? || self.next_chooses(by)) {
            return Ok(false);
        }
        let Some((priced, shown)) = self.asks_as_it_enters(by) else {
            return Ok(false);
        };
        if priced {
            return Ok(true);
        }
        let read = self.read()?;
        Ok((read.zones.iter())
            .filter(|z| z.0 == Zone::Hand && z.1.map(usize::from) == Some(by))
            .flat_map(|z| &z.2)
            .all(|o| !o.all_creature_types && !o.subtypes.iter().any(|s| shown.contains(s))))
    }
}

/// The counter kinds permanents and players hold, and whether one of them holds two.
fn kinds_held(read: &GameRead) -> (Vec<String>, bool) {
    let mut held = Vec::new();
    let mut two = false;
    for o in battlefield(read) {
        two |= o.counters.len() > 1;
        held.extend(o.counters.iter().map(|(k, _)| k.clone()));
    }
    for s in &read.seats {
        let kinds = [
            ("poison", s.poison),
            ("energy", s.energy),
            ("rad", s.rad),
            ("experience", s.experience),
            ("ticket", s.tickets),
        ];
        two |= kinds.iter().filter(|k| k.1 > 0).count() > 1;
        held.extend(kinds.iter().filter(|k| k.1 > 0).map(|k| k.0.to_string()));
    }
    (held, two)
}
