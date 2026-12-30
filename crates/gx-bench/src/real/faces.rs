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
//! routines are named by that id like any row's (D-1459-29). A face's name id is
//! that of its printed name ([`name_ids`]); `Program::name_count` stays the
//! number of cards.
//!
//! Cost: built once with the program; a read is one vector index.

use gx_compile::filter::{EXTRA_NAME_BASE, EXTRA_NAME_CAP, Refusal, Subtypes};
use gx_compile::layout::{Row, compile_card};
use gx_compile::toggle;
use gx_front::ir::card::{Card, Layout};
use gx_front::lower::Lowered;
use gx_prog::table::name::{both, each};

// The row's `split` byte and the engine's flags are one set of bits.
const _: () = assert!(
    gx_compile::layout::fused::FUSE == gx_view::ce::part::split::FUSE
        && gx_compile::layout::fused::AFTERMATH == gx_view::ce::part::split::AFTERMATH
);

/// Whether `l` has faces beyond face 0 the program serves.
fn has_extra_faces(l: &Lowered) -> bool {
    !l.faces.is_empty() && l.layout.names_other_faces()
}

/// How many faces past face 0 the program serves for `l`: its other faces, or
/// the prototyped face of a Prototype card (CR 719.1), or the bestowed face of
/// a card with bestow (CR 702.103b); a Room has its shared type line after its
/// halves (CR 709.5).
fn extra_faces(l: &Lowered) -> usize {
    if has_extra_faces(l) {
        l.faces.len() + usize::from(l.layout == Layout::Room)
    } else {
        usize::from(matches!(
            l.layout,
            Layout::Prototype | Layout::Bestow | Layout::Mutate
        ))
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
            if l.layout == Layout::Mutate {
                let face = gx_compile::bestow::mutating(row, st)?.ok_or("engine:mutate face")?;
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
/// with it. A split card has no name but its halves' (CR 709.4a): its id is the left half's, if no
/// other card has that name. Any other face's name is a card's of that name or gets an id past them.
///
/// # Panics
/// When the names do not fit the 16 bits an object's word has for each: cards up to
/// [`EXTRA_NAME_BASE`], and [`EXTRA_NAME_CAP`] names of other faces and of absent cards past it.
pub fn name_cards<'a>(
    cards: impl IntoIterator<Item = &'a Lowered>,
    st: &gx_compile::filter::Subtypes,
) {
    let cards: Vec<&Lowered> = cards.into_iter().collect();
    assert!(
        cards.len() < usize::from(EXTRA_NAME_BASE),
        "card names: {} cards reach the ids of other names, from {EXTRA_NAME_BASE:#x}",
        cards.len()
    );
    for split in [false, true] {
        let whole = cards.iter().enumerate();
        let whole = whole.filter(|(_, l)| halves(l).is_some() == split);
        let first = |l: &'a Lowered| halves(l).map_or(l.name.as_str(), |(a, _)| a);
        st.set_card_names(whole.map(|(i, l)| (first(l), i as u16 + 1)));
    }
    for name in cards.iter().flat_map(|l| &l.face_names) {
        assert!(
            st.resolve_card_name(name).is_some(),
            "card names: more than {EXTRA_NAME_CAP} names of other faces"
        );
    }
}

/// The names of the cards the effects of `cards` make tokens of (CR 111.11)
/// and that are not among `cards`: each is a card of the program too, in
/// no deck.
pub fn named_elsewhere<'a>(cards: &[&'a Lowered]) -> std::collections::BTreeSet<&'a str> {
    let mut out: std::collections::BTreeSet<&str> = cards
        .iter()
        .flat_map(|l| std::iter::once(&l.card).chain(&l.faces))
        .flat_map(gx_compile::tokens::named_cards)
        .collect();
    for l in cards {
        out.remove(l.name.as_str());
    }
    out
}

/// The names of a split card's or Room's two halves (CR 709.4a); `None` for any other card.
fn halves(l: &Lowered) -> Option<(&str, &str)> {
    match l.face_names.as_slice() {
        [a, b] if matches!(l.layout, Layout::Split | Layout::Room) => Some((a, b)),
        _ => None,
    }
}

/// The names past those of the program's cards ([`EXTRA_NAME_BASE`]), with their ids.
pub(super) fn other_names(st: &Subtypes) -> Vec<(String, u16)> {
    let all = st.card_names().into_iter();
    all.filter(|&(_, id)| id >= EXTRA_NAME_BASE).collect()
}

