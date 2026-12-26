//! `gx-scenario::run::engine::payment::ordered`: the order of the mana
//! abilities an automatic payment activates (CR 601.2g, 605.3a, 605.3b).
//!
//! `gx-core`'s automatic payment sacrifices a source at the lowest slot once
//! the free sources cannot pay alone. A free source whose ability reads the
//! board (a count of artifacts, say) may need the very permanent that the
//! sacrifice removes, so the adapter taps such a source first and leaves the
//! sacrifice to the window's next opening.

use super::super::{Game, Layout};
use super::{Pips, unit};
use crate::run::Refusal;
use gx_core::control::activate;
use gx_core::control::cast::autopay::{self, plan};
use gx_core::control::{Ctx, GameStore};
use gx_core::cost::WidePips;
use gx_core::legal::{arg_of, class, class_of, code};
use gx_core::mana;
use gx_prog::spell::{Ability, Leg, leg};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

/// Whether a cost leg removes a permanent from the battlefield (CR 701.21a).
fn sacrifices(costs: &[Leg]) -> bool {
    costs.iter().any(|l| {
        matches!(
            l.kind,
            leg::SACRIFICE_SELF | leg::SACRIFICE | leg::SACRIFICE_OTHER
        )
    })
}

/// A mana ability that costs `{T}` and nothing else but a condition on the
/// board (CR 605.1a, 602.5a).
fn free_tap(ab: &Ability<'_>) -> bool {
    ab.mana
        && ab.tap
        && ab.cost == [0; 8]
        && ab.costs.iter().all(|l| l.kind == leg::REQUIRES_CONTROL)
}

/// The types the plan still lacks in `pool`: a bit per coloured or colourless
/// type whose pips outnumber its units; 0 when only generic pips remain.
fn short_types(plan: &Pips, pool: &[u32; unit::TYPES]) -> u8 {
    (0..unit::TYPES).fold(0u8, |m, t| {
        let need = plan.get(t).copied().map_or(0, u32::from);
        m | (u8::from(need > pool[t]) << t)
    })
}

fn collect_legal<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (bar, admit): (activate::Bar, u128),
    legal: &[u32],
    out: &mut [plan::Cand; plan::MAX_CANDS],
) -> Option<usize> {
    let mut raw = [plan::Cand::EMPTY; plan::MAX_CANDS];
    let n = plan::collect_admit(cx, seat, bar.reserved(), admit, &mut raw)?;
    let has = |slot, a| legal.contains(&code(class::MANA, activate::operand(slot, a)));
    let mut k = 0;
    for &c in &raw[..n] {
        let slot = c.key as u16;
        let kept = match c.yield_ {
            plan::Yield::Fixed { abil, .. } => has(slot, abil).then_some(c),
            plan::Yield::Flex {
                rest,
                mut mask,
                abil,
            } => {
                for (t, &a) in abil.iter().enumerate() {
                    if mask & (1 << t) != 0 && (a == u8::MAX || !has(slot, a)) {
                        mask &= !(1 << t);
                    }
                }
                (mask != 0).then_some(plan::Cand {
                    yield_: plan::Yield::Flex { rest, mask, abil },
                    ..c
                })
            }
        };
        if let Some(cand) = kept {
            out[k] = cand;
            k += 1;
        }
    }
    Some(k)
}

fn solve_plan(
    cells: &[u32; unit::CELLS],
    pips: &Pips,
    slice: &[plan::Cand],
    admit: u128,
    avoid: &[u16],
) -> Option<autopay::Auto> {
    let mut chosen = [false; plan::MAX_CANDS];
    let out = chosen.get_mut(..slice.len())?;
    plan::best_admit(cells, pips, slice, admit, out)?;
    let (idx, cand) = slice
        .iter()
        .enumerate()
        .filter(|&(i, _)| out[i])
        .min_by_key(|&(_, c)| {
            let s = (c.key & 0xffff) as u16;
            (avoid.contains(&s), s)
        })?;
    let slot = (cand.key & 0xffff) as u16;
    let abil = match cand.yield_ {
        plan::Yield::Fixed { abil, .. } => abil,
        plan::Yield::Flex { .. } => {
            let mut types = [unit::NO_TYPE; plan::MAX_CANDS];
            let ts = types.get_mut(..slice.len())?;
            plan::assign_admit(cells, pips, slice, out, admit, ts).then_some(())?;
            cand.ability_for(ts[idx])?
        }
    };
    Some(autopay::Auto::Activate(slot, abil))
}

