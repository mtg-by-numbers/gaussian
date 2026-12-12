//! `gx-scenario::vizier::reserve`: which floating units a cast spends
//! (CR 106.4, 601.2f, 601.2h).
//!
//! `gx-core` pays generic pips with colourless mana first, then the lowest
//! colour. A case that loads one pool for every later action then loses the
//! scarce colour a later cast needs. The engine's order is not changed: the
//! adapter holds back the units it does not want spent, lets the cast pay
//! from the rest, and puts the held units back.

use super::Driver;
use gx_oracle::vizier::Refusal;
use gx_oracle::vizier::case::Act;

type Pool = [u32; 6];

/// Units of `pool` to keep out of a payment of `cost` (pips in `W, U, B, R, G,
/// C, snow, generic` order): coloured and colourless pips come from their own
/// type, then each generic pip from colourless, else from the colour with the
/// most units over `later` (the coloured pips of the casts still to come),
/// lowest first; the units held are at most `later`. `None` when the pool cannot pay
/// or nothing is held back.
pub(super) fn held_back(pool: &Pool, cost: &[u8; 8], later: &Pool) -> Option<Pool> {
    let mut spend = [0u32; 6];
    for t in 0..6 {
        spend[t] = u32::from(cost[t]);
        if spend[t] > pool[t] {
            return None;
        }
    }
    for _ in 0..cost[7] {
        let spare = |t: usize| i64::from(pool[t]) - i64::from(spend[t]);
        let t = if spare(5) > 0 {
            5
        } else {
            (0..5)
                .filter(|&t| spare(t) > 0)
                .max_by_key(|&t| (spare(t) - i64::from(later[t]), -(t as i64)))?
        };
        spend[t] += 1;
    }
    // Only what a later cast needs: a cost the printed pips understate (a
    // flashback, a buyback) still finds the rest of the pool.
    let held: Pool = core::array::from_fn(|t| (pool[t] - spend[t]).min(later[t]));
    (held != [0; 6]).then_some(held)
}

