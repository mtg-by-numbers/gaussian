//! `gx-core::control::admit::prop`: mana that pays only a spell with a property (CR 106.6, 601.2g,
//! 601.2h): colourless (CR 105.2c), multicoloured (CR 105.2b) or with devoid (CR 702.114a).
//!
//! The entry in `Program::mana_subtypes` is flagged `MANA_SUB_PAIR | MANA_SUB_PROP`, its low two
//! bits `gx-compile::routine::mana::class`. The spell is read as it is while paid for (colours after
//! layer 5, keywords after layer 6, from its `chars`); a cast listing reads the printed face. It
//! pays no ability and no cost-only frame; a face-down spell is colourless (CR 708.2a).
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md).

use gx_prog::spell::{MANA_SUB_PAIR, MANA_SUB_PROP};
use gx_state::store::d06_layers::ChEntry;
use gx_view::ce::part::Face;

/// What the test reads: the spell's colours (WUBRG bits) and keywords.
#[derive(Clone, Copy, Default)]
pub struct Props {
    /// Colours (CR 105.2).
    pub colours: u8,
    /// Keywords (CR 702).
    pub keywords: u64,
}

impl Props {
    /// A face-down spell: colourless and no keyword (CR 708.2a).
    pub const DOWN: Props = Props {
        colours: 0,
        keywords: 0,
    };

    /// The printed face's, for a listing that has no spell yet.
    pub fn of_face(f: &Face) -> Self {
        Props {
            colours: f.colours,
            keywords: f.keywords,
        }
    }

    /// The spell's now, from its `chars` entry (layers 5 and 6).
    pub fn of_entry(e: &ChEntry) -> Self {
        Props {
            // The signature byte also has the colourless and multicoloured flags (bits 5, 6).
            colours: gx_view::chars::colours(e) & 0x1f,
            keywords: gx_view::chars::keywords(e),
        }
    }

    /// Whether the property `code` (`MANA_SUB_PROP`) holds.
    fn has(self, code: u8) -> bool {
        match code {
            1 => self.colours == 0 || gx_state::mutant::on("mana-prop-colourless-pays-coloured"),
            2 => {
                self.colours.count_ones() >= 2
                    || gx_state::mutant::on("mana-prop-multicoloured-pays-any")
            }
            3 => {
                self.keywords & gx_view::chars::kw::DEVOID != 0
                    || gx_state::mutant::on("mana-prop-devoid-pays-any")
            }
            _ => false,
        }
    }
}

/// The mask bits of the property entries of `list` that a spell reading `p` satisfies.
pub fn bits(list: &[u16], p: Props) -> u128 {
    let flag = MANA_SUB_PAIR | MANA_SUB_PROP;
    let mut out = 0u128;
    for (k, &e) in list.iter().take(64).enumerate() {
        if e & flag == flag && p.has((e & 3) as u8) {
            out |= 1u128 << (64 + k as u32);
        }
    }
    out
}

/// Whether `e` is a property entry.
pub const fn is_prop(e: u16) -> bool {
    e & (MANA_SUB_PAIR | MANA_SUB_PROP) == MANA_SUB_PAIR | MANA_SUB_PROP
}

/// The bits for a spell with `chars` entry `entry` (its printed `face` when it has none yet).
pub fn spell_bits(list: &[u16], entry: Option<&ChEntry>, face: &Face) -> u128 {
    bits(
        list,
        entry.map_or_else(|| Props::of_face(face), Props::of_entry),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const COLOURLESS: u16 = MANA_SUB_PAIR | MANA_SUB_PROP | 1;
    const MULTI: u16 = MANA_SUB_PAIR | MANA_SUB_PROP | 2;
    const DEVOID: u16 = MANA_SUB_PAIR | MANA_SUB_PROP | 3;
    const LIST: [u16; 3] = [COLOURLESS, MULTI, DEVOID];

    fn at(colours: u8, keywords: u64) -> u128 {
        bits(&LIST, Props { colours, keywords })
    }

    /// CR 105.2b, 105.2c: no colour, two or more; bit `64 + k` is entry `k`.
    #[test]
    fn each_property_reads_the_colours() {
        assert_eq!(at(0, 0), 1u128 << 64);
        assert_eq!(at(0b00101, 0), 1u128 << 65);
        assert_eq!(at(0b11111, 0), 1u128 << 65);
        let devoid = gx_view::chars::kw::DEVOID; // CR 702.114a
        assert_eq!(at(0, devoid), 1u128 << 64 | 1u128 << 66);
        assert_eq!(at(0b00100, devoid), 1u128 << 66);
    }

    /// No property entry pays an ability or a cost-only frame, and a plain pair entry is not one.
    /// A `chars` colour byte also has the colourless and multicoloured flags (bits 5, 6): `of_entry`
    /// masks them, or a colourless spell would read as one colour and never pay.
    #[test]
    fn a_property_entry_is_not_a_pair_class() {
        assert!(is_prop(COLOURLESS) && !is_prop(MANA_SUB_PAIR | 3 << 3));
        assert_eq!(
            super::super::mask_ability(0xFFFF, true, &[], &LIST) >> 64,
            0
        );
        assert_eq!(
            bits(&LIST, Props::DOWN),
            1u128 << 64,
            "face-down: colourless"
        );
    }
}