fn choose_avoiding(
    cells: &[u32; unit::CELLS],
    pips: &Pips,
    cands: &mut [plan::Cand],
    admit: u128,
    avoid: &[u16],
    defer_avoid: bool,
) -> Option<autopay::Auto> {
    if mana::plan(cells, pips, admit).is_some() {
        return Some(autopay::Auto::Pay);
    }
    let (mut kept, mut kn) = ([plan::Cand::EMPTY; plan::MAX_CANDS], 0);
    for &c in cands.iter() {
        if !avoid.contains(&(c.key as u16)) {
            kept[kn] = c;
            kn += 1;
        }
    }
    if kn > 0
        && let Some(a) = solve_plan(cells, pips, &kept[..kn], admit, avoid)
    {
        return Some(a);
    }
    if defer_avoid {
        return Some(autopay::Auto::Ask);
    }
    for c in cands.iter_mut() {
        if avoid.contains(&(c.key as u16)) {
            c.creature = true;
            c.key |= 1 << 16;
        }
    }
    solve_plan(cells, pips, cands, admit, avoid)
}

fn supply_from(
    pool: [u32; unit::CELLS],
    cands: &[plan::Cand],
    avoid: &[u16],
) -> Option<mana::Supply> {
    supply_excluding(pool, cands, avoid, &[])
}

fn supply_excluding(
    pool: [u32; unit::CELLS],
    cands: &[plan::Cand],
    a: &[u16],
    b: &[u16],
) -> Option<mana::Supply> {
    let mut s = mana::Supply::of(pool);
    for &c in cands {
        let slot = (c.key & 0xffff) as u16;
        if a.contains(&slot) || b.contains(&slot) {
            continue;
        }
        match c.yield_ {
            plan::Yield::Fixed { words, len, .. } => words[..usize::from(len)]
                .iter()
                .for_each(|&w| mana::merge(&mut s.cells, w)),
            plan::Yield::Flex { rest, mask, .. } if !s.flex.push(rest, mask) => return None,
            plan::Yield::Flex { .. } => {}
        }
    }
    Some(s)
}

/// Ready mechanical mana sources collected for a `Topic::Mana` window so
/// convoke planning can compute exact supplies excluding tapped mana creatures.
pub(super) struct ManaSources {
    pub pool: [u32; unit::CELLS],
    pub cands: [plan::Cand; plan::MAX_CANDS],
    pub len: usize,
}

impl ManaSources {
    pub(super) fn supply_excluding(&self, a: &[u16], b: &[u16]) -> Option<mana::Supply> {
        supply_excluding(self.pool, &self.cands[..self.len], a, b)
    }
}

fn covers_all_legal_mana(cands: &[plan::Cand], legal: &[u32]) -> bool {
    legal
        .iter()
        .copied()
        .filter(|&c| class_of(c) == class::MANA)
        .all(|c| {
            let slot = activate::split(arg_of(c)).0;
            cands.iter().any(|cand| (cand.key & 0xffff) as u16 == slot)
        })
}

/// Plans one automatic payment step avoiding `avoid` slots whenever ready
/// non-avoided mechanical sources pay `pips`, and builds the non-avoided mana
/// supply when the step falls back to `Auto::Ask` (for convoke or delve).
pub(super) fn plan_and_supply<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    pips: &WidePips,
    (bar, admit): (activate::Bar, u128),
    (legal, avoid, defer_avoid): (&[u32], &[u16], bool),
) -> (autopay::Auto, mana::Supply, Option<ManaSources>) {
    let mut cands = [plan::Cand::EMPTY; plan::MAX_CANDS];
    let collected = (!avoid.is_empty())
        .then(|| collect_legal(cx, seat, (bar, admit), legal, &mut cands))
        .flatten();
    let pool = mana::pool(cx.g, seat);
    let narrow = (pips.generic <= u8::MAX as u16).then(|| pips.saturating_pips());
    let auto = collected
        .zip(narrow)
        .and_then(|(n, p)| choose_avoiding(&pool, &p, &mut cands[..n], admit, avoid, defer_avoid))
        .unwrap_or_else(|| autopay::next_except(cx, seat, pips, bar, admit));
    let mut supply = mana::Supply::of([0; unit::CELLS]);
    let mut sources = None;
    if auto == autopay::Auto::Ask {
        if let Some(s) = collected.and_then(|n| supply_from(pool, &cands[..n], avoid)) {
            supply = s;
        } else {
            activate::potential_into_bar(cx, seat, &bar, &mut supply);
        }
        let n = collected.or_else(|| collect_legal(cx, seat, (bar, admit), legal, &mut cands));
        if let Some(n) = n
            && covers_all_legal_mana(&cands[..n], legal)
        {
            sources = Some(ManaSources {
                pool,
                cands,
                len: n,
            });
        }
    }
    (auto, supply, sources)
}

