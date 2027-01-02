//! `gx-scenario::run::engine::pending`: what the pending `Choose` decision
//! is, for the corpus adapter (docs/compliance.md), which must translate a
//! fixture's answer to the engine's own numbering (CR 700.2a, 105.1, 702.136a).

use super::snapshot::{resolve_dest, resolve_obj, source_slot};
use super::{CoreEngine, Counts, Either, Game, Layout, ScenarioTape};
use crate::run::Refusal;
use gx_core::control::{self as ctl, FrameKind};
use gx_core::legal::class;
pub mod forced;

/// The shape of a pending `Choose` decision as the adapter sees it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PendingChoice {
    /// The decision's topic, as a name.
    pub topic: &'static str,
    /// The posing `Choose` frame's kind (the low nibble of `ckind`), if it is one.
    pub ckind: Option<u8>,
    /// The `CHOOSE` arguments the legal list offers, in canonical order.
    pub choices: Vec<u32>,
    /// Whether `DONE` is legal.
    pub done: bool,
    /// Whether the decision asks a mode (CR 700.2a): a modal spell's or a
    /// modal triggered ability's.
    pub mode: bool,
    /// How many more picks a counted choose frame still requires (its `min`
    /// less what is picked); `0` when the frame has no such bound.
    pub required: u8,
    /// The opponent a per-opponent yes/no question is about (myriad asks once
    /// for each, CR 702.116a), when the open decision is one.
    pub seat: Option<u8>,
    /// The slot of the attacker an optional exert is asked of (CR 508.1g, 701.43d).
    pub exert: Option<usize>,
    /// Whether the decision is a spell's optional splice picks (CR 702.47a).
    pub splice: bool,
    /// Whether the decision is an optional additional cost of the spell being cast, paid once
    /// or not (kicker, buyback; CR 601.2b, 702.27a, 702.33a).
    pub kick: bool,
    /// Whether an untap step's list is of what untaps and not of what stays tapped, as it is
    /// under a limit on untapping (CR 502.3); it says nothing of another step's list.
    pub untaps: bool,
    /// Whether a card's name is asked (CR 201.4).
    pub names: bool,
    /// What an `OPTION` decision's numbers stand for; `None` for another kind.
    pub options: Option<Options>,
    /// One of two colours is asked for each mana that is added (CR 106.1b).
    pub either_each: bool,
    /// The words the numbers of a list of options stand for, where the card's text says them (CR 608.2d).
    pub words: Vec<&'static str>,
    /// The card's text offers a number of cards ("may draw up to three cards", CR 608.2d).
    pub offers: bool,
    /// The code that declines the open replacement, when it is a commander's
    /// move to its owner's hand or library that the owner may decline (CR 903.9b).
    pub decline: Option<u32>,
    /// What an entry choice of two answers asks (CR 614.1c), or `Price` for the pick of what is paid
    /// for one; `None` for another decision.
    pub entry: Option<EntryAsk>,
}

/// What a permanent's entry asks its controller with two answers (CR 614.1c).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntryAsk {
    /// Counters or not: riot's (CR 702.136a), unleash's (CR 702.98a) and tribute's (CR 702.104a);
    /// `0` is the counters.
    Counter,
    /// Pay life or reveal a card, or enter tapped (CR 118.12, 701.20a); `0` does it.
    Price,
    /// Which of the listed kinds of counter it enters with, or without when it gets all but one
    /// (CR 614.1c, 614.12a).
    CounterKind,
    /// Odd or even (CR 107.1); `0` is even.
    Parity,
    /// A card type (CR 205.2a); the answer is its place in the order of 02-signature.
    CardType,
    /// A basic land type (CR 305.6), answered by its name.
    BasicLand,
    /// One of two printed words (CR 607.2f), or a chapter or another entry answer.
    Other,
}

/// The one target of a spell or ability on the stack (CR 115.1).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Aim {
    Seat(u8),
    Slot(usize),
}

/// What a spell or ability on the stack may let a player take (CR 608.2d).
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct Offer {
    /// Its text has a "may".
    pub may: bool,
    /// And one of somebody other than "you".
    pub other: bool,
    /// Each "may" is said of the player its target tells ([`Offer::aim`]).
    pub told: bool,
    /// What it targets, when that is one thing: a player by seat, or an object by slot.
    pub aim: Option<Aim>,
    /// Its routine has a choice or a payment to make.
    pub choice: bool,
}

impl PendingChoice {
    /// Whether the answers are targets, players or objects, a player by the seat's number (CR 115.1, 608.2d).
    pub fn names_players(&self) -> bool {
        use gx_core::control::choose::kind;
        self.topic == "target"
            || self.options == Some(Options::Defender)
            || matches!(self.ckind, Some(kind::OBJECT | kind::PLAYER))
    }
}

/// What the numbers of an option decision stand for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Options {
    /// Printed options or colours, one of them (CR 608.2d, 700.2).
    OneOf,
    /// Printed options or colours, one or more of them, one at a time
    /// (CR 105.3, 608.2d).
    SomeOf,
    /// An amount the instruction takes as it is (CR 107.1b).
    Amount,
    /// How many counters of one kind to remove or move, from `0` (CR 122.1, 122.5).
    Counters,
    /// An amount to pay, `0` paying nothing (CR 118.12, 107.14).
    Payment,
    /// Which player or planeswalker a creature attacks (CR 508.4).
    Defender,
    /// Yes or no: take the first pile (CR 700.3).
    Pile,
    /// Another player's pick of a pile: `1` is the first pile (CR 700.3).
    PileOf,
    /// Yes or no: act on the card just looked at (CR 608.2d).
    TopCard,
    /// Which dungeon a venture begins, or which room it goes to (CR 701.49a, 701.49b).
    Venture,
    /// Whether a mutating creature spell goes on top, `1`, or under, `0` (CR 702.140c).
    Merge,
    /// A kind among the counters on something, by its counter id (CR 122.1, 608.2d).
    CounterKind,
}

/// A priority-decision action probed before settling the stack.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActionProbe {
    /// Casting `(face, mode)` (`bool` = seat may use completion mana).
    Cast(u8, u8, bool),
    /// Activating ability `index`.
    Activate(u8),
    /// Taking a keyword special action.
    Special(super::Special),
}