/// The names of each row (`gx_prog::table::name::both`), as [`name_cards`] gave them to `st`: the
/// cards', the `tokens`' and those of the cards' other faces, whose rows come in that order. Cards
/// with one name have one id (CR 201.2a), also when a program holds the same card twice. A split
/// card has the names of both halves (CR 709.4a), and a Room with no door unlocked none (CR 709.5).
/// Any other face has its printed name; a prototyped permanent and a bestowed Aura keep the card's
/// (CR 719.2a, 702.103b).
pub(super) fn name_ids(
    cards: &[&Lowered],
    tokens: &[u32],
    st: &gx_compile::filter::Subtypes,
) -> Vec<u32> {
    let id = |name: &str| st.card_name(name);
    let ids = |l: &Lowered| halves(l).and_then(|(a, b)| Some((id(a)?, id(b)?)));
    let of = |(i, l): (usize, &&Lowered)| match ids(l) {
        // Wrong (scenario mutants, CR 709.4a, 201.2a): one name of its own, or the left half's.
        Some(_) if toggle::on("split-card-has-own-name") => 0x8000 + i as u32,
        Some((a, _)) if toggle::on("split-card-has-left-name") => u32::from(a),
        Some((a, b)) => both(a, b),
        None => id(&l.name).map_or(i as u32 + 1, u32::from),
    };
    let mut out: Vec<u32> = cards.iter().enumerate().map(of).collect();
    out.extend(tokens);
    for (i, l) in cards.iter().enumerate() {
        for k in 0..extra_faces(l) {
            let own = out.len() as u32 + 1;
            let printed = l.face_names.get(k).and_then(|n| id(n));
            out.push(match (ids(l), printed) {
                (Some(_), Some(name)) => name.into(),
                // Wrong (scenario mutant, CR 709.5): a Room with no door unlocked has both names.
                (Some((a, b)), None) if toggle::on("closed-room-has-names") => both(a, b),
                (Some(_), None) => 0,
                // Wrong (scenario mutant, CR 201.2a): the face has a name of its own.
                _ if toggle::on("other-face-has-own-name") => own,
                (None, Some(name)) => name.into(),
                _ if matches!(
                    l.layout,
                    Layout::Prototype | Layout::Bestow | Layout::Mutate
                ) =>
                {
                    of((i, l))
                }
                (None, None) => own,
            });
        }
    }
    out
}

/// The names of the cards' faces a player may choose (CR 201.4b, 201.4d, 201.4f) that no id of
/// `1..=Program::name_count` stands for, ascending: a right half's, a back face's, an inset's.
/// With those ids they are every name of a card, and each half of a split card is one by itself.
pub(super) fn choosable(cards: usize, tokens: usize, names: &[u32]) -> Vec<u32> {
    let faces = names.iter().skip(cards + tokens);
    let mut out: Vec<u32> = faces.flat_map(|&n| each(n)).collect();
    out.retain(|&n| n > cards as u32);
    out.sort_unstable();
    out.dedup();
    out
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
    /// The names of the faces and halves, ascending, each with its row ([`Faces::name`]).
    named: Vec<(u32, u16)>,
    /// The program's subtype id of `Siege` (`Program::siege_subtype`, CR
    /// 310.12), `0` when no row is a battle.
    pub siege: u16,
    /// The program's subtype id of `Role` (`Program::role_subtype`, CR 111.10j,
    /// 704.5z): a card or a token an effect makes names it, else `0`.
    pub role: u16,
}

impl Faces {
    /// Keeps the row of each name (CR 201.4b to 201.4f) that a face or half after the first `fronts`
    /// rows has; `names` are every row's ([`name_ids`]). A Room's shared line has none (CR 709.5).
    pub fn name(&mut self, names: &[u32], fronts: usize) {
        let own = names.iter().enumerate().skip(fronts);
        self.named = own
            .filter(|&(_, &id)| id != 0 && id >> 16 == 0)
            .filter_map(|(i, &id)| Some((id, u16::try_from(i + 1).ok()?)))
            .collect();
        self.named.sort_unstable();
        self.named.dedup_by_key(|x| x.0);
    }

    /// The row of the face or half with the name `id`, for a name that is no whole card's.
    pub fn named(&self, id: u32) -> Option<u16> {
        let at = self.named.binary_search_by_key(&id, |x| x.0).ok()?;
        self.named.get(at).map(|x| x.1)
    }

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
            named: Vec::new(),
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
