//! `gx-core::control::question::ask`: what callers ask the payment judge about a payment as it
//! stands, and after one more mana ability (CR 601.2g, 601.2h, 602.2b).
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md), "Dead ends".

use super::*;
use crate::judge::NO_LIMIT;

/// What the judge says about the payment frame `f` stands in; `None` when it is not asked. A yes
/// counts only while no mana ability in the question costs mana itself: the engine chooses which
/// unit pays for that one, and can spend the one the judge's plan needs (CR 601.2g, 605.3a).
#[cold]
#[inline(never)]
pub(in crate::control) fn said<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Option<Answer> {
    let asked = window(cx, f, Yield::default()).ok()?;
    let said = asked.says(&Change::default());
    let fee = asked.facts().uses.iter().any(|u| u.fee != 0);
    // Engine point (wrong): the yes hides the way out all the same.
    let trusted = !fee || gx_state::mutant::on("pay-window-yes-beside-a-fee");
    (said != Answer::Yes || trusted).then_some(said)
}

impl Asked {
    /// Whether nothing pays any more once `ability` of the permanent in `slot` is activated,
    /// whichever object its cost takes. `false` too when that is not known: it costs mana, takes
    /// more than one object, adds a unit whose type is picked, has a limit of its own, or gives up
    /// what could be a card in the graveyard to pay with.
    pub(in crate::control) fn loses(&self, slot: u16, ability: u8) -> bool {
        self.lost(slot, ability).unwrap_or(false)
    }

    fn lost(&self, slot: u16, ability: u8) -> Option<bool> {
        let (q, obj) = (self.facts(), self.bits(|s| s == slot));
        let named = |u: &&Use| 1 << (u.obj & 31) == obj && u.tag == ability;
        let u = q.uses.iter().find(named)?;
        let mut takes = u.takes.iter().filter(|t| t.n != 0);
        let take = takes.next();
        let limited = !u.tap && !u.leaves && u.most != NO_LIMIT;
        if u.fee != 0 || u.add.n != 0 || limited || takes.next().is_some() {
            return None;
        }
        let yard = q.delve != 0 || q.own.iter().any(|t| t.n != 0 && t.how == How::Yard);
        let gives = u.leaves || take.is_some_and(|t| t.how != How::Tap);
        if gives && yard {
            return None;
        }
        let c = Change {
            add: &u.add.words,
            life: u.life.into(),
            tapped: if u.tap { obj } else { 0 },
            gone: if u.leaves { obj } else { 0 },
            ..Change::default()
        };
        let Some(take) = take else {
            return Some(self.says(&c) == Answer::No);
        };
        let taps = take.how == How::Tap;
        if take.n != 1 || !taps && !matches!(take.how, How::Leave | How::Exile) {
            return None;
        }
        let dead = |i: u32| {
            let (tapped, gone) = if taps { (1 << i, 0) } else { (0, 1 << i) };
            self.says(&Change {
                tapped: c.tapped | tapped,
                gone: c.gone | gone,
                ..c
            }) == Answer::No
        };
        let free = take.from & !c.gone & !if taps { c.tapped } else { 0 };
        Some((0..u32::BITS).filter(|i| free >> i & 1 != 0).all(dead))
    }
}
