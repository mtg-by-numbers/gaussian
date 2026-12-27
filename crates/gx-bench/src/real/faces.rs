//! `gx-bench::real::faces`: the cards with more than one face in the real-card
//! program (CR 712.1, 716.1, 709.1; `Program::layout`, `Features::faces`).
//!
//! A transforming or modal double-faced card, an Adventure card and a split
//! card compile to one row per face (`gx_compile::layout::compile_card`): two
//! rows for the first three, three for a split card, whose face 0 is the
//! halves combined (CR 709.4) and whose faces 1 and 2 are its left and right
//! half. Face 0's row is the card's own row, its card id; the other faces' rows
//! are appended after the token rows in face order, so no card id and no token
//! id moves. A Prototype card (CR 719.1) has one such face: face 1 is its own
//! row with the prototype's mana cost, mana value, colours, power and toughness
//! (`Row::proto`, CR 719.2, 719.3) and every other characteristic and ability
//! kept (CR 719.3b). A card with bestow has one too: face 1 is the bestowed
//! Aura (`gx_compile::bestow::face`, CR 702.103b). A face's row is read through its row id ([`Faces::row_of`]); its
//! routines are named by that id like any row's (D-1459-29). Such a face's name
//! id is its own row id, distinct from every card's and token's, while
//! `Program::name_count` stays the number of cards.
//!
//! Cost: built once with the program; a read is one vector index.

use gx_compile::filter::{Refusal, Subtypes};
use gx_compile::layout::{Row, compile_card};
use gx_front::ir::card::{Card, Layout};
use gx_front::lower::Lowered;

// The row's `split` byte and the engine's flags are one set of bits.
const _: () = assert!(
    gx_compile::layout::fused::FUSE == gx_view::ce::part::split::FUSE
        && gx_compile::layout::fused::AFTERMATH == gx_view::ce::part::split::AFTERMATH
);

/// Whether `l` has faces beyond face 0 the program serves: a transforming or
/// modal double-faced card, an Adventure card, an Omen card (CR 721.1) or a
/// split card.
fn has_extra_faces(l: &Lowered) -> bool {
    !l.faces.is_empty()
        && matches!(
            l.layout,
            Layout::Transforming
                | Layout::Modal
                | Layout::Adventure
                | Layout::Omen
                | Layout::Prepare
                | Layout::Split
                | Layout::Room
        )
}

/// How many faces past face 0 the program serves for `l`: its other faces, or
/// the prototyped face of a Prototype card (CR 719.1), or the bestowed face of
/// a card with bestow (CR 702.103b); a Room has its shared type line after its
/// halves (CR 709.5).
fn extra_faces(l: &Lowered) -> usize {
    if has_extra_faces(l) {
        l.faces.len() + usize::from(l.layout == Layout::Room)
    } else {
        usize::from(matches!(l.layout, Layout::Prototype | Layout::Bestow))
    }
}

/// The prototyped face of a Prototype card's `row` (CR 719.2, 719.3, 719.3b):
/// the row with the prototype's mana cost, mana value, colours, power and
/// toughness, everything else as printed. `None` with no prototype.
fn prototyped(row: &Row) -> Option<Row> {
    let p = row.proto.as_ref()?;
    let mut face = row.clone();
    face.cost = p.cost;
    face.flex = p.flex.clone();
    face.mana_value = p.mana_value;
    face.colours = p.colours;
    face.power = p.power;
    face.toughness = p.toughness;
    face.proto = None;
    Some(face)
}

