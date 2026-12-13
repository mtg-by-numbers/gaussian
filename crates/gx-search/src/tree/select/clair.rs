//! The clairvoyant searcher (`crate::clair`): the sight handed to the world
//! maker, and the leaf oracle's playouts. Nothing here runs unless
//! [`Searcher::clairvoyant`] was called.

use gx_core::control::Outcome as Step;
use gx_core::legal;
use gx_policy::Policy;
use gx_policy::seed;
use gx_state::play::fork as fk;

use crate::clair::{self as cl, Clair};
use crate::determinise::reseed_chance;
use crate::sim::leaf;
use crate::sim::walk::{self, At, WalkCfg};
use crate::sim::world::World;
use crate::sim::{SEATS, SearchCtx};

use super::{Searcher, Sim};

/// The oracle's buffers, made once by [`Searcher::clairvoyant`]: one world
/// to play out in, one policy per seat, and its settings.
pub(super) struct Oracle<P> {
    world: World,
    pols: [P; SEATS],
    playouts: u32,
    cap: u32,
}

impl<'a, P: Policy + Clone> Searcher<'a, P> {
    /// Makes this a clairvoyant searcher: the world maker deals by `c.sight`,
    /// and with `c.oracle` every new leaf is played out. Research only
    /// (`crate::clair`): a seat built from the masked contract never calls it.
    /// Allocates the oracle's buffers now, so no run does.
    pub fn clairvoyant(&mut self, c: Clair) {
        self.redeal.set_sight(c.sight);
        self.oracle = c.oracle.map(|o| {
            Box::new(Oracle {
                world: World::new(),
                pols: core::array::from_fn(|_| self.pol.clone()),
                playouts: o.playouts.max(1),
                cap: o.cap,
            })
        });
    }

    /// The base policy every seat's clone is restored from, for a harness
    /// whose policy reads the seat it sits at (the clairvoyant opponent model).
    pub fn base_policy_mut(&mut self) -> &mut P {
        &mut self.pol
    }

    /// The oracle's leaf where the world stood after its settle: the mean of
    /// the playouts' leaf vectors, each a copy of the world with its header
    /// generator reseeded (`stream(sim seed, ORACLE, k)`) and the seats'
    /// policies as they are now, walked with no stops. `None` (the static
    /// leaf) when the game is over (the static leaf is exact), the walk was
    /// capped or stalled, or every playout stalled.
    pub(super) fn oracle_value(&mut self, at: At, sim: &Sim) -> Option<[i64; SEATS]> {
        let At::Searched(dec) = at else {
            return None;
        };
        let o = self.oracle.as_deref_mut()?;
        let mut sum = [0i64; SEATS];
        let mut n = 0i64;
        for k in 0..o.playouts {
            let ps = seed::stream(sim.seed, cl::ORACLE, u64::from(k));
            fk::fork(&self.world.g, &self.world.d, &mut o.world.g, &mut o.world.d);
            legal::clear_tag(&mut o.world.x.legal_tag);
            reseed_chance(&mut o.world.g, ps);
            for (p, q) in o.pols.iter_mut().zip(&self.pols) {
                p.clone_from(q);
            }
            let cfg = WalkCfg {
                stop_at: 0,
                cap: o.cap,
            };
            let cx = SearchCtx { seed: ps };
            let r = walk::walk(
                &mut o.world,
                &mut o.pols,
                self.program,
                &cx,
                0,
                Step::Decision(dec),
                &cfg,
            );
            if !r.at.scored() {
                continue;
            }
            let v = leaf::value_with(
                &o.world.g,
                &mut o.world.d,
                self.program,
                &mut o.world.x,
                sim.cfg.leaf,
            );
            for (s, x) in sum.iter_mut().zip(v) {
                *s += x;
            }
            n += 1;
        }
        (n > 0).then(|| sum.map(|s| s / n))
    }
}
