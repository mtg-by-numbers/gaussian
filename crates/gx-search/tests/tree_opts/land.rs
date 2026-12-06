//! `Config::land_first` (landmiss): a priority point where the base policy
//! plays a land is played, not searched, at the root and below it; off,
//! nothing moves.

use gx_core::legal::operand::{Action, decode};
use gx_search::sim::Config;
use gx_search::tree::Searcher;

use super::roots;
use super::{SEED, outcome};

/// `Config` at `sims` simulations with `land_first` as given.
fn cfg(sims: u32, on: bool) -> Config {
    Config {
        sims,
        land_first: on,
        ..Config::DEFAULT
    }
}

/// On, a root whose base answer plays a land answers it unsearched, and the
/// tree plays lands at its points; off, it counts none and searches as the
/// default does.
#[test]
fn land_first_plays_the_base_land() {
    let _g = super::GATE.read().unwrap_or_else(|e| e.into_inner());
    let Some(fx) = roots::build() else {
        return;
    };
    let mut tree = Searcher::new(fx.program());
    let today = Config {
        sims: 48,
        ..Config::DEFAULT
    };
    assert_eq!(today, cfg(48, false), "the default is the key off");
    let mut played = 0u32;
    for (i, r) in fx.all().enumerate() {
        let off = outcome(&mut tree, r, fx.program(), SEED, &cfg(48, false));
        assert_eq!(off.lands_first, 0, "root {i} ({}): counted off", r.label);
        let again = outcome(&mut tree, r, fx.program(), SEED, &today);
        assert_eq!(off, again, "root {i} ({}): the key off moved", r.label);
        let on = outcome(&mut tree, r, fx.program(), SEED, &cfg(48, true));
        let land = matches!(
            decode(r.codes[usize::from(off.base)]),
            Action::PlayLand { .. }
        );
        if land {
            assert!(
                !on.searched && on.choice == on.base && on.lands_first == 1,
                "root {i} ({}): the base's land was searched: {on:?}",
                r.label
            );
        } else {
            assert_eq!(on.base, off.base, "root {i} ({}): base moved", r.label);
        }
        played += on.lands_first;
    }
    assert!(played > 0, "no land played by the key over the fixture");
}
