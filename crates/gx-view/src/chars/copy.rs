//! Layer 0's copy value and sublayers 1a and 1b (11 "Sublayers 1a and 1b",
//! 06 "Layers and sublayers"). The result is `CHARS_COPY`, the copiable
//! values (CR 613.2c).
//!
//! Cost: layer 0 reads the slot's status word it already loaded (one bit
//! test for 1b) and writes four bytes (a transformed or flipped permanent
//! reads its front face's mana value too); a game with no copy effect runs no
//! 1a entry (they sort first, so the walk reads one entry and stops).
//!
//! [`ability_face`] names the face whose activated and triggered abilities
//! an object has. Cost: in a game with no copy
//! effect (`ce`'s header bit, kept by its build: [`copies`]) it reads only
//! the slot record the caller already holds; with one, one 4-byte `chars`
//! read per asked slot.

use super::{ChEntry, colour_byte, field, set_field, sig, sig_of};
use crate::ce::part::{Face, Program, copy_val, layout};
use crate::derive::Facts;
use gx_prog::copy::flag as copy_flag;
use gx_prog::filter::{OBJECT_SUBTYPE_CELLS, object_subtypes};
use gx_state::event::emit::patch::{self, PATCH_SIZE};
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::store::d11_copy_faces::Patch;
use gx_state::zone::{self, status};

/// How many patches [`RootFirst`] holds at a time. A longer chain, a merged permanent's (CR 702.140e), is read in
/// more than one piece.
const PIECE: usize = 16;

/// One patch of a chain.
#[derive(Clone, Copy)]
struct Link {
    /// Its exception; `0` none.
    template: u16,
    /// The size it sets, if it does.
    size: Option<(i16, i16)>,
    /// Only the abilities of the exception count (`patch::PATCH_ABILITIES`).
    abilities: bool,
    /// The card and face whose abilities it adds (CR 702.140e).
    part: Option<(u16, u8)>,
}
const NO_LINK: Link = Link {
    template: 0,
    size: None,
    abilities: false,
    part: None,
};

impl Link {
    #[inline]
    fn of(p: &Patch) -> Self {
        let part = patch::part_of(p);
        Self {
            template: if part.is_some() { 0 } else { p.template },
            size: (p.flags & PATCH_SIZE != 0).then_some((p.power, p.toughness)),
            abilities: p.flags & patch::PATCH_ABILITIES != 0,
            part,
        }
    }
}

/// The links of patch `id`'s chain, the one its holder names first.
fn leaf_first(patches: &[Patch], id: u8) -> impl Iterator<Item = Link> {
    patch::chain(patches, id).map(Link::of)
}

/// The links of a chain from its root on, as they apply (CR 707.3).
struct RootFirst<'a> {
    patches: &'a [Patch],
    id: u8,
    /// How many links, from the leaf, are not in `piece` yet.
    ahead: usize,
    piece: [Link; PIECE],
    held: usize,
}

fn root_first(patches: &[Patch], id: u8) -> RootFirst<'_> {
    RootFirst {
        patches,
        id,
        ahead: patch::chain(patches, id).count(),
        piece: [NO_LINK; PIECE],
        held: 0,
    }
}

impl Iterator for RootFirst<'_> {
    type Item = Link;

    fn next(&mut self) -> Option<Link> {
        if self.held == 0 {
            let skip = self.ahead.saturating_sub(PIECE);
            let links = leaf_first(self.patches, self.id).skip(skip);
            for (dst, l) in self.piece.iter_mut().zip(links.take(self.ahead - skip)) {
                (*dst, self.held) = (l, self.held + 1);
            }
            self.ahead = skip;
        }
        self.held = self.held.checked_sub(1)?;
        self.piece.get(self.held).copied()
    }
}

const _: () = assert!(
    gx_state::event::emit::patch::PATCH_SINGLE_FACED == gx_prog::copy::SINGLE_FACED
        && gx_state::event::emit::patch::PATCH_SAME_FACES == gx_prog::copy::SAME_FACES
        && gx_state::event::emit::patch::PATCH_SAME_FACES_BACK == gx_prog::copy::SAME_FACES_BACK
);

/// The leaf-most face mark in `patch`'s chain: [`gx_prog::copy::SINGLE_FACED`],
/// [`gx_prog::copy::SAME_FACES`], [`gx_prog::copy::SAME_FACES_BACK`], or `0` for none (CR 707.8a).
pub fn face_mark_of(patches: &[Patch], patch: u8) -> u16 {
    use gx_prog::copy::{SAME_FACES, SAME_FACES_BACK, SINGLE_FACED};
    leaf_first(patches, patch)
        .map(|l| l.template)
        .find(|&t| matches!(t, SINGLE_FACED | SAME_FACES | SAME_FACES_BACK))
        .unwrap_or(0)
}

/// Whether the leaf-most face mark in `patch`'s chain is [`gx_prog::copy::SINGLE_FACED`].
pub fn marked_single_faced(patches: &[Patch], patch: u8) -> bool {
    face_mark_of(patches, patch) == gx_prog::copy::SINGLE_FACED
}

/// Whether the leaf-most face mark in `patch`'s chain is [`gx_prog::copy::SAME_FACES`] or
/// [`gx_prog::copy::SAME_FACES_BACK`]: both faces of the double-faced token carry the same
/// copied values (CR 707.8a).
pub fn marked_same_faces(patches: &[Patch], patch: u8) -> bool {
    matches!(
        face_mark_of(patches, patch),
        gx_prog::copy::SAME_FACES | gx_prog::copy::SAME_FACES_BACK
    )
}

/// Whether the patch chain of `patch` says that its values, if a back face's, are of no front face:
/// a single-faced token's or a same-faces double-faced token's (CR 202.3b, 707.8a).
pub fn marked_frontless(patches: &[Patch], patch: u8) -> bool {
    face_mark_of(patches, patch) != 0
}

