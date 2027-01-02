//! Ward, enchant restrictions, hexproof from and protection from (CR 702.21a, 702.5a, 702.11d, 702.16a; 06 "Algorithms").
//!
//! A group of `Program`'s methods, assembled into the one trait body by
//! `part.rs` (`program.rs` explains the scheme). A lane adding a method in this
//! area adds it here with a neutral default body, plus one forward line in
//! `part/forward.rs`.

macro_rules! items {
    () => {
        /// Whether some face asks "attacked this step" (CR 601.3, 508.1); `has_casting` by default.
        fn has_when_attacked(&self) -> bool {
            self.has_casting()
        }
        /// The blocker filter of part `part` of the effects routine `routine`
        /// makes, when it is a "can't be blocked by" part (CR 509.1b). None by
        /// default.
        fn effect_block(&self, routine: u16, part: u8) -> Option<&gx_prog::combat::Check> {
            let _ = (routine, part);
            None
        }
        /// The program's ward table: costs a ward code holds by index when the
        /// compact form cannot (CR 702.21a); at most 128 entries.
        fn ward_costs(&self) -> &[gx_prog::spell::Pips] {
            &[]
        }
        /// Printed ward mana cost of `(card, face)` (CR 702.21a); all zero if none.
        fn ward_cost(&self, _card: u16, _face: u8) -> gx_prog::spell::Pips {
            [0; 8]
        }
        /// Printed "ward - pay N life" of `(card, face)` (CR 702.21a, 119.4): `N`
        /// (1 to 15), or `0` when the face has no life ward. The ward code's low
        /// byte holds it (`WARD_LIFE_BASE`), or an index into [`Self::ward_parts`]
        /// with bit 7 set. `0` by default.
        fn ward_life(&self, _card: u16, _face: u8) -> u8 {
            0
        }
        /// Entry `i` of the program's wards with more than mana or life alone (CR
        /// 702.21a), at most 128: the mana and the other parts. A face with one
        /// answers `0x80 | i` as its [`Self::ward_life`]. None by default.
        fn ward_parts(&self, _i: u8) -> Option<(gx_prog::spell::Pips, &[gx_prog::spell::Leg])> {
            None
        }
        /// Who must control what the Aura `(card, face)` enchants, relative to its
        /// controller (`gx_prog::spell::enchant`, CR 702.5a, 303.4a). `ANY` by default.
        fn enchant_controller(&self, _card: u16, _face: u8) -> u8 {
            gx_prog::spell::enchant::ANY
        }
        /// Whether any Aura has an enchant filter (gates the host re-test).
        fn has_enchant_filters(&self) -> bool {
            false
        }
        /// The compiled filter the Aura `(card, face)` may enchant beyond types and
        /// controller (CR 702.5a, 303.4a); `None` by default.
        fn enchant_filter(&self, _card: u16, _face: u8) -> Option<&gx_prog::filter::Filter> {
            None
        }
        /// Printed "hexproof from" `(colours, types)` masks of `(card, face)` (CR 702.11d).
        fn hexproof_from(&self, _card: u16, _face: u8) -> (u8, u16) {
            (0, 0)
        }
        /// Printed "protection from" filters of `(card, face)` (CR 702.16a).
        fn protection_filters(&self, _card: u16, _face: u8) -> &[gx_prog::filter::Filter] {
            &[]
        }
        /// The compiled quality of the layer-6 protection grant `id` (1 to 255,
        /// `chars::PROTECTION_ID_ARG`; CR 702.16a, 613.1f); `None` by default.
        fn granted_protection_filter(&self, _id: u8) -> Option<&gx_prog::filter::Filter> {
            None
        }
        /// The Auras that protection grant `id` does not remove (`gx_prog::filter::keeps`,
        /// CR 702.16n). None by default.
        fn granted_protection_keeps(&self, _id: u8) -> u8 {
            gx_prog::filter::keeps::NONE
        }
        /// The granted static ability whose parts routine `routine` serves
        /// (`Op::GrantStatic`; CR 113.10, 613.1f): part count and optional
        /// condition. `None` by default.
        fn granted_static(&self, _routine: u16) -> Option<GrantedStatic<'_>> {
            None
        }
        /// Whether some [`granted_static`](Self::granted_static) says that something can't be done
        /// ([`gx_prog::player_rule::bans`]; CR 101.2, 611.2a).
        fn gives_cast_ban(&self) -> bool {
            false
        }
        /// Whether some [`granted_static`](Self::granted_static) says that a player can't play lands, search
        /// libraries or become the monarch (CR 101.2, 305.2, 701.23a, 726.2), or that the legend rule doesn't
        /// apply to some permanents (CR 704.5j).
        fn gives_wide_rule(&self) -> bool {
            false
        }
        /// Whether some effect says that a permanent can't be the target of something
        /// ([`gx_prog::combat::Kind::CantBeTargeted`]; CR 115.1, 611.2a).
        fn effects_bar_targets(&self) -> bool {
            false
        }
        /// Whether some [`granted_static`](Self::granted_static) gives a replacement effect (CR 113.10, 614.1a).
        fn gives_replacement(&self) -> bool {
            false
        }
        /// Whether an effect lets a player cast spells for a cost of its own (CR 118.9): some
        /// [`granted_static`](Self::granted_static) names one ([`gx_prog::player_rule::gives_cost`]), or some permission
        /// ([`gx_prog::side::price::COST`]).
        fn gives_spell_cost(&self) -> bool {
            false
        }
    };
}

pub(in crate::ce::part) use items;
