//! Replacement definitions (CR 614.1, 615.1; 07 "Data").
//!
//! A group of `Program`'s methods, assembled into the one trait body by
//! `part.rs` (`program.rs` explains the scheme). A lane adding a method in this
//! area adds it here with a neutral default body, plus one forward line in
//! `part/forward.rs`.

macro_rules! items {
    () => {
        /// Whether any card of the program serves replacement definitions
        /// ([`repl_defs`](Self::repl_defs)): a fact of the program, so a slot the
        /// stub table does not know reads none with one flag test when false (07
        /// "Data"). False by default.
        fn has_repl_defs(&self) -> bool {
            false
        }
        /// Whether some replacement may say that an object can't move out of the zone it is in
        /// ([`ReplDef::cant_move`](crate::repl_index::ReplDef::cant_move), CR 614.17), or that counters can't be put or
        /// removed. When false, a cost asks nothing
        /// before it takes an object (CR 614.17b). It counts what the index can list from: [`Self::repl_defs`] of
        /// every face, back and token faces too; [`Self::repl_routine_at`], which a spell or ability creates as it
        /// resolves. The stub cards of tests are no cards of a program: one that is played with them adds them
        /// itself. A debug build of the index checks each definition it lists against it.
        /// True by default: a program that doesn't know is only slower.
        fn has_cant_move(&self) -> bool {
            true
        }
        /// Whether some replacement may say that an object can't enter the battlefield
        /// ([`ReplDef::cant_enter`](crate::repl_index::ReplDef::cant_enter), CR 614.17d). When false, a land play asks
        /// nothing before it is offered. It counts what [`Self::has_cant_move`] counts, and is checked like it.
        /// True by default: a program that doesn't know is only slower.
        fn has_cant_enter(&self) -> bool {
            true
        }
        /// Whether some replacement is of all the cards of one instruction to draw
        /// ([`qual::DRAWS`](gx_prog::repl::qual::DRAWS), CR 121.2a). When false, a draw asks nothing before its first
        /// card. It counts what [`Self::has_cant_move`] counts, and is checked like it. By default, any replacement:
        /// a program that doesn't know is only slower.
        fn has_whole_draws(&self) -> bool {
            self.has_repl_defs() || self.has_repl_routines()
        }
        /// Whether any card of the program grants graveyard-land dredge
        /// (`GRANT_GRAVEYARD_LAND`, CR 702.52a): `repl_index` skips graveyard-grant
        /// scans when false. Defaults to [`Self::has_repl_defs`].
        fn has_yard_grants(&self) -> bool {
            self.has_repl_defs()
        }
        /// Replacement definitions of `(card, face)` (CR 614.1, 615.1; read only
        /// when [`Self::has_repl_defs`] is true; stub ids come from
        /// [`crate::repl_index::stub::defs`]).
        fn repl_defs(&self, card: u16, face: u8) -> &[crate::repl_index::ReplDef] {
            let _ = (card, face);
            &[]
        }
        /// Compiled filter row `k` of `(card, face)`'s replacement filters, the row
        /// a [`crate::repl_index::program`] code names (CR 614.1, 615.1).
        fn repl_filter(&self, card: u16, face: u8, k: u16) -> Option<&gx_prog::filter::Filter> {
            let _ = (card, face, k);
            None
        }
        /// Condition and inner affected filter of conditional replacement row `k`
        /// of `(card, face)` ([`crate::repl_index::program::cond_row`]; CR 614.1, 615.1, 611.3a).
        fn repl_cond(&self, card: u16, face: u8, k: u16) -> Option<(&gx_prog::spell::Cond, u16)> {
            let _ = (card, face, k);
            None
        }
        /// The card id of the token face the `EXILE_RIDER` replacement of `card`
        /// with rider index `rider` creates (CR 111.1, 614.1a); `0` for none.
        fn repl_token(&self, card: u16, rider: u16) -> u16 {
            let _ = (card, rider);
            0
        }
        /// Body row `k`: what a replacement whose routine names it does in place of damage
        /// (`gx_prog::repl::body`; CR 614.1a, 615.5).
        fn repl_body(&self, k: u8) -> Option<&gx_prog::repl::body::Body> {
            let _ = k;
            None
        }
        /// Whether any routine serves a created replacement def (D-M1S-3).
        fn has_repl_routines(&self) -> bool {
            false
        }
        /// Created replacement definition for `routine` (D-M1S-3; CR 614.1).
        fn repl_routine(&self, routine: u16) -> Option<crate::repl_index::ReplDef> {
            let _ = routine;
            None
        }
        /// Created replacement definition `index` for `routine` (D-M1S-3; CR
        /// 614.1, 615.1): defaults to [`Self::repl_routine`] for index `0`, and
        /// `None` above it. Row `k` of the filters its [`crate::repl_index::program`]
        /// codes name is row `k` of `routine` in side table [`gx_prog::side::SHIELD_ROW`].
        fn repl_routine_at(&self, routine: u16, index: u16) -> Option<crate::repl_index::ReplDef> {
            (index == 0).then(|| self.repl_routine(routine)).flatten()
        }
        /// Whether some face has an "as this transforms" modifier
        /// ([`turn_entry`](Self::turn_entry); CR 701.27i, 701.28a). False by default.
        fn has_turn_entries(&self) -> bool {
            false
        }
        /// "As this transforms" modifiers of face `face` of card `card`, read from
        /// the face being turned to (CR 701.27i, 701.28a).
        /// [`gx_prog::enter::Entry::NONE`] by default.
        fn turn_entry(&self, card: u16, face: u8) -> gx_prog::enter::Entry {
            let _ = (card, face);
            gx_prog::enter::Entry::NONE
        }
    };
}

pub(in crate::ce::part) use items;