/// The `ckind` values the adapter tells apart.
pub mod ckind {
    /// An optional or "unless" payment (CR 118.12).
    pub const PAY: u8 = gx_core::control::choose::kind::PAY;
    /// A set of any of the objects listed.
    pub const SET: u8 = gx_core::control::choose::kind::SET;
    /// An entry colour choice (CR 105.1, 614.12).
    pub const COLOUR: u8 = gx_core::control::choose::kind::COLOUR;
    /// An entry choice of a creature type or of what to copy (CR 614.12a).
    pub const ENTRY: u8 = gx_core::control::choose::kind::TYPE;
    /// A two-word entry choice, riot's among them (CR 702.136a).
    pub const WORD: u8 = gx_core::control::choose::kind::WORD;
    /// An option list (`ChooseOne`, CR 700.2a, 608.2d).
    pub const OPTION: u8 = gx_core::control::choose::kind::OPTION;
    /// A pick of objects, or of a player among them (an opponent to clash
    /// with, CR 701.30b).
    pub const OBJECT: u8 = gx_core::control::choose::kind::OBJECT;
    /// A "you may" posed while an instruction resolves (CR 608.2d).
    pub const FLOW: u8 = gx_core::control::choose::kind::FLOW;
}

impl CoreEngine {
    /// The pending `Choose` decision's shape; `None` before a setup or when
    /// no `Choose` decision is pending.
    pub fn pending_choice(&mut self) -> Option<Result<PendingChoice, Refusal>> {
        match &mut self.game {
            Some(Either::N2(g)) => g.pending_choice().transpose(),
            Some(Either::N4(g)) => g.pending_choice().transpose(),
            Some(Either::N8(g)) => g.pending_choice().transpose(),
            None => None,
        }
    }
}

impl CoreEngine {
    /// What the last ability to add to `seat`'s pool at or after `since` made (`Counts::last_made`).
    pub fn last_made(&self, seat: usize, since: u64) -> Vec<(u16, u32)> {
        match &self.game {
            Some(Either::N2(g)) => g.log.last_made(seat, since),
            Some(Either::N4(g)) => g.log.last_made(seat, since),
            Some(Either::N8(g)) => g.log.last_made(seat, since),
            None => Vec::new(),
        }
    }

    /// The mana added to `seat`'s pool so far (`Counts::mana_made`); empty before a setup.
    pub fn mana_made(&self, seat: usize) -> Vec<(u16, u32)> {
        match &self.game {
            Some(Either::N2(g)) => g.log.mana_made(seat),
            Some(Either::N4(g)) => g.log.mana_made(seat),
            Some(Either::N8(g)) => g.log.mana_made(seat),
            None => Vec::new(),
        }
    }

    /// Whether the card in `slot` last came to its library from another zone
    /// (CR 400.7); `false` before a setup.
    pub fn put_into_library(&self, slot: usize) -> bool {
        match &self.game {
            Some(Either::N2(g)) => g.log.put_into_library(slot),
            Some(Either::N4(g)) => g.log.put_into_library(slot),
            Some(Either::N8(g)) => g.log.put_into_library(slot),
            None => false,
        }
    }

    /// Whether the card in `slot` was put into a library since row `since` of the event log.
    pub fn put_since(&self, slot: usize, since: u64) -> bool {
        match &self.game {
            Some(Either::N2(g)) => g.log.put_since(slot, since),
            Some(Either::N4(g)) => g.log.put_since(slot, since),
            Some(Either::N8(g)) => g.log.put_since(slot, since),
            None => false,
        }
    }

    /// The slots of cards put into `seat`'s library since row `since` of the event log and shuffled there.
    pub fn shuffled_in(&self, seat: usize, since: u64) -> Vec<usize> {
        match &self.game {
            Some(Either::N2(g)) => g.log.shuffled_in(seat, since),
            Some(Either::N4(g)) => g.log.shuffled_in(seat, since),
            Some(Either::N8(g)) => g.log.shuffled_in(seat, since),
            None => Vec::new(),
        }
    }

    /// Whether the card in `slot` was last put into a graveyard by an effect
    /// or a mill; `false` before a setup.
    pub fn put_into_graveyard(&self, slot: usize) -> bool {
        match &self.game {
            Some(Either::N2(g)) => g.log.put_into_graveyard(slot),
            Some(Either::N4(g)) => g.log.put_into_graveyard(slot),
            Some(Either::N8(g)) => g.log.put_into_graveyard(slot),
            None => false,
        }
    }
}

impl CoreEngine {
    /// Whether the pending decision is the ordering loop of a scry or a
    /// surveil (CR 701.22a); `false` before a setup.
    pub fn scry_loop_pending(&mut self) -> Result<bool, Refusal> {
        match &mut self.game {
            Some(Either::N2(g)) => g.scry_loop_pending(),
            Some(Either::N4(g)) => g.scry_loop_pending(),
            Some(Either::N8(g)) => g.scry_loop_pending(),
            None => Ok(false),
        }
    }
}

impl CoreEngine {
    /// The `CHOOSE` argument that keeps the target already at the open
    /// new-targets decision's cursor (CR 115.7c-d, 707.10c): `None` outside
    /// such a decision, `Some(Some(code))` when the kept target is live, and
    /// `Some(None)` when the kept target object has left its zone.
    pub fn copy_kept_target(&mut self) -> Option<Option<u32>> {
        match &mut self.game {
            Some(Either::N2(g)) => g.copy_kept_target(),
            Some(Either::N4(g)) => g.copy_kept_target(),
            Some(Either::N8(g)) => g.copy_kept_target(),
            None => None,
        }
    }

    /// Whether `handle` is the source of the pending `Choose` decision (the
    /// ability or spell that poses it); `None` before a setup.
    pub fn is_decision_source(&mut self, handle: &str) -> Option<Result<bool, Refusal>> {
        match &mut self.game {
            Some(Either::N2(g)) => Some(g.is_decision_source(handle)),
            Some(Either::N4(g)) => Some(g.is_decision_source(handle)),
            Some(Either::N8(g)) => Some(g.is_decision_source(handle)),
            None => None,
        }
    }

    /// The slots on the stack of what resolved at or after `since` in the event log (CR 608.2).
    pub fn resolved_since(&self, since: u64) -> Vec<u16> {
        match &self.game {
            Some(Either::N2(g)) => g.log.resolved_since(since),
            Some(Either::N4(g)) => g.log.resolved_since(since),
            Some(Either::N8(g)) => g.log.resolved_since(since),
            None => Vec::new(),
        }
    }

    /// What the spell or ability in stack slot `slot` may let a player take (CR 608.2d):
    /// its source's slot and what its card and routine say of a "may".
    pub fn offer_of(&mut self, slot: usize) -> Option<(usize, Offer)> {
        match &mut self.game {
            Some(Either::N2(g)) => g.offer_of(slot),
            Some(Either::N4(g)) => g.offer_of(slot),
            Some(Either::N8(g)) => g.offer_of(slot),
            None => None,
        }
    }

    /// Whether the text of the card `handle` names says "learn" (CR 701.48a).
    pub fn learns(&mut self, handle: &str) -> bool {
        match &mut self.game {
            Some(Either::N2(g)) => g.learns(handle),
            Some(Either::N4(g)) => g.learns(handle),
            Some(Either::N8(g)) => g.learns(handle),
            None => false,
        }
    }

