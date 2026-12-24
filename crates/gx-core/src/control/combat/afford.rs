//! `gx-core::control::combat::afford`: whether an attack's cost can be paid (CR 508.1d,
//! 508.1f, 508.1h to 508.1j).
//!
//! The cost is one total for all attackers together, and it is paid once they are tapped. So
//! [`Offers`] asks about the attackers declared so far and one more. The payment judge
//! ([`crate::judge`]) answers: a yes offers the attack, a no leaves it out. When it does not know,
//! the supply test says (`activate::pays_tapped`), but where the payment
//! needs life that a mana ability gives (`question::gain`); as it does when a replacement effect
//! watches taps (CR 614.1): the attackers may then stay untapped. The question is read before
//! they tap. A no is not known when an ability could turn on with the taps, and a yes when one
//! could turn off ([`turns_off`]; CR 602.5b, 611.3a).
//!
//! Design: [10-combat.md](../../../../../docs/hld/10-combat.md).

use gx_prog::spell::Pips;
use gx_state::event::EventKind;
use gx_state::event::emit::{combat_flag, combat_role};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::zone;
use gx_view::ce::{self, part::static_cond as cond};
use gx_view::derive::{Buffer, ViewId};
use gx_view::{chars, repl_index};

use super::checks::{add_pips, is_zero};
use super::{Unit, kw};
use crate::control::question::{self, Asked, Change};
use crate::control::{Ctx, GameStore, StepError, activate, admit};
use crate::judge::{Answer, Why, Yield};
use crate::mana;

mod offers;
mod unpaid;
pub(super) use offers::{Offers, finish, offer};
use unpaid::on_payment;

type Slots = [u32; activate::SLOT_WORDS];

/// What one listing keeps between its attacks: the seat's payment as the judge reads it, read
/// once, and the last answer.
pub(super) struct Payer {
    /// `None` until an attack has a cost; then the question, if the judge is asked at all.
    /// With it whether a yes is in doubt.
    read: Option<Option<(Asked, bool)>>,
    /// The attacker's slot, the total and the answer.
    last: Option<(u16, Pips, bool)>,
}

