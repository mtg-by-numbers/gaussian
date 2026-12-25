//! `gx-core::control::question::reach`: the most mana a seat could pay with if every object some
//! cost looked at were used the best way, so that the payment judge is not asked for a play that
//! nothing could pay (CR 601.2g, 601.2h, 605.3a).
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md), "The judge".

use gx_prog::spell::Pips;
use gx_state::event::mana as unit;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

use super::super::{Ctx, GameStore, activate};
use crate::judge::Yield;
use crate::mana::Supply;

/// The types of mana, a bit each.
const ALL: u8 = (1 << unit::TYPES) - 1;

/// More units than any cost asks for.
const LOTS: u16 = 1 << 12;

/// What one activation adds at most past what it costs, and what it adds of each type.
#[derive(Clone, Copy, Default)]
struct Most {
    net: u16,
    units: u16,
    types: u8,
    /// Its source is not tapped for one of them, so that one can be activated again.
    again: bool,
    /// And that one costs mana: it turns as much mana into its types as there is.
    turns: bool,
}

/// What the sources a walk noted could add past the supply: units, and units of each type.
#[derive(Clone, Copy, Default)]
pub(crate) struct Reach {
    units: u16,
    types: [u16; unit::TYPES],
}

impl Reach {
    fn add(&mut self, m: Most, times: u16) {
        self.units = self.units.saturating_add(m.net.saturating_mul(times));
        let n = if m.turns {
            LOTS
        } else {
            m.units.saturating_mul(times)
        };
        for (t, all) in self.types.iter_mut().enumerate() {
            *all = all.saturating_add(if m.types >> t & 1 != 0 { n } else { 0 });
        }
    }
}

/// The types a unit of `key` that could be any of `mask` can pay.
fn types(key: u16, mask: u8) -> u8 {
    match (mask & ALL, unit::ty(key)) {
        (0, t) if usize::from(t) < unit::TYPES => 1 << t,
        (0, _) => ALL,
        (m, _) => m,
    }
}

impl Most {
    fn or(self, y: &Yield, (tap, fee): (bool, u32)) -> Self {
        let mut all = self.types;
        for &w in y.words.iter().filter(|&&w| unit::count(w) != 0) {
            all |= types(unit::key_of(w), 0);
        }
        if y.n != 0 {
            all |= types(y.key, y.mask);
        }
        let (units, short) = (y.units(), |n: u32| u16::try_from(n).unwrap_or(LOTS));
        Self {
            net: self.net.max(short(units.saturating_sub(fee))),
            units: self.units.max(short(units)),
            types: all,
            again: self.again || !tap,
            turns: self.turns || !tap && fee != 0,
        }
    }
}

/// How many units of `pot` could be of type `ty`.
fn of_type(pot: &Supply, ty: usize) -> u32 {
    let has = |key: u16, mask: u8| types(key, mask) >> ty & 1 != 0;
    let cells = pot.cells.iter().filter(|&&c| has(unit::key_of(c), 0));
    let fixed: u32 = cells.map(|&c| u32::from(unit::count(c))).sum();
    let (f, m) = (&pot.flex, &pot.multi);
    let flex = f.masks.iter().zip(&f.counts).take(usize::from(f.len));
    let flex: u32 = flex
        .filter(|(mask, _)| has(0, **mask))
        .map(|(_, &n)| u32::from(n))
        .sum();
    let rows = m.alt_key.iter().zip(&m.alt_mask).zip(&m.alt_amt);
    let rows = rows.zip(m.count.iter().zip(&m.n_alts));
    let multi: u32 = rows
        .take(usize::from(m.len))
        .map(|(((keys, masks), amts), (&n, &alts))| {
            let alts = keys.iter().zip(masks).zip(amts).take(usize::from(alts));
            let most = alts.filter(|((k, mask), _)| has(**k, **mask));
            u32::from(n) * most.map(|(_, &a)| u32::from(a)).max().unwrap_or(0)
        })
        .sum();
    fixed + flex + multi
}

/// Whether `total` is within reach of `pot`, `help` more units of any type, and the objects `met`
/// notes: each could make its own mana, and be what an ability takes that did not get all it asked
/// for. True where that is not known.
#[cold]
#[inline(never)]
pub(in crate::control) fn within<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (pot, met, help): (&Supply, &mut activate::Met, u32),
    total: &Pips,
) -> bool {
    let more = match met.reach {
        Some(r) => r,
        None => *met.reach.insert(past(cx, met)),
    };
    let Some(more) = more else {
        return true;
    };
    // CR 611.3b: what a permanent given up has stopped until then is in no walk.
    holds((pot, more, help), total) || activate::question::freed::could(cx, met.objects())
}

/// Whether `pot`, what `more` adds and `help` more units of any type could be `total`.
fn holds((pot, more, help): (&Supply, Reach, u32), total: &Pips) -> bool {
    let need = total.iter().map(|&n| u32::from(n)).sum::<u32>();
    if pot.units() + u32::from(more.units) + help < need {
        return false;
    }
    // A source that turns mana into mana of another type is in no unit's types.
    pot.coupled.len != 0
        || (total.iter().zip(more.types).enumerate())
            .all(|(t, (&n, m))| n == 0 || of_type(pot, t) + u32::from(m) + help >= u32::from(n))
}

/// What the sources and the objects `met` notes could add; `None` where that is not known.
fn past<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    met: &activate::Met,
) -> Option<Reach> {
    let mut out = Reach::default();
    let times = u16::try_from(met.contested()).unwrap_or(LOTS);
    // A source changed for another is one of them.
    for slot in met.askers()? {
        let m = most(cx, slot)?;
        // As often as there is mana for it, it adds more than it costs.
        if m.turns && m.net != 0 {
            return None;
        }
        out.add(m, if m.again { times } else { 1 });
    }
    for slot in met.objects() {
        out.add(most(cx, slot)?, 1);
    }
    Some(out)
}

/// The most mana one mana ability of the object in `slot` adds; `None` when that is not read.
fn most<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
) -> Option<Most> {
    let (mut all, mut read) = (Most::default(), true);
    activate::question::amounts(cx, slot, |y, tap, fee| match y {
        Some(y) => all = all.or(&y, (tap, fee)),
        None => read = false,
    })
    .ok()?;
    read.then_some(all)
}