    /// `(log_tail, resolutions)` of the run's event log; `None` before a setup.
    pub fn auto_choice_log(&self) -> Option<(u64, u32)> {
        match &self.game {
            Some(Either::N2(g)) => Some((g.log.tail(), g.log.resolutions())),
            Some(Either::N4(g)) => Some((g.log.tail(), g.log.resolutions())),
            Some(Either::N8(g)) => Some((g.log.tail(), g.log.resolutions())),
            None => None,
        }
    }

    /// The coins `seat` flipped at or after `since` in the event log (CR 705.1).
    pub fn coins_since(&self, since: u64, seat: u8) -> usize {
        match &self.game {
            Some(Either::N2(g)) => g.log.coins_since(since, seat),
            Some(Either::N4(g)) => g.log.coins_since(since, seat),
            Some(Either::N8(g)) => g.log.coins_since(since, seat),
            None => 0,
        }
    }

    /// Whether something is attached to the object in `slot` (CR 701.3a).
    pub fn has_attached(&mut self, slot: usize) -> bool {
        use gx_state::event::emit::{EmitStore, attached_to};
        match &mut self.game {
            Some(Either::N2(g)) => attached_to(g.g.regions().slots, slot).next().is_some(),
            Some(Either::N4(g)) => attached_to(g.g.regions().slots, slot).next().is_some(),
            Some(Either::N8(g)) => attached_to(g.g.regions().slots, slot).next().is_some(),
            None => false,
        }
    }

    /// Whether the object `handle` names is paired with another (CR 702.95b).
    pub fn is_paired(&mut self, handle: &str) -> bool {
        match &mut self.game {
            Some(Either::N2(g)) => g.is_paired(handle),
            Some(Either::N4(g)) => g.is_paired(handle),
            Some(Either::N8(g)) => g.is_paired(handle),
            None => false,
        }
    }

    /// Whether something may be paid as `handle`'s card enters (CR 614.1c, 614.12a).
    pub fn priced_entry(&mut self, handle: &str) -> bool {
        match &mut self.game {
            Some(Either::N2(g)) => g.priced_entry(handle),
            Some(Either::N4(g)) => g.priced_entry(handle),
            Some(Either::N8(g)) => g.priced_entry(handle),
            None => false,
        }
    }

    /// Whether the Aura card `handle` names put onto the battlefield under `seat`
    /// would stay where it is for want of a permanent to enchant (CR 303.4g,
    /// 303.4i): the engine's own entry rule, not a reading of its type line.
    pub fn aura_stays_unattached(&mut self, seat: u8, handle: &str) -> Option<bool> {
        match &mut self.game {
            Some(Either::N2(g)) => Some(g.aura_stays_unattached(seat, handle)),
            Some(Either::N4(g)) => Some(g.aura_stays_unattached(seat, handle)),
            Some(Either::N8(g)) => Some(g.aura_stays_unattached(seat, handle)),
            None => None,
        }
    }

    /// Whether the card `handle` names offers to forage (CR 701.61a).
    pub fn forages(&mut self, handle: &str) -> bool {
        match &mut self.game {
            Some(Either::N2(g)) => g.forages(handle),
            Some(Either::N4(g)) => g.forages(handle),
            Some(Either::N8(g)) => g.forages(handle),
            None => false,
        }
    }

    /// The subtypes of the cards that may be revealed as the card `handle` names
    /// enters (CR 614.12); empty for any other card.
    pub fn shown_to_enter(&mut self, handle: &str) -> Vec<String> {
        match &mut self.game {
            Some(Either::N2(g)) => g.shown_to_enter(handle),
            Some(Either::N4(g)) => g.shown_to_enter(handle),
            Some(Either::N8(g)) => g.shown_to_enter(handle),
            None => Vec::new(),
        }
    }

    /// `(batch, slot)` of every kept `Cause::Discard` move at or after `since`.
    pub fn discarded_since(&self, since: u64) -> Vec<(u16, u16)> {
        match &self.game {
            Some(Either::N2(g)) => g.log.discarded_since(since),
            Some(Either::N4(g)) => g.log.discarded_since(since),
            Some(Either::N8(g)) => g.log.discarded_since(since),
            None => Vec::new(),
        }
    }

    /// Whether the card in `slot` came from a library to where it is after the discard `batch` (at or after
    /// `since`).
    pub fn came_after_discard(&self, since: u64, batch: u16, slot: u16) -> bool {
        match &self.game {
            Some(Either::N2(g)) => g.log.came_after_discard(since, batch, slot),
            Some(Either::N4(g)) => g.log.came_after_discard(since, batch, slot),
            Some(Either::N8(g)) => g.log.came_after_discard(since, batch, slot),
            None => false,
        }
    }

    /// When an APNAP `HAND` discard round is open for another seat and `seat`
    /// has already been auto-picked (CR 101.3, 101.4), returns `Some(slots)`;
    /// `None` otherwise or before a setup.
    pub fn apnap_hand_picked(&mut self, seat: u8) -> Option<Result<Option<Vec<usize>>, Refusal>> {
        match &mut self.game {
            Some(Either::N2(g)) => Some(g.apnap_hand_picked(seat)),
            Some(Either::N4(g)) => Some(g.apnap_hand_picked(seat)),
            Some(Either::N8(g)) => Some(g.apnap_hand_picked(seat)),
            None => None,
        }
    }

    /// Whether `seat` is a non-active player trying to pass priority first
    /// right after casting a madness spell during a madness trigger's
    /// resolution (CR 117.3b, 608.2g, 702.35a).
    pub fn madness_turn_priority(&mut self, seat: u8) -> Option<Result<bool, Refusal>> {
        match &mut self.game {
            Some(Either::N2(g)) => Some(g.madness_turn_priority(seat)),
            Some(Either::N4(g)) => Some(g.madness_turn_priority(seat)),
            Some(Either::N8(g)) => Some(g.madness_turn_priority(seat)),
            None => None,
        }
    }

    /// Whether `seat` has priority and tried to activate a `{Q}` (`UNTAP_SELF`)
    /// ability on a battlefield permanent it controls that is untapped or a
    /// summoning-sick creature without haste (CR 107.6, 302.6).
    pub fn untap_symbol_blocked(
        &mut self,
        seat: u8,
        handle: &str,
        index: u8,
    ) -> Option<Result<bool, Refusal>> {
        match &mut self.game {
            Some(Either::N2(g)) => Some(g.untap_symbol_blocked(seat, handle, index)),
            Some(Either::N4(g)) => Some(g.untap_symbol_blocked(seat, handle, index)),
            Some(Either::N8(g)) => Some(g.untap_symbol_blocked(seat, handle, index)),
            None => None,
        }
    }