/// Compiles every face of the cards with extra faces among `cards` (`rows` are
/// their front rows, card id = index plus one): each front row takes the
/// identity of the union of its faces (CR 903.4), and the other faces' rows come
/// back in card order, each card's in face order.
pub fn compile(cards: &[&Lowered], rows: &mut [Row], st: &Subtypes) -> Result<Vec<Row>, Refusal> {
    let mut backs = Vec::new();
    for (l, row) in cards.iter().zip(rows.iter_mut()) {
        if !has_extra_faces(l) {
            if l.layout == Layout::Prototype {
                let face = prototyped(row).ok_or("engine:prototype face")?;
                backs.push(face);
            }
            if l.layout == Layout::Bestow {
                let face = gx_compile::bestow::face(row, st)?.ok_or("engine:bestow face")?;
                backs.push(face);
            }
            continue;
        }
        let faces: Vec<&Card> = core::iter::once(&l.card).chain(l.faces.iter()).collect();
        let mut compiled = compile_card(&faces, l.layout, st)?.into_iter();
        if let Some(front) = compiled.next() {
            // A split card's face 0 is the halves combined (CR 709.4) with its
            // `split` byte, and with fuse the fused spell (CR 702.102b-c):
            // `compile_card`'s row is the card's row.
            if matches!(l.layout, Layout::Split | Layout::Room) {
                *row = front;
            } else {
                row.identity = front.identity;
            }
        }
        backs.extend(compiled.take(extra_faces(l)));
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

/// Gives `st` the program's card names (CR 201.4): a name's id is the card id of the first card
/// with it ([`name_ids`]).
pub fn name_cards<'a>(
    cards: impl IntoIterator<Item = &'a Lowered>,
    st: &gx_compile::filter::Subtypes,
) {
    st.set_card_names(
        cards
            .into_iter()
            .enumerate()
            .map(|(i, l)| (l.name.as_str(), i as u16 + 1)),
    );
}

/// The name id of each card, as [`name_cards`] gave them to `st`: cards with one name have one id
/// (CR 201.2a), also when a program holds the same card twice.
pub(super) fn name_ids(cards: &[&Lowered], st: &gx_compile::filter::Subtypes) -> Vec<u32> {
    let of = |(i, l): (usize, &&Lowered)| st.card_name(&l.name).map_or(i as u32 + 1, u32::from);
    cards.iter().enumerate().map(of).collect()
}

/// The meld pair of each card, by card id - 1 (`(0, 0)` for none), and the layout code of the
/// meld cards in `layouts` (CR 701.42, 712.1). A pair needs its partner and the card it makes in
/// the program, found by name; a card whose record names one that is absent has no pair, so it
/// is never offered to a meld. A "partner with" card's pair is the card it names and no melded
/// card (CR 702.124j): the engine reads the name from it, for the search of its entry trigger.
fn meld_pairs(cards: &[&Lowered], layouts: &mut [u8]) -> Vec<(u16, u16)> {
    let id = |name: &str| {
        let at = cards.iter().position(|l| l.name == name)?;
        u16::try_from(at + 1).ok()
    };
    let mut out = vec![(0, 0); cards.len()];
    for (i, l) in cards.iter().enumerate() {
        let named = l.card.abilities.iter().find_map(|a| match a {
            gx_front::ir::ability::Ability::Keyword(
                gx_front::ir::keyword::Keyword::PartnerWith(n),
            ) => Some(n),
            _ => None,
        });
        if let Some(p) = named.and_then(|n| id(n.as_str()))
            && l.layout != Layout::Meld
        {
            out[i] = (p, 0);
        }
        if l.layout != Layout::Meld {
            continue;
        }
        layouts[i] = Layout::Meld as u8;
        if let Some((partner, result)) = &l.meld
            && let (Some(p), Some(m)) = (id(partner), id(result))
        {
            out[i] = (p, m);
        }
    }
    out
}

/// Each card's rows and layout, by card id - 1.
pub struct Faces {
    /// The row id of face 0 (the card id), of faces 1 to 3 (0 for none; a Room's face 3 is
    /// its shared type line).
    rows: Vec<[u16; 4]>,
    /// The card's layout code (`gx_ir::card::Layout as u8`); 0 for a card
    /// with one face.
    layouts: Vec<u8>,
    /// Each card's face-0 `Row::split` byte (fuse, aftermath; CR 702.102a, 702.127a).
    splits: Vec<u8>,
    /// Whether some `splits` byte has the aftermath bit: asked once per cast
    /// listing, so it is decided here, not by a walk of `splits` per call.
    aftermath: bool,
    /// Whether some card is a Room (`Program::has_rooms`, CR 709.5).
    rooms: bool,
    /// Each card's meld partner and melded card ids (`Program::meld_pair`, CR 701.42b); `(0, 0)`
    /// for a card with no pair in the program.
    melds: Vec<(u16, u16)>,
    any: bool,
    /// The program's subtype id of `Siege` (`Program::siege_subtype`, CR
    /// 310.12), `0` when no row is a battle.
    pub siege: u16,
    /// The program's subtype id of `Role` (`Program::role_subtype`, CR 111.10j,
    /// 704.5z): a card or a token an effect makes names it, else `0`.
    pub role: u16,
}

impl Faces {
    /// The faces of `cards` (`fronts` are their compiled face-0 rows, the token
    /// rows after them), whose extra rows start after the `base` card and token
    /// rows, in card order, then those of the transforming tokens (`token_backs`:
    /// per token row, whether it has a back row; CR 111.10i).
    pub fn of(cards: &[&Lowered], fronts: &[Row], base: usize, token_backs: &[bool]) -> Self {
        let mut next = base;
        let splits: Vec<u8> = fronts.iter().map(|r| r.split).collect();
        let aftermath = splits
            .iter()
            .any(|&f| f & gx_compile::layout::fused::AFTERMATH != 0);
        let mut rows = Vec::with_capacity(cards.len());
        let mut layouts = Vec::with_capacity(cards.len());
        for (i, l) in cards.iter().enumerate() {
            let mut row = [u16::try_from(i + 1).unwrap_or(0), 0, 0, 0];
            let mut lay = 0;
            if extra_faces(l) > 0 {
                for slot in row.iter_mut().skip(1).take(extra_faces(l)) {
                    next += 1;
                    *slot = u16::try_from(next).unwrap_or(0);
                }
                lay = l.layout as u8;
            }
            rows.push(row);
            layouts.push(lay);
        }
        // A transforming token (CR 111.10i) has the layout and a back row of
        // its own; a token of one face reads as face 0 (`row_of`).
        for (k, &back) in token_backs.iter().enumerate() {
            let mut row = [u16::try_from(cards.len() + k + 1).unwrap_or(0), 0, 0, 0];
            let mut lay = 0;
            if back {
                next += 1;
                row[1] = u16::try_from(next).unwrap_or(0);
                lay = Layout::Transforming as u8;
            }
            rows.push(row);
            layouts.push(lay);
        }
        let rooms = layouts.contains(&(Layout::Room as u8));
        let melds = meld_pairs(cards, &mut layouts);
        let melded = melds.iter().any(|&p| p.1 != 0);
        Self {
            rows,
            layouts,
            splits,
            aftermath,
            rooms,
            melds,
            any: next > base || melded,
            siege: 0,
            role: 0,
        }
    }

    /// Rows past face 0 in the program (every extra face of every card).
    pub fn backs(&self) -> usize {
        self.rows
            .iter()
            .flat_map(|r| &r[1..])
            .filter(|&&x| x != 0)
            .count()
    }

    /// The row id of face `face` of card `card` (faces 2 and 3 like face 1): the
    /// card's own row for face 0, a card without that face or an unknown face.
    #[inline]
    pub fn row_of(&self, card: u16, face: u8) -> u16 {
        if face == 0 || !self.any {
            return card;
        }
        self.rows
            .get(usize::from(card).wrapping_sub(1))
            .and_then(|own| own.get(usize::from(face)))
            .copied()
            .filter(|&row| row != 0)
            .unwrap_or(card)
    }

    /// The layout code of `card` (`Program::layout`).
    pub fn layout(&self, card: u16) -> u8 {
        usize::from(card)
            .checked_sub(1)
            .and_then(|k| self.layouts.get(k))
            .copied()
            .unwrap_or(0)
    }

    /// The partner and the melded card of `card` (`Program::meld_pair`, CR 701.42b, 713.1).
    pub fn meld_pair(&self, card: u16) -> Option<(u16, u16)> {
        let at = usize::from(card).checked_sub(1)?;
        self.melds.get(at).copied().filter(|&p| p != (0, 0))
    }

    /// The `split` flags of `card` (`Program::split_flags`).
    pub fn split_flags(&self, card: u16) -> u8 {
        usize::from(card)
            .checked_sub(1)
            .and_then(|k| self.splits.get(k))
            .copied()
            .unwrap_or(0)
    }

    /// Whether some card has an aftermath half (`Program::has_aftermath`):
    /// one stored flag, as [`Self::any`] is.
    pub fn has_aftermath(&self) -> bool {
        self.aftermath
    }

    /// Whether some card is a Room (`Program::has_rooms`): one stored flag.
    pub fn has_rooms(&self) -> bool {
        self.rooms
    }

    /// Whether some card has a face past face 0 (`Features::faces`).
    pub fn any(&self) -> bool {
        self.any
    }
}