impl Driver<'_> {
    /// The coloured pips of the casts `by` makes after action `at`.
    pub(super) fn later_pips(&mut self, at: usize, by: usize) -> Pool {
        let mut later = [0u32; 6];
        let casts: Vec<_> = self
            .case
            .actions
            .get(at + 1..)
            .unwrap_or(&[])
            .iter()
            .collect();
        for a in casts {
            let Act::Cast { by: b, card, x, .. } = a else {
                continue;
            };
            let Ok(crate::dsl::Arg::Handle(h)) = self.handle(card) else {
                continue;
            };
            if let Some(Some(p)) = (*b == by)
                .then(|| self.eng.printed_pips(&h, 0, *x))
                .flatten()
            {
                (0..6).for_each(|t| later[t] += u32::from(p[t]));
            }
        }
        later
    }

    /// Holds back the units of `by`'s pool a later cast needs, before the cast
    /// of `card` (face `face`) pays (none when `skip`); returns them with `by`'s sticky mana as
    /// it stood, for [`Driver::put_back`]. Nothing is held when no later cast
    /// of `by` needs a colour, or the pool cannot pay exactly.
    pub(super) fn hold_back(
        &mut self,
        skip: bool,
        (at, by): (usize, usize),
        (card, face, x): (&str, u8, Option<u32>),
    ) -> Result<Option<(Pool, Pool)>, Refusal> {
        if skip {
            return Ok(None);
        }
        let later = self.later_pips(at, by);
        let pool = self.pool_of(by)?;
        if later == [0; 6] || pool == [0; 6] {
            return Ok(None);
        }
        let crate::dsl::Arg::Handle(h) = self.handle(card)? else {
            return Ok(None);
        };
        let Some(Some(cost)) = self.eng.printed_pips(&h, face, x) else {
            return Ok(None);
        };
        let Some(held) = held_back(&pool, &cost, &later) else {
            return Ok(None);
        };
        self.hold_pool(by, held)
    }

    /// Holds back the units of `by`'s pool a later cast needs, before the
    /// ability `index` of `source` pays its mana cost; as [`Driver::hold_back`].
    pub(super) fn hold_back_ability(
        &mut self,
        (at, by): (usize, usize),
        (source, index): (&str, u8),
    ) -> Result<Option<(Pool, Pool)>, Refusal> {
        let later = self.later_pips(at, by);
        let pool = self.pool_of(by)?;
        if later == [0; 6] || pool == [0; 6] {
            return Ok(None);
        }
        let crate::dsl::Arg::Handle(h) = self.handle(source)? else {
            return Ok(None);
        };
        let Some(Some(cost)) = self.eng.printed_ability_pips(&h, index) else {
            return Ok(None);
        };
        match held_back(&pool, &cost, &later) {
            Some(held) => self.hold_pool(by, held),
            None => Ok(None),
        }
    }

    /// What an activation holds back before it pays: the units not named by
    /// the `payment spend` lines that follow (`prep`), else what a later cast
    /// needs when no payment follows and the ability is not a mana ability;
    /// with whether the units were named, for [`Driver::settle_held`].
    pub(super) fn hold_activation(
        &mut self,
        prep: Option<&super::payment::Prep>,
        mana: bool,
        (at, by): (usize, usize),
        (source, index): (&str, u8),
    ) -> Result<(Option<(Pool, Pool)>, bool), Refusal> {
        match prep {
            Some(p) if !p.2 => Ok((self.hold_unnamed(by, &p.3)?, true)),
            None if !mana => Ok((self.hold_back_ability((at, by), (source, index))?, false)),
            _ => Ok((None, false)),
        }
    }

    /// Takes `held` out of `by`'s pool; the units with `by`'s sticky mana as it
    /// stood, for [`Driver::put_back`]. `None` when the engine holds nothing.
    fn hold_pool(&mut self, by: usize, held: Pool) -> Result<Option<(Pool, Pool)>, Refusal> {
        let saved = self.sticky_mana.get(by).copied().unwrap_or([0; 6]);
        match self.eng.hold_back_pool(by as u8, &held) {
            Some(Ok(true)) => Ok(Some((held, saved))),
            Some(Ok(false)) | None => Ok(None),
            Some(Err(_)) => Err(Refusal::fault("holding back floating mana")),
        }
    }

    /// Holds back every unit of `by`'s pool the player did not name for the
    /// payment that follows (`named`: the units of the `payment spend` lines and
    /// of the mana the `payment activate` lines produced; CR 601.2h), so the
    /// engine's order can only spend what was named. `None` when nothing is
    /// named or nothing is left over.
    pub(super) fn hold_unnamed(
        &mut self,
        by: usize,
        named: &Pool,
    ) -> Result<Option<(Pool, Pool)>, Refusal> {
        if *named == [0; 6] {
            return Ok(None);
        }
        let pool = self.pool_of(by)?;
        let held: Pool = core::array::from_fn(|t| pool[t].saturating_sub(named[t]));
        if held == [0; 6] {
            return Ok(None);
        }
        self.hold_pool(by, held)
    }

    /// Puts back what a payment held (`named`: the units named for it, not the
    /// ones a later cast needs), then returns its result. A payment still open
    /// after the units not named were held out means the named units cannot
    /// pay the cost: illegal (CR 601.2h).
    pub(super) fn settle_held(
        &mut self,
        by: usize,
        (held, named): (Option<(Pool, Pool)>, bool),
        res: Result<(), Refusal>,
    ) -> Result<(), Refusal> {
        let held_any = held.is_some();
        if let Some(held) = held {
            self.put_back(by, held)?;
        }
        res?;
        if named && held_any && self.mana_window_for(by)? {
            return Err(Refusal::illegal("the mana chosen cannot pay the cost"));
        }
        Ok(())
    }

    /// Returns what [`Driver::hold_back`] held to `by`'s pool, and its sticky
    /// mana to what is still unspent.
    pub(super) fn put_back(
        &mut self,
        by: usize,
        (held, saved): (Pool, Pool),
    ) -> Result<(), Refusal> {
        if let Some(Err(_)) = self.eng.add_pool_mana(by as u8, &held) {
            return Err(Refusal::fault("returning held floating mana"));
        }
        let pool = self.pool_of(by)?;
        if let Some(row) = self.sticky_mana.get_mut(by) {
            *row = core::array::from_fn(|t| saved[t].min(pool[t]));
        }
        Ok(())
    }
}