impl Payer {
    pub(super) const fn new() -> Self {
        Self {
            read: None,
            last: None,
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

/// What the blocks of one listing cost: the total of those declared, and what mana the seat could
/// have, counted once.
pub(super) struct Blocks {
    pub(super) base: Pips,
    supply: Option<mana::Supply>,
}

impl Blocks {
    pub(super) const fn new(base: Pips) -> Self {
        Self { base, supply: None }
    }
}

/// Whether `seat` can pay `first` and `extra` on top of what its blocks cost (CR 509.1e).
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
    if blocks.supply.is_none() {
        let s = mana::Supply::of([0; gx_state::event::mana::CELLS]);
        let s = blocks.supply.insert(s);
        on_payment(cx, |cx| activate::try_potential_into(cx, seat, s))?;
    }
    let tax = admit::combat_tax(cx);
    Ok(blocks
        .supply
        .as_ref()
        .is_some_and(|s| mana::pays(s, &need, tax)))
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
    if let Some((slot, total, can)) = payer.last
        && slot == ask.slot
        && total == *need
    {
        return Ok(can);
    }
    let mut taps = *declared;
    if !ask.stays {
        tap_slot(&mut taps, ask.slot);
    }
    let asked = match &payer.read {
        Some(a) => a,
        None => payer.read.insert(read(cx, seat)),
    };
    // Engine point (CR 508.1i, 508.1k): wrong, an attacker makes no mana and is nothing to
    // sacrifice.
    let out = gx_state::mutant::on("declared-attacker-pays-nothing");
    let mut gone = if out { taps } else { [0; activate::SLOT_WORDS] };
    // Engine point (CR 605.3a): wrong, no hand card is discarded for the mana of an attack's cost.
    if gx_state::mutant::on("attack-cost-keeps-the-hand") {
        let r = cx.g.regions();
        let hand = zone::segment(r.order, r.zones, r.index, zone::hand(usize::from(seat)));
        hand.iter().for_each(|&s| tap_slot(&mut gone, s));
    }
    let some = taps.iter().any(|&t| t != 0);
    let said = asked
        .as_ref()
        .map(|(a, off)| answer(a, [&taps, &gone], need, *off && some));
    let can = match said {
        Some(Answer::Yes) => true,
        Some(Answer::No) => false,
        // CR 119.4, 601.2g, 508.1i: a mana ability gives the life that another costs. Engine point
        // (wrong): only the life there is now is counted.
        Some(Answer::Unknown(Why::Gain)) if !gx_state::mutant::on("attack-cost-gain-uncounted") => {
            true
        }
        // Engine point (wrong): what the judge does not know cannot be paid.
        _ => {
            !gx_state::mutant::on("attack-cost-in-doubt-hides") && {
                let admit = admit::combat_tax(cx);
                activate::pays_tapped(cx, seat, (&taps, out), (need, admit))?
            }
        }
    };
    payer.last = Some((ask.slot, *need, can));
    Ok(can)
}

/// The mana `seat` can pay an attack cost with, as a question with no total. `None` when the
/// judge is not asked. With it whether a yes is in doubt.
fn read<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
) -> Option<(Asked, bool)> {
    // Engine point (wrong): only the supply is counted.
    if gx_state::mutant::on("attack-cost-judge-unread") || question::ask::stands_down() {
        return None;
    }
    cx.pull(ViewId::ReplIndex).ok()?;
    let kinds = repl_index::read(&*cx.d).ok()?.kinds();
    if kinds & EventKind::Tap.mask() != 0 {
        return None;
    }
    let admit = admit::combat_tax(cx);
    let a = question::mana_alone(cx, seat, ([0; 8], admit), Yield::default()).ok()?;
    // Engine point (wrong): what works before the attackers tap works after it.
    let off = !gx_state::mutant::on("attack-cost-tap-turns-nothing-off")
        && (a.conditions.0 || turns_off(cx));
    Some((a, off))
}

/// Whether some permanent has a static ability or a prohibition that a tap could change, met or
/// not (CR 611.3a), so an ability that works now may not work once the attackers are tapped.
pub(in crate::control) fn turns_off<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> bool {
    let (v, prog, r) = (cx.d.view(), cx.env.derive.prog, cx.g.regions());
    let copies = chars::copies(v.ce_orders);
    let reads = |c: u8| {
        c >= cond::DYNAMIC && !matches!(c, cond::UNLESS_OTHER_POWER | cond::DURING_YOUR_TURN)
    };
    let field = zone::segment(r.order, r.zones, r.index, zone::battlefield(r.n));
    ce::status_scoped(&v)
        || field.iter().any(|&slot| {
            let at = usize::from(slot);
            let face = r.slots.get(at);
            let face = face.and_then(|s| chars::ability_face(prog, copies, s, v.chars, at));
            face.is_some_and(|(card, face)| {
                let mut statics = 0..prog.statics(card, face).len() as u8;
                let row = |f| repl_index::program::cond_row(f).is_some();
                statics.any(|i| reads(prog.static_cond(card, face, i)))
                    || (prog.repl_defs(card, face).iter())
                        .any(|d| d.class == repl_index::class::CANT && row(d.affected))
            })
        })
}

/// Whether `need` can be paid once the permanents in `taps` are tapped, without what is in
/// `gone`. `off`: a tap could turn off an ability that the question holds as working.
fn answer(asked: &Asked, [taps, gone]: [&Slots; 2], need: &Pips, off: bool) -> Answer {
    let of = |set: &Slots| {
        asked.bits(|slot| {
            let word = set.get(usize::from(slot) / 32).copied().unwrap_or(0);
            word >> (slot % 32) & 1 != 0
        })
    };
    let c = Change {
        total: Some(*need),
        tapped: of(taps),
        gone: of(gone),
        turns: true,
        ..Change::default()
    };
    if off {
        asked.partial().says(&c)
    } else {
        asked.says(&c)
    }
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
