//! `gx-bench::real::casting`: the real-card program's ways to cast (CR 601.2b, 118.9, 702.34a)
//! as `Program::has_casting` and `Program::casting` of [`super::RealBook`] read them.
//!
//! Built from each row's `Row.casting` records (`gx_compile::casting`), and
//! its madness cost (`Row.madness`, CR 702.35a) as `Program::has_madness`
//! and `Program::madness_cost` read it (D-M2), and
//! each row's suspend (`Mech::suspend`, CR 702.62a) for `Program::suspend`,
//! and each row's dash or blitz rider (`Rows::rider`, CR 702.109a, 702.152a)
//! for `Program::alt_rider` (D-M2).
//!
//! Cost: built once with the program; a read is one flag or vector index.

use gx_compile::layout::Row;
use gx_prog::casting::{Casting, flag};
use gx_prog::spell::{Leg, Pips};

/// The casting records of every card, by card id - 1.
pub struct Castings {
    /// Each card's suspend (CR 702.62a), and whether some card has one.
    suspend: (Vec<Option<(u8, Pips)>>, bool),
    /// Each card's foretell cost (CR 702.143a), and whether some card has one.
    foretell: (Vec<Option<Pips>>, bool),
    /// Each card's plot cost (CR 702.170a), and whether some card has one.
    plot: (Vec<Option<Pips>>, bool),
    /// Whether some card has a rule about plot and the top card of a library (CR 702.170a).
    plots_top: bool,
    /// Each card's morph, megamorph or disguise turn-up cost and disguise flag
    /// (CR 702.37e, 702.168a, 702.168b), and whether some card has one.
    morph: (Vec<Option<(Pips, bool)>>, bool),
    /// Each card's plot and suspend cost symbols as `FLEX_PIP` legs (CR 107.4e, 602.2b).
    legs: [Vec<Vec<Leg>>; 2],
    by_card: Vec<Vec<Casting>>,
    /// The required additional mana cost of each card (`Spell::additional`).
    additional: Vec<Pips>,
    any: bool,
    /// Some record holds its cast to the step its caster was attacked in (CR 601.3, 508.1).
    any_when_attacked: bool,
    /// The madness cost of each card (CR 702.35a, 702.35b).
    madness: Vec<Option<Pips>>,
    /// How many `{X}` symbols each card's madness cost has (CR 702.35a, 107.3a).
    madness_x: Vec<u8>,
    /// Some card has madness, or gives miracle, whose cost the same cast pays.
    any_madness: bool,
    /// Whether each card has miracle (CR 702.94a), whose cost is in the same cell; and whether one does.
    miracle: (Vec<bool>, bool),
    /// Whether each card gives miracle to others (`Program::gives_miracle`).
    gives_miracle: Vec<bool>,
    /// Some card has mayhem without a cost (CR 702.187c).
    mayhem_land: bool,
    /// The rider on each card's alternative cost (CR 702.109a, 702.152a), and
    /// whether some card has one.
    riders: (Vec<u8>, bool),
}

