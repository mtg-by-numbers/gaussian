//! What stickers do to the objects they are on (CR 123.6 to 123.8, 612.9).
//!
//! The state holds one row for each sticker on an object (`gx_state::event::emit::sticker`). An ability sticker
//! and one of a power and toughness are static `number - 6` of their sheet ([`Program::sticker_sheet`]): its
//! layer parts become entries whose source is the object, stamped as [`stamp`] says, so layers 6 and 7b apply them
//! as they apply any other effect. A name sticker is an entry of layer 3 ([`BUILTIN_NAME_STICKER_ROUTINE`]).
//!
//! These effects are no abilities of the object (CR 123.7: it *gains* the ability), so losing all abilities does
//! not end them, and only what is older goes ([`super::builtin::from_ability`]). They apply in every public zone,
//! and to a face-down object (CR 123.6c); a phased-out one has none (CR 702.26b). An entry of a sticker holds
//! the number of its row plus 1 in `text_map`, 0 in any other entry.
//!
//! Cost: one program flag in a game with no sheet; else one pass over the 64 rows a build, and one bit of the
//! slot for each dirty slot in the quiet test.

use super::build::Builder;
use super::builtin::BUILTIN_NAME_STICKER_ROUTINE;
use super::part::Static;
use super::{ID, push_static_parts, zone_bit_of};
use crate::derive::{DeriveError, Facts, Program};
use gx_prog::sticker::{Kind, Measure, NAME_WORDS, joined, kind};
use gx_prog::table::name::{each, is_made};
use gx_state::event::emit::sticker;
use gx_state::event::facet::{self, FacetSet};
use gx_state::store::ObjRef;
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::store::d15_everything_in::Sticker;
use gx_state::zone::status;

/// The live rows on objects, each with its number and the slot of its object.
fn live<'a>(f: &'a Facts<'_>) -> impl Iterator<Item = (usize, &'a Sticker, usize, &'a Slot)> {
    let (stickers, free) = f.stickers();
    sticker::rows(stickers, free).filter_map(|(i, r)| {
        let si = f.resolve(r.obj)?;
        Some((i, r, si, f.slots.get(si)?))
    })
}

/// The timestamp of row `r` on the object in `slot` (CR 613.7k): the later one of its own and the object's.
fn stamp(r: &Sticker, slot: &Slot) -> u32 {
    // Engine point (CR 613.7k): wrong, the sticker keeps the stamp it was put on with.
    if gx_state::mutant::on("sticker-stamp-stays-old") {
        return r.ts;
    }
    r.ts.max(slot.timestamp)
}

/// Whether slot `si`, dirty in `d`, has a sticker whose entries the last build may lack: one put on it, one of an
/// object that moved, or one of an object that was phased out then (CR 702.26b, 702.26c). A sticker that had its
/// entries is found by them, whatever changed.
pub(super) fn comes(f: &Facts<'_>, si: usize, d: FacetSet) -> bool {
    // Engine point (CR 702.26c): wrong, an object that phases in has nothing of its stickers yet.
    if d & facet::STICKERS == 0 && gx_state::mutant::on("sticker-phased-in-is-quiet") {
        return false;
    }
    here(f, si)
}

/// Adds the entries of every sticker on an object, numbered from `effect`, oldest first.
pub(super) fn add(
    b: &mut Builder<'_>,
    prog: &dyn Program,
    f: &Facts<'_>,
    mut effect: usize,
    effects: usize,
) -> Result<(), DeriveError> {
    let mut last = 0;
    loop {
        // The rows are few and lie in no order: the next one by its own stamp, which is unique.
        let next = live(f)
            .filter(|(_, r, ..)| r.ts > last)
            .min_by_key(|x| x.1.ts);
        let Some((row, r, si, slot)) = next else {
            return Ok(());
        };
        last = r.ts;
        if slot.status & status::PHASED_OUT != 0 {
            continue;
        }
        if effect >= effects {
            return Err(DeriveError::Capacity(ID));
        }
        let before = b.n;
        one(b, prog, (f, row, r), (si, slot), effect as u16)?;
        effect += usize::from(b.n != before);
    }
}

