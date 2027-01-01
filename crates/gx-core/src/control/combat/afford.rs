//! `gx-core::control::combat::afford`: whether an attack's cost can be paid (CR 508.1d,
//! 508.1f, 508.1h to 508.1j), and a block's (CR 509.1d to 509.1f).
//!
//! The cost is one total for all attackers together, and it is paid once they are tapped. So
//! [`Offers`] asks about the attackers declared so far and one more. The packed search answers
//! ([`payable`]): a yes offers the attack, a no leaves it out. Where it has no answer the payment
//! judge ([`crate::judge`]) is asked. When it does not know either,
//! the supply test says (`activate::pays_tapped`), but where the payment
//! needs life that a mana ability gives (`question::gain`); as it does when a replacement effect
//! watches taps (CR 614.1): the attackers may then stay untapped. On a board where something reads
//! what is tapped, the attackers are tapped under an undo mark while the question is asked
//! ([`tapped::once`]), so what their tap turns on, turns off or lets a cost take is read as it
//! will be (CR 602.5b, 611.3a). Anywhere else the set of them says enough. What only a tap for mana
//! turns on is counted by [`first`].
//!
//! Blocks are asked about the same way ([`can_afford_block`]): one total for all the seat's
//! blockers. Nothing taps for a block, so what the judge reads is the board as it is paid on.
//!
//! Design: [10-combat.md](../../../../../docs/hld/10-combat.md).

use gx_prog::spell::Pips;
use gx_state::event::emit::{combat_flag, combat_role};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::zone;

use super::checks::{add_pips, is_zero};
use super::{Unit, kw};
use crate::control::question::{self, Asked, Change};
use crate::control::{Ctx, GameStore, StepError, activate, admit};
use crate::judge::{Answer, Why, Yield};
use crate::mana;

mod asked;
mod first;
mod heeds;
mod offers;
mod tapped;
mod unpaid;
pub(super) use asked::payable;
pub(in crate::control) use heeds::{own, own_size};
pub(super) use offers::{Offers, finish, offer};
pub(super) use tapped::Taps;
pub(in crate::control) use tapped::{counted, turns_off};
use unpaid::on_payment;

type Slots = [u32; activate::SLOT_WORDS];

/// The answers a listing keeps, known or not: for each the attacker's slot, the total and whether
/// it can be paid. With two different costs, or a creature that two must block, the totals asked
/// about take turns.
struct Kept {
    said: [Option<(u16, Pips, bool)>; 16],
    /// The place of the next answer.
    next: usize,
}

impl Kept {
    const NONE: Self = Self {
        said: [None; 16],
        next: 0,
    };

    fn find(&self, who: u16, need: &Pips) -> Option<bool> {
        let mut said = self.said.iter().flatten();
        let found = said.find(|(slot, total, _)| *slot == who && total == need);
        found.map(|&(.., can)| can)
    }

    /// Keeps an answer in the place of the oldest.
    fn keep(&mut self, who: u16, need: &Pips, can: bool) {
        if let Some(old) = self.said.get_mut(self.next) {
            *old = Some((who, *need, can));
        }
        self.next = (self.next + 1) % self.said.len();
    }
}

/// What one listing keeps between its attacks: the seat's payment as the judge reads it, read
/// once, and the last answer.
pub(super) struct Payer {
    /// `None` until an attack has a cost.
    read: Option<Read>,
    /// What the taps of the attackers mean for the board; `None` until an attack has a cost.
    how: Option<(Taps, Slots)>,
    /// The question on the board before the attackers tap, once it was needed; `None` inside where
    /// a yes to it is in doubt.
    before: Option<Option<Asked>>,
    kept: Kept,
}

/// The seat's payment on the board with some attackers tapped.
struct Read {
    /// Those of them whose tap something on it reads. The others are tapped in the question alone.
    taps: Slots,
    /// The question, if the judge is asked at all.
    asked: Option<Asked>,
    /// Whether what is off stays off, once that was asked ([`question::steady::stays_off`]).
    firm: Option<bool>,
}

