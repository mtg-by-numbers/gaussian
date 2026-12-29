//! `gx-scenario::vizier::unasked`: answers to questions the engine does not
//! ask, because only one answer is possible
//! ([docs/compliance.md](../../../../docs/compliance.md#driving)).

use super::Driver;
use crate::dsl::Zone;
use crate::run::engine::{GameRead, ObjectRead};
use gx_oracle::vizier::Refusal;
use gx_oracle::vizier::case::{Act, PickList};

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

/// The offers a case may still decline though the engine made none.
#[derive(Default)]
pub(super) struct Offers {
    /// Spells and abilities that had resolved before the last action that is no
    /// answer.
    pub(super) resolved: u32,
    declined: u32,
    /// Counter kinds named since then that the engine asked no question for.
    pub(super) kinds: u32,
    /// The counter kinds something held then: one that came with the resolution is not a kind
    /// the player was asked to choose among (CR 608.2d).
    held: Vec<String>,
    /// The length of the event log then, and the coins called since.
    log: u64,
    called: usize,
    /// Whether any answer of the case called a coin.
    pub(super) coin_called: bool,
}

impl Driver<'_> {
    pub(super) fn snapshot_offers(&mut self) {
        let (log, resolved) = self.eng.auto_choice_log().unwrap_or((0, 0));
        let held = self
            .read()
            .map_or_else(|_| Vec::new(), |r| kinds_held(&r).0);
        self.auto_choice.offers = Offers {
            held,
            resolved,
            log,
            coin_called: self.auto_choice.offers.coin_called,
            ..Offers::default()
        };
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

    /// Whether `word` is a `false` to a "you may" there was nothing to take for:
    /// the engine asks nothing (CR 608.2d), and taking nothing is what happened.
    /// Once for each spell or ability that resolved; `true` stays refused, since the
    /// case then says something could be taken.
    pub(super) fn declines_no_offer(&mut self, word: &str) -> Result<bool, Refusal> {
        let resolved = self.resolved();
        let offers = &mut self.auto_choice.offers;
        if !word.eq_ignore_ascii_case("false")
            || offers.declined >= resolved.saturating_sub(offers.resolved)
        {
            return Ok(false);
        }
        offers.declined += 1;
        self.at_priority()
    }

    /// Whether `word` names a kind of counter where the engine asks no question because one
    /// kind is all it could be (CR 122.1, 608.2d): something holds that kind, and no permanent
    /// and no player holds two. Once for each spell or ability that resolved.
    pub(super) fn names_an_unasked_counter_kind(&mut self, word: &str) -> Result<bool, Refusal> {
        let resolved = self.resolved();
        let offers = &self.auto_choice.offers;
        if offers.kinds >= resolved.saturating_sub(offers.resolved)
            || self.pending_choice()?.is_some()
        {
            return Ok(false);
        }
        let is = |k: &String| k.eq_ignore_ascii_case(word);
        let (now, two) = kinds_held(&self.read()?);
        let held = !two && now.iter().any(is) && self.auto_choice.offers.held.iter().any(is);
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
