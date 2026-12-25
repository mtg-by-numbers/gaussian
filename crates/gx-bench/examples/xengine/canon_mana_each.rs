//! Sources that add several mana, each of a type its controller picks as the
//! ability resolves, so one tap may make two colours (D-XPAR1;
//! CR 106.1, 605.3a, 605.3b; `canon.rs` grain rule 2).
//!
//! In a payment the plan makes these picks, and no decision is recorded. The
//! plan gets one alternative for each way to spread the units over the types
//! the cost names ([`ways`]). The chosen one is kept beside the plan
//! ([`Choosing`]) and answers the engine's asks, lowest type first.

use gx_core::control::activate::each_unit;
use gx_core::control::cast::autopay::plan::{Cand as PlanCand, Yield};
use gx_core::control::{Decision, DecisionKind, Topic};
use gx_core::legal::operand::{Action, decode};
use gx_prog::spell::Ability;
use gx_state::event::mana as unit;
use gx_view::ce::part::Program;

use super::yield_::LinearYield;
use super::{CanonSession, costed};

/// Units by type.
type Types = [u8; unit::TYPES];

/// The most chosen sources whose units are kept.
const MOST: usize = 8;

/// What a plan's sources make, and the asks of the source just tapped.
#[derive(Clone, Copy)]
pub(in crate::canon_adapter) struct Choosing {
    /// Chosen sources by `(ref, ability)` with the units each makes.
    made: [(u32, u8, Types); MOST],
    /// The payment window whose step asks, the types on offer, what is still
    /// to pick.
    now: Option<(u16, u8, Types)>,
}

impl Choosing {
    pub(super) const NONE: Self = Self {
        made: [(u32::MAX, u8::MAX, [0; unit::TYPES]); MOST],
        now: None,
    };

    /// The units of the candidates `chosen` of `cands`.
    pub(super) fn of(cands: &[PlanCand], chosen: &[bool]) -> Self {
        let mut out = Self::NONE;
        let fixed = cands.iter().zip(chosen).filter(|&(_, &on)| on);
        let several = fixed.filter_map(|(c, _)| match c.yield_ {
            Yield::Fixed { words, len, abil } => Some((c.key, abil, types(&words[..len.into()]))),
            Yield::Flex { .. } => None,
        });
        for (to, from) in out.made.iter_mut().zip(several) {
            *to = from;
        }
        out
    }
}

fn types(words: &[u32]) -> Types {
    let mut out = [0; unit::TYPES];
    for &w in words {
        if let Some(n) = out.get_mut(usize::from(unit::ty(unit::key_of(w)))) {
            *n += u8::try_from(unit::count(w)).unwrap_or(u8::MAX);
        }
    }
    out
}

/// The types of `mask` worth making for the cost `pips`: those it names, or
/// the lowest where it names none, as any type pays a generic cost.
fn worth(mask: u8, pips: &[u8; 8]) -> u8 {
    let named = (0..unit::TYPES).filter(|&t| mask & (1 << t) != 0 && pips[t] > 0);
    match named.fold(0u8, |m, t| m | 1 << t) {
        0 => mask.isolate_lowest_one(),
        m => m,
    }
}

/// Calls `note` with the yield of each way to spread the units of `each` over
/// the types worth making for `pips`, most of the lowest type first.
pub(super) fn ways(
    (key, mask, n): (u16, u8, u8),
    pips: &[u8; 8],
    mut note: impl FnMut(LinearYield),
) {
    let mut at = [0u8; unit::TYPES];
    spread(worth(mask, pips), 0, n, &mut at, &mut |made| {
        let mut y = LinearYield::EMPTY;
        for (t, &k) in (0u16..).zip(made).filter(|&(_, &k)| k > 0) {
            let _ = y.push(unit::word(key | t << 8, k));
        }
        note(y);
    });
}

fn spread(mask: u8, t: usize, left: u8, at: &mut Types, f: &mut impl FnMut(&Types)) {
    if t == unit::TYPES {
        if left == 0 {
            f(at);
        }
        return;
    }
    let most = if mask & (1 << t) != 0 { left } else { 0 };
    for k in (0..=most).rev() {
        at[t] = k;
        spread(mask, t + 1, left - k, at, f);
    }
    at[t] = 0;
}