impl Payer {
    pub(super) const fn new() -> Self {
        Self {
            read: None,
            how: None,
            before: None,
            kept: Kept::NONE,
        }
    }
}

/// The question what an attack costs: the slot of the attacker, whether it stays untapped, and the
/// total of all attackers with it.
#[derive(Clone, Copy)]
struct Ask {
    slot: u16,
    stays: bool,
    need: Pips,
}

impl Ask {
    /// The question when `u` attacks for `extra` on top of `base` (CR 508.1f, 508.1i); `None` when
    /// nothing is to be paid. Attackers without vigilance tap before mana is made. The tap is no
    /// cost, but it takes the attacker's own `{T}` mana away: a creature with no attack cost of its
    /// own is no legal attacker when the declared attackers' costs need that mana (CR 508.1d,
    /// 508.1h).
    #[inline]
    fn of(u: &Unit, base: &Pips, extra: &Pips) -> Option<Self> {
        let stays = u.any(kw::VIGILANCE);
        // The hot path: nothing is charged for this attacker and nothing is locked. One that stays
        // untapped takes no mana away.
        if is_zero(extra) && (is_zero(base) || stays) {
            return None;
        }
        // Engine point (CR 508.1h): wrong, the offer reads no locked total.
        let off = gx_state::mutant::on("attack-offer-ignores-the-total");
        let mut need = if off { Pips::default() } else { *base };
        add_pips(&mut need, extra);
        let slot = u.obj.slot;
        Some(Self { slot, stays, need })
    }
}

/// Whether `seat` can pay `extra` on top of `base` when it attacks with `u` too, for one attack
/// alone ([`Ask::of`]). Propagates a `SbaCand` capacity stall (D5).
pub(super) fn can_afford_once<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, u): (u8, &Unit),
    (base, extra): (&Pips, &Pips),
) -> Result<bool, StepError> {
    let Some(ask) = Ask::of(u, base, extra) else {
        return Ok(true);
    };
    let taps = tapped_attackers(cx);
    on_payment(cx, |cx| pays(cx, &mut Payer::new(), (seat, &taps), &ask))
}

/// What the blocks of one listing cost: the total of those declared, the seat's payment as the
/// judge reads it, if it is asked at all, and what mana the seat could have. Each is read once.
pub(super) struct Blocks {
    pub(super) base: Pips,
    asked: Option<Option<Asked>>,
    supply: Option<mana::Supply>,
    kept: Kept,
}

impl Blocks {
    pub(super) const fn new(base: Pips) -> Self {
        Self {
            base,
            asked: None,
            supply: None,
            kept: Kept::NONE,
        }
    }

    /// Counts what mana `seat` could have, on the board it pays on.
    fn count<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &mut self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        seat: u8,
    ) -> Result<(), StepError> {
        let none = mana::Supply::of([0; gx_state::event::mana::CELLS]);
        activate::try_potential_into(cx, seat, self.supply.insert(none))
    }
}

