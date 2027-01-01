//! `gx-scenario::vizier::forms`: answers the suite gives in another form than
//! the engine asks
//! ([docs/compliance.md](../../../../docs/compliance.md#driving)).

use super::Driver;
use crate::dsl::{Arg, Verb, Zone};
use crate::run::engine::{GameRead, ObjectRead, Options, PendingChoice, ckind};
use gx_core::legal::operand::OBJECT_BASE;
use gx_oracle::vizier::Refusal;
use gx_oracle::vizier::case::{Act, PickList, Target};

/// 02-signature card type bits.
const PLANESWALKER: u16 = 1 << 11;
const BATTLE: u16 = 1 << 1;

/// The objects of `seat`'s `zone`, top first.
fn objects(r: &GameRead, zone: Zone, seat: usize) -> &[ObjectRead] {
    r.zones
        .iter()
        .find(|z| z.0 == zone && z.1.map(usize::from) == Some(seat))
        .map_or(&[], |z| &z.2)
}

/// Whether `word` is a boolean.
fn boolean(word: &str) -> Option<bool> {
    ["true", "false"]
        .into_iter()
        .find(|b| word.eq_ignore_ascii_case(b))
        .map(|b| b == "true")
}

impl Driver<'_> {
    /// Takes `a` when the suite words it unlike the engine's question;
    /// `false` leaves it to the ordinary answer.
    pub(super) fn answer_form(&mut self, a: &Act) -> Result<bool, Refusal> {
        if let Act::ChooseMany { by, picks } | Act::ChooseOrdered { by, picks } = a
            && self.act_with_hand(*by, picks)?
        {
            return Ok(true);
        }
        match a {
            Act::Choose { by, value, .. } => {
                Ok(self.named_defender(*by, value)? || self.named_top_card(*by, value)?)
            }
            Act::ChooseMany {
                by,
                picks: PickList::Targets(ts),
            } => match ts.as_slice() {
                [one] => self.named_top_card(*by, one),
                _ => Ok(false),
            },
            Act::ChooseWord { by, of, word, .. } => match boolean(word) {
                Some(yes) => Ok(self.pile(*by, yes)? || self.no_outside_card(*by, of, yes)?),
                None => Ok(false),
            },
            _ => Ok(false),
        }
    }

    /// The attack of each copy the case named with its yes, once the engine
    /// has made the copies and asks (CR 702.116a): the engine asks every "you
    /// may" first, the suite names the defender in the same word.
    pub(super) fn answer_copies(&mut self) -> Result<(), Refusal> {
        while !self.copies.is_empty()
            && let Some(seat) = self.eng.defender_seat()
            && let Some((by, _, at)) = self.copies.iter().rfind(|c| c.1 == seat).cloned()
            && self.named_defender(by, &at)?
        {}
        Ok(())
    }

    fn pending_of(&mut self, options: Options) -> Result<Option<PendingChoice>, Refusal> {
        Ok(self
            .pending_choice()?
            .filter(|p| p.options == Some(options)))
    }

    /// The defender of a creature put onto the battlefield attacking, by name
    /// (CR 508.4). The engine numbers the opponents in seat order, then their
    /// planeswalkers in object order.
    fn named_defender(&mut self, by: usize, value: &Target) -> Result<bool, Refusal> {
        let Some(p) = self.pending_of(Options::Defender)? else {
            return Ok(false);
        };
        let r = self.read()?;
        let active = usize::from(r.active);
        let only = self.eng.defender_seat().map(usize::from);
        let opponent = |s: usize| {
            s != active && only.is_none_or(|o| o == s) && r.seats.get(s).is_some_and(|x| !x.left)
        };
        let permanents = || {
            r.zones
                .iter()
                .filter(|z| z.0 == Zone::Battlefield)
                .flat_map(|z| &z.2)
        };
        // A battle's protector is not read: the list could not be rebuilt. One
        // player's own list holds no battle (CR 702.116a).
        if only.is_none() && permanents().any(|o| o.types & BATTLE != 0) {
            return Ok(false);
        }
        let mut walkers: Vec<&ObjectRead> = permanents()
            .filter(|o| o.types & PLANESWALKER != 0 && opponent(usize::from(o.controller)))
            .collect();
        walkers.sort_by_key(|o| o.slot);
        let players: Vec<usize> = (0..self.case.labels.len())
            .filter(|&s| opponent(s))
            .collect();
        if players.len() + walkers.len() != p.choices.len() {
            return Ok(false);
        }
        let at = match value {
            Target::Player(q) => players.iter().position(|s| s == q),
            Target::Object(o) => {
                let Arg::Handle(h) = self.handle(o)? else {
                    return Ok(false);
                };
                walkers
                    .iter()
                    .position(|w| w.handles.contains(&h))
                    .map(|i| players.len() + i)
            }
        };
        let at = at.ok_or_else(|| Refusal::illegal("not a defender the engine offers"))?;
        let at = i64::try_from(at).map_err(|_| Refusal::fault("a defender's number"))?;
        self.apply(by, Verb::Choose, vec![Arg::Int(at)])?;
        Ok(true)
    }

    /// "You may exile it" or "may put that card on the bottom" (clash, CR 701.30c):
    /// naming the card looked at, the top of a player's library, says yes (CR 608.2d).
    fn named_top_card(&mut self, by: usize, value: &Target) -> Result<bool, Refusal> {
        let top_opt = self.pending_of(Options::TopCard)?.is_some();
        let may = self
            .pending_choice()?
            .is_some_and(|p| p.topic == "yesno" && p.ckind == Some(ckind::FLOW));
        if !top_opt && !may {
            return Ok(false);
        }
        let Target::Object(o) = value else {
            return Ok(false);
        };
        // A name that is of no card, as the ability's own, is an answer of another form.
        let Some(h) = self.handles.get(o).cloned() else {
            return Ok(false);
        };
        let r = self.read()?;
        let matched = if top_opt {
            (0..r.seats.len())
                .filter_map(|s| objects(&r, Zone::Library, s).first())
                .any(|top| top.handles.contains(&h))
        } else {
            objects(&r, Zone::Library, by)
                .first()
                .is_some_and(|top| top.handles.contains(&h))
        };
        if !matched {
            return Ok(false);
        }
        self.apply(by, Verb::Choose, vec![Arg::Word("yes".into())])?;
        Ok(true)
    }

    /// The pile to take: the suite's `false` is the first pile, the one the
    /// separator named, which is the engine's `yes` (CR 700.3).
    fn pile(&mut self, by: usize, yes: bool) -> Result<bool, Refusal> {
        if self.pending_of(Options::Pile)?.is_none() {
            return Ok(false);
        }
        let word = if yes { "no" } else { "yes" };
        self.apply(by, Verb::Choose, vec![Arg::Word(word.into())])?;
        Ok(true)
    }

    /// "Learn" is two booleans to the suite: a card from outside the game,
    /// which the engine never offers, then the discard (CR 701.48a). A first
    /// `false` of two says nothing to an optional pick from the hand, and with
    /// an empty hand, where nothing is asked, neither boolean does.
    fn no_outside_card(&mut self, by: usize, of: &str, yes: bool) -> Result<bool, Refusal> {
        let word_by = |a: Option<&Act>| match a {
            Some(Act::ChooseWord { by: b, word, .. }) if *b == by => boolean(word),
            _ => None,
        };
        let next = word_by(self.case.actions.get(self.at + 1));
        let last = self
            .at
            .checked_sub(1)
            .and_then(|i| self.case.actions.get(i));
        let before = self
            .at
            .checked_sub(2)
            .and_then(|i| self.case.actions.get(i));
        let second = word_by(last) == Some(false) && word_by(before) != Some(false);
        let first = !yes && next.is_some() && word_by(last) != Some(false);
        if !first && !second {
            return Ok(false);
        }
        // Only a card that says "learn" has these two answers, and only its controller's.
        let Some(h) = self.handles.get(of).cloned() else {
            return Ok(false);
        };
        let slot = self.eng.handle_slot(&h);
        let p = self.pending_choice()?;
        let r = self.read()?;
        let theirs = r
            .zones
            .iter()
            .flat_map(|z| &z.2)
            .any(|o| Some(o.slot) == slot && usize::from(o.controller) == by);
        if !theirs || !self.eng.learns(&h) {
            return Ok(false);
        }
        let hand = objects(&r, Zone::Hand, by);
        match p {
            None => Ok(hand.is_empty() && r.decision.is_some_and(|d| d.1 == "priority")),
            Some(p) => Ok(first
                && p.done
                && p.topic == "permanent"
                && p.ckind == Some(ckind::OBJECT)
                && !p.choices.is_empty()
                && p.choices.iter().all(|c| {
                    hand.iter()
                        .any(|o| u32::try_from(o.slot).is_ok_and(|s| *c == OBJECT_BASE + s))
                })),
        }
    }
}
