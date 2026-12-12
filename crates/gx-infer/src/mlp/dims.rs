//! The widths of an `mlp` net as data ([`Dims`]): the one place a width that
//! follows from another is computed.

use super::OWN;
use super::front::{self, PLACES};

/// The widest object embedding.
pub const MAX_EMB: usize = 128;
/// The widest hidden layer.
pub const MAX_HID: usize = 512;

/// A net's widths.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Dims {
    /// An object's embedding.
    pub emb: usize,
    /// A hidden layer.
    pub hid: usize,
}

impl Dims {
    /// `mlp/1`'s: 32 and 64.
    pub const V1: Dims = Dims {
        emb: super::EMB,
        hid: super::model::HID,
    };

    /// A seat row's own pools' end, where the game's features start.
    pub const fn game_at(&self) -> usize {
        OWN + PLACES * self.emb
    }

    /// Where a seat row's input holds the board pools.
    pub const fn board(&self) -> usize {
        self.game_at() + front::GAME.len()
    }

    /// A seat row's input.
    pub const fn seat_in(&self) -> usize {
        self.board() + PLACES * self.emb
    }

    /// The trunk's input.
    pub const fn trunk_in(&self) -> usize {
        2 * self.hid
    }

    /// An option row's input.
    pub const fn opt_in(&self) -> usize {
        front::OPTION.len() + 3 * self.emb + 2 * self.hid
    }
}

const _: () = assert!(Dims::V1.seat_in() == super::SEAT_IN && Dims::V1.game_at() == super::GAME_AT);