/// Whether `seat` can pay `first` and `extra` on top of what its blocks cost (CR 509.1d, 509.1e):
/// what the judge says, or when it does not know, the count of the mana there could be.
/// Propagates a `SbaCand` capacity stall (D5).
pub(super) fn can_afford_block<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    blocks: &mut Blocks,
    (first, extra): (&Pips, &Pips),
) -> Result<bool, StepError> {
    if is_zero(extra) {
        return Ok(true);
    }
    let mut need = blocks.base;
    add_pips(&mut need, first);
    add_pips(&mut need, extra);
    if let Some(can) = blocks.kept.find(u16::MAX, &need) {
        return Ok(can);
    }
    let none = [0; activate::SLOT_WORDS];
    // Nothing taps for a block.
    let asked = |cx: &mut Ctx<'_, '_, J, L, G, C>| payable(cx, seat, (Taps::Unread, &none), &need);
    if let Some(can) = on_payment(cx, asked)? {
        blocks.kept.keep(u16::MAX, &need, can);
        return Ok(can);
    }
    let says = |a: &Option<Asked>| known(answer(a.as_ref()?, [&none; 2], &need));
    let said = match &blocks.asked {
        Some(a) => says(a),
        // Both are read under one mark when the first question needs the count too.
        None => on_payment(cx, |cx| {
            // Engine point (wrong): only the supply is counted.
            let unread = gx_state::mutant::on("block-cost-judge-unread");
            let asked = if unread { None } else { read(cx, seat) };
            let said = says(blocks.asked.insert(asked));
            if said.is_none() {
                blocks.count(cx, seat)?;
            }
            Ok(said)
        })?,
    };
    if said.is_none() && blocks.supply.is_none() {
        on_payment(cx, |cx| blocks.count(cx, seat))?;
    }
    let tax = admit::combat_tax(cx);
    let count = |s: &mana::Supply| mana::pays(s, &need, tax);
    let mut can = said.unwrap_or_else(|| blocks.supply.as_ref().is_some_and(count));
    // Not known: a tap for mana could turn on what pays the rest.
    // Engine point (wrong): that is not looked at.
    let unread = gx_state::mutant::on("block-cost-own-taps-unread");
    if !can && said.is_none() && !unread && turns_off(cx) {
        can = on_payment(cx, |cx| first::pays(cx, seat, &need))?;
    }
    blocks.kept.keep(u16::MAX, &need, can);
    Ok(can)
}

/// What the judge knows. CR 119.4, 601.2g, 508.1i: a mana ability gives the life that another
/// costs.
fn known(said: Answer) -> Option<bool> {
    match said {
        Answer::Yes => Some(true),
        Answer::No => Some(false),
        // Engine point (wrong): only the life there is now is counted.
        Answer::Unknown(Why::Gain) if !gx_state::mutant::on("attack-cost-gain-uncounted") => {
            Some(true)
        }
        Answer::Unknown(_) => None,
    }
}

/// Whether `seat` can pay what `ask` says while the attackers `declared` are tapped. The board is
/// the one it pays on.
#[cold]
#[inline(never)]
fn pays<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    payer: &mut Payer,
    (seat, declared): (u8, &Slots),
    ask: &Ask,
) -> Result<bool, StepError> {
    let need = &ask.need;
    if let Some(can) = payer.kept.find(ask.slot, need) {
        return Ok(can);
    }
    let mut taps = *declared;
    if !ask.stays {
        tap_slot(&mut taps, ask.slot);
    }
    let none = [0; activate::SLOT_WORDS];
    let (how, seen) = match payer.how {
        _ if taps == none => (Taps::Unread, none),
        Some(how) => how,
        None => {
            // The attackers declared, and one more.
            let most = declared.iter().map(|w| w.count_ones()).sum::<u32>() + 1;
            *payer.how.insert(tapped::how(cx, seat, most)?)
        }
    };
    if let Some(can) = payable(cx, seat, (how, &taps), need)? {
        payer.kept.keep(ask.slot, need, can);
        return Ok(can);
    }
    let mut key = taps;
    key.iter_mut().zip(seen).for_each(|(k, s)| *k &= s);
    // Engine point (wrong): only the supply is counted.
    let unread = gx_state::mutant::on("attack-cost-judge-unread");
    if payer.read.as_ref().is_none_or(|r| r.taps != key) {
        let asked = if unread || how == Taps::Watched {
            None
        } else if key == none {
            super::pull(cx)?;
            read(cx, seat)
        } else {
            tapped::once(cx, &key, |cx| Ok(read(cx, seat)))?
        };
        payer.read = Some(Read {
            taps: key,
            asked,
            firm: None,
        });
    }
    let of = payer.read.as_mut();
    let said = of.as_ref().and_then(|r| r.asked.as_ref());
    let said = said.map(|a| (answer(a, [&taps, &spent(cx, seat, &taps)], need), a.left));
    let can = match said.and_then(|(said, _)| known(said)) {
        Some(can) => can,
        // Engine point (wrong): what the judge does not know cannot be paid.
        None if gx_state::mutant::on("attack-cost-in-doubt-hides") => false,
        None => {
            let counted = question::left::OFF | question::left::AMOUNT;
            let left = |(said, left)| said == Answer::Unknown(Why::More) && left & !counted == 0;
            let whole = said.is_some_and(left);
            let counted = if key == none {
                None
            } else {
                let of = of.filter(|_| whole);
                tapped::once(cx, &taps, |cx| on_board(cx, of, (seat, &taps), need))?
            };
            match counted {
                Some(can) => can,
                // Not known: what the board says before the taps hides nothing that it could pay.
                None => {
                    super::pull(cx)?;
                    counts(cx, (seat, &taps), need)?
                        || !unread && key != none && was(cx, &mut payer.before, (seat, &taps), need)
                        || how != Taps::Watched && turned_on(cx, (seat, &taps), need)?
                }
            }
        }
    };
    payer.kept.keep(ask.slot, need, can);
    Ok(can)
}