impl<G: Layout> Game<G> {
    /// The listed mana ability to activate when the rule of `gx-core` names
    /// none, a cost it leaves to the player (a counter removed, say): one that
    /// adds a type `plan` still lacks before any other (CR 601.2g), a permanent
    /// outside `avoid` first.
    pub(super) fn any_mana_pick(
        &mut self,
        seat: u8,
        plan: Option<&Pips>,
        legal: &[u32],
        avoid: &[u16],
    ) -> Option<u32> {
        let short = plan.map_or(0, |p| short_types(p, &self.pool_by_colour(seat)));
        let mana = legal.iter().filter(|&&c| class_of(c) == class::MANA);
        mana.copied().min_by_key(|&c| {
            let (slot, i) = activate::split(arg_of(c));
            let adds = self.mana_ability(slot, i).map_or(0, |(_, all, _)| all);
            // An ability whose types are unknown keeps its place.
            let useless = short != 0 && adds != 0 && adds & short == 0;
            (useless, avoid.contains(&slot))
        })
    }

    /// Prefers a free `{T}` ability before a sacrifice ability (non-avoided
    /// first), and swaps an avoided pick for an equivalent non-avoided source.
    pub(super) fn order_mana_pick(
        &mut self,
        seat: u8,
        plan: &Pips,
        legal: &[u32],
        pick: u32,
        avoid: &[u16],
    ) -> Result<u32, Refusal> {
        if class_of(pick) != class::MANA {
            return Ok(pick);
        }
        let (slot, i) = activate::split(arg_of(pick));
        let Some((pick_free, _, pick_sac)) = self.mana_ability(slot, i) else {
            return Ok(pick);
        };
        let short = short_types(plan, &self.pool_by_colour(seat));
        let useful = |m: u8| m != 0 && (short == 0 || short & m != 0);
        let (mut fb, mut alt) = (None, None);
        for &c in legal.iter().filter(|&&c| class_of(c) == class::MANA) {
            let (s, j) = activate::split(arg_of(c));
            let Some((fm, pm, sac)) = (s != slot).then(|| self.mana_ability(s, j)).flatten() else {
                continue;
            };
            if pick_sac && useful(fm) {
                if !avoid.contains(&s) {
                    return Ok(c);
                }
                fb.get_or_insert(c);
            } else if pick_sac && sac && avoid.contains(&slot) && !avoid.contains(&s) && useful(pm)
            {
                alt.get_or_insert(c);
            } else if !pick_sac
                && !sac
                && avoid.contains(&slot)
                && !avoid.contains(&s)
                && pick_free != 0
                && useful(fm)
                && (short == 0 || fm & short & pick_free != 0)
            {
                return Ok(c);
            }
        }
        Ok(fb.or(alt).unwrap_or(pick))
    }

    /// Swaps `pick` for a source as good that adds no colour the case's later costs name
    /// (`flex_later`) and too few sources are left for, when there is one: the generic part of
    /// this cost takes the others (CR 601.2g leaves the player to choose).
    pub(super) fn spare_later_colours(
        &mut self,
        seat: u8,
        plan: &Pips,
        legal: &[u32],
        pick: u32,
        avoid: &[u16],
    ) -> Result<u32, Refusal> {
        let need = self.flex_later;
        if need[..unit::TYPES - 1].iter().all(|&n| n == 0) {
            return Ok(pick);
        }
        let mut sources: Vec<(u16, u8)> = Vec::new();
        for &c in legal.iter().filter(|&&c| class_of(c) == class::MANA) {
            let (slot, i) = activate::split(arg_of(c));
            let Some((_, all, _)) = self.mana_ability(slot, i) else {
                continue;
            };
            match sources.iter_mut().find(|(s, _)| *s == slot) {
                Some((_, m)) => *m |= all,
                None => sources.push((slot, all)),
            }
        }
        let scarce = (0..unit::TYPES - 1)
            .filter(|&t| {
                let have = sources.iter().filter(|(_, m)| m & 1 << t != 0).count();
                need[t] > 0 && have <= need[t] as usize
            })
            .fold(0u8, |m, t| m | 1 << t);
        let mut spare = avoid.to_vec();
        spare.extend(
            sources
                .iter()
                .filter(|(_, m)| m & scarce != 0)
                .map(|(s, _)| *s),
        );
        self.order_mana_pick(seat, plan, legal, pick, &spare)
    }

    fn mana_ability(&mut self, slot: u16, i: u8) -> Option<(u8, u8, bool)> {
        let at = self.ability_face(usize::from(slot))?;
        let v = gx_view::derive::Buffer::view(&*self.d);
        let ab = gx_view::act_sets::ability_at(&self.prog, &v, Some(at), usize::from(slot), i)?;
        let pure = autopay::pure_ops(&ab);
        Some((
            if free_tap(&ab) { pure } else { 0 },
            pure,
            sacrifices(ab.costs),
        ))
    }
}
