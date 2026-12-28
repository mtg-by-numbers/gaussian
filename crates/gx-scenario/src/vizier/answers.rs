//! `gx-scenario::vizier::answers`: the corpus's answers the engine takes in
//! another shape: a named opponent at a question asked once for each of them
//! (CR 702.116a), an empty list at an optional target stage (CR 115.6,
//! 603.3d), a lone legal announcement (CR 107.3b), and a regeneration shield
//! named by number (CR 701.19a, 616.1).

use super::Driver;
use crate::dsl::{Arg, Verb};
use crate::run::engine::{GameRead, ObjectRead, ShieldGroup};
use gx_oracle::vizier::Refusal;
use gx_oracle::vizier::case::Target;

/// What the driver remembers of the regeneration shields before an action.
#[derive(Default)]
pub(super) struct ShieldSnap {
    /// Shields standing, by recipient.
    before: Vec<ShieldGroup>,
    /// `ShieldUse` events kept so far.
    uses: u32,
    /// A number was taken for this action's regeneration.
    used: bool,
}

impl Driver<'_> {
    /// A named player at a yes/no question asked for one opponent: the
    /// opponent it is about is yes, any other player is not a legal answer.
    /// A planeswalker says yes for its controller; the copy attacks it, which
    /// the engine asks once the copies are made ([`Driver::answer_copies`]; CR
    /// 508.4, 702.116a). `Ok(false)` when no such question is open or the
    /// answer is any other object.
    pub(super) fn answer_opponent(&mut self, by: usize, who: &Target) -> Result<bool, Refusal> {
        let Some(asked) = self.pending_choice()?.and_then(|c| c.seat) else {
            return Ok(false);
        };
        let named = match who {
            Target::Player(p) => *p,
            // The player asked answers for themselves, with an object of
            // their own: not a myriad copy's defender.
            Target::Object(_) if usize::from(asked) == by => return Ok(false),
            Target::Object(_) => {
                let slots = self.object_slots(std::slice::from_ref(who));
                let read = self.read()?;
                let walker = read
                    .zones
                    .iter()
                    .filter(|z| z.0 == crate::dsl::Zone::Battlefield)
                    .flat_map(|z| &z.2)
                    .find(|o| slots.contains(&o.slot) && o.types & (1 << 11) != 0);
                let Some(walker) = walker else {
                    return Ok(false);
                };
                usize::from(walker.controller)
            }
        };
        if named != usize::from(asked) {
            return Err(Refusal::illegal("not the opponent the question is about"));
        }
        self.copies.push((by, asked, who.clone()));
        self.apply(by, Verb::Choose, vec![Arg::Word("yes".into())])?;
        Ok(true)
    }

    /// An empty list at an open target stage that offers `DONE`: it leaves
    /// that target and the rest of its word unchosen, and the stage goes on
    /// at the next word (CR 115.6, 601.2c, 603.3d).
    pub(super) fn close_target_stage(&mut self, by: usize) -> Result<bool, Refusal> {
        let Some(p) = self.pending_choice()? else {
            return Ok(false);
        };
        if p.topic != "target" || !p.done {
            return Ok(false);
        }
        self.apply(by, Verb::Choose, vec![Arg::Word("done".into())])?;
        self.auto_choice.words.closed = true;
        Ok(true)
    }

    /// Records the shields before an action that may regenerate (CR 701.19a).
    pub(super) fn snapshot_shields(&mut self) {
        self.auto_choice.shields = ShieldSnap {
            before: self.eng.regen_shields().unwrap_or_default(),
            uses: self.eng.shield_uses().unwrap_or(0),
            used: false,
        };
    }

    /// Whether a regeneration shield was used since the last snapshot and no
    /// number of the case has named it.
    pub(super) fn shield_used_since_snapshot(&mut self) -> bool {
        !self.auto_choice.shields.used
            && self.eng.shield_uses().unwrap_or(0) > self.auto_choice.shields.uses
    }

    /// A number at priority naming one of a permanent's `n` regeneration shields: the
    /// engine used one when the action just made regenerated a permanent that
    /// had two or more, so no question was asked (CR 616.1). Taken when the
    /// number is 1 to `n`, the chooser controls the permanent, and not twice.
    pub(super) fn regen_shield_number(&mut self, by: usize, n: i64) -> Result<bool, Refusal> {
        if !self.at_priority()? || !self.shield_used_since_snapshot() {
            return Ok(false);
        }
        let now = self.eng.regen_shields().unwrap_or_default();
        let read = self.read()?;
        let battlefield = read
            .zones
            .iter()
            .find(|z| z.0 == crate::dsl::Zone::Battlefield);
        let taken = self.auto_choice.shields.before.iter().any(|&(who, had)| {
            let left = now.iter().find(|g| g.0 == who).map_or(0, |g| g.1);
            let slot = usize::from(gx_state::store::ObjRef::from_u32(who).slot);
            had >= 2
                && left + 1 == had
                && (1..=i64::from(had)).contains(&n)
                && battlefield.is_some_and(|z| {
                    z.2.iter()
                        .any(|o| o.slot == slot && usize::from(o.controller) == by)
                })
        });
        self.auto_choice.shields.used |= taken;
        Ok(taken)
    }
}