/// Whether the object in `slot` is a token that only has a double-faced card's
/// copiable values (CR 707.8a, 712.9): its patch chain's leaf-most face mark is
/// [`gx_prog::copy::SINGLE_FACED`]. A card is never marked, whatever it copies.
pub fn single_faced_token(patches: &[Patch], slot: &Slot) -> bool {
    slot.status & status::TOKEN != 0
        && marked_single_faced(patches, copy_val::patch(slot.base))
        && !gx_state::mutant::on("single-faced-token-copy-turns")
}

/// Whether the object in `slot` is a double-faced token whose front and back faces hold the same
/// copied face (CR 707.8a): its patch chain's leaf-most face mark is
/// [`gx_prog::copy::SAME_FACES`] or [`gx_prog::copy::SAME_FACES_BACK`]. A card is never one.
pub fn same_faces_token(patches: &[Patch], slot: &Slot) -> bool {
    slot.status & status::TOKEN != 0 && marked_same_faces(patches, copy_val::patch(slot.base))
}

/// Whether the object in `slot` is double-faced itself, whatever it copies (CR 707.8a): its card is, or
/// it is a token made with two faces. What more than one card represents is not (CR 701.27h).
pub fn two_faced(prog: &dyn Program, patches: &[Patch], slot: &Slot) -> bool {
    same_faces_token(patches, slot)
        || (slot.pile == 0
            && layout::double_faced(prog.layout(slot.card))
            && !single_faced_token(patches, slot))
}

/// [`copied`] of an object under a copy effect that has one face.
pub const COPIED_ONE_FACE: u8 = 1;
/// [`copied`] of a double-faced object under a copy effect. Once it is gone, nothing but its
/// last known information says so (CR 608.2h, 707.8a).
pub const COPIED_TWO_FACES: u8 = 2;

/// How many faces the object of `e` has itself while a copy effect applies to it: [`COPIED_ONE_FACE`],
/// [`COPIED_TWO_FACES`], or 0 when none does. The nibble that holds it is named `n_sub` in the layout.
/// This and [`set_copied`] are the only places that touch it.
pub fn copied(e: &ChEntry) -> u8 {
    e.n_sub()
}

/// Writes what [`copied`] reads.
fn set_copied(e: &mut ChEntry, faces: u8) {
    e.set_n_sub(faces);
}

/// Whether the permanent in `slot` currently has its back face up (CR 701.27h, 707.8a):
/// `status::TRANSFORMED` for a [`same_faces_token`], else [`is_transformed`] off its card and face.
#[inline]
pub fn is_back_face_up(prog: &dyn Program, patches: &[Patch], slot: &Slot) -> bool {
    if same_faces_token(patches, slot) {
        slot.status & status::TRANSFORMED != 0
    } else {
        is_transformed(
            prog,
            (slot.card, slot.face),
            single_faced_token(patches, slot),
        )
    }
}

/// Whether a permanent represented by the one card or token `card` with face `face` up is a
/// "transformed permanent": a double-faced one with its back face up, a modal one too (CR 701.27h,
/// 712.1). What it copies says nothing about that. `single` is [`single_faced_token`].
#[inline]
pub fn is_transformed(prog: &dyn Program, (card, face): (u16, u8), single: bool) -> bool {
    face != 0 && !single && layout::double_faced(prog.layout(card))
}

/// The status of the object in `slot`, with [`status::TRANSFORMED`] on a transformed permanent
/// ([`is_transformed`], [`same_faces_token`]).
#[inline]
pub(super) fn shown_status(f: &Facts<'_>, prog: &dyn Program, slot: &Slot) -> u16 {
    let st = f.status(slot);
    if gx_state::mutant::LIVE && turned_mutants(prog, slot) {
        return st | status::TRANSFORMED;
    }
    let out = if slot.face == 0 {
        st
    } else {
        back_status(f, prog, slot, st)
    };
    if gx_state::mutant::LIVE
        && out & status::TRANSFORMED != 0
        && slot.status & status::TOKEN != 0
        // Engine point (CR 707.8a): wrong, no token is.
        && gx_state::mutant::on("token-back-face-is-not-transformed")
    {
        out & !status::TRANSFORMED
    } else {
        out
    }
}

/// Engine points (CR 701.27h): wrong, a double-faced permanent with its front face up is transformed;
/// a melded one is.
fn turned_mutants(prog: &dyn Program, slot: &Slot) -> bool {
    (gx_state::mutant::on("transformed-status-sticks")
        && prog.layout(slot.card) == layout::TRANSFORMING)
        || (slot.pile != 0 && gx_state::mutant::on("melded-permanent-is-transformed"))
}

/// `st` with [`status::TRANSFORMED`] for a transformed permanent in `slot`, whose face is not its
/// first, else cleared.
#[cold]
#[inline(never)]
fn back_status(f: &Facts<'_>, prog: &dyn Program, slot: &Slot, st: u16) -> u16 {
    if slot.zone != zone::battlefield(f.n)
        // CR 708.2, 712.12a: face down it shows neither face.
        || slot.status & status::FACE_DOWN != 0
        // CR 701.27h: an object that more than one card represents never is.
        || slot.pile != 0
        // Engine point (CR 701.27h, 712.1): wrong, no modal one is.
        || (prog.layout(slot.card) == layout::MODAL
            && gx_state::mutant::on("modal-back-face-is-not-transformed"))
    {
        return st & !status::TRANSFORMED;
    }
    // CR 707.8a: a same-faces double-faced token tracks which face is up in `slot.status`, not in
    // `slot.face` (which holds the copied face index).
    if same_faces_token(f.patches, slot) {
        return st;
    }
    let turned = is_transformed(
        prog,
        (slot.card, slot.face.max(1)),
        single_faced_token(f.patches, slot),
    );
    st | (u16::from(turned) * status::TRANSFORMED)
}

