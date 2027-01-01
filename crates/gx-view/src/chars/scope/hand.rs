//! `gx-view::chars::scope::hand`: the cards in a hand, as a hand-size count reads them
//! (CR 402.1, 716.2c), and the seat's this-turn tally a count reads (CR 500.4;
//! [`super::count`]; design: 06-layers.md).

use super::Walk;
use gx_prog::count::COUNT_TURN_TALLY;
use gx_state::zone;

impl Walk<'_, '_> {
    /// The cards in the hand zone `hand` (CR 402.1), as the hand-size count
    /// reads them: one for each card, an Adventurer's two sets included (CR
    /// 716.2c). The wrong engine `adventurer-counts-as-two-cards` counts a
    /// card with an Adventure once for each set (docs/hld/16-scenarios.md).
    pub(super) fn hand_cards(&self, hand: u8) -> i32 {
        let n = self.held(hand);
        if !gx_state::mutant::on("adventurer-counts-as-two-cards") {
            return n;
        }
        let held = zone::segment(self.f.order, self.f.zones, self.f.index, hand);
        let two = held.iter().filter(|&&si| {
            self.f
                .slots
                .get(usize::from(si))
                .is_some_and(|s| self.prog.layout(s.card) == crate::ce::part::layout::ADVENTURE)
        });
        n + two.count() as i32
    }

    /// The amount of a commander-casts count `arg` (CR 903.8, 500.4): the
    /// seat's tally whose id is in `arg`'s low byte under [`COUNT_TURN_TALLY`]
    /// (the cards it drew this turn, the creatures that entered under its
    /// control), its counters of the kind in that byte when it names one (CR 122.1), else its
    /// commander casts. A seat or id that is not there reads 0.
    pub(super) fn casts_or_tally(&self, ctl: u8, arg: u64) -> i32 {
        let id = arg as u8;
        if arg & COUNT_TURN_TALLY == 0 {
            if id == 0 {
                return self.commander_casts(ctl);
            }
            if arg & gx_prog::count::COUNT_OPPONENTS != 0 {
                return self.opponents_counters(ctl, id);
            }
            let (seats, facts) = (self.f.seats, self.f.seat_facts);
            return gx_state::event::counter::of_seat(seats, facts, usize::from(ctl), id).into();
        }
        gx_prog::spell::tally::assert_read(self.prog.tally_reads(), u16::from(id));
        self.f
            .history
            .get(usize::from(ctl))
            .and_then(|h| h.get(usize::from(id)))
            .map_or(0, |&t| i32::from(t))
    }

    /// The counters of kind `id` the opponents of `ctl` have, added up (CR 122.1, 102.3). A
    /// player who left the game is no opponent any more (CR 800.4a).
    #[cold]
    fn opponents_counters(&self, ctl: u8, id: u8) -> i32 {
        let of = gx_state::event::counter::of_seat;
        self.players(true, ctl)
            .filter(|&s| s < self.f.seats.len())
            .map(|s| i32::from(of(self.f.seats, self.f.seat_facts, s, id)))
            .sum()
    }
}
