//! Mana potential (CR 106, 107.4; 05 "Mana potential").
//!
//! A group of `Program`'s methods, assembled into the one trait body by
//! `part.rs` (`program.rs` explains the scheme). A lane adding a method in this
//! area adds it here with a neutral default body, plus one forward line in
//! `part/forward.rs`.

macro_rules! items {
    () => {
        /// Whether any card has two or more `{T}`-only mana abilities (precomputed
        /// so false counts only each source's first ability; 05 "Mana potential").
        fn has_flex_mana(&self) -> bool {
            false
        }
        /// Whether any card has a "tapped for mana" trigger (CR 106.12a,
        /// precomputed): false costs the tap-for-mana hook one flag test.
        fn has_mana_trigger(&self) -> bool {
            false
        }
        /// Whether any card of the program has hybrid or Phyrexian pips in its
        /// optional side-list (CR 107.4e, 107.4f). False by default, so ordinary
        /// programs never read [`flex_pips`](Self::flex_pips).
        fn has_flex_pips(&self) -> bool {
            false
        }
        /// Optional side-list of hybrid and Phyrexian mana symbols for face `face`
        /// of card `card` (CR 107.4e, 107.4f, 118.13). Empty for ordinary cards.
        fn flex_pips(&self, card: u16, face: u8) -> &[gx_prog::spell::FlexPip] {
            let _ = (card, face);
            &[]
        }
        /// Whether any mana a program produces carries a restriction on how it
        /// may be spent (CR 106.12). False by default.
        fn has_restricted_mana(&self) -> bool {
            false
        }
        /// The program's restricted-mana spell subtypes (CR 106.6, 205.3), in
        /// class order: a unit of class `64 + k` may pay only a spell whose
        /// printed face has subtype `mana_subtypes()[k]` (`gx-core`
        /// `control::admit`'s mask). At most 64 ids, each the subtype of one
        /// class; empty by default, so a program whose restricted mana names
        /// only card types pays nothing more.
        fn mana_subtypes(&self) -> &[u16] {
            &[]
        }
    };
}

pub(in crate::ce::part) use items;