/// A patch's size, when it has one, replaces the face's power and toughness.
fn set_size(f: &mut Face, size: Option<(i16, i16)>) {
    if let Some((p, t)) = size {
        (f.power, f.toughness) = (p, t);
    }
}

/// The card types whose subtypes the exceptions `ex` name as the only ones (CR 707.9b, 205.1a); 0 for none.
fn only_kinds(prog: &dyn Program, ex: &gx_prog::copy::CopyExcept) -> u16 {
    if ex.flags & copy_flag::SET_SUBTYPES == 0 {
        return 0;
    }
    let named = ex.add_subtypes.iter().filter(|&&id| id != 0);
    named.fold(0, |k, &id| k | prog.subtype_types(id))
}

/// Leaves out of `cur` the subtypes that the exceptions `ex` take: those of a card type `f` no longer has,
/// and every one of a kind that the exceptions name the only ones of (CR 707.9b, 205.1a). Whether any went.
fn drop_subtypes(
    prog: &dyn Program,
    ex: &gx_prog::copy::CopyExcept,
    f: &Face,
    cur: &mut [u16; OBJECT_SUBTYPE_CELLS],
) -> bool {
    if ex.flags & (copy_flag::SET_TYPES | copy_flag::SET_SUBTYPES) == 0 {
        return false;
    }
    let only = only_kinds(prog, ex);
    let old = *cur;
    let kept = old.into_iter().filter(|&id| {
        let kind = prog.subtype_types(id);
        id != 0 && (kind == 0 || kind & f.types != 0) && kind & only == 0
    });
    *cur = [0; OBJECT_SUBTYPE_CELLS];
    cur.iter_mut().zip(kept).for_each(|(c, id)| *c = id);
    *cur != old
}

/// The colours, card types and creature types of `f` that the exceptions `ex` replace or add to, before
/// anything is added (CR 707.9b).
fn set_values(prog: &dyn Program, ex: &gx_prog::copy::CopyExcept, f: &mut Face) {
    if ex.flags & copy_flag::SET_COLOURS != 0 {
        f.colours = ex.colours;
    }
    if ex.flags & copy_flag::ADD_COLOURS != 0 {
        f.colours |= ex.colours;
    }
    if ex.flags & copy_flag::SET_TYPES != 0 {
        f.types = 0;
    }
    // CR 707.9d: the exceptions name the creature types, so an ability that defines them is not copied.
    if only_kinds(prog, ex) & gx_prog::subtype_kinds::ty::CREATURE != 0 {
        f.keywords &= !super::kw::CHANGELING;
    }
    if !gx_state::mutant::on("copy-exception-supertype-not-added") {
        f.supertypes |= ex.add_supertypes;
    }
}

/// Types and keywords added, supertypes removed (CR 707.9b), before the
/// subtypes are tested against `f.types`.
fn add_values(ex: &gx_prog::copy::CopyExcept, f: &mut Face, shared: bool) {
    use gx_prog::subtype_kinds::ty::CREATURE;
    let before = f.types & CREATURE != 0;
    if !gx_state::mutant::on("copy-exception-type-dropped") {
        f.types |= ex.add_types;
    }
    if !gx_state::mutant::on("copy-exception-legend-kept") {
        f.supertypes &= !ex.remove_supertypes;
    }
    // CR 707.9f: a condition is judged on the copy with the other changes of
    // this effect applied, never on the copied permanent's present state.
    let creature = if gx_state::mutant::on("copy-exception-condition-before-types") {
        before
    } else {
        f.types & CREATURE != 0
    };
    let held = ex.flags & copy_flag::IF_CREATURE == 0
        || creature
        || gx_state::mutant::on("copy-exception-condition-ignored");
    // Engine point: an ability a copy effect gave stays on the first copy but
    // is lost when the patch has gone on to a second holder (CR 707.9a).
    if held && !(shared && gx_state::mutant::on("copy-exception-keyword-lost-on-recopy")) {
        f.keywords |= ex.add_keywords;
    }
    if ex.name != 0 && !gx_state::mutant::on("copy-exception-name-dropped") {
        f.name = ex.name;
    }
}

/// [`defines`] bit: the exceptions set the colour.
pub(crate) const SETS_COLOUR: u8 = 1;
/// [`defines`] bit: the exceptions set the power and toughness.
pub(crate) const SETS_SIZE: u8 = 2;
/// [`defines`] bit: the exceptions set the creature types (CR 707.9d).
pub(crate) const SETS_CREATURE_TYPES: u8 = 4;

/// The characteristics the copy exceptions of `v`'s patch chain give a value
/// for, as `SETS_*` bits (CR 707.9d): the copied abilities that define one of
/// them are not the copy's. An exception that only adds a type sets none.
pub(crate) fn defines(prog: &dyn Program, patches: &[Patch], v: u32) -> u8 {
    let own = patch::chain(patches, copy_val::patch(v));
    sets(prog, own.filter(|p| p.flags & patch::PATCH_ABILITIES == 0))
}

/// [`defines`] of the lower card `nth` of a merged permanent whose copiable value names patch `id` (CR 702.140e):
/// what the exceptions of the copy that it was give a value for.
#[cold]
pub(crate) fn defines_below(prog: &dyn Program, patches: &[Patch], (id, nth): (u8, usize)) -> u8 {
    // Engine point (CR 707.9d): wrong, the card under the top has every ability that the copied one has.
    if gx_state::mutant::on("merged-lower-copy-keeps-defining-ability") {
        return 0;
    }
    sets(prog, patch::over(patches, id, nth))
}

