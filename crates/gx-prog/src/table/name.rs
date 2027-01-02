//! The name table (CR 201.4): every card name the program knows, with a u32
//! name id ([02](../../../../docs/hld/02-ir-program-filters.md), "identifiers").
//!
//! The table is two pointer-free arrays: `text`, every name concatenated in
//! sorted byte order, and `ends`, the end offset of each name. A name's id is
//! its index, so ids are stable for as long as the table is: within one program.
//! Lookup by name is a binary search, O(log n) compares; lookup by id is two
//! loads. [`pack`] builds the arrays from names in any order and with repeats,
//! into buffers the caller owns, so nothing allocates.
//!
//! Every entry is a name a player may choose (CR 201.4): a split card's halves,
//! a flip card's alternative name, back faces and a melded face each get their
//! own entry (CR 201.4b to 201.4f, 200-213 rule map). Interchangeable names
//! (CR 201.3) are alias classes, a separate table.

use core::cmp::Ordering;

/// A name's id: its index in the sorted table.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct NameId(pub u32);

/// The names of an object in one word: a name id in each half, 0 for none (CR 201.2). A split card
/// and a Room with both doors unlocked have two (CR 709.4a, 709.5); everything else has one, in the
/// low half, so a word of one name is that name's id.
pub const fn both(a: u16, b: u16) -> u32 {
    a as u32 | (b as u32) << 16
}

/// The high bits of a word that is no name of a card but one made by stickers (CR 123.6b;
/// [`crate::sticker::joined`]). No name id reaches them: a program refuses more names than that.
pub const MADE: u32 = 0xF000_0000;

/// Whether the word `names` is one made name ([`MADE`]).
#[inline]
pub const fn is_made(names: u32) -> bool {
    names >= MADE
}

/// The names in the word `names`, 0 for none.
#[inline]
pub const fn each(names: u32) -> [u32; 2] {
    if is_made(names) {
        return [names, 0];
    }
    [names & 0xFFFF, names >> 16]
}

/// Whether two objects, by their words of names, have the same name: at least one in common
/// (CR 201.2a, 709.4a). An object with no name (the word 0) has the same name as nothing.
#[inline]
pub const fn shares(a: u32, b: u32) -> bool {
    a != 0 && (a == b || (a | b) >> 16 != 0 && one_of(a, b))
}

/// [`shares`] where some object has two names.
#[cold]
const fn one_of(a: u32, b: u32) -> bool {
    let ([a0, a1], [b0, b1]) = (each(a), each(b));
    a0 != 0 && (a0 == b0 || a0 == b1) || a1 != 0 && (a1 == b0 || a1 == b1)
}

/// Of two objects that share a name, whether the one with `held` stays in a group with different
/// names (CR 201.2b) and the one with `other` is left out: the one with one name, which leaves the
/// other name free, else the first (`first`: `held`'s). So the size of the group does not depend on
/// the order in which its objects are asked.
#[inline]
pub const fn stays(held: u32, other: u32, first: bool) -> bool {
    let ([_, held], [_, other]) = (each(held), each(other));
    let (held, other) = (held != 0, other != 0);
    if held == other { first } else { other }
}

/// Why a name table was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NameError {
    /// Name `i` is empty.
    Empty(u32),
    /// Name `i` is not after name `i - 1` in byte order.
    Unsorted(u32),
    /// Name `i` equals name `i - 1`.
    Duplicate(u32),
    /// End offset `i` is past the text, before the previous end, or not on a
    /// character boundary.
    BadEnd(u32),
    /// The last end offset is not the length of the text.
    Trailing,
    /// The names do not fit the caller's text buffer.
    TextFull,
    /// The names do not fit the caller's ends buffer.
    EndsFull,
    /// More names or bytes than a u32 can index.
    TooLarge,
}

/// A sorted, deduplicated table of names over borrowed arrays.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NameTable<'a> {
    text: &'a str,
    ends: &'a [u32],
}

