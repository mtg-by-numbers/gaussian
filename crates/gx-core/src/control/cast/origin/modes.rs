//! The registry of cast-as modes: every value a stack object's `cast_as`
//! byte takes, in one list, so a duplicate number or a field too narrow for
//! the highest mode is a test or compile failure, not a reading. Design:
//! [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md#algorithms).

use gx_state::event::emit::cast_as as base;

use super::{exile_permit, foretell, plot};

/// Every cast-as mode with its name. A new mode takes its line here, with an
/// unused number; `gx_state`'s `cast_as::MAX` is the largest.
pub(super) const ALL: &[(u8, &str)] = &[
    (base::NORMAL, "NORMAL"),
    (base::HALF, "HALF"),
    (base::FUSED, "FUSED"),
    (base::INSET, "INSET"),
    (base::PROTOTYPE, "PROTOTYPE"),
    (base::TRANSFORMED, "TRANSFORMED"),
    (base::FACE_DOWN, "FACE_DOWN"),
    (base::ON_ADVENTURE, "ON_ADVENTURE"),
    (super::FLASHBACK, "FLASHBACK"),
    (super::YARD, "YARD"),
    (super::TURN, "TURN"),
    (super::AFTERMATH, "AFTERMATH"),
    (super::EXILE_PERMIT, "EXILE_PERMIT"),
    (super::TOP, "TOP"),
    (super::FREE_HAND, "FREE_HAND"),
    (super::GRAVE_TYPE, "GRAVE_TYPE"),
    (super::MADNESS, "MADNESS"),
    (foretell::CAST_AS, "foretell::CAST_AS"),
    (plot::CAST_AS, "plot::CAST_AS"),
    (super::TOP_GRANT, "TOP_GRANT"),
    (super::RETRACE, "RETRACE"),
    (super::JUMP_START, "JUMP_START"),
    (super::escape::CAST_AS, "escape::CAST_AS"),
    (super::given::CAST_AS, "given::CAST_AS"),
    (exile_permit::HELD_CAST_AS, "HELD_CAST_AS"),
    (exile_permit::HELD_CAST_AS_COLOUR, "HELD_CAST_AS_COLOUR"),
    (exile_permit::HELD_CAST_AS_TWO, "HELD_CAST_AS_TWO"),
];

#[cfg(test)]
mod tests {
    use super::*;

    /// The `pub const NAME: u8` lines of `src` that start a line.
    fn u8_consts(src: &str, pat: fn(&str) -> bool) -> usize {
        src.lines()
            .filter_map(|l| l.strip_prefix("pub const "))
            .filter(|r| {
                r.split_once(':')
                    .is_some_and(|(n, t)| pat(n) && t.trim_start().starts_with("u8"))
            })
            .count()
    }

    #[test]
    fn modes_are_unique() {
        for (i, &(a, na)) in ALL.iter().enumerate() {
            for &(b, nb) in &ALL[i + 1..] {
                assert_ne!(a, b, "{na} and {nb} are both cast-as mode {a}");
            }
        }
    }

    #[test]
    fn max_is_the_largest_mode() {
        let top = ALL.iter().map(|&(m, _)| m).max().unwrap();
        assert_eq!(top, base::MAX, "cast_as::MAX is not the highest mode");
    }

    #[test]
    fn every_mode_constant_is_listed() {
        let origin = include_str!("../origin.rs");
        let own = u8_consts(origin, |_| true);
        let ext = u8_consts(include_str!("foretell.rs"), |n| n == "CAST_AS")
            + u8_consts(include_str!("escape.rs"), |n| n == "CAST_AS")
            + u8_consts(include_str!("given.rs"), |n| n == "CAST_AS")
            + u8_consts(include_str!("plot.rs"), |n| n == "CAST_AS")
            + u8_consts(include_str!("exile_permit.rs"), |n| {
                n.starts_with("HELD_CAST_AS")
            });
        assert_eq!(
            ALL.len(),
            8 + own + ext,
            "a cast-as mode constant is not in ALL"
        );
    }
}