/// The `SETS_*` bits of the exceptions `of`.
fn sets<'a>(prog: &dyn Program, of: impl Iterator<Item = &'a Patch>) -> u8 {
    let mut bits = 0;
    for l in of.filter(|p| patch::part_of(p).is_none()).map(Link::of) {
        let ex = prog.copy_except(l.template);
        bits |= u8::from(ex.flags & copy_flag::SET_COLOURS != 0) * SETS_COLOUR;
        bits |= u8::from(l.size.is_some() || ex.flags & copy_flag::SET_PT != 0) * SETS_SIZE;
        bits |= u8::from(only_kinds(prog, &ex) & gx_prog::subtype_kinds::ty::CREATURE != 0)
            * SETS_CREATURE_TYPES;
    }
    bits
}

/// What copy value `v` says past a card's face: the subtype that its face-down profile lists, kept in the cells
/// of entry `x` as a changed one is (CR 708.2, 305.6), then the exceptions of its patch (CR 707.9).
#[cold]
pub(super) fn shown(prog: &dyn Program, patches: &[Patch], v: u32, f: &mut Face, x: &mut ChEntry) {
    if copy_val::face(v) & copy_val::PROFILE != 0 {
        let listed = super::subtype::face_down(prog, copy_val::face(v));
        if listed[0] != 0 {
            x.subtypes = listed;
            x.flags |= super::ch_flag::SUBTYPES;
        }
    }
    if copy_val::patch(v) != 0 {
        apply_patch_face(prog, patches, v, f, Some(x));
    }
}

/// The colours that an ability of the face `f` gives it, devoid or a text that says them (CR 604.3, 702.114a).
fn colours_by_ability(f: &Face) -> Option<u8> {
    let own =
        f.keywords & super::kw::DEVOID != 0 || f.colours & gx_prog::cda::COLOURS_BY_ABILITY != 0;
    own.then_some(f.colours)
}

/// What a card under the top of a merged permanent gives it, its own (`l` is a [`patch::PATCH_PART`]) or the
/// exceptions of the copy it is (CR 702.140e, 707.9a): keywords, and the colours that an ability of it defines
/// (CR 604.3a, 613.3). Its other values don't show (CR 731.2a). `at` names it for [`defines_below`].
#[cold]
fn below(prog: &dyn Program, patches: &[Patch], l: &Link, f: &mut Face, at: (u8, usize)) {
    let Some((card, face)) = l.part else {
        f.keywords |= prog.copy_except(l.template).add_keywords;
        return;
    };
    let of = prog.face(card, printed_face(prog, card, face));
    let defs = defines_below(prog, patches, at);
    // CR 707.9d, 702.140e: a copy exception that replaces creature types omits the
    // copied object's changeling/all-creature-types CDA, so mutating onto it must not
    // resurrect it from the lower card.
    // Engine point (CR 707.9d, 702.140e): wrong, lower card's changeling resurrects.
    let kw = if defs & SETS_CREATURE_TYPES != 0
        && !gx_state::mutant::on("merged-lower-keeps-dropped-changeling")
    {
        of.keywords & !super::kw::CHANGELING
    } else {
        of.keywords
    };
    f.keywords |= kw;
    // CR 702.16a: the qualities go with the keyword, those of both cards.
    f.protection |= of.protection;
    // Engine point (CR 604.3a, 702.140e): wrong, it is as coloured as the card on top.
    if !gx_state::mutant::on("merged-lower-colours-unread")
        && let Some(c) = colours_by_ability(&of)
        && defs & SETS_COLOUR == 0
    {
        f.colours = c;
    }
}

/// Applies the copy-exception patch chain of `v` root-to-leaf onto `f` (and
/// `x`'s subtypes when given; CR 707.9b).
#[cold]
#[inline(never)]
pub(super) fn apply_patch_face(
    prog: &dyn Program,
    patches: &[Patch],
    v: u32,
    f: &mut Face,
    x: Option<&mut ChEntry>,
) {
    // Engine point: the whole chain is left out (CR 707.9).
    if copy_val::patch(v) == 0 || gx_state::mutant::on("copy-exceptions-not-applied") {
        return;
    }
    let shared = patches
        .get(usize::from(copy_val::patch(v)).wrapping_sub(1))
        .is_some_and(|p| p.refs > 1);
    let fi = copy_val::face(v);
    let mut cur = if x.is_none() {
        [0; OBJECT_SUBTYPE_CELLS]
    } else if fi & copy_val::PROFILE != 0 {
        super::subtype::face_down(prog, fi)
    } else {
        object_subtypes(prog.subtypes(copy_val::card(v), fi))
    };
    let id = copy_val::patch(v);
    let lower = |l: &Link| l.part.is_some();
    let (mut changed, mut nth) = (false, leaf_first(patches, id).filter(lower).count());
    for l in root_first(patches, id) {
        let Link { template, size, .. } = l;
        if l.abilities || l.part.is_some() {
            nth -= usize::from(l.part.is_some());
            below(prog, patches, &l, f, (id, nth));
            continue;
        }
        // CR 111.3, 707.2: a size set when the token was made, in chain order.
        set_size(f, size);
        // Template 0 is none: every program answers it with no exception.
        let mut ex = prog.copy_except(template);
        // Engine point (CR 205.1a): wrong, the copy keeps the types that the exception replaces.
        if gx_state::mutant::on("copy-exception-other-types-kept") {
            ex.flags &= !(copy_flag::SET_TYPES | copy_flag::SET_SUBTYPES);
        }
        set_values(prog, &ex, f);
        if ex.flags & copy_flag::SET_PT != 0 {
            (f.power, f.toughness) = (ex.power, ex.toughness);
        }
        if ex.flags & copy_flag::NO_COST != 0 {
            (f.mana_value, f.no_cost) = (0, true);
        }
        add_values(&ex, f, shared);
        if x.is_some() {
            changed |= drop_subtypes(prog, &ex, f, &mut cur);
            changed |= put_subtypes(prog, &ex, f, &mut cur);
        }
    }
    if changed && let Some(e) = x {
        e.subtypes = cur;
        e.flags |= super::ch_flag::SUBTYPES;
    }
}