    /// Whether the pending `Choose` decision for `seat` is a proliferate
    /// choice (`CR 701.34a`) and every rejected item in `items` is a live
    /// unmarked battlefield permanent or live unmarked seat.
    pub fn proliferate_unmarked(
        &mut self,
        seat: u8,
        items: &[crate::dsl::Arg],
    ) -> Option<Result<bool, Refusal>> {
        match &mut self.game {
            Some(Either::N2(g)) => Some(g.proliferate_unmarked(seat, items)),
            Some(Either::N4(g)) => Some(g.proliferate_unmarked(seat, items)),
            Some(Either::N8(g)) => Some(g.proliferate_unmarked(seat, items)),
            None => None,
        }
    }

    /// Whether ability `index` on `handle` is a mana ability (CR 605.1a).
    pub fn is_mana_ability(&mut self, handle: &str, index: u8) -> bool {
        match &mut self.game {
            Some(Either::N2(g)) => g.is_mana_ability(handle, index),
            Some(Either::N4(g)) => g.is_mana_ability(handle, index),
            Some(Either::N8(g)) => g.is_mana_ability(handle, index),
            None => false,
        }
    }

    /// The number X a text-defined activation cost of ability `index` of `handle` comes to
    /// (CR 107.3c, 602.2b), `None` when it has none.
    pub fn text_x(&mut self, seat: u8, handle: &str, index: u8) -> Option<u32> {
        match &mut self.game {
            Some(Either::N2(g)) => g.text_x(seat, handle, index),
            Some(Either::N4(g)) => g.text_x(seat, handle, index),
            Some(Either::N8(g)) => g.text_x(seat, handle, index),
            None => None,
        }
    }

    /// Whether ability `index` of `handle` has a life leg and a counter leg in its cost (CR 118.3).
    pub fn x_cost_legs(&mut self, handle: &str, index: u8) -> (bool, bool) {
        match &mut self.game {
            Some(Either::N2(g)) => g.x_cost_legs(handle, index),
            Some(Either::N4(g)) => g.x_cost_legs(handle, index),
            Some(Either::N8(g)) => g.x_cost_legs(handle, index),
            None => (false, false),
        }
    }

    /// Whether the activator of ability `index` of `handle` announces an X (CR 107.3a, 602.2b).
    pub fn announces_x(&mut self, handle: &str, index: u8) -> bool {
        match &mut self.game {
            Some(Either::N2(g)) => g.announces_x(handle, index),
            Some(Either::N4(g)) => g.announces_x(handle, index),
            Some(Either::N8(g)) => g.announces_x(handle, index),
            None => false,
        }
    }

    /// The mana ability of printed line `line` (from 0) of `handle` that adds the line's mode
    /// `mode` (from 0), when the line's modes compiled to one mana ability each; of the ones for
    /// each way to pay a hybrid symbol, one that can be activated now (CR 107.4e).
    pub fn mana_mode(&mut self, handle: &str, line: usize, mode: usize) -> Option<u8> {
        let at = match &mut self.game {
            Some(Either::N2(g)) => g.mana_mode(handle, line, mode),
            Some(Either::N4(g)) => g.mana_mode(handle, line, mode),
            Some(Either::N8(g)) => g.mana_mode(handle, line, mode),
            None => None,
        }?;
        self.is_mana_ability(handle, at).then_some(at)
    }

    /// Whether `seat` can legally take `probe` on `handle` at the present
    /// `Priority` decision.
    pub fn action_legal_now(
        &mut self,
        seat: u8,
        handle: &str,
        probe: ActionProbe,
    ) -> Option<Result<bool, Refusal>> {
        match &mut self.game {
            Some(Either::N2(g)) => Some(g.action_legal_now(seat, handle, probe)),
            Some(Either::N4(g)) => Some(g.action_legal_now(seat, handle, probe)),
            Some(Either::N8(g)) => Some(g.action_legal_now(seat, handle, probe)),
            None => None,
        }
    }
}

impl<G: Layout> Game<G> {
    fn priced_entry(&mut self, handle: &str) -> bool {
        let at = self.live_slot(handle).or_else(|| self.follow(handle));
        let slot = at.and_then(|i| self.g.regions().slots.get(i).copied());
        match (&self.prog, slot) {
            (super::Prog::Real(book), Some(s)) => book.priced(s.card),
            _ => false,
        }
    }
    fn aura_stays_unattached(&mut self, seat: u8, handle: &str) -> bool {
        let Some(si) = self.live_slot(handle).or_else(|| self.follow(handle)) else {
            return false;
        };
        // Only a card of their hand is left out so: a search leaves out what it does not look for.
        let hand = gx_state::zone::hand(usize::from(seat));
        if self
            .g
            .regions()
            .slots
            .get(si)
            .is_none_or(|s| s.zone != hand)
        {
            return false;
        }
        let mut pcx = gx_view::derive::PullCx::new(&self.prog, &mut *self.walk);
        if !gx_core::exec::aura_stays_unattached(&mut *self.g, &mut *self.d, &mut pcx, (si, seat))
            .unwrap_or(false)
        {
            return false;
        }
        // A pick that asks for another kind of card does not ask for this Aura at all; naming it
        // is no answer to that pick.
        let asked = self.control(|g, d, log, env| {
            let mut cx =
                gx_core::control::Ctx::<gx_state::journal::Full, Counts, G, ScenarioTape>::new(
                    g, d, log, env,
                );
            let Some(dec) = cx.decision()? else {
                return Ok(None);
            };
            if dec.kind != ctl::DecisionKind::Choose {
                return Ok(None);
            }
            gx_core::control::choose::posed_offers(&mut cx, dec.frame, si)
        });
        !matches!(asked, Ok(Some(false)))
    }

    fn forages(&mut self, handle: &str) -> bool {
        let card = self.bound(handle).map(|b| b.card);
        matches!((&self.prog, card), (super::Prog::Real(book), Some(c)) if book.forages(c))
    }
    fn shown_to_enter(&mut self, handle: &str) -> Vec<String> {
        let at = self.live_slot(handle).or_else(|| self.follow(handle));
        let slot = at.and_then(|i| self.g.regions().slots.get(i).copied());
        match (&self.prog, slot) {
            (super::Prog::Real(book), Some(s)) => book.shown_to_enter(s.card).to_vec(),
            _ => Vec::new(),
        }
    }

    fn is_paired(&mut self, handle: &str) -> bool {
        let at = self.live_slot(handle).and_then(|i| u16::try_from(i).ok());
        at.is_some_and(|slot| {
            let r = self.g.regions();
            let incarnation = r.slots[usize::from(slot)].incarnation;
            let obj = gx_state::store::ObjRef { slot, incarnation };
            gx_core::marks::link_value(&mut *self.g, obj.to_u32(), gx_core::marks::link::PAIRED)
                != 0
        })
    }