/// What the count of the mana there could be says of `need`, with `taps` tapped on the board. A no
/// stands when `of` had every source that is on, and nothing that is off can come on by paying
/// (CR 602.5b, 611.3a); else it is not known, since the count can be too low.
fn on_board<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    of: Option<&mut Read>,
    (seat, taps): (u8, &Slots),
    need: &Pips,
) -> Result<Option<bool>, StepError> {
    let mut supply = mana::Supply::of([0; gx_state::event::mana::CELLS]);
    activate::try_potential_into(cx, seat, &mut supply)?;
    if mana::pays(&supply, need, admit::combat_tax(cx)) || counts(cx, (seat, taps), need)? {
        return Ok(Some(true));
    }
    let Some(Read {
        asked: Some(a),
        firm,
        ..
    }) = of
    else {
        return Ok(None);
    };
    let firm = match *firm {
        Some(firm) => firm,
        None => *firm.insert(question::steady::stays_off(cx, seat, a)?),
    };
    Ok(firm.then_some(false))
}

/// Whether `need` could be paid with `taps` tapped and with what the taps for mana then turn on.
fn turned_on<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, taps): (u8, &Slots),
    need: &Pips,
) -> Result<bool, StepError> {
    // Engine point (wrong): what a tap for mana turns on is not looked at.
    if !turns_off(cx) || gx_state::mutant::on("attack-cost-own-taps-unread") {
        return Ok(false);
    }
    let said = tapped::once(cx, taps, |cx| first::pays(cx, seat, need).map(Some))?;
    super::pull(cx)?;
    Ok(said == Some(true))
}

/// Whether `need` could be paid with `taps` tapped if nothing else on the board read that. `before`
/// keeps the question.
fn was<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    before: &mut Option<Option<Asked>>,
    (seat, taps): (u8, &Slots),
    need: &Pips,
) -> bool {
    let asked = match before {
        Some(asked) => asked,
        None => {
            let sure = |a: &Asked| !a.conditions.0;
            let asked = read(cx, seat)
                .filter(sure)
                .filter(|_| !tapped::turns_off(cx));
            before.insert(asked)
        }
    };
    let none = [0; activate::SLOT_WORDS];
    asked
        .as_ref()
        .is_some_and(|a| answer(a, [taps, &none], need) == Answer::Yes)
}

/// Engine points: what is taken not to be there for the payment.
fn spent<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    taps: &Slots,
) -> Slots {
    let mut gone = if pays_nothing() {
        *taps
    } else {
        [0; activate::SLOT_WORDS]
    };
    // Engine point (CR 605.3a): wrong, no hand card is discarded for the mana of an attack's cost.
    if gx_state::mutant::on("attack-cost-keeps-the-hand") {
        let r = cx.g.regions();
        let hand = zone::segment(r.order, r.zones, r.index, zone::hand(usize::from(seat)));
        hand.iter().for_each(|&s| tap_slot(&mut gone, s));
    }
    gone
}