/// Adds to `cur` the subtypes that the exception `ex` adds and a type in `f` has (CR 205.1b, 707.9a); whether it did.
fn put_subtypes(
    prog: &dyn Program,
    ex: &gx_prog::copy::CopyExcept,
    f: &Face,
    cur: &mut [u16; OBJECT_SUBTYPE_CELLS],
) -> bool {
    let mut changed = false;
    for id in ex.add_subtypes.into_iter().filter(|&i| i != 0) {
        let kind = prog.subtype_types(id);
        if !cur.contains(&id)
            && (kind == 0 || kind & f.types != 0)
            && let Some(free) = cur.iter_mut().find(|c| **c == 0)
        {
            *free = id;
            changed = true;
        }
    }
    changed
}

/// Gives each object of `set` the abilities that the exceptions of the copy it is give it (CR 707.9a,
/// 613.2c). They are copiable values, so they come before every ability an effect gives in layer 6,
/// and a removal there takes them too (CR 613.1f). `walk` holds the values after layer 1.
#[cold]
#[inline(never)]
pub(super) fn give_abilities(
    f: &Facts<'_>,
    prog: &dyn Program,
    (walk, set): (&[ChEntry], &[u32]),
    grants: &mut [u32],
    mut visit: Option<&mut super::trace::Visit<'_>>,
) -> Result<(), crate::derive::DeriveError> {
    use crate::ce::part::Op;
    use gx_prog::copy::Given;
    // Engine point (CR 707.9a): wrong, the copy has none of them.
    if gx_state::mutant::on("copy-exception-ability-dropped") {
        return Ok(());
    }
    for si in crate::derive::members(set) {
        let (Some(x), Some(slot)) = (walk.get(si), f.slots.get(si)) else {
            continue;
        };
        let patch = copy_val::patch(x.copy);
        // Engine point (CR 707.9a): wrong, a copy of the copy does not have them.
        let shared = || {
            f.patches
                .get(usize::from(patch) - 1)
                .is_some_and(|p| p.refs > 1)
        };
        if patch == 0 || gx_state::mutant::on("copy-exception-ability-lost-on-recopy") && shared() {
            continue;
        }
        let me = gx_state::store::ObjRef {
            slot: si as u16,
            incarnation: slot.incarnation,
        };
        let by = (me.to_u32(), slot.timestamp);
        for l in root_first(f.patches, patch) {
            for g in prog.copy_except(l.template).given {
                let (op, routine) = match g {
                    Given::Trigger(r) => (Op::GrantTrigger, r),
                    Given::Activated(r) => (Op::GrantActivated, r),
                    Given::Static(r) => (Op::GrantStatic, r),
                    Given::None | Given::Table(_) | Given::This => continue,
                };
                let given = super::granted::grant_for(prog, op, routine, by);
                super::granted::record(grants, si, given, None, None)?;
                if let Some(super::trace::Visit::Layer6(target, visit)) = visit.as_deref_mut() {
                    visit(super::trace::L6Step::given(op, routine, *target == si, by));
                }
            }
        }
    }
    Ok(())
}

/// Layer 0 and 1b of `slot`: dispatches piled permanents to `pile_layer0`.
#[inline(always)]
pub(super) fn layer0_of(f: &Facts<'_>, prog: &dyn Program, slot: &Slot) -> (Face, u32) {
    let r = if slot.pile != 0 {
        pile_layer0(f, prog, slot)
    } else {
        layer0(f, prog, slot)
    };
    #[cfg(debug_assertions)]
    let r = wrong_layer0(f.n, prog, slot, r);
    r
}

/// Layer 0 of `slot` as the scenario crate's wrong engines read it (debug
/// builds only; CR 712.6b,
/// 712.6c, 712.6e: a double-faced spell or permanent has only the
/// characteristics of the face that is up).
#[cfg(debug_assertions)]
#[cold]
#[inline(never)]
fn wrong_layer0(n: usize, prog: &dyn Program, slot: &Slot, (mut f, v): (Face, u32)) -> (Face, u32) {
    use gx_state::event::emit::cast_as;
    let bf = gx_state::zone::battlefield(n);
    if slot.cast_as == cast_as::TRANSFORMED
        && gx_state::mutant::on("transformed-cast-keeps-front-types")
    {
        f.types |= prog.face(slot.card, 0).types;
    }
    let front = prog.face(slot.card, 0);
    let back = prog.face(slot.card, 1);
    if slot.zone == bf
        && slot.face == 0
        && gx_state::mutant::on("front-up-shows-back-size")
        && prog.layout(slot.card) == layout::TRANSFORMING
    {
        (f.power, f.toughness) = (back.power, back.toughness);
    }
    if slot.zone == bf
        && slot.face != 0
        && gx_state::mutant::on("modal-up-shows-front-size")
        && prog.layout(slot.card) == layout::MODAL
    {
        (f.power, f.toughness) = (front.power, front.toughness);
    }
    // CR 721.2, 721.3b, 721.4: an Omen spell has only the inset's values, and
    // an omen card anywhere but the stack has only its own.
    if prog.layout(slot.card) == layout::OMEN {
        if slot.cast_as == cast_as::INSET {
            if gx_state::mutant::on("omen-spell-keeps-card-cost") {
                f.mana_value = front.mana_value;
            }
            if gx_state::mutant::on("omen-spell-keeps-card-types") {
                f.types |= front.types;
            }
        } else if slot.zone != gx_state::zone::stack(n)
            && gx_state::mutant::on("omen-shows-inset-off-stack")
        {
            (f.types, f.mana_value) = (back.types, back.mana_value);
        }
    }
    // Engine point (CR 405.4): wrong, a spell on the stack loses its card's types.
    if slot.zone == gx_state::zone::stack(n)
        && slot.stack_source == 0
        && gx_state::mutant::on("stack-spell-loses-card-types")
    {
        f.types = 0;
    }
    (f, v)
}