    fn is_decision_source(&mut self, handle: &str) -> Result<bool, Refusal> {
        let Some(dec) = self.pending()? else {
            return Ok(false);
        };
        let Some(slot) = self.live_slot(handle).or_else(|| self.follow(handle)) else {
            return Ok(false);
        };
        let r = self.g.regions();
        let obj = resolve_dest(r.frames, r.control.used, dec.frame)
            .and_then(|res| resolve_obj(r.frames, res));
        Ok(obj.is_some_and(|o| source_slot(r.slots, o) == Some(slot)))
    }

    fn apnap_hand_picked(&mut self, seat: u8) -> Result<Option<Vec<usize>>, Refusal> {
        use core::mem::offset_of;
        use gx_core::control::choose::{APNAP, kind};
        use gx_state::store::d04_control_stack::FrameChoose;
        use gx_state::zone;

        let Some(dec) = self.pending()? else {
            return Ok(None);
        };
        if dec.kind != ctl::DecisionKind::Choose || dec.answerer == seat {
            return Ok(None);
        }
        let n = self.n().max(1);
        let r = self.g.regions();
        let Some(f) = ctl::frame_at(r.frames, r.control.used, dec.frame)
            .filter(|f| f.kind == FrameKind::Choose)
        else {
            return Ok(None);
        };
        let at = usize::from(f.at);
        let ck = r
            .frames
            .get(at + offset_of!(FrameChoose, ckind))
            .copied()
            .unwrap_or(0);
        if ck & APNAP == 0 || ck & 0x0f != kind::HAND {
            return Ok(None);
        }
        let reg = r
            .frames
            .get(at + offset_of!(FrameChoose, reg))
            .copied()
            .unwrap_or(0);
        if reg.checked_sub(2) == Some(seat) {
            return Ok(None);
        }
        let start = r
            .frames
            .get(at + offset_of!(FrameChoose, start))
            .copied()
            .unwrap_or(0);
        let rel = |s: u8| (usize::from(s) % n + n - usize::from(start) % n) % n;
        if rel(seat) >= rel(dec.answerer) {
            return Ok(None);
        }
        let set_at = at + FrameChoose::SIZE;
        let hand = zone::hand(usize::from(seat));
        let mut picked = Vec::new();
        for &sl in zone::segment(r.order, r.zones, r.index, hand) {
            let si = usize::from(sl);
            let b = r.frames.get(set_at + si / 8).copied().unwrap_or(0);
            if b & (1 << (si % 8)) != 0 {
                picked.push(si);
            }
        }
        Ok(Some(picked))
    }

    /// The byte at `off` of the frame `dec` asks from, of a `Choose` frame only when `choose`.
    pub(super) fn choose_byte(
        &mut self,
        dec: &ctl::Decision,
        choose: bool,
        off: usize,
    ) -> Option<u8> {
        let r = self.g.regions();
        ctl::frame_at(r.frames, r.control.used, dec.frame)
            .filter(|f| !choose || f.kind == FrameKind::Choose)
            .and_then(|f| r.frames.get(usize::from(f.at) + off).copied())
    }

    pub(super) fn pending_choice(&mut self) -> Result<Option<PendingChoice>, Refusal> {
        use gx_core::control::{DecisionKind, Topic};
        use gx_state::store::d04_control_stack::FrameChoose;
        let Some(dec) = self.pending()? else {
            return Ok(None);
        };
        if dec.kind != DecisionKind::Choose {
            return Ok(None);
        }
        let ckind = self
            .choose_byte(&dec, true, core::mem::offset_of!(FrameChoose, ckind))
            .map(|c| c & 0x0f);
        let mut choices = Vec::new();
        let mut done = false;
        for c in self.legal_codes(&dec)? {
            if gx_core::legal::class_of(c) == class::CHOOSE {
                choices.push(gx_core::legal::arg_of(c));
            } else if gx_core::legal::class_of(c) == class::DONE {
                done = true;
            }
        }
        // A modal trigger's mode is the `TriggerOrder` frame's announce stage
        // (CR 603.3c); its divided shares report `Asked::Share` (CR 603.3d,
        // 601.2d) and are not modes. A spell's mode is the cast frame's (601.2b).
        let trigger = {
            let r = self.g.regions();
            ctl::frame_at(r.frames, r.control.used, dec.frame)
                .is_some_and(|f| f.kind == FrameKind::TriggerOrder)
        };
        let asked = gx_core::control::cast::asked(&mut *self.g, &self.prog, dec.frame);
        let mode = (trigger
            && dec.topic == Topic::Announce
            && !matches!(asked, Some(gx_core::control::cast::Asked::Share)))
            || matches!(asked, Some(gx_core::control::cast::Asked::Mode));
        let kick = matches!(asked, Some(gx_core::control::cast::Asked::Kick(_, false)));
        let required = self
            .pending()?
            .and_then(|d| self.choose_frame_bounds(&d))
            .map_or(0, |(min, _, picked)| min.saturating_sub(picked));
        let seat = self.asked_seat(&dec);
        let exert = self.exert_asked(&dec);
        let splice = self.splice_picks(&dec);
        let options = (ckind == Some(ckind::OPTION) || ckind == Some(ckind::FLOW))
            .then(|| self.options_of(&dec))
            .or_else(|| self.merges(&dec).then_some(Options::Merge));
        let asks = self.asks(&dec, options, choices.len());
        let decline = self.commander_decline(&dec, &choices);
        let untaps =
            self.choose_byte(&dec, false, core::mem::offset_of!(FrameChoose, reg)) == Some(1);
        let entry = self.entry_of(&dec, ckind, &choices)?;
        Ok(Some(PendingChoice {
            decline,
            entry,
            splice,
            kick,
            untaps,
            names: ckind == Some(gx_core::control::choose::kind::NAME),
            exert,
            options,
            either_each: asks.either_each,
            words: asks.words,
            offers: asks.offers,
            topic: topic_name(dec.topic),
            required,
            ckind,
            choices,
            done,
            mode,
            seat,
        }))
    }

    /// What `dec` asks as something enters, `None` for another question.
    fn entry_of(
        &mut self,
        dec: &ctl::Decision,
        ckind: Option<u8>,
        choices: &[u32],
    ) -> Result<Option<EntryAsk>, Refusal> {
        Ok(if ckind == Some(ckind::WORD) {
            Some(self.entry_asked(dec)?)
        } else if ckind == Some(ckind::OBJECT) {
            Some(self.entry_asked(dec)?).filter(|e| *e == EntryAsk::Price)
        } else if ckind == Some(gx_core::control::choose::kind::TYPE) {
            let lands = gx_front::lower::chosen::BASIC_LANDS.map(|w| self.prog.subtype_id(w));
            let land = |c: &u32| lands.contains(&u16::try_from(*c).ok());
            (!choices.is_empty() && choices.iter().all(land)).then_some(EntryAsk::BasicLand)
        } else {
            None
        })
    }

