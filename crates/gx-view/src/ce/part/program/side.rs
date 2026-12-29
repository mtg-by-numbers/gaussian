//! The side tables (`gx_prog::side`): rows only a few cards have, by a packed key.
//!
//! A group of `Program`'s methods, assembled into the one trait body by `part.rs`
//! (`program.rs` explains the scheme). A new table of a kind of row that is here needs
//! no method; its number is in `gx_prog::side`.

macro_rules! items {
    () => {
        /// Which side tables have a row: a [`gx_prog::side::flag`] for each, computed at
        /// build. A reader tests its bit first. None by default.
        fn side_flags(&self) -> u32 {
            0
        }
        /// The filter of `key` ([`gx_prog::side::key`]) in side table `table`
        /// ([`gx_prog::side::PART`] and the others below [`gx_prog::side::FILTERS`]).
        fn side_filter(&self, table: u8, key: u32) -> Option<&gx_prog::filter::Filter> {
            let _ = (table, key);
            None
        }
        /// What cost record `record` of `(card, face)` says beyond its packed row
        /// ([`gx_prog::side::CAST_EXTRA`]; CR 601.2b, 601.2f).
        fn cast_extra(&self, card: u16, face: u8, record: u8) -> Option<&gx_prog::side::CastExtra> {
            let _ = (card, face, record);
            None
        }
        /// The keywords `(card, face)` names that no signature bit holds, a bit for each
        /// ([`gx_prog::side::WORDS`], [`gx_prog::filter::atom::family::word`]).
        fn words(&self, card: u16, face: u8) -> u16 {
            let _ = (card, face);
            0
        }
        /// The rules over the picks routine `routine` makes together
        /// ([`gx_prog::side::PICK_RULES`]; CR 601.2c).
        fn pick_rules(&self, routine: u16) -> Option<&gx_prog::side::PickRules> {
            let _ = routine;
            None
        }
        /// The index of the permission to play that record `record` of `(card, face)`
        /// prints ([`gx_prog::side::PERMIT`]; CR 601.3).
        fn permit_printed(&self, card: u16, face: u8, record: u8) -> Option<u16> {
            let _ = (card, face, record);
            None
        }
        /// The index of permission `index` that routine `routine` makes
        /// ([`gx_prog::side::PERMIT`]; CR 601.3, 611.2).
        fn permit_made(&self, routine: u16, index: u8) -> Option<u16> {
            let _ = (routine, index);
            None
        }
        /// The permission at index `at`, as [`Self::permit_printed`] and
        /// [`Self::permit_made`] answer it and a mark in play keeps it.
        fn permit(&self, at: u16) -> Option<&gx_prog::side::Permit> {
            let _ = at;
            None
        }
        /// Whether any static's scope carries a program filter (computed at build).
        /// False keeps the layer walk on its five tests alone.
        fn has_part_filters(&self) -> bool {
            self.side_flags() & gx_prog::side::flag(gx_prog::side::PART) != 0
        }
        /// The program filter of part `part` of static routine `routine`, beside
        /// the five tests of `Part::filter` (06 "Static scopes"; CR 611.3a).
        fn part_filter(&self, routine: u16, part: u8) -> Option<&gx_prog::filter::Filter> {
            self.side_filter(gx_prog::side::PART, gx_prog::side::key(routine, part, 0))
        }
    };
}
pub(in crate::ce::part) use items;