/// Whether the count of the mana there could be pays `need` without the `{T}` of `taps`.
fn counts<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, taps): (u8, &Slots),
    need: &Pips,
) -> Result<bool, StepError> {
    let admit = admit::combat_tax(cx);
    activate::pays_tapped(cx, seat, (taps, pays_nothing()), (need, admit))
}

/// Engine point (CR 508.1i, 508.1k): wrong, an attacker makes no mana and is nothing to sacrifice.
fn pays_nothing() -> bool {
    gx_state::mutant::on("declared-attacker-pays-nothing")
}

/// The mana `seat` can pay the cost of its attacks or blocks with, as a question with no total.
/// `None` when the judge is not asked.
fn read<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
) -> Option<Asked> {
    if question::ask::stands_down() {
        return None;
    }
    let admit = admit::combat_tax(cx);
    question::mana_alone(cx, seat, ([0; 8], admit), Yield::default(), None).ok()
}

/// Whether `need` can be paid once the permanents in `taps` are tapped, without what is in
/// `gone`.
fn answer(asked: &Asked, [taps, gone]: [&Slots; 2], need: &Pips) -> Answer {
    let of = |set: &Slots| {
        asked.bits(|slot| {
            let word = set.get(usize::from(slot) / 32).copied().unwrap_or(0);
            word >> (slot % 32) & 1 != 0
        })
    };
    asked.says(&Change {
        total: Some(*need),
        tapped: of(taps),
        gone: of(gone),
        ..Change::default()
    })
}

/// Adds `slot` to the set of slots that are tapped before the cost is paid.
#[inline]
fn tap_slot(tapped: &mut Slots, slot: u16) {
    if let Some(w) = tapped.get_mut(usize::from(slot) / 32) {
        *w |= 1 << (slot % 32);
    }
}

/// Every already-declared non-vigilance attacker (CR 508.1f,
/// 508.1h): declaring it taps it, so its `{T}` mana is gone and it is no
/// creature for another source's cost to tap (CR 602.2b).
fn tapped_attackers<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> Slots {
    let mut tapped: Slots = [0; activate::SLOT_WORDS];
    for i in 0..super::n_rows(cx.g) {
        let Some(c) = super::row(cx.g, i) else {
            continue;
        };
        if c.flags & combat_flag::ENTERED != 0 || !super::is(cx.g, &c, combat_role::ATTACKER) {
            continue;
        }
        let slot = ObjRef::from_u32(c.obj).slot;
        if super::unit(cx, usize::from(slot)).is_some_and(|a| !a.any(kw::VIGILANCE)) {
            tap_slot(&mut tapped, slot);
        }
    }
    tapped
}

#[cfg(test)]
mod tests {
    use super::Kept;

    /// Totals that take turns are each asked about once, for each attacker.
    #[test]
    fn answers_to_several_totals_are_kept() {
        let need = |n: u8| [0, 0, 0, 0, 0, 0, 0, n];
        let (mut kept, mut asked) = (Kept::NONE, 0);
        for turn in 0..90 {
            let (who, n) = (turn / 30, 2 + turn as u8 % 3);
            let can = kept.find(who, &need(n)).unwrap_or_else(|| {
                asked += 1;
                kept.keep(who, &need(n), n < 4);
                n < 4
            });
            assert_eq!(can, n < 4);
        }
        assert_eq!(asked, 9);
        // The oldest makes room.
        (0..16).for_each(|n| kept.keep(9, &need(n), true));
        assert_eq!(
            (kept.find(9, &need(0)), kept.find(0, &need(2))),
            (Some(true), None)
        );
    }
}