    fn mana_mode(&mut self, handle: &str, line: usize, mode: usize) -> Option<u8> {
        let slot = self.live_slot(handle)?;
        let cf = self.ability_face(slot)?;
        let ways = super::oracle::printed::mana_choice(&self.prog, cf, line, mode);
        for &i in &ways {
            let o = ctl::activate::operand(u16::try_from(slot).ok()?, i);
            let code = gx_core::legal::code(gx_core::legal::class::MANA, o);
            if self.listed(code).ok()? {
                return Some(i);
            }
        }
        ways.first().copied()
    }

    /// What the entry choice `dec` of two answers asks (CR 614.1c).
    fn entry_asked(&mut self, dec: &ctl::Decision) -> Result<EntryAsk, Refusal> {
        use super::{Counts, Full, ScenarioTape};
        use gx_core::chosen::{
            COUNTER_CHOICE_LINK, ENTER_PRICE_LINK, RIOT_LINK, TRIBUTE_LINK, UNLEASH_LINK,
        };
        use gx_core::marks::link::{CHOSEN_CARD_TYPE, CHOSEN_PARITY};
        let link = self.control(|g, d, log, env| {
            let mut cx = ctl::Ctx::<Full, Counts, G, ScenarioTape>::new(g, d, log, env);
            Ok(cx
                .frame(dec.frame)
                .and_then(|f| ctl::choose::entry_link(&mut cx, f)))
        })?;
        Ok(match link {
            Some(RIOT_LINK | UNLEASH_LINK | TRIBUTE_LINK) => EntryAsk::Counter,
            Some(ENTER_PRICE_LINK) => EntryAsk::Price,
            Some(COUNTER_CHOICE_LINK) => EntryAsk::CounterKind,
            Some(CHOSEN_PARITY) => EntryAsk::Parity,
            Some(CHOSEN_CARD_TYPE) => EntryAsk::CardType,
            _ => EntryAsk::Other,
        })
    }

    /// Whether `dec` is a cast's splice picks: a `Choose` of hand cards that
    /// delivers to a `Cast` frame (CR 702.47a, 601.2b).
    fn splice_picks(&mut self, dec: &ctl::Decision) -> bool {
        use gx_state::store::d04_control_stack::FrameChoose;
        let r = self.g.regions();
        let Some(f) = ctl::frame_at(r.frames, r.control.used, dec.frame)
            .filter(|f| f.kind == FrameKind::Choose)
        else {
            return false;
        };
        let at = usize::from(f.at);
        let ck = r.frames.get(at + core::mem::offset_of!(FrameChoose, ckind));
        let dest = at + core::mem::offset_of!(FrameChoose, dest);
        let Some(&[lo, hi]) = r.frames.get(dest..dest + 2) else {
            return false;
        };
        ck == Some(&gx_core::control::choose::kind::HAND)
            && ctl::frame_at(r.frames, r.control.used, u16::from_le_bytes([lo, hi]))
                .is_some_and(|d| d.kind == FrameKind::Cast)
    }

    fn copy_kept_target(&mut self) -> Option<Option<u32>> {
        let dec = self.pending().ok()??;
        if dec.kind != ctl::DecisionKind::Choose || dec.topic != ctl::Topic::Target {
            return None;
        }
        let r = self.g.regions();
        let f = ctl::frame_at(r.frames, r.control.used, dec.frame)?;
        super::snapshot::copy_kept_target(r.frames, r.slots, r.targets, f)
    }

    /// The decline code of an open replacement whose only entry is a commander's
    /// 903.9b rules entry (the owner applies or declines it), read from the
    /// legal list; `None` for any other decision.
    fn commander_decline(&mut self, dec: &ctl::Decision, choices: &[u32]) -> Option<u32> {
        use gx_core::control::Topic;
        if dec.topic != Topic::Replacement {
            return None;
        }
        let f = {
            let r = self.g.regions();
            ctl::frame_at(r.frames, r.control.used, dec.frame)?
        };
        let cand = ctl::replace::choices(&mut *self.g, f);
        let mut cx = gx_view::derive::PullCx::new(&self.prog, &mut *self.walk);
        let idx =
            gx_view::repl_index::pull(&*self.g, &mut *self.d, &self.prog, &mut cx.work).ok()?;
        let i = gx_view::repl_index::first(&cand)?;
        let owner_decides = gx_view::repl_index::commander::owner_decides(&idx.entry(i));
        let no = 0x8000 | i as u32;
        (owner_decides && choices.contains(&no)).then_some(no)
    }

    fn madness_turn_priority(&mut self, seat: u8) -> Result<bool, Refusal> {
        use gx_state::event::emit::cast_as;
        use gx_state::zone;
        use gx_view::derive::Program as _;
        let Some(dec) = self.pending()? else {
            return Ok(false);
        };
        let active = self.g.regions().turn_plan.active;
        if dec.kind != ctl::DecisionKind::Priority
            || dec.answerer != active
            || active == seat
            || self.priority_passes(Some(dec)) != 0
        {
            return Ok(false);
        }
        let r = self.g.regions();
        let Some(&top) = zone::segment(r.order, r.zones, r.index, zone::stack(r.n)).last() else {
            return Ok(false);
        };
        let Some(s) = r.slots.get(usize::from(top)) else {
            return Ok(false);
        };
        Ok(s.stack_source == 0
            && s.controller() == seat
            && s.cast_as != cast_as::NORMAL
            && self.prog.madness_cost(s.card, s.face).is_some())
    }

    fn untap_symbol_blocked(&mut self, seat: u8, handle: &str, index: u8) -> Result<bool, Refusal> {
        use gx_prog::spell_legs::UNTAP_SELF;
        use gx_state::zone::status;
        use gx_view::derive::Buffer as _;
        use gx_view::{act_sets, chars};
        let Some(dec) = self.pending()? else {
            return Ok(false);
        };
        if dec.kind != ctl::DecisionKind::Priority || dec.answerer != seat {
            return Ok(false);
        }
        let Some(slot) = self.live_slot(handle) else {
            return Ok(false);
        };
        let r_st = {
            let r = self.g.regions();
            battlefield_status(r.slots, r.n, slot)
        };
        let Some(st) = r_st else {
            return Ok(false);
        };
        let Some((card, face)) = self.ability_face(slot) else {
            return Ok(false);
        };
        let v = self.d.view();
        if chars::controller_at(&v, slot) != Some(seat) {
            return Ok(false);
        }
        let Some(e) = chars::get(&v, slot) else {
            return Ok(false);
        };
        let Some(ab) = act_sets::ability_at(&self.prog, &v, Some((card, face)), slot, index) else {
            return Ok(false);
        };
        if !ab.costs.iter().any(|l| l.kind == UNTAP_SELF) {
            return Ok(false);
        }
        let untapped = st & status::TAPPED == 0;
        let sick = st & status::SICK != 0
            && chars::types(&e) & (1 << 3) != 0
            && !chars::has(&e, chars::kw::HASTE);
        Ok(untapped || sick)
    }