/// Layer 0 and 1b of `slot`: the face values and the copy value. A token or
/// copy names its `base` patch (CR 111.4, 707.10); a face-down permanent
/// shows its profile (708.2), and copying it copies the profile (707.2). A card face down
/// anywhere else, as in exile, shows nothing (406.3a).
fn layer0(f: &Facts<'_>, prog: &dyn Program, slot: &Slot) -> (Face, u32) {
    // Engine point (CR 712.12): wrong, a face-down double-faced permanent
    // shows its own face.
    if slot.status & status::FACE_DOWN != 0
        && !((gx_state::mutant::LIVE && gx_state::mutant::on("face-down-dfc-shows-face"))
            && prog.layout(slot.card) == layout::TRANSFORMING)
    {
        // Engine point (CR 613.2c): the copiable values are the card under
        // the profile, not what layer 1 made the permanent.
        let shown = if gx_state::mutant::on("copy-reads-layer0") {
            slot.face
        } else {
            copy_val::PROFILE | slot.down
        };
        // CR 708.2, 708.5: the profile alone is copied. What copies it (a token, an effect's record,
        // a last known row) is seen by every player and names no card.
        let named = if shown & copy_val::PROFILE == 0 {
            slot.card
        } else {
            0
        };
        let v = copy_val::pack(named, shown, 0);
        // Engine point (CR 406.3a): wrong, a card face down in exile is a 2/2 creature card.
        let mut face = if [zone::battlefield(f.n), zone::stack(f.n)].contains(&slot.zone)
            || gx_state::mutant::on("face-down-in-exile-is-a-creature")
        {
            prog.face_down(slot.down)
        } else {
            Face::NOTHING
        };
        // Engine point (CR 702.37c): a face-down permanent keeps its mana value.
        if gx_state::mutant::on("face-down-keeps-mana-value") {
            face.mana_value = prog.face(slot.card, slot.face).mana_value;
        }
        // Engine point (CR 613.2b): layer 1b leaves the card's name.
        if gx_state::mutant::on("face-down-keeps-name") {
            face.name = prog.face(slot.card, slot.face).name;
        }
        return (face, v);
    }
    // CR 111.4, 707.10, 731.2a: a token's, a copy's or a merged permanent's; a card has none.
    let patch = copy_val::patch(slot.base);
    let v = copy_val::pack(slot.card, face_mutants(prog, slot), patch);
    let mut face = face_of(prog, v);
    face.mana_value = front_value(prog, f.patches, v, face.mana_value);
    (face, v)
}

/// The mana value, before its copy exceptions, of a spell or permanent whose own layer-0 copy value
/// is `v` and whose shown face has `own`: the back of a double-faced card and a flipped one take it
/// from the front face's mana cost (CR 202.3b, 712.6d, 710.1c). So does a token copy, exceptions or
/// not, for it has both faces (CR 707.8a, 707.10g), but for one of a permanent that only copied a
/// back face ([`marked_frontless`]). A permanent that copies a back face is
/// not asked: its value is that of the copied face, 0 (CR 202.3b).
#[inline]
fn front_value(prog: &dyn Program, patches: &[Patch], v: u32, own: u8) -> u8 {
    let face = copy_val::face(v);
    if face == 0 || face & copy_val::PROFILE != 0 {
        return own;
    }
    back_value(prog, patches, v, own)
}

#[cold]
#[inline(never)]
fn back_value(prog: &dyn Program, patches: &[Patch], v: u32, own: u8) -> u8 {
    let (card, patch) = (copy_val::card(v), copy_val::patch(v));
    // Engine point (CR 707.8a): wrong, a copy with exceptions has no front face.
    let bare = patch != 0 && gx_state::mutant::on("copy-exception-loses-front-face");
    // Engine point (CR 710.1c): wrong, a flipped permanent has no mana value.
    if prog.layout(card) == layout::FLIP && gx_state::mutant::on("flipped-mana-value-dropped") {
        return 0;
    }
    // Engine point (CR 202.3b, 707.8a): wrong, a token copy of a double-faced permanent copying a
    // back face takes the copied card's front mana cost.
    let frontless = marked_frontless(patches, patch)
        && !(marked_same_faces(patches, patch)
            && gx_state::mutant::on("copied-back-token-has-front-cost"));
    // CR 710.1c: a flip card has one mana cost, whatever faces the token that copies it has.
    let front = match prog.layout(card) {
        layout::FLIP => true,
        layout::TRANSFORMING => !frontless,
        _ => false,
    };
    if front && !bare {
        prog.face(card, 0).mana_value
    } else {
        own
    }
}

/// The mana value of a spell or permanent whose own layer-0 copy value is `v`, its copy exceptions
/// applied ([`front_value`], CR 707.9b).
pub fn own_mana_value(prog: &dyn Program, patches: &[Patch], v: u32) -> u8 {
    let mut f = face_of(prog, v);
    f.mana_value = front_value(prog, patches, v, f.mana_value);
    if copy_val::patch(v) != 0 {
        apply_patch_face(prog, patches, v, &mut f, None);
    }
    f.mana_value
}

