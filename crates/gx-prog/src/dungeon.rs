//! `gx-prog::dungeon`: a dungeon's room graph, as `VENTURE` reads it (CR 309.2,
//! 701.49).
//!
//! Rooms are numbered top down: room `i` has up to [`MAX_ARROWS`] arrows, each
//! to a later room, so the bottom room is the one with no arrow (CR 309.2a). A
//! dungeon is data of the program (`Program::dungeons`), never named in code.
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md), "Dungeons".

/// The most rooms a dungeon has.
pub const MAX_ROOMS: usize = 16;
/// The most arrows a room has.
pub const MAX_ARROWS: u32 = 4;

/// One dungeon: its card and the arrows of each room.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Dungeon {
    /// The dungeon card's id.
    pub card: u16,
    /// The number of rooms, 1 to [`MAX_ROOMS`].
    pub rooms: u8,
    /// Per room, the mask of the rooms its arrows lead to (bit `j` is room `j`).
    pub next: [u16; MAX_ROOMS],
    /// Whether a venture may begin it only by naming it (CR 701.49d): a free
    /// venture never offers it, a named one offers only these.
    pub named: bool,
}

impl Dungeon {
    /// A dungeon with `next[i]` the arrows of room `i`; `None` when the graph is
    /// not one: no rooms, over [`MAX_ROOMS`], over [`MAX_ARROWS`] arrows in a
    /// room, or an arrow that does not lead to a later room.
    pub fn new(card: u16, next: &[u16]) -> Option<Self> {
        // `u16::MAX` is no card: a seat's marker stores the card id plus one.
        let rooms = u8::try_from(next.len())
            .ok()
            .filter(|&n| n > 0 && card != u16::MAX)?;
        let mut cells = [0u16; MAX_ROOMS];
        for (i, (cell, &m)) in cells.iter_mut().zip(next).enumerate() {
            let later = u16::MAX.checked_shl(i as u32 + 1).unwrap_or(0);
            if m.count_ones() > MAX_ARROWS || m & !later != 0 || u32::from(m) >> rooms != 0 {
                return None;
            }
            *cell = m;
        }
        (next.len() <= MAX_ROOMS).then_some(Self {
            card,
            rooms,
            next: cells,
            named: false,
        })
    }

    /// The same dungeon, begun only by a venture that names it (CR 701.49d).
    #[must_use]
    pub const fn only_by_name(mut self) -> Self {
        self.named = true;
        self
    }

    /// The arrows of `room`, as a mask; none for a room the dungeon lacks.
    pub fn arrows(&self, room: u8) -> u16 {
        self.next.get(usize::from(room)).copied().unwrap_or(0)
    }

    /// Whether `room` is the bottom room (CR 309.2a): it has no arrow.
    pub fn bottom(&self, room: u8) -> bool {
        self.arrows(room) == 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_graph_runs_top_down() {
        let d = Dungeon::new(7, &[0b0110, 0b1000, 0b1000, 0]).unwrap();
        assert_eq!(
            (d.arrows(0), d.bottom(0), d.bottom(3), d.bottom(9)),
            (6, false, true, true)
        );
        // An arrow back up, past the last room, five arrows, no rooms, 17 rooms, no card.
        for bad in [
            &[1u16, 0][..],
            &[4, 0],
            &[0b111110, 0, 0, 0, 0, 0],
            &[],
            &[0; 17],
        ] {
            assert!(Dungeon::new(7, bad).is_none());
        }
        assert!(Dungeon::new(u16::MAX, &[0]).is_none());
        assert!(Dungeon::new(7, &[0b11110, 0, 0, 0, 0]).is_some());
    }
}