impl Castings {
    /// The records of `rows` (card id = index + 1).
    pub fn of(rows: &[Row]) -> Self {
        let by_card: Vec<Vec<Casting>> = rows.iter().map(|r| r.casting.records.clone()).collect();
        let any = by_card.iter().any(|v| !v.is_empty());
        // CR 702.185a: a given keyword has its rider too.
        let given_rider = by_card.iter().flatten().any(|c| c.given_keyword() != 0);
        let any_when_attacked = by_card.iter().flatten().any(Casting::when_attacked);
        let additional = by_card
            .iter()
            .map(|v| {
                let mut sum: Pips = [0; 8];
                for c in v.iter().filter(|c| c.flags & flag::ADDITIONAL != 0) {
                    for (s, p) in sum.iter_mut().zip(c.pips) {
                        *s = s.saturating_add(p);
                    }
                }
                sum
            })
            .collect();
        let suspend: Vec<_> = rows.iter().map(|r| r.mech.suspend).collect();
        let foretell: Vec<_> = rows.iter().map(|r| r.mech.foretell).collect();
        let plot: Vec<_> = rows.iter().map(|r| r.mech.plot).collect();
        let of_top = |r: &Row| {
            let what = gx_prog::player_rule::kind::PLOTS_TOP;
            r.player_rules.iter().any(|p| p.what() == what)
        };
        let plots_top = rows.iter().any(of_top);
        let morph: Vec<_> = rows.iter().map(|r| r.mech.morph).collect();
        let free = |c: &Casting| c.mayhem() && c.flags & flag::PRINTED == 0 && c.pips == [0; 8];
        let mayhem_land = by_card.iter().flatten().any(free);
        Self {
            mayhem_land,
            morph: (morph.clone(), morph.iter().any(Option::is_some)),
            foretell: (foretell.clone(), foretell.iter().any(Option::is_some)),
            plot: (plot.clone(), plots_top || plot.iter().any(Option::is_some)),
            plots_top,
            suspend: (
                suspend.clone(),
                suspend.iter().any(Option::is_some) || rows.iter().any(Row::gives_suspend),
            ),
            legs: [
                rows.iter().map(|r| r.plot_legs.clone()).collect(),
                rows.iter().map(|r| r.suspend_legs.clone()).collect(),
            ],
            by_card,
            additional,
            any,
            any_when_attacked,
            madness: rows.iter().map(|r| r.madness).collect(),
            madness_x: rows.iter().map(|r| r.madness_x).collect(),
            any_madness: rows
                .iter()
                .any(|r| r.madness.is_some() || r.gives_miracle()),
            miracle: (
                rows.iter().map(|r| r.miracle).collect(),
                rows.iter().any(|r| r.miracle || r.gives_miracle()),
            ),
            gives_miracle: rows.iter().map(Row::gives_miracle).collect(),
            riders: (
                rows.iter().map(|r| r.casting.rider).collect(),
                given_rider || rows.iter().any(|r| r.casting.rider != 0),
            ),
        }
    }

    /// Whether some card is cast only if its caster was attacked this step
    /// (`Program::has_when_attacked`).
    pub fn any_when_attacked(&self) -> bool {
        self.any_when_attacked
    }

    /// Whether some card has foretell (`Program::has_foretell`).
    pub fn any_foretell(&self) -> bool {
        self.foretell.1
    }

    /// The foretell cost of card id `card` (`Program::foretell_cost`).
    pub fn foretell(&self, card: u16) -> Option<Pips> {
        usize::from(card)
            .checked_sub(1)
            .and_then(|k| self.foretell.0.get(k))
            .copied()
            .flatten()
    }

    /// Whether some card has a rule about plot and the top card of a library
    /// (`Program::plots_from_top`).
    pub fn plots_from_top(&self) -> bool {
        self.plots_top
    }

    /// Whether some card has plot, or gives it (`Program::has_plot`).
    pub fn any_plot(&self) -> bool {
        self.plot.1
    }

    /// The plot cost of card id `card` (`Program::plot_cost`).
    pub fn plot(&self, card: u16) -> Option<Pips> {
        usize::from(card)
            .checked_sub(1)
            .and_then(|k| self.plot.0.get(k))
            .copied()
            .flatten()
    }

    /// The plot cost symbols of card id `card` (`Program::plot_flex`).
    pub fn plot_flex(&self, card: u16) -> &[Leg] {
        self.flex_of(0, card)
    }

    /// The suspend cost symbols of card id `card` (`Program::suspend_flex`).
    pub fn suspend_flex(&self, card: u16) -> &[Leg] {
        self.flex_of(1, card)
    }

    fn flex_of(&self, which: usize, card: u16) -> &[Leg] {
        let at = usize::from(card).checked_sub(1);
        at.and_then(|k| self.legs.get(which)?.get(k))
            .map_or(&[], Vec::as_slice)
    }

    /// Whether some card has a morph or disguise cost (`Features::faces`).
    pub fn any_morph(&self) -> bool {
        self.morph.1
    }

    /// The turn-up cost of card id `card`'s morph or disguise (`Program::morph_cost`).
    pub fn morph(&self, card: u16) -> Option<Pips> {
        usize::from(card)
            .checked_sub(1)
            .and_then(|k| self.morph.0.get(k))
            .copied()
            .flatten()
            .map(|(p, _)| p)
    }

    /// The face-down profile of card id `card` (`Program::face_down_profile`,
    /// CR 708.4, 702.168b): `DISGUISE` when the card has disguise, `PLAIN` otherwise.
    pub fn face_down_profile(&self, card: u16) -> u8 {
        if usize::from(card)
            .checked_sub(1)
            .and_then(|k| self.morph.0.get(k))
            .copied()
            .flatten()
            .is_some_and(|(_, disguise)| disguise)
        {
            gx_view::ce::part::face_down::DISGUISE
        } else {
            gx_view::ce::part::face_down::PLAIN
        }
    }