/// The face slot `slot` shows at layer 0: its own, but for four wrong engines.
/// CR 716.2: a spell cast as an Adventure keeps the card's own characteristics.
/// CR 723.4: a preparation card shows its prepare spell's characteristics.
#[inline(always)]
fn face_mutants(prog: &dyn Program, slot: &Slot) -> u8 {
    if !gx_state::mutant::LIVE {
        return slot.face;
    }
    if slot.cast_as == gx_state::event::emit::cast_as::INSET
        && gx_state::mutant::on("inset-spell-keeps-the-card-face")
    {
        0
    } else if slot.face == 0
        && gx_state::mutant::on("prepare-card-shows-spell-face")
        && prog.layout(slot.card) == layout::PREPARE
    {
        1
    } else if slot.face != 0
        // Engine point (CR 712.6d): wrong, a transformed permanent shows its
        // front face; (CR 712.6): wrong, a double-faced card's back face reads
        // as its front.
        && (gx_state::mutant::on("transformed-shows-front-face")
            && prog.layout(slot.card) == layout::TRANSFORMING
            || gx_state::mutant::on("back-face-reads-front")
                && layout::double_faced(prog.layout(slot.card)))
    {
        0
    } else {
        slot.face
    }
}

/// Layer 0 for a piled permanent (CR 713.5c melded, CR 731.2a merged).
#[cold]
#[inline(never)]
pub(super) fn pile_layer0(f: &Facts<'_>, prog: &dyn Program, slot: &Slot) -> (Face, u32) {
    use gx_state::event::emit::pile::{self, PILE_MELD, PILE_MERGE};
    if slot.status & status::FACE_DOWN != 0 {
        return layer0(f, prog, slot);
    }
    let p = f
        .piles
        .get(usize::from(slot.pile.saturating_sub(1)))
        .filter(|p| p.refs != 0);
    // CR 731.2a: a merged one shows its top component, whose card and face the slot holds; what the
    // others give stands in the patch of its copiable value.
    if p.is_some_and(|p| p.flags & PILE_MERGE != 0) {
        return layer0(f, prog, slot);
    }
    let (v, mut face) = (
        copy_val::pack(slot.card, slot.face, 0),
        face_of(prog, copy_val::pack(slot.card, slot.face, 0)),
    );
    if let Some(p) = p.filter(|p| p.flags & PILE_MELD != 0) {
        // Engine point (CR 713.5c): wrong, only the first front face counts.
        let n = usize::from(p.len).min(pile::MAX_COMPONENTS);
        let n = if gx_state::mutant::on("meld-mana-value-one-half") {
            n.min(1)
        } else {
            n
        };
        face.mana_value = (0..n).fold(0u8, |mv, i| {
            mv.saturating_add(
                prog.face(pile::comp_card(pile::pile_comp(p, i)), 0)
                    .mana_value,
            )
        });
    }
    (face, v)
}

/// CR 709.5b, 709.5c: a copy of a Room has both halves, and which of them it
/// shows is the doors of the permanent that copies it (designations are the
/// permanent's, not the copiable values'): `v` with the face its facts word
/// names, the left half alone 1, the right alone 2, both 0, neither 3.
#[inline]
fn door_face(prog: &dyn Program, facts: &Facts<'_>, si: usize, v: u32) -> u32 {
    use gx_state::facts::{self as reg, DOOR_0, DOOR_1};
    // Engine point (CR 709.5c): the shown half ignores the doors.
    if !prog.has_rooms()
        || prog.layout(copy_val::card(v)) != layout::ROOM
        || gx_state::mutant::on("room-copy-shows-no-door")
    {
        return v;
    }
    let w = facts.slot_facts.get(si).copied().unwrap_or(0);
    let face = match (reg::get(w, DOOR_0) != 0, reg::get(w, DOOR_1) != 0) {
        (false, false) => 3,
        (true, true) => 0,
        (true, false) => 1,
        (false, true) => 2,
    };
    copy_val::pack(copy_val::card(v), face, copy_val::patch(v))
}

/// The face a copy value names: a face row, or a face-down profile.
pub fn face_of(prog: &dyn Program, v: u32) -> Face {
    let face = copy_val::face(v);
    if face & copy_val::PROFILE != 0 {
        prog.face_down(face & !copy_val::PROFILE)
    } else {
        prog.face(copy_val::card(v), face)
    }
}

/// The face a copy value names with its copy-exception patch chain applied (CR 707.9b).
pub fn face_of_patched(prog: &dyn Program, patches: &[Patch], v: u32) -> Face {
    let mut f = face_of(prog, v);
    if copy_val::patch(v) != 0 {
        apply_patch_face(prog, patches, v, &mut f, None);
    }
    f
}

/// Whether an object with the values `f` has every creature type: it has changeling (CR 702.73a) and is a
/// creature or kindred, for no other object has a creature type (CR 205.3d).
pub fn every_creature_type(f: &Face) -> bool {
    use gx_prog::subtype_kinds::ty::{CREATURE, KINDRED};
    f.keywords & super::kw::CHANGELING != 0 && f.types & (CREATURE | KINDRED) != 0
}

/// The face a copy value names with its copy exceptions applied, and its subtypes with the
/// exceptions' (CR 707.9b, 707.9d): what a permanent entering as that copy has (CR 614.12).
pub fn values_patched(
    prog: &dyn Program,
    patches: &[Patch],
    v: u32,
) -> (Face, [u16; OBJECT_SUBTYPE_CELLS]) {
    let mut f = face_of(prog, v);
    let mut x = ChEntry::ZERO;
    if copy_val::face(v) & copy_val::PROFILE == 0 {
        x.subtypes = object_subtypes(prog.subtypes(copy_val::card(v), copy_val::face(v)));
    }
    if copy_val::patch(v) != 0 {
        apply_patch_face(prog, patches, v, &mut f, Some(&mut x));
    }
    (f, x.subtypes)
}