impl<P: Program> CanonSession<'_, P> {
    /// The units of `ab`, an ability of the permanent in `slot`, where it picks
    /// the type of each and the payment admits them.
    pub(super) fn each_unit(
        &mut self,
        slot: u16,
        ab: &Ability<'_>,
        admit: u128,
    ) -> Option<(u16, u8, u8)> {
        let e = each_unit(ab, self.snow_bit(slot) != 0)?;
        gx_core::mana::admits(admit, e.0 | u16::from(e.1.trailing_zeros() as u8) << 8).then_some(e)
    }

    /// Remembers what the step that activates `ability` of `slot` in payment
    /// window `d` will ask to pick: the plan's units, or without a plan the
    /// types the cost still lacks.
    pub(super) fn note_units(&mut self, d: &Decision, (slot, ability): (u16, u8)) {
        self.mana_plan.each.now = None;
        let snow = self.snow_bit(slot) != 0;
        let Some(ab) = self.slot_ability(slot, ability) else {
            return;
        };
        let Some((_, mask, n)) = each_unit(&ab, snow) else {
            return;
        };
        let pays_own = self.cost_admit(slot);
        let key = self.refs.ref_of(self.g, slot).map(u32::from);
        let made = &self.mana_plan.each.made;
        let kept = made.iter().find(|m| Some(m.0) == key && m.1 == ability);
        let want = match kept.map(|m| m.2) {
            Some(w) if w.iter().sum::<u8>() == n => w,
            _ => self.lacking(d, mask, (n, &ab.cost, pays_own)),
        };
        self.mana_plan.each.now = Some((d.frame, mask, want));
    }

    /// The types to pick for `n` units: those the cost lacks of what the pool holds
    /// once the ability's own mana cost is paid from it (CR 601.2g, 605.1a).
    fn lacking(&mut self, d: &Decision, mask: u8, (n, own, admit): (u8, &[u8; 8], u128)) -> Types {
        let pips = self.locked_pips(d).unwrap_or([0; 8]);
        let pool = costed::after_cost(&gx_core::mana::pool(self.g, d.seat), own, admit);
        let have = types(&pool);
        let (mut want, mut left) = ([0; unit::TYPES], n);
        for t in (0..unit::TYPES).filter(|&t| mask & (1 << t) != 0) {
            want[t] = pips[t].saturating_sub(have[t]).min(left);
            left -= want[t];
        }
        want[mask.trailing_zeros() as usize % unit::TYPES] += left;
        want
    }

    /// Whether `d` asks for the type of a unit the payment step just taken adds. What the
    /// ability's cost takes is asked before (CR 602.2b) and is not a type.
    pub(super) fn choosing_units(&self, d: &Decision) -> bool {
        let now = self.mana_plan.each.now;
        now.is_some_and(|(f, _, left)| f != d.frame && left != [0; unit::TYPES])
            && d.kind == DecisionKind::Choose
            && !matches!(d.topic, Topic::Mana | Topic::Permanent)
    }

    /// The entry of the list of `d` that the plan picks: an option's number is the place of
    /// its type among those the ability adds, and the list may leave out types that cannot
    /// finish the payment (CR 601.2g).
    pub(super) fn unit_pick(&mut self, codes: &[u32]) -> Option<u16> {
        let (_, mask, left) = self.mana_plan.each.now.as_mut()?;
        let entry = |t: usize| {
            let n = (*mask & ((1u8 << t) - 1)).count_ones();
            codes
                .iter()
                .position(|&c| matches!(decode(c), Action::Choose { n: i } if i == n))
        };
        let wanted = (0..unit::TYPES).filter(|&t| left[t] > 0);
        let listed = wanted.clone().find_map(|t| Some((t, entry(t)?)));
        // No planned type is listed: the first listed one, and one unit fewer to pick.
        let (t, at) = match listed {
            Some(found) => found,
            None => (wanted.min()?, 0),
        };
        left[t] -= 1;
        u16::try_from(at).ok()
    }
}