    fn is_proliferate_choose(&mut self, dec: &ctl::Decision) -> bool {
        use core::mem::offset_of;
        use gx_core::control::choose::{MIXED, kind};
        use gx_state::store::d04_control_stack::FrameChoose;
        let r = self.g.regions();
        let Some(f) = ctl::frame_at(r.frames, r.control.used, dec.frame)
            .filter(|f| f.kind == FrameKind::Choose)
        else {
            return false;
        };
        let at = usize::from(f.at);
        let byte = |off: usize| r.frames.get(at + off).copied().unwrap_or(0);
        if byte(offset_of!(FrameChoose, ckind)) != kind::OBJECT | MIXED
            || byte(offset_of!(FrameChoose, min)) != 0
        {
            return false;
        }
        let Some(res) = resolve_dest(r.frames, r.control.used, dec.frame) else {
            return false;
        };
        let Some(slot) = resolve_obj(r.frames, res)
            .and_then(|o| gx_state::store::resolve(r.slots, o))
            .and_then(|si| r.slots.get(usize::from(si)))
        else {
            return false;
        };
        ctl::resolve::effect_of(&self.prog, slot)
            .is_some_and(|sp| prev_op_is_proliferate(sp.ops, sp.consts, usize::from(res.pc)))
    }

    fn proliferate_unmarked(
        &mut self,
        seat: u8,
        items: &[crate::dsl::Arg],
    ) -> Result<bool, Refusal> {
        let Some(dec) = self.pending()? else {
            return Ok(false);
        };
        if dec.kind != ctl::DecisionKind::Choose
            || dec.answerer != seat
            || !self.is_proliferate_choose(&dec)
        {
            return Ok(false);
        }
        let offered: Vec<u32> = self
            .legal_codes(&dec)?
            .into_iter()
            .filter(|&c| gx_core::legal::class_of(c) == class::CHOOSE)
            .collect();
        let mut saw_unmarked = false;
        for item in items {
            match self.check_proliferate_item(item, &offered) {
                Some(true) => saw_unmarked = true,
                Some(false) => {}
                None => return Ok(false),
            }
        }
        Ok(saw_unmarked)
    }

    fn is_mana_ability(&mut self, handle: &str, index: u8) -> bool {
        self.ability_is(handle, index, |ab| ab.mana)
    }

    /// The [`may::bits`](super::oracle::may::bits) of the face the object in `slot` shows.
    fn may_bits(&mut self, slot: usize) -> Option<u8> {
        let (card, face) = self.ability_face(slot)?;
        Some(match &self.prog {
            super::Prog::Real(book) => book.may_bits(card, face),
            super::Prog::Scen(_) => 0,
        })
    }

    fn learns(&mut self, handle: &str) -> bool {
        let bits = self.live_slot(handle).and_then(|s| self.may_bits(s));
        bits.is_some_and(|b| b & super::oracle::may::LEARN != 0)
    }

    fn offer_of(&mut self, slot: usize) -> Option<(usize, Offer)> {
        use super::oracle::may;
        use gx_prog::op::{Instr, Opcode};
        let none = gx_state::store::ObjRef::NONE;
        let obj = gx_state::store::ObjRef {
            slot: u16::try_from(slot).ok()?,
            ..none
        };
        let r = self.g.regions();
        let source = source_slot(r.slots, obj)?;
        let codes: Vec<Opcode> = ctl::resolve::effect_of(&self.prog, r.slots.get(slot)?)?
            .ops
            .iter()
            .filter_map(|o| Instr::decode(*o).ok().map(|i| i.op))
            .collect();
        let bits = self.may_bits(source)?;
        let r = self.g.regions();
        let aim = sole_aim(r.slots, r.targets, obj);
        let has = |of: &[Opcode]| codes.iter().any(|c| of.contains(c));
        let offer = Offer {
            may: bits & may::ANY != 0,
            other: bits & may::OTHER != 0,
            told: bits & may::TOLD != 0,
            aim,
            choice: has(&[
                Opcode::ChooseMay,
                Opcode::ChooseObj,
                Opcode::ChooseObjs,
                Opcode::ChooseHand,
                Opcode::ChooseSeat,
                Opcode::ChooseNumber,
                Opcode::ChooseValue,
                Opcode::Search,
                Opcode::PayCost,
            ]),
        };
        Some((source, offer))
    }

    fn announces_x(&mut self, handle: &str, index: u8) -> bool {
        self.ability_is(handle, index, gx_core::control::activate::announces_x)
    }

    /// Whether ability `index` of `handle` has a life cost leg and a counter cost leg (CR 118.3).
    pub fn x_cost_legs(&mut self, handle: &str, index: u8) -> (bool, bool) {
        let out = std::cell::Cell::new((false, false));
        self.ability_is(handle, index, |ab| {
            use gx_prog::{spell::leg, spell_legs as l};
            out.set((
                ab.costs
                    .iter()
                    .any(|c| matches!(c.kind, leg::LIFE | l::LIFE_HALF | l::LIFE_X)),
                ab.costs.iter().any(|c| {
                    matches!(
                        c.kind,
                        leg::REMOVE_COUNTERS_SELF
                            | l::REMOVE_COUNTERS_SELF_X
                            | l::REMOVE_COUNTERS_FROM
                            | l::REMOVE_COUNTERS_AMONG
                    )
                }),
            ));
            false
        });
        out.get()
    }

    fn text_x(&mut self, seat: u8, handle: &str, index: u8) -> Option<u32> {
        use super::{Counts, Full, ScenarioTape};
        use gx_view::derive::Buffer;
        let slot = self.live_slot(handle)?;
        let at = self.ability_face(slot)?;
        let slot = u16::try_from(slot).ok()?;
        self.control(|g, d, log, env| {
            let mut cx = ctl::Ctx::<Full, Counts, G, ScenarioTape>::new(g, d, log, env);
            cx.pull(gx_view::derive::ViewId::Chars)?;
            let v = cx.d.view();
            let Some(ab) = gx_view::act_sets::ability_at(
                cx.env.derive.prog,
                &v,
                Some(at),
                usize::from(slot),
                index,
            ) else {
                return Ok(None);
            };
            gx_core::control::activate::text_x(&mut cx, seat, slot, &ab)
        })
        .ok()
        .flatten()
    }

