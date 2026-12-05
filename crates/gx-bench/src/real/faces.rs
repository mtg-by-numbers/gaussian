//! `gx-bench::real::faces`: the two-faced cards of the real-card program
//! (CR 712.1; `Program::layout`, `Program::has_faces`).
//!
//! A transforming or modal double-faced card compiles to one row per face
//! (`gx_compile::layout::compile_card`). Face 0's row is the card's own row,
//! its card id; the back face's row is appended after the token rows, so no
//! card id and no token id moves. A back row is read through its row id
//! ([`Faces::row_of`]); its routines are named by that id like any row's
//! (D-1459-29). A back face's name id is its own row id, distinct from every
//! card's and token's, while `Program::name_count` stays the number of cards.
//!
//! Cost: built once with the program; a read is one vector index.

use gx_compile::filter::{Refusal, Subtypes};
use gx_compile::layout::{Row, compile_card};
use gx_front::ir::card::{Card, Layout};
use gx_front::lower::Lowered;

/// Whether `l` is a two-faced card the program serves faces for.
fn two_faced(l: &Lowered) -> bool {
    !l.faces.is_empty() && matches!(l.layout, Layout::Transforming | Layout::Modal)
}

/// Compiles every face of the two-faced cards among `cards` (`rows` are their
/// front rows, card id = index plus one): each front row takes the identity of
/// the union of its faces (CR 903.4), and the back rows come back in card order.
pub fn compile(cards: &[&Lowered], rows: &mut [Row], st: &Subtypes) -> Result<Vec<Row>, Refusal> {
    let mut backs = Vec::new();
    for (l, row) in cards.iter().zip(rows.iter_mut()).filter(|x| two_faced(x.0)) {
        let faces: Vec<&Card> = core::iter::once(&l.card).chain(l.faces.iter()).collect();
        let mut compiled = compile_card(&faces, l.layout, st)?.into_iter();
        if let Some(front) = compiled.next() {
            row.identity = front.identity;
        }
        backs.extend(compiled.take(1));
    }
    Ok(backs)
}

/// The subtype id of `Siege` when some row is a battle (CR 310.12: a Siege's
/// protector and its defeat trigger key off the subtype), else `0`.
pub fn siege(rows: &[Row], st: &Subtypes) -> Result<u16, Refusal> {
    if rows
        .iter()
        .any(|r| r.types & gx_compile::layout::types::BATTLE != 0)
    {
        st.id("Siege")
    } else {
        Ok(0)
    }
}

/// Each card's rows and layout, by card id - 1.
pub struct Faces {
    /// The row id of face 0 (the card id) and of face 1 (0 for none).
    rows: Vec<[u16; 2]>,
    /// The card's layout code (`gx_ir::card::Layout as u8`); 0 for a card
    /// with one face.
    layouts: Vec<u8>,
    any: bool,
    /// The program's subtype id of `Siege` (`Program::siege_subtype`, CR
    /// 310.12), `0` when no row is a battle.
    pub siege: u16,
}

impl Faces {
    /// The faces of `cards`, whose back rows start at row id `base + 1`
    /// (`base` is the number of card and token rows), in card order.
    pub fn of(cards: &[&Lowered], base: usize) -> Self {
        let mut next = base;
        let mut rows = Vec::with_capacity(cards.len());
        let mut layouts = Vec::with_capacity(cards.len());
        for (i, l) in cards.iter().enumerate() {
            let mut back = 0;
            let mut lay = 0;
            if two_faced(l) {
                next += 1;
                back = u16::try_from(next).unwrap_or(0);
                lay = l.layout as u8;
            }
            rows.push([u16::try_from(i + 1).unwrap_or(0), back]);
            layouts.push(lay);
        }
        Self {
            rows,
            layouts,
            any: next > base,
            siege: 0,
        }
    }

    /// Back-face rows in the program.
    pub fn backs(&self) -> usize {
        self.rows.iter().filter(|r| r[1] != 0).count()
    }

    /// The row id of face `face` of card `card`: the card's own row for face
    /// 0, a card with one face or an unknown face.
    pub fn row_of(&self, card: u16, face: u8) -> u16 {
        let own = self
            .rows
            .get(usize::from(card).wrapping_sub(1))
            .copied()
            .unwrap_or([card, 0]);
        if face == 1 && own[1] != 0 {
            own[1]
        } else {
            card
        }
    }

    /// The layout code of `card` (`Program::layout`).
    pub fn layout(&self, card: u16) -> u8 {
        usize::from(card)
            .checked_sub(1)
            .and_then(|k| self.layouts.get(k))
            .copied()
            .unwrap_or(0)
    }

    /// Whether some card has a second face (`Program::has_faces`).
    pub fn any(&self) -> bool {
        self.any
    }
}