impl<'a> NameTable<'a> {
    /// The table with no names.
    pub const EMPTY: NameTable<'static> = NameTable {
        text: "",
        ends: &[],
    };

    /// Checks `text` and `ends` and wraps them: every name non-empty, on
    /// character boundaries and strictly after the one before it.
    pub fn new(text: &'a str, ends: &'a [u32]) -> Result<NameTable<'a>, NameError> {
        if ends.len() > u32::MAX as usize || text.len() > u32::MAX as usize {
            return Err(NameError::TooLarge);
        }
        let mut start = 0usize;
        let mut prev: Option<&str> = None;
        for (i, &end) in ends.iter().enumerate() {
            let idx = i as u32;
            let end = end as usize;
            if end < start || end > text.len() || !text.is_char_boundary(end) {
                return Err(NameError::BadEnd(idx));
            }
            let name = text.get(start..end).ok_or(NameError::BadEnd(idx))?;
            if name.is_empty() {
                return Err(NameError::Empty(idx));
            }
            if let Some(p) = prev {
                match p.as_bytes().cmp(name.as_bytes()) {
                    Ordering::Less => {}
                    Ordering::Equal => return Err(NameError::Duplicate(idx)),
                    Ordering::Greater => return Err(NameError::Unsorted(idx)),
                }
            }
            prev = Some(name);
            start = end;
        }
        if start != text.len() {
            return Err(NameError::Trailing);
        }
        Ok(NameTable { text, ends })
    }

    /// The number of names.
    pub fn len(&self) -> usize {
        self.ends.len()
    }

    /// Whether the table has no names.
    pub fn is_empty(&self) -> bool {
        self.ends.is_empty()
    }

    /// The packed names: every name concatenated in id order. With
    /// [`ends`](NameTable::ends), what a program stores and reopens with
    /// [`NameTable::new`].
    pub const fn text(&self) -> &'a str {
        self.text
    }

    /// The end offset in [`text`](NameTable::text) of each name, in id order.
    pub const fn ends(&self) -> &'a [u32] {
        self.ends
    }

    /// Name `i`; `None` past the end (`new` checked every offset).
    fn at(&self, i: usize) -> Option<&'a str> {
        let start = match i.checked_sub(1) {
            None => 0,
            Some(p) => *self.ends.get(p)? as usize,
        };
        let end = *self.ends.get(i)? as usize;
        self.text.get(start..end)
    }

    /// The name with id `id`, if there is one.
    pub fn name(&self, id: NameId) -> Option<&'a str> {
        self.at(usize::try_from(id.0).ok()?)
    }

    /// The id of `name`, by binary search over the sorted names.
    pub fn id(&self, name: &str) -> Option<NameId> {
        let (mut lo, mut hi) = (0usize, self.ends.len());
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            match self.at(mid)?.as_bytes().cmp(name.as_bytes()) {
                Ordering::Less => lo = mid + 1,
                Ordering::Greater => hi = mid,
                Ordering::Equal => return Some(NameId(mid as u32)),
            }
        }
        None
    }

    /// Every name with its id, in id order: the full list a CR 201.4 choice offers.
    pub fn iter(&self) -> impl Iterator<Item = (NameId, &'a str)> + '_ {
        (0..self.ends.len()).filter_map(move |i| Some((NameId(i as u32), self.at(i)?)))
    }
}

/// Sorts and deduplicates `names` in place, writes the table into `text` and
/// `ends`, and returns it. Names may come in any order and repeat; the ids are
/// the same for every order of the same set of names.
pub fn pack<'b>(
    names: &mut [&str],
    text: &'b mut [u8],
    ends: &'b mut [u32],
) -> Result<NameTable<'b>, NameError> {
    names.sort_unstable_by(|a, b| a.as_bytes().cmp(b.as_bytes()));
    let mut n = 0usize;
    let mut used = 0usize;
    let mut prev: Option<&str> = None;
    for (i, &name) in names.iter().enumerate() {
        if name.is_empty() {
            return Err(NameError::Empty(i as u32));
        }
        if prev == Some(name) {
            continue;
        }
        prev = Some(name);
        // Checked first: on a 32-bit target the sum is the overflow risk.
        let end = used.checked_add(name.len()).ok_or(NameError::TooLarge)?;
        if end > u32::MAX as usize {
            return Err(NameError::TooLarge);
        }
        text.get_mut(used..end)
            .ok_or(NameError::TextFull)?
            .copy_from_slice(name.as_bytes());
        *ends.get_mut(n).ok_or(NameError::EndsFull)? = end as u32;
        used = end;
        n += 1;
    }
    let text: &'b [u8] = text;
    let ends: &'b [u32] = ends;
    // Whole names were copied, so the bytes are valid UTF-8.
    let text = text.get(..used).ok_or(NameError::TextFull)?;
    let ends = ends.get(..n).ok_or(NameError::EndsFull)?;
    let text = core::str::from_utf8(text).map_err(|_| NameError::BadEnd(0))?;
    NameTable::new(text, ends)
}