pub(super) fn plus_one_count(o: &ObjectRead) -> u32 {
    o.counters
        .iter()
        .find(|(k, _)| k == "+1/+1")
        .map_or(0, |(_, v)| *v)
}

pub(super) fn is_army_creature(o: &ObjectRead, by: usize) -> bool {
    o.controller == by as u8
        && o.types & (1 << 3) != 0
        && (o.all_creature_types || o.subtypes.iter().any(|s| s == "Army"))
}

impl Driver<'_> {
    pub(super) fn consume_singleton_army(
        &mut self,
        by: usize,
        read: &GameRead,
        alias: &str,
    ) -> bool {
        let Some(handle) = self.handles.get(alias).cloned() else {
            return false;
        };
        let Some(bf) = read
            .zones
            .iter()
            .find(|z| z.0 == crate::dsl::Zone::Battlefield)
        else {
            return false;
        };
        let armies: Vec<&ObjectRead> = bf.2.iter().filter(|o| is_army_creature(o, by)).collect();
        let [only] = armies.as_slice() else {
            return false;
        };
        if !only.handles.iter().any(|h| h == &handle) {
            return false;
        }
        let now = plus_one_count(only);
        let prev = self.auto_choice.plus_one.get(&handle).copied().unwrap_or(0);
        if now <= prev {
            return false;
        }
        self.auto_choice.plus_one.insert(handle, now);
        true
    }

    /// The pick of a bolster with one creature of the least toughness: the
    /// engine put the counters on it without posing a choice, so the named
    /// creature has more of them than before the action (CR 701.39a).
    pub(super) fn consume_sole_bolster(&mut self, by: usize, read: &GameRead, alias: &str) -> bool {
        let Some(handle) = self.handles.get(alias).cloned() else {
            return false;
        };
        // One the case picked got its counters from that pick.
        let slot = self.eng.handle_slot(&handle);
        if slot.is_none_or(|s| self.auto_choice.explicit_slots.contains(&s)) {
            return false;
        }
        let mine = |o: &&ObjectRead| o.controller == by as u8 && o.types & (1 << 3) != 0;
        let creatures = || {
            (read.zones.iter())
                .filter(|z| z.0 == crate::dsl::Zone::Battlefield)
                .flat_map(|z| &z.2)
                .filter(mine)
        };
        let Some(o) = creatures().find(|o| o.handles.contains(&handle)) else {
            return false;
        };
        let now = plus_one_count(o);
        // A creature that was not there before was not on the list.
        let Some(before) = self.auto_choice.plus_one.get_mut(&handle) else {
            return false;
        };
        let more = now > *before;
        // It was the only one that could be chosen: no other has as little toughness as it had.
        let had = o.toughness - i16::try_from(now.saturating_sub(*before)).unwrap_or(i16::MAX);
        let least = (creatures().filter(|c| c.slot != o.slot)).all(|c| c.toughness > had);
        if more && least {
            *before = now;
        }
        more && least
    }

    /// The pick of a manifest dread that had one card to look at: the engine
    /// put it onto the battlefield face down without posing a choice, so the
    /// named card is a face-down permanent of the chooser's that no earlier
    /// answer took (CR 701.62a, 701.40a).
    pub(super) fn consume_sole_manifest(
        &mut self,
        by: usize,
        read: &GameRead,
        alias: &str,
    ) -> bool {
        let Some(handle) = self.handles.get(alias).cloned() else {
            return false;
        };
        let Some(slot) = self.eng.handle_slot(&handle) else {
            return false;
        };
        let Some(bf) = read
            .zones
            .iter()
            .find(|z| z.0 == crate::dsl::Zone::Battlefield)
        else {
            return false;
        };
        let manifested = bf.2.iter().any(|o| {
            o.slot == slot
                && o.controller == by as u8
                && o.face_down()
                && o.handles.contains(&handle)
        });
        if !manifested || self.auto_choice.consumed_slots.contains(&slot) {
            return false;
        }
        // Manifested by the action just made, as the last card of the library.
        let library =
            (read.zones.iter()).find(|z| z.0 == crate::dsl::Zone::Library && z.1 == Some(by as u8));
        let last = library.is_none_or(|z| z.2.is_empty());
        if self.auto_choice.plus_one.contains_key(&handle) || !last {
            return false;
        }
        self.auto_choice.consumed_slots.push(slot);
        true
    }
}
