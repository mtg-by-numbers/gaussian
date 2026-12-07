//! Alternative casting and cost changes (CR 601.2b, 601.2f, 702.62a, 702.143a, 702.170a; 05 "Casting").
//!
//! A group of `Program`'s methods, assembled into the one trait body by
//! `part.rs` (`program.rs` explains the scheme). A lane adding a method in this
//! area adds it here with a neutral default body, plus one forward line in
//! `part/forward.rs`.

macro_rules! items {
    () => {
        /// Whether some face changes what spells cost
        /// ([`cost_mods`](Self::cost_mods)): a fact of the program, so casting
        /// reads no modifier when false (the w10-costred brief fills it; CR 601.2f). False by default.
        fn has_cost_mods(&self) -> bool {
            false
        }
        /// The cost modifiers of face `face` of card `card` (CR 601.2f; the
        /// w10-costred brief fills it). None by default.
        fn cost_mods(&self, card: u16, face: u8) -> &[gx_prog::costmod::CostMod] {
            let _ = (card, face);
            &[]
        }
        /// Whether some face has a way to cast it besides the printed one
        /// ([`casting`](Self::casting)), a program fact (CR 601.2b). False by default.
        fn has_casting(&self) -> bool {
            false
        }
        /// Whether some card has suspend (CR 702.62a), so the special action's
        /// listing, the upkeep and the counter watch look. False by default.
        fn has_suspend(&self) -> bool {
            false
        }
        /// Card `card`'s suspend: its time counters and the cost of the special
        /// action that exiles it with them (CR 702.62a, 116.2f). None by default.
        fn suspend(&self, card: u16) -> Option<(u8, gx_prog::spell::Pips)> {
            let _ = card;
            None
        }
        /// Whether some card has foretell (CR 702.143a). False by default.
        fn has_foretell(&self) -> bool {
            false
        }
        /// Card `card`'s foretell cost (CR 702.143a). None by default.
        fn foretell_cost(&self, card: u16) -> Option<gx_prog::spell::Pips> {
            let _ = card;
            None
        }
        /// Whether some card has plot (CR 702.170a). False by default.
        fn has_plot(&self) -> bool {
            false
        }
        /// Card `card`'s plot cost (CR 702.170a). None by default.
        fn plot_cost(&self, _card: u16) -> Option<gx_prog::spell::Pips> {
            None
        }
        /// Whether card `card` may be cast face down for {3} (CR 708.4; morph,
        /// megamorph, disguise). False by default.
        fn has_face_down_cast(&self, card: u16) -> bool {
            let _ = card;
            false
        }
        /// The cost of turning card `card` face up when it is face down: its morph
        /// or disguise cost (CR 702.37e, 702.168a). None by default: a face-down
        /// card without one turns up for its mana cost (CR 701.40b, 701.58b).
        fn morph_cost(&self, card: u16) -> Option<gx_prog::spell::Pips> {
            let _ = card;
            None
        }
        /// Whether some face has madness (CR 702.35a): a fact of the program, so
        /// a batch looks for a madness exile only when it is true. False by default.
        fn has_madness(&self) -> bool {
            false
        }
        /// The madness cost of face `face` of card `card` (CR 702.35a, 702.35b),
        /// the cost its madness trigger casts it for. None by default.
        fn madness_cost(&self, card: u16, face: u8) -> Option<gx_prog::spell::Pips> {
            let _ = (card, face);
            None
        }
        /// Whether some face has rebound (CR 702.88a): a fact of the program, so
        /// a cast and a resolution look for rebound only when it is true. False
        /// by default.
        fn has_rebound(&self) -> bool {
            false
        }
        /// Whether face `face` of card `card` has rebound (CR 702.88a). False by default.
        fn rebound(&self, card: u16, face: u8) -> bool {
            let _ = (card, face);
            false
        }
        /// Whether some face has a dash or blitz rider on its alternative cost
        /// (CR 702.109a, 702.152a): a resolution looks for one only when it is
        /// true. False by default.
        fn has_alt_riders(&self) -> bool {
            false
        }
        /// The rider on the alternative cost of face `face` of card `card`
        /// (`gx_prog::casting::rider`), 0 for none. 0 by default.
        fn alt_rider(&self, card: u16, face: u8) -> u8 {
            let _ = (card, face);
            0
        }
        /// The ways to cast face `face` of card `card` besides the printed one
        /// (CR 601.2b, 118.9; the w11-casting brief fills it). None by default.
        fn casting(&self, card: u16, face: u8) -> &[gx_prog::casting::Casting] {
            let _ = (card, face);
            &[]
        }
        /// Whether some card has mutate (CR 702.140a). False by default.
        fn has_mutate(&self) -> bool {
            false
        }
        /// The mutate target filter of `card` (CR 702.140a: a non-Human
        /// creature with the same owner); None by default.
        fn mutate_target(&self, card: u16) -> Option<&gx_prog::filter::Filter> {
            let _ = card;
            None
        }
    };
}

pub(in crate::ce::part) use items;
