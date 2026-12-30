//! Sagas, Rooms, counter bands, preparation and read ahead (CR 715, 709.5, 711.2, 722.2, 723, 702.155a; 06 "Algorithms").
//!
//! A group of `Program`'s methods, assembled into the one trait body by
//! `part.rs` (`program.rs` explains the scheme). A lane adding a method in this
//! area adds it here with a neutral default body, plus one forward line in
//! `part/forward.rs`.

macro_rules! items {
    () => {
        /// The rare-parts word (`gx_prog::rare`): which of the parts only a few
        /// cards bring the program has. The hot path tests it once. Costly here:
        /// an implementor that keeps a program for long overrides this with the
        /// word made once from [`rare_scan`](Self::rare_scan).
        fn rare(&self) -> u32 {
            self.rare_scan()
        }
        /// Reads the rare-parts word off the program's own methods. A part the
        /// methods cannot tell (state triggers, excess damage) is set, so a program that does
        /// not say asks the cold path.
        fn rare_scan(&self) -> u32 {
            use gx_prog::rare as r;
            let ds = self.dungeons();
            let flag = |on: bool, bit: u32| if on { bit } else { 0 };
            // CR 101.2, 601.3: the cards the bitset names are read once. A program
            // with player rules and no bitset cannot tell, so it says yes.
            let ban = || {
                self.card_masks().is_none_or(|m| {
                    m.cards_with_rules()
                        .any(|(c, f)| gx_prog::player_rule::bans(self.player_rules(c, f)))
                })
            };
            let guard = || {
                self.card_masks().is_none_or(|m| {
                    m.cards_with_rules()
                        .any(|(c, f)| gx_prog::player_rule::guards(self.player_rules(c, f)))
                })
            };
            let skip = || {
                self.card_masks().is_none_or(|m| {
                    m.cards_with_rules()
                        .any(|(c, f)| gx_prog::player_rule::skips(self.player_rules(c, f)))
                })
            };
            let from_exile = || {
                self.card_masks().is_none_or(|m| {
                    m.cards_with_rules()
                        .any(|(c, f)| gx_prog::player_rule::plays_exile(self.player_rules(c, f)))
                })
            };
            // A program with player rules and no bitset cannot tell whom they bind.
            let wide = || {
                self.card_masks().is_none_or(|m| {
                    m.cards_with_rules().any(|(c, f)| {
                        self.player_rules(c, f)
                            .iter()
                            .any(gx_prog::player_rule::PlayerRule::is_wide)
                    })
                })
            };
            r::STATE
                | r::EXCESS
                | flag(!ds.is_empty(), r::DUNGEON)
                | flag(ds.iter().any(|d| d.named), r::NAMED)
                | flag(self.has_entries(), r::BOUND)
                | flag(self.has_sagas(), r::SAGA)
                | flag(self.siege_subtype() != 0, r::SIEGE)
                | flag(self.has_madness() || self.has_rebound(), r::MADNESS)
                | flag(self.has_miracle(), r::MIRACLE)
                | flag(self.has_first_tap(), r::FIRST_TAP)
                | flag(self.has_first_counter(), r::FIRST_COUNTER)
                | flag(self.has_activated_trigger(), r::ACTIVATED)
                | flag(self.has_suspend(), r::SUSPEND)
                | flag(self.has_rooms(), r::ROOM)
                | match self.has_player_rules() && ban() {
                    true => r::CAST_BAN | r::PRINTED_BAN,
                    false => flag(self.gives_cast_ban(), r::CAST_BAN),
                }
                | flag(self.has_source_pick(), r::SOURCE_PICK)
                | flag(self.has_source_while(), r::SOURCE_WHILE)
                | flag(self.has_delayed_source(), r::DELAYED_SOURCE)
                | flag(self.has_player_rules() && skip(), r::SKIP_STEP)
                | flag(
                    self.has_player_rules() && (wide() || self.gives_wide_rule()),
                    r::WIDE_RULE,
                )
                | flag(
                    self.has_player_rules() && guard() || self.effects_bar_targets(),
                    r::TARGET_BAN,
                )
                | flag(self.has_player_rules() && from_exile(), r::PLAY_EXILE)
                | flag(self.has_mana_trigger(), r::MANA_TRIGGER)
                | flag(self.reads_counters_put(), r::COUNTERS_PUT)
                | flag(self.reads_fought(), r::FOUGHT)
                | flag(self.reads_crewed(), r::CREWED)
                | flag(self.reads_base_size(), r::BASE_SIZE)
                | flag(self.reads_was_cast(), r::WAS_CAST)
                | flag(self.shares_target_types(), r::LEFT_TYPES)
                | flag(self.reads_pairs() || self.links_cards(), r::LINKED)
        }
        /// Whether some filter asks who put counters on an object this turn (CR 122.6;
        /// `gx_prog::filter::atom::COUNTERS_PUT`): each put is marked only then. False by default.
        fn reads_counters_put(&self) -> bool {
            false
        }
        /// Whether some filter asks what blocks its source, or what its source blocks (CR 509.1g,
        /// 608.2h): what blocked an attacker as it left is kept only then. False by default.
        fn reads_fought(&self) -> bool {
            false
        }
        /// Whether some filter asks what crewed or saddled a permanent this turn (CR 702.122c,
        /// 702.171c): the creatures tapped for it are noted only then. False by default.
        fn reads_crewed(&self) -> bool {
            false
        }
        /// Whether some filter asks for a base power or toughness (CR 208.4b): the layer walk keeps
        /// it only then. False by default.
        fn reads_base_size(&self) -> bool {
            false
        }
        /// Whether some filter asks whether an object was cast (CR 601.2a;
        /// `gx_prog::filter::atom::WAS_CAST`). False by default.
        fn reads_was_cast(&self) -> bool {
            false
        }
        /// Whether two targets of some spell or ability must share a creature type (CR 205.3m,
        /// 608.2h): what the first last had is kept only then. False by default.
        fn shares_target_types(&self) -> bool {
            false
        }
        /// Whether some filter asks whether a creature is paired (CR 702.95b;
        /// `gx_prog::filter::atom::PAIRED`). False by default.
        fn reads_pairs(&self) -> bool {
            false
        }
        /// The program's subtype id of `Attraction` (CR 718.1) when some card of it has lit
        /// numbers, else 0: gates every Attraction path with one test. 0 by default.
        fn attraction_subtype(&self) -> u16 {
            0
        }
        /// The lit numbers printed on `(card, face)`, number `n` at bit `n - 1` (CR 718.1): not 0
        /// exactly for a card with the Attraction back. 0 by default. The lights of an object are
        /// [`crate::attraction::lights`].
        fn lights(&self, card: u16, face: u8) -> u8 {
            let _ = (card, face);
            0
        }
        /// Whether some card of the program is a sticker sheet (CR 123.2): gates every sticker path
        /// with one test. False by default.
        fn has_stickers(&self) -> bool {
            false
        }
        /// Whether some spell or ability counts stickers (CR 123.4): those of an object that leaves are
        /// kept only then (CR 608.2h). False by default.
        fn counts_stickers(&self) -> bool {
            false
        }
        /// The sheet that card `card` is, whose static `n` is what its sticker `n + 6` does to its
        /// object. `None` by default.
        fn sticker_sheet(&self, card: u16) -> Option<&gx_prog::sticker::Sheet> {
            let _ = card;
            None
        }
        /// The words of the name with the id `name` (CR 123.6a), by their ids among the program's
        /// words; kept only when a card is a sheet. None by default.
        fn name_words(&self, name: u32) -> &[u16] {
            let _ = name;
            &[]
        }
        /// The id of the name of a card of the program that has exactly these words, 0 for none.
        fn name_of(&self, words: &[u16]) -> u32 {
            let _ = words;
            0
        }
        /// Whether some permanent keeps a choice made as its ability resolves (CR 607.2d;
        /// `gx_prog::enter::DESIGNATE_KEEP_CHOICE`), so what it chose can change while it stays.
        /// False by default.
        fn keeps_choices(&self) -> bool {
            false
        }
        /// Whether some face has a chapter ability (CR 715.2): gates every Saga
        /// path with one flag test. False by default.
        fn has_sagas(&self) -> bool {
            false
        }
        /// The program's subtype id (02 "Subtypes in faces and filters") of
        /// `Saga` (CR 715.1), or `0` when the program names no Saga subtype.
        fn saga_subtype(&self) -> u16 {
            0
        }
        /// The final chapter number of `(card, face)` (CR 715.2d): the greatest
        /// chapter number among its chapter abilities, `0` for none.
        fn final_chapter(&self, card: u16, face: u8) -> u8 {
            let _ = (card, face);
            0
        }
        /// Chapter number N of trigger `i` of `(card, face)` (CR 715.2b), `0`
        /// when that trigger is not a chapter ability.
        fn trigger_chapter(&self, card: u16, face: u8, i: u8) -> u8 {
            let _ = (card, face, i);
            0
        }
        /// Whether `(card, face)` has read ahead (CR 702.155a, 715.3b): it
        /// enters with the chosen number of lore counters instead of one.
        fn read_ahead(&self, card: u16, face: u8) -> bool {
            let _ = (card, face);
            false
        }
        /// Whether some face states a limit on the counters it may carry
        /// (CR 704.5r): gates the limit check with one flag test. False by default.
        fn has_counter_limits(&self) -> bool {
            false
        }
        /// The limit `(card, face)` states on itself: a counter kind (the ids of
        /// `sba_cand::counter`) and the most of it the permanent keeps (CR 704.5r).
        /// None by default.
        fn counter_limit(&self, card: u16, face: u8) -> Option<(u8, u16)> {
            let _ = (card, face);
            None
        }
        /// Whether some card is a Room (CR 709.5). False by default.
        fn has_rooms(&self) -> bool {
            false
        }
        /// Door of trigger `i` of `(card, face)` (CR 709.5h): 0 none, 1 left, 2 right.
        fn trigger_door(&self, card: u16, face: u8, i: u8) -> u8 {
            let _ = (card, face, i);
            0
        }
        /// Whether some face has a counter band (CR 711.2, 722.2). False by default.
        fn has_bands(&self) -> bool {
            false
        }
        /// Counter band of trigger `i` of `(card, face)` (CR 711.2, 722.2): the
        /// counter id, `min << 8`, `max << 16` (`0xFF` none); `0` for no band.
        fn trigger_band(&self, card: u16, face: u8, i: u8) -> u32 {
            let _ = (card, face, i);
            0
        }
        /// Counter band of activated ability `routine` (CR 711.2, 722.2), packed
        /// as [`trigger_band`](Self::trigger_band); `0` for no band.
        fn ability_band(&self, routine: u16) -> u32 {
            let _ = routine;
            0
        }
        /// What ends the effect of `routine` that begins at part `part`, where a payment does (CR 116.2c,
        /// 611.2a; `ce::dur::UNTIL_PAID`). None by default.
        fn end_cost(&self, routine: u16, part: u8) -> Option<gx_prog::spell::Pips> {
            let _ = (routine, part);
            None
        }
        /// Whether [`end_cost`](Self::end_cost) names a cost for some effect. True by default.
        fn has_end_costs(&self) -> bool {
            true
        }
        /// Whether some card is a preparation card (CR 723.1). False by default.
        fn has_prepare(&self) -> bool {
            false
        }
        /// Whether `(card, face)` says "this enters prepared" (CR 723.3a).
        fn enters_prepared(&self, card: u16, face: u8) -> bool {
            let _ = (card, face);
            false
        }
        /// Whether some filter of the program reads per-turn (source, recipient)
        /// damage pairs (CR 120.3): gates `LinkSet` writes in `damage_results`.
        fn has_damage_pairs(&self) -> bool {
            false
        }
        /// Whether some filter of the program asks which players an object dealt combat damage this
        /// turn (CR 510.2, 120.3a; `Filter::reads_combat_seats`): only then is each hit of a player
        /// recorded, one link row for each creature. True by default: a program that cannot say keeps
        /// the record.
        fn reads_combat_seats(&self) -> bool {
            true
        }
    };
}

pub(in crate::ce::part) use items;