    /// Whether ability `index` of `handle` is there and is what `like` says.
    fn ability_is(
        &mut self,
        handle: &str,
        index: u8,
        like: impl Fn(&gx_prog::spell::Ability<'_>) -> bool,
    ) -> bool {
        let Some(slot) = self.live_slot(handle) else {
            return false;
        };
        let at = self.ability_face(slot);
        let v = gx_view::derive::Buffer::view(&*self.d);
        gx_view::act_sets::ability_at(&self.prog, &v, at, slot, index).is_some_and(|ab| like(&ab))
    }

    fn action_legal_now(
        &mut self,
        seat: u8,
        handle: &str,
        probe: ActionProbe,
    ) -> Result<bool, Refusal> {
        use {super::Special as S, gx_core::control::land, gx_core::legal::code};
        use {gx_prog::spell::Timing, gx_state::zone, gx_view::ce::part::Program as _};
        let Some(dec) = self
            .pending()?
            .filter(|d| d.kind == ctl::DecisionKind::Priority && d.answerer == seat)
        else {
            return Ok(false);
        };
        let Some(slot) = self.live_slot(handle) else {
            return Ok(false);
        };
        let legal = self.legal_codes(&dec)?;
        let (face, mode, complete) = match probe {
            ActionProbe::Cast(f, m, c) => (f, m, c),
            ActionProbe::Special(S::FaceDown) => (0, 6, false),
            ActionProbe::Activate(i) => {
                let o = gx_core::control::activate::operand(slot as u16, i);
                return Ok(legal.contains(&code(class::ACTIVATE, o))
                    || legal.contains(&code(class::MANA, o)));
            }
            ActionProbe::Special(kind) => {
                let act = match kind {
                    S::TurnUp => land::action::TURN_FACE_UP,
                    S::Suspend => land::action::SUSPEND,
                    S::Foretell => land::action::FORETELL,
                    S::Plot => land::action::PLOT,
                    S::EndEffect => land::action::END_EFFECT,
                    S::UnlockLeft => land::action::UNLOCK_LEFT,
                    S::UnlockRight => land::action::UNLOCK_RIGHT,
                    S::FaceDown => return Ok(false),
                };
                return Ok(
                    legal.contains(&code(class::SPECIAL, land::operand(slot as u16, act as u8)))
                );
            }
        };
        let want = code(
            class::CAST,
            gx_core::control::cast::operand(slot as u16, face, mode),
        );
        if legal.contains(&want) {
            return Ok(true);
        }
        if complete && self.pool_units(usize::from(seat)) == 0 {
            let r = self.g.regions();
            let s = r.slots.get(slot);
            return Ok(s.is_some_and(|s| {
                (s.zone == zone::hand(usize::from(seat))
                    || s.zone == zone::exile(r.n)
                    || s.zone == zone::command(r.n))
                    && self
                        .prog
                        .spell(s.card, face)
                        .is_some_and(|sp| sp.timing == Timing::Instant)
            }));
        }
        Ok(false)
    }

    /// `Some(false)` when `item` is already offered, `Some(true)` when it is a
    /// live unmarked battlefield permanent or unmarked live seat, `None` when
    /// it is illegal for another reason.
    fn check_proliferate_item(&mut self, item: &crate::dsl::Arg, offered: &[u32]) -> Option<bool> {
        use crate::dsl::Arg;
        use gx_core::legal::{code, operand::OBJECT_BASE};
        use gx_state::store::d13_multiplayer::SeatHeader;
        use gx_state::zone::{self, status};
        match item {
            Arg::Handle(h) => {
                let slot = self.live_slot(h)?;
                let c = code(class::CHOOSE, OBJECT_BASE + slot as u32);
                if offered.contains(&c) {
                    return Some(false);
                }
                let r = self.g.regions();
                let s = r.slots.get(slot)?;
                let live_bf =
                    s.zone == zone::battlefield(r.n) && s.status & status::PHASED_OUT == 0;
                let unmarked =
                    (s.counters_0 | s.counters_1 | s.counters_2) == 0 && s.spill == zone::END;
                (live_bf && unmarked).then_some(true)
            }
            Arg::Seat(p) => {
                let c = code(class::CHOOSE, u32::from(p.0));
                if offered.contains(&c) {
                    return Some(false);
                }
                let r = self.g.regions();
                let left = r
                    .header
                    .seat_fields
                    .get(core::mem::offset_of!(SeatHeader, left))
                    .copied()
                    .unwrap_or(0);
                let live = usize::from(p.0) < r.n && left & (1 << p.0) == 0;
                let of = gx_state::event::counter::of_seat;
                let unmarked = gx_state::event::counter::SEAT_KINDS
                    .iter()
                    .all(|&k| of(r.seats, r.seat_facts, usize::from(p.0), k) == 0);
                (live && unmarked).then_some(true)
            }
            _ => None,
        }
    }
}

fn battlefield_status(
    slots: &[gx_state::store::d01_store_identity_zones::Slot],
    n: usize,
    slot: usize,
) -> Option<u16> {
    use gx_state::zone::{self, status};
    let s = slots.get(slot)?;
    (s.zone == zone::battlefield(n) && s.status & status::PHASED_OUT == 0).then_some(s.status)
}

fn prev_op_is_proliferate(
    ops: &[gx_prog::op::d02_ir_program_filters::Op],
    consts: &[u32],
    pc: usize,
) -> bool {
    use gx_prog::op::{Arg, Instr, Opcode, choose_objs};
    let Some((add, ch)) = pc.checked_sub(2).and_then(|i| {
        Some((
            Instr::decode(*ops.get(i)?).ok()?,
            Instr::decode(*ops.get(i + 1)?).ok()?,
        ))
    }) else {
        return false;
    };
    ch.op == Opcode::ChooseObjs
        && add.op == Opcode::Add
        && add.args[0] == ch.args[2]
        && matches!(
            add.args[2],
            Arg::Const(k)
                if consts.get(usize::from(k)).is_some_and(|&w| choose_objs::unpack(w).3 == choose_objs::COUNTERS)
        )
}

/// The word a scenario uses for what a question is about.
fn topic_name(t: gx_core::control::Topic) -> &'static str {
    use gx_core::control::Topic;
    match t {
        Topic::Plain => "plain",
        Topic::Mana => "mana",
        Topic::Target => "target",
        Topic::Announce => "announce",
        Topic::Hand => "hand",
        Topic::Permanent => "permanent",
        Topic::YesNo => "yesno",
        Topic::Replacement => "replacement",
        Topic::StateBased => "statebased",
        Topic::Library => "library",
    }
}

/// The one target of the stack object `obj`, when it has exactly one (CR 115.1).
fn sole_aim(
    slots: &[super::StoreSlot],
    targets: &[gx_state::store::ObjRef],
    obj: gx_state::store::ObjRef,
) -> Option<Aim> {
    use gx_state::event::stack_word;
    let (first, n) = stack_word::run(slots.get(usize::from(obj.slot))?.targets_at)?;
    let &[t] = targets.get(first..first + n.min(8))? else {
        return None;
    };
    let raw = t.to_u32();
    if raw < gx_core::exec::SEAT_LIMIT {
        return u8::try_from(raw).ok().map(Aim::Seat);
    }
    gx_state::store::resolve(slots, t).map(|s| Aim::Slot(usize::from(s)))
}