/// The entries of row `row` (`r`) on the object in `slot`: none for an art sticker (CR 123.9).
fn one(
    b: &mut Builder<'_>,
    prog: &dyn Program,
    (f, row, r): (&Facts<'_>, usize, &Sticker),
    (si, slot): (usize, &Slot),
    effect: u16,
) -> Result<(), DeriveError> {
    let name = Static {
        routine: BUILTIN_NAME_STICKER_ROUTINE,
        parts: 1,
        ..Static::default()
    };
    let st = match kind(r.sticker_kind) {
        Kind::Name => &name,
        Kind::Art => return Ok(()),
        Kind::Ability | Kind::Size => {
            let at = usize::from(r.sticker_kind - gx_prog::sticker::FIRST_COST);
            // Every sheet of the program has the static of each such sticker.
            let st = prog.statics(r.sticker, 0).get(at);
            st.ok_or(DeriveError::Mismatch)?
        }
    };
    let src = ObjRef {
        slot: si as u16,
        incarnation: slot.incarnation,
    };
    let at = (src.to_u32(), stamp(r, slot), zone_bit_of(slot.zone, f.n));
    push_static_parts(prog, b, st, at, (effect, 0, row as u8 + 1), false)
}

/// The [`worn`](gx_prog::filter::atom::worn) bit of the object `obj` for a test of the kinds of sticker `of` (CR
/// 123.4), of the sticker rows and their free mask.
pub fn worn((stickers, free): (&[Sticker], &[u32]), obj: u32, of: u8) -> u8 {
    let has = sticker::rows(stickers, free)
        .filter(|(_, r)| r.obj == obj)
        .any(|(_, r)| {
            // Engine point (CR 123.4): wrong, a sticker of another kind is one too.
            of >> kind(r.sticker_kind) as u8 & 1 != 0
                || gx_state::mutant::on("sticker-of-any-kind-counts")
        });
    if has {
        gx_prog::filter::atom::worn::STICKERED
    } else {
        0
    }
}

/// How many words the name `name` has (CR 123.6a), as a `chars` entry holds it.
pub fn words_in(prog: &dyn Program, name: u32) -> usize {
    if is_made(name) {
        return gx_prog::sticker::words_of(name);
    }
    prog.name_words(each(name)[0]).len()
}

/// The made names of one walk, each beside the rest of its hash, up to the first `(0, 0)`.
pub(crate) type Made = [(u32, u32); 64];

/// Notes the made name `new`: an error for one whose number another name of this walk has (CR 201.2a). The name of
/// a card is noted beside the object that stickers gave it to.
fn note(made: &mut Option<Made>, new: (u32, u32)) -> Result<(), DeriveError> {
    let made = made.get_or_insert([(0, 0); 64]);
    let clash = |x: &(u32, u32)| is_made(new.0) && x.0 == new.0 && x.1 != new.1;
    if made.iter().any(clash) {
        return Err(DeriveError::Capacity(ID));
    }
    let at = made.iter_mut().find(|x| **x == new || x.0 == 0);
    let at = at.ok_or(DeriveError::Capacity(ID))?;
    *at = new;
    Ok(())
}

/// The name of the object in slot `si` whose face has the name `printed`, where no layer walk gives it: with the words
/// of its name stickers (CR 123.6c). One flag test in a program without a sheet, else one bit of the slot.
pub fn card_name((f, prog): (&Facts<'_>, &dyn Program), si: usize, printed: u32) -> u32 {
    // Engine point (CR 123.6c): wrong, a card off the battlefield has the name it is printed with.
    if !prog.has_stickers()
        || !here(f, si)
        || gx_state::mutant::on("card-name-without-its-stickers")
    {
        return printed;
    }
    let oldest = live(f)
        .filter(|(_, r, at, _)| *at == si && kind(r.sticker_kind) == Kind::Name)
        .min_by_key(|x| x.1.ts);
    // A name no store can hold stops the walk of the layers, which reads this object too.
    oldest.map_or(printed, |x| {
        name((f, prog), &mut None, x.0 as u8 + 1, printed).unwrap_or(printed)
    })
}

/// `m` of the stickers on the object `obj` names, 0 when it is gone (CR 123.6d). A sticker put on the source of a
/// static rebuilds its entries ([`comes`]).
pub(crate) fn counted((f, prog): (&Facts<'_>, &dyn Program), obj: u32, m: Measure) -> u32 {
    let on = live(f).filter(|x| x.1.obj == obj);
    on.map(|(_, r, ..)| {
        prog.sticker_sheet(r.sticker)
            .map_or(0, |s| m.adds(s, r.sticker_kind))
    })
    .sum()
}

/// Whether the object in slot `si` has a sticker.
fn here(f: &Facts<'_>, si: usize) -> bool {
    let on = |s: &Slot| s.status & status::STICKERED != 0;
    f.slots.get(si).is_some_and(on)
}

/// The name of an object that has the name `now` as its name sticker's entry with `text_map` applies (CR 612.9,
/// 123.6b): with the first word put into a name that no sticker has changed yet, the words of all its younger name
/// stickers go in too, each at its place in the name as it is by then, so the entries after it find the name made.
pub(crate) fn name(
    (f, prog): (&Facts<'_>, &dyn Program),
    made: &mut Option<Made>,
    text_map: u8,
    now: u32,
) -> Result<u32, DeriveError> {
    let (stickers, free) = f.stickers();
    let first = usize::from(text_map).checked_sub(1);
    let first = first.and_then(|i| stickers.get(i));
    let first = first.ok_or(DeriveError::Mismatch)?;
    // The name an older sticker made is whole already, also where it is the name of a card.
    let whole = |m: &Made| now != 0 && m.contains(&(now, first.obj));
    if is_made(now) || made.as_ref().is_some_and(whole) {
        return Ok(now);
    }
    let (mut words, mut len) = ([0u16; NAME_WORDS], 0);
    for (to, &w) in words.iter_mut().zip(prog.name_words(each(now)[0])) {
        *to = w;
        len += 1;
    }
    let mut at = first.ts;
    loop {
        let on = |r: &&Sticker| r.obj == first.obj && kind(r.sticker_kind) == Kind::Name;
        let rows = sticker::rows(stickers, free).map(|x| x.1);
        let next = rows.filter(on).filter(|r| r.ts >= at).min_by_key(|r| r.ts);
        let Some(r) = next else {
            break;
        };
        at = r.ts + 1;
        let sheet = prog.sticker_sheet(r.sticker).ok_or(DeriveError::Mismatch)?;
        let new = sheet.words.get(usize::from(r.sticker_kind));
        let new = new.ok_or(DeriveError::Mismatch)?;
        let new = new.split(|w| *w == 0).next().unwrap_or(&[]);
        // Engine point (CR 123.6b): wrong, the word goes to the end whatever place was chosen.
        let place = if gx_state::mutant::on("name-sticker-always-last") {
            len
        } else {
            (r.value as usize).min(len)
        };
        let room = words.get_mut(place..len + new.len());
        let room = room.ok_or(DeriveError::Capacity(ID))?;
        room.rotate_right(new.len());
        if let Some(to) = room.get_mut(..new.len()) {
            to.copy_from_slice(new);
        }
        len += new.len();
    }
    let words = words.get(..len).unwrap_or(&[]);
    let known = prog.name_of(words);
    if known != 0 {
        note(made, (known, first.obj))?;
        return Ok(known);
    }
    let new = joined(words);
    note(made, new)?;
    Ok(new.0)
}
