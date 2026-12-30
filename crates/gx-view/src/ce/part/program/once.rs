//! A triggered ability's once-each-turn limit shared by the events of one printed
//! ability (CR 603.2h), its target count read from the game (CR 603.3d), and
//! whether any static reads a hand or the stack (CR 604.3, 611.3a).
//!
//! A group of `Program`'s methods, assembled into the one trait body by
//! `part.rs` (`program.rs` explains the scheme).

macro_rules! items {
    () => {
        /// Whether triggered ability `routine`'s "only once each turn" limit is
        /// the one of the routine before it: two events of one printed ability
        /// share one limit (CR 603.2h). False by default.
        fn once_with_prev(&self, routine: u16) -> bool {
            let _ = routine;
            false
        }
        /// Whether triggered ability `routine` "triggers only once" for as long as its source is that
        /// object (CR 603.2h). False by default.
        fn once_ever(&self, routine: u16) -> bool {
            let _ = routine;
            false
        }
        /// Whether some static of the program may read cards in a hand or on the
        /// stack: a counted size of a hand, or a condition that reads either zone
        /// ([`features::static_reads_hand_or_stack`](super::super::features::static_reads_hand_or_stack)).
        /// A cast's listing judges its targets with the card on the stack (CR 601.2c)
        /// only when this is true, read once with the environment, so a program
        /// without such a static pays no read per card. True by default: a program
        /// that does not say is asked.
        fn has_hand_stack_reads(&self) -> bool {
            true
        }
        /// Whether some static of the program gives split second (CR 702.61a, 113.10): the stack is asked
        /// for the keyword as printed when none does. True by default: a program that does not say is asked.
        fn gives_split_second(&self) -> bool {
            true
        }
        /// The target count spell, ability or trigger `routine` reads from the game
        /// as its targets are chosen (CR 603.3d, 601.2c, 602.2b). `None` by default.
        fn trigger_count(&self, routine: u16) -> Option<gx_prog::spell::CountRead> {
            let _ = routine;
            None
        }
        /// The run word of spell or ability `routine` (CR 601.2c, 107.3a): 0 when
        /// no target word of it is bounded by X past its places, else 1 + the
        /// entry of its targets run where the word's picks start (the next X
        /// entries, read by `RUN_WORD`). 0 by default.
        fn run_word(&self, routine: u16) -> u8 {
            let _ = routine;
            0
        }
        /// Whether the cost of activated ability `routine` prints a mana part that is `{0}`: a payment
        /// of no mana, which is not the same as no mana part (CR 118.5, 602.1a). False by default.
        fn prints_zero_mana(&self, routine: u16) -> bool {
            let _ = routine;
            false
        }
        /// The sort of activated ability `routine` is (`gx_prog::spell::ability_sort`), read while a
        /// trigger hears activations and for what restricted mana pays (CR 106.6). 0, none a trigger names, by default.
        fn ability_sort(&self, routine: u16) -> u8 {
            let _ = routine;
            0
        }
        /// Whether activated mana ability `routine` is one printed ability with the
        /// ability before it: a choice of mana types split into one ability per type
        /// (CR 106.1, 605.3c). False by default.
        fn mana_with_prev(&self, routine: u16) -> bool {
            let _ = routine;
            false
        }
        /// Whether any routine has a [`Program::run_word`], read once with the
        /// environment so a program with none pays no read per cast or target
        /// decision (CR 601.2c). False by default; a program whose `run_word` is
        /// ever non-zero says true.
        fn has_run_words(&self) -> bool {
            false
        }
        /// The target-total constraints of spell or ability `routine` (CR
        /// 601.2c): each row caps the sum of one characteristic across the
        /// chosen targets in its `mask`. Empty by default.
        /// Whether any routine has a [`Program::target_totals`] row, read once with
        /// the environment so a program with none pays no per-target read. False by
        /// default; a program whose `target_totals` is ever non-empty says true.
        fn has_target_totals(&self) -> bool {
            false
        }
        fn target_totals(&self, routine: u16) -> &[gx_prog::spell::TargetTotal] {
            let _ = routine;
            &[]
        }
        /// How many `{X}` symbols the madness cost of face `face` of card `card`
        /// has (CR 702.35a, 107.3a); 0 by default.
        fn madness_x(&self, card: u16, face: u8) -> u8 {
            let _ = (card, face);
            0
        }
        /// Whether some row asks for the first time a permanent became tapped this turn
        /// (`gx_prog::spell::first_tapped`; CR 603.2). False by default.
        fn has_first_tap(&self) -> bool {
            false
        }
        /// Whether some trigger asks for the first time counters were put on a permanent this turn
        /// (`gx_prog::spell::first_time`; CR 603.2, 122.6). False by default.
        fn has_first_counter(&self) -> bool {
            false
        }
        /// Whether some trigger hears an ability that is activated (`gx_prog::spell::On::Activated`; CR
        /// 602.2). False by default.
        fn has_activated_trigger(&self) -> bool {
            false
        }
        /// Whether some card has miracle (CR 702.94a) or a rule that has a player reveal the first card
        /// they draw in a turn (`REVEAL_FIRST_DRAW`, CR 121.2): that card is looked at only then. False
        /// by default.
        fn has_miracle(&self) -> bool {
            false
        }
        /// Whether face `face` of card `card` has miracle (CR 702.94a); its cost is in
        /// `madness_cost`'s cell. False by default.
        fn miracle(&self, card: u16, face: u8) -> bool {
            let _ = (card, face);
            false
        }
        /// Whether face `face` of card `card` has a static ability that gives miracle to other cards (CR
        /// 702.94a, 113.10): [`has_miracle`](Self::has_miracle) says so too. False by default.
        fn gives_miracle(&self, card: u16, face: u8) -> bool {
            let _ = (card, face);
            false
        }
        /// Precomputed plain-mana `(word, identity)` for printed ability `i` of
        /// `(card, face)` (`None`: not precomputed; `Some(None)`: not plain;
        /// `Some(Some((u32::MAX, id)))`: plain without a single constant word).
        fn plain_mana_word(&self, card: u16, face: u8, i: u8) -> Option<Option<(u32, u8)>> {
            let _ = (card, face, i);
            None
        }
        /// Precomputed `(w0, type_mask)` for a 2..=6 plain `{T}` mana source
        /// (`want` ability mask, `seat_id` identity mask; `Some(Some((0, 0)))`
        /// if all disallowed by `seat_id`).
        fn plain_mana_multi(&self, c: u16, f: u8, w: u8, sid: u8) -> Option<Option<(u32, u8)>> {
            let _ = (c, f, w, sid);
            None
        }
        /// Whether any filter of the program reads the per-object graveyard
        /// arrival fact (`gx_state::facts::ARRIVED`, CR 400.7, 514.2): `gx-core`
        /// writes it beside the act tally scan and walks graveyards at turn
        /// start only when true. False by default.
        fn reads_arrivals(&self) -> bool {
            false
        }
        /// Per-card presence bitsets for hot battlefield/hand scans (`None`: check all).
        fn card_masks(&self) -> Option<CardMasks<'_>> {
            None
        }
        /// Whether any face carries Start your engines! (`static_cond::START_YOUR_ENGINES`,
        /// CR 702.179a): `sba_cand` skips per-permanent and designation scans when false.
        /// Defaults to [`Self::has_static_conds`].
        fn has_start_engines(&self) -> bool {
            self.has_static_conds()
        }
    };
}
pub(in crate::ce::part) use items;