/// Sublayer 1a: `x`'s copiable values become `v` (CR 707.2, 613.2a); its
/// zone, status, controller and owner stay. A face-down member keeps its
/// profile, which 1b applies after 1a (708.10): it is the copy once turned
/// face up.
pub(super) fn apply(
    prog: &dyn Program,
    facts: &Facts<'_>,
    (si, x): (Option<usize>, &mut ChEntry),
    regs: [i16; 3],
) {
    let mut v = copy_val::from_regs(regs);
    if let Some(si) = si {
        v = door_face(prog, facts, si, v);
        if let Some(slot) = facts.slots.get(si) {
            set_copied(
                x,
                if two_faced(prog, facts.patches, slot) {
                    COPIED_TWO_FACES
                } else {
                    COPIED_ONE_FACE
                },
            );
        }
    }
    let mut s = sig_of(x);
    // CR 110.5b, 710.2: which half of a flip card it shows is its own status.
    if prog.layout(copy_val::card(v)) == layout::FLIP
        // Engine point (CR 710.2): wrong, a flipped permanent shows the upper half of what it copies.
        && !gx_state::mutant::on("flipped-copy-shows-upper-half")
    {
        let flipped = field(s, sig::STATUS, 16) as u16 & status::FLIPPED != 0;
        v = copy_val::pack(copy_val::card(v), u8::from(flipped), copy_val::patch(v));
    }
    if field(s, sig::STATUS, 16) as u16 & status::FACE_DOWN != 0
        && !gx_state::mutant::on("face-down-copy-shows-copied-values")
    {
        return;
    }
    let mut f = face_of(prog, v);
    x.subtypes = [0; OBJECT_SUBTYPE_CELLS];
    x.flags &= !super::ch_flag::SUBTYPES;
    if copy_val::more_than_a_face(v) {
        shown(prog, facts.patches, v, &mut f, x);
    }
    set_field(&mut s, sig::TYPES, 16, f.types as u64);
    set_field(&mut s, sig::SUPER, 8, f.supertypes as u64);
    set_field(&mut s, sig::COLOURS, 8, colour_byte(f.colours as u64));
    set_field(&mut s, sig::KEYWORDS, 48, f.keywords);
    x.signature = s.to_le_bytes();
    // The protection quality is a copiable value with its keyword (CR
    // 707.2, 702.16a; AUDIT-w5 W5-12): the copied face's, as layer 0 seeds it.
    x.protection = if f.keywords & super::kw::PROTECTION != 0 {
        f.protection
    } else {
        0
    };
    // CR 702.73a, 707.2: changeling CDA follows the copied face's keywords.
    if every_creature_type(&f) {
        x.flags |= super::ch_flag::ALL_CREATURE_TYPES;
    } else {
        x.flags &= !super::ch_flag::ALL_CREATURE_TYPES;
    }
    x.name = f.name;
    x.power = f.power;
    x.toughness = f.toughness;
    x.mana_value = f.mana_value;
    // Engine point (CR 202.3b): wrong, a permanent that copies a back face has its front's.
    if gx_state::mutant::on("copied-back-face-keeps-front-cost") {
        x.mana_value = own_mana_value(prog, facts.patches, v);
    }
    x.copy = v;
}

/// Whether some `ce` entry is a layer-1a copy effect (CR 613.2a): the
/// header bit `ce`'s build writes, so a game with none reads one u16.
pub fn copies(ce_orders: &[u8]) -> bool {
    crate::ce::special(ce_orders) & crate::ce::head::special::COPY != 0
}

/// Whether some `ce` entry rewrites what abilities a permanent has: a layer-1a
/// copy effect or one that removes all abilities (CR 613.1a, 613.1f). Two bits
/// of `ce`'s header, so a game with neither reads one u16.
pub fn rewrites_abilities(ce_orders: &[u8]) -> bool {
    use crate::ce::head::special;
    crate::ce::special(ce_orders) & (special::COPY | special::REMOVE_ALL) != 0
}

/// The copy value `chars` holds for slot `si`.
pub(super) fn copy_value(chars: &[u8], si: usize) -> u32 {
    let at = ChEntry::SIZE * si + core::mem::offset_of!(ChEntry, copy);
    chars
        .get(at..at + 4)
        .and_then(|b| <[u8; 4]>::try_from(b).ok())
        .map_or(0, u32::from_le_bytes)
}

/// The card and face whose activated and triggered abilities the object in
/// slot `si` has: none face down (CR 708.2a); the copiable values `chars`
/// computed, when a copy effect exists (`copies`, CR 707.2, 613.2a; a
/// face-down copy keeps its profile, 708.10); else the slot's own card and
/// up face, a transformed or flipped one's included (712.6d, 710.1a).
/// `chars` is `derived`'s current `chars` region.
#[inline]
pub fn ability_face(
    prog: &dyn Program,
    copies: bool,
    slot: &Slot,
    chars: &[u8],
    si: usize,
) -> Option<(u16, u8)> {
    if !copies {
        return (slot.status & status::FACE_DOWN == 0 && slot.face & copy_val::PROFILE == 0)
            .then(|| (slot.card, printed_face(prog, slot.card, slot.face)));
    }
    let v = copy_value(chars, si);
    let face = copy_val::face(v);
    (face & copy_val::PROFILE == 0).then(|| {
        let card = copy_val::card(v);
        (card, printed_face(prog, card, face))
    })
}

/// The face whose abilities an object showing face `face` of `card` has: a
/// prototyped permanent shows the prototype (face 1), but only its power,
/// toughness, mana cost and colour are the prototype's; its abilities are
/// the printed face's (CR 719.5, 719.3b). A bestowed Aura (face 1 of a card
/// with bestow) has the card's abilities too (CR 702.103b changes only its
/// types and gives it enchant creature), and so has a mutating creature spell (702.140a). Every other face is its own. Cost:
/// a test of `face` for the printed face, a layout read otherwise.
pub fn printed_face(prog: &dyn Program, card: u16, face: u8) -> u8 {
    if face != 1 {
        return face;
    }
    let l = prog.layout(card);
    u8::from(l != layout::PROTOTYPE && !layout::own_cost(l))
}