    /// Whether some card has suspend (`Program::has_suspend`).
    pub fn any_suspend(&self) -> bool {
        self.suspend.1
    }

    /// The suspend of card id `card` (`Program::suspend`).
    pub fn suspend(&self, card: u16) -> Option<(u8, Pips)> {
        usize::from(card)
            .checked_sub(1)
            .and_then(|k| self.suspend.0.get(k))
            .copied()
            .flatten()
    }

    /// The additional mana cost of card id `card`, zero for none.
    pub fn additional(&self, card: u16) -> Pips {
        usize::from(card)
            .checked_sub(1)
            .and_then(|k| self.additional.get(k))
            .copied()
            .unwrap_or([0; 8])
    }

    /// Whether some card has madness (`Program::has_madness`).
    pub fn any_madness(&self) -> bool {
        self.any_madness
    }

    /// The madness cost of card id `card` (`Program::madness_cost`).
    pub fn madness(&self, card: u16) -> Option<Pips> {
        usize::from(card)
            .checked_sub(1)
            .and_then(|k| self.madness.get(k))
            .copied()
            .flatten()
    }

    /// The madness `{X}` count of card id `card` (`Program::madness_x`).
    pub fn madness_x(&self, card: u16) -> u8 {
        usize::from(card)
            .checked_sub(1)
            .and_then(|k| self.madness_x.get(k))
            .copied()
            .unwrap_or(0)
    }

    /// Whether some card has miracle (`Program::has_miracle`).
    pub fn any_miracle(&self) -> bool {
        self.miracle.1
    }

    /// Whether card id `card` has miracle (`Program::miracle`).
    pub fn miracle(&self, card: u16) -> bool {
        usize::from(card)
            .checked_sub(1)
            .and_then(|k| self.miracle.0.get(k))
            .is_some_and(|&m| m)
    }

    /// Whether card id `card` gives miracle to other cards (`Program::gives_miracle`).
    pub fn gives_miracle(&self, card: u16) -> bool {
        usize::from(card)
            .checked_sub(1)
            .and_then(|k| self.gives_miracle.get(k))
            .is_some_and(|&m| m)
    }

    /// Whether some card has mayhem without a cost.
    pub fn any_mayhem_land(&self) -> bool {
        self.mayhem_land
    }

    /// Whether some card has a dash or blitz rider (`Program::has_alt_riders`).
    pub fn any_rider(&self) -> bool {
        self.riders.1
    }

    /// The rider on card id `card`'s alternative cost (`Program::alt_rider`).
    pub fn rider(&self, card: u16) -> u8 {
        usize::from(card)
            .checked_sub(1)
            .and_then(|k| self.riders.0.get(k))
            .copied()
            .unwrap_or(0)
    }

    /// Whether some card has one (`Program::has_casting`).
    pub fn any(&self) -> bool {
        self.any
    }

    /// The records of card id `card` (`Program::casting`).
    pub fn of_card(&self, card: u16) -> &[Casting] {
        usize::from(card)
            .checked_sub(1)
            .and_then(|k| self.by_card.get(k))
            .map_or(&[], Vec::as_slice)
    }
}

/// The madness `Program` methods, read from `$s.casting` by the face's row.
macro_rules! madness_methods {
    ($s:ident) => {
        fn has_madness(&$s) -> bool {
            $s.casting.any_madness()
        }
        fn madness_cost(&$s, card: u16, f: u8) -> Option<gx_prog::spell::Pips> {
            $s.casting.madness($s.dfc.row_of(card, f))
        }
        fn madness_x(&$s, card: u16, f: u8) -> u8 {
            $s.casting.madness_x($s.dfc.row_of(card, f))
        }
        fn has_miracle(&$s) -> bool {
            $s.casting.any_miracle() || $s.players.first_draw()
        }
        fn miracle(&$s, card: u16, f: u8) -> bool {
            $s.casting.miracle($s.dfc.row_of(card, f))
        }
        fn gives_miracle(&$s, card: u16, f: u8) -> bool {
            $s.casting.gives_miracle($s.dfc.row_of(card, f))
        }
    };
}
pub(crate) use madness_methods;
