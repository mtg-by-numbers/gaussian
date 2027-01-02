//! `gx-view::chars`: CR 613 characteristics and signatures, one entry per slot (D9).
//!
//! Design: [06-layers.md](../../../docs/hld/06-layers.md) ("The walk over
//! R", "Started is per effect"); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).
//!
//! A refresh walks the re-derive set R through the layers in order (613.1,
//! 613.4), layer-major: every entry of a layer, in `ce`'s walk order (CDAs
//! first, 613.3; then timestamp, 613.7), is applied to its members in R.
//! R is the slots whose dirty facets meet [`SLOT_INPUTS`]. It is every slot
//! (the full-R fallback) on a first build, when `ce`'s entry set changed,
//! and when a dirty slot is the source of an entry that reaches other
//! objects. While an entry that removes abilities is live it is every slot an
//! entry can reach, sources included (they must be walked for 613.6; 06 "A
//! live removal of abilities"). An effect that started in an earlier layer keeps
//! applying to the same objects even if its ability is gone (613.6, one
//! started bit per effect id); a static whose ability is gone before its
//! first layer is dormant.
//!
//! Layer 1a is built (the leading copy run, `chars/copy.rs`). Not built: layers 1b
//! and 3, player and rules effects, and 613.8
//! dependencies beyond layers 2, 4, 6 and 7 ([`dep`]); a pull with an entry in one
//! of them reports [`DeriveError::NotBuilt`]. Text maps are not built either; a
//! face's subtypes are the program's ([`subtypes`]), and an entry holds its own
//! only after a layer-4 change. The `chars` spill pool holds layer 6's granted
//! trigger routines ([`granted`]) and nothing else. Nothing allocates.
//!
//! Keyword bits (02 "Keyword bits"): layer 0 takes the face's printed
//! keywords, layer 6 adds and removes them (`AddKeywords`, `RemoveKeywords`,
//! and `RemoveAll`, which also sets `LOST_ALL`), and keyword counters
//! (CR 122.1b) add theirs at their timestamps within layer 6.

use crate::ce::part::{Op, Part, layer};
use crate::ce::{self, flag};
use crate::derive::{
    self, Buffer, DeriveError, Facts, Program, Pull, Refresh, Source, View, ViewId, Work, seat_bit,
};
use gx_state::event::chars_field as cf;
use gx_state::event::facet::{self, FacetSet};
use gx_state::store::d06_layers::{CeEntry, ChEntry};

/// This view's id in derive's dependency order (D4).
pub const ID: ViewId = ViewId::Chars;

/// Store facets `chars` reads per slot: 06's `CHAR_INPUTS` and the status
/// facets its signature copies (`CONTROL_SINCE` owns `status::SICK`, F2).
pub const SLOT_INPUTS: FacetSet = facet::ZONE
    | facet::INCARNATION
    | facet::CHARS_BASE
    | facet::COUNTERS
    | facet::TIMESTAMP
    | facet::ATTACH
    | facet::CONTROLLER
    | facet::OWNER
    | facet::DESIGNATION
    | facet::CE
    | facet::TAPPED
    | facet::PHASING
    | facet::FACE_DOWN
    | facet::COMBAT
    | facet::CONTROL_SINCE
    | facet::STACK
    | facet::PILE
    | facet::STICKERS;

// gx-state sets the slot's `chars` dirty-summary bit from exactly these facets
// (03 "Incremental behaviour"); keep the two in step at compile time, as
// `OWED_READS` is kept against the specs' slot inputs.
const _: () = assert!(SLOT_INPUTS == gx_state::event::emit::CHARS_READS);

/// Header-level store facets `chars` reads: `SEAT_STATUS` (13-seat-header
/// `left` mask; CR 800.4a, 800.4b: layer-2 control effects ignore a departed
/// seat). Invalidates `chars` on departure/rollback without holding per-seat
/// dirty bits back from `sba_cand`.
pub const HEADER_INPUTS: FacetSet = facet::SEAT_STATUS;

/// Engine point (CR 800.4b): wrong, a control effect for a departed seat
/// gives it control, in layer 2 and in the control follow alike.
pub fn departed_control_applied() -> bool {
    gx_state::mutant::on("departed-seat-control-applied")
}

/// Most slots of R the walk lists once; a larger R is read from its set.
const RLIST: usize = 16;

/// Slot-set words the walk holds on its stack for one entry's members: the
/// eight-seat store's S (D17), the largest layout.
const MAX_WORDS: usize = gx_state::store::n8::SET_WORDS;

mod abilities;
/// `ChEntry.flags` bits (06-ch-entry.toml).
pub mod ch_flag;

// ---------------------------------------------------------------- signature

/// Signature field bit positions, in 02-signature.toml's field order.
pub mod sig;

pub mod adopt;
mod apply;
mod attacked;
pub use attacked::Fight;
pub(crate) mod base;
pub use base::whole_mana_value;
mod cda;
pub mod chosen;
mod cmdr;
mod codec;
pub mod colour;
mod commit;
mod copy;
pub mod count;
mod dep;
pub mod devotion;
pub mod last_attack;
pub mod pairs;
pub mod party;
pub use copy::{
    COPIED_ONE_FACE, COPIED_TWO_FACES, ability_face, copied, copies, every_creature_type,
    face_mark_of, face_of, face_of_patched, is_back_face_up, is_transformed, marked_frontless,
    marked_same_faces, marked_single_faced, own_mana_value, printed_face, rewrites_abilities,
    same_faces_token, single_faced_token, two_faced, values_patched,
};
pub(crate) use copy::{SETS_COLOUR, SETS_CREATURE_TYPES, SETS_SIZE, defines, defines_below};
pub use dep::{MAX_GROUPS, depends, pick};
pub(crate) use dep::{
    filters_by_controller as dep_filters_by_controller, reads_colours as dep_reads_colours,
    reads_control_source as dep_reads_control_source, reads_keywords as dep_reads_keywords,
    reads_pt as dep_reads_pt, reads_types as dep_reads_types, writes_colours as dep_writes_colours,
    writes_keywords as dep_writes_keywords, writes_pt as dep_writes_pt,
    writes_types as dep_writes_types,
};
#[cfg(debug_assertions)]
#[doc(hidden)]
pub use dep::{refmode, trial_count};
pub use pile_faces::{
    AbilityFaces, ability_faces, field_faces, lower_ability_faces, lower_faces, value_faces,
};
mod keyword;
mod level;
pub use level::{casting_active, cda_active, level_of, record_active, repl_active, rules_active};
mod granted;
pub use granted::{
    Kept, hexproofs as granted_hexproofs, high_water as granted_high_water,
    keywords_of::Found as KeywordsFound, landwalks as granted_landwalks, landwalks_now,
    protections as granted_protections, protections_chosen as granted_protections_chosen,
    routines as granted_routines,
};
mod members;
use members::{counter_pt_pass, seed_walk};
#[cfg(debug_assertions)]
#[doc(hidden)]
pub use {granted::pool_writes, granted::records_read, members::words_visited};
mod patch;
mod pile_faces;
mod protect;
pub(crate) use protect::removes;
pub use protect::{
    Given as ProtectionsGiven, face_entry, is_theirs, protected_by_value, protected_from,
    protected_from_player, value_entry,
};
mod rules;
pub use rules::{
    attack_player, block_reqs, cant_activate, cant_activate_of, cant_untap, combat_damage,
    ignore_defender, toughness_damage,
};
pub(crate) mod scope;
pub mod shared;
#[cfg(debug_assertions)]
#[doc(hidden)]
pub use scope::count::count_passes;
pub use scope::entered;
pub(crate) mod seed;
pub use seed::{WIDE, board_reads_hand_or_stack, board_reads_zone, hand_stack_writes};
mod subtype;
mod trace;
pub mod values;
mod walk_made;

use apply::apply;
pub use cmdr::{commander_of, is_commander};
use codec::put_entry;
pub use codec::{
    SbaFields, ViewFields, controller_at, entry_at, flags_at, grants_at, sba_fields, sig_at,
    view_fields,
};
pub use colour::colour_byte;
use commit::commit;
use keyword::keyword_counters_pass;
pub use keyword::{
    HEXPROOF_ARG, HEXPROOF_COLOUR_COUNTS, HEXPROOF_COLOURLESS, HEXPROOF_MONOCOLOURED,
    HEXPROOF_MULTICOLOURED, HEXPROOF_TYPE_ARG, LANDWALK_ARG, LANDWALK_BASIC_MASK,
    LANDWALK_VARIANT_SHIFT, PROTECTION_ARG, PROTECTION_CHOSEN, PROTECTION_EVERYTHING,
    PROTECTION_FILTERED, PROTECTION_ID_ARG, TOXIC_ARG, WARD_ARG, WARD_LIFE, granted_filter_id,
    granted_hexproof, granted_landwalk_byte, has, kw, landwalk_variant, protection, with_keywords,
};
use patch::{diff, patch_status};
pub use scope::controller_has;
use seed::seed;
use sig::{field, of as sig_of, set_field};
pub use subtype::{
    candidate, candidate_here, creature_types_of, face_family, families, fill_counters, fill_face,
    fill_facts, fill_family, fill_host_entry, fill_host_of, fill_printed, fill_worn,
    fill_worn_walk, filter_subtypes, has_subtype, is_basic_land_set, keeps_abilities,
    lacks_subtype, of as subtypes, paid_options, worn_now,
};
pub use trace::{
    L6Step, Would, as_spell, base_size, face_down_given, face_up, has_layer6, layer6_trace,
};

// ---------------------------------------------------------------- read

/// Layer-0 characteristics of a single component `comp` of the merged or melded permanent at slot
/// `si`, keeping its battlefield zone and controller while reading `comp`'s own card, owner, and
/// token/card status (CR 603.10a, 731.3, 713.8).
#[cold]
#[inline(never)]
pub fn pile_component(
    f: &Facts<'_>,
    prog: &dyn Program,
    si: usize,
    comp: u32,
    ctl: u8,
) -> Option<ChEntry> {
    use gx_state::event::emit::pile;
    let raw = f.slots.get(si)?;
    let mut slot = *raw;
    let card = pile::comp_card(comp);
    let is_token = pile::comp_flags(comp) & pile::COMP_TOKEN != 0;
    slot.card = card;
    slot.face = 0;
    slot.base = crate::ce::part::copy_val::pack(card, 0, 0);
    slot.pile = 0;
    slot.set_owner(pile::comp_owner(comp));
    slot.set_controller(ctl);
    slot.ctl_base = 0;
    slot.status &= !(gx_state::zone::status::TOKEN | gx_state::zone::status::FACE_DOWN);
    if is_token {
        slot.status |= gx_state::zone::status::TOKEN;
    }
    let mut e = ChEntry::ZERO;
    base::write_base_slot(f, prog, si, &slot, false, &mut e);
    Some(e)
}

/// Slot `slot`'s current entry (pull first). `trig_index`, `repl_index` and
/// `sba_cand`'s object checks read through this and the helpers below.
#[inline]
pub fn get(v: &View<'_>, slot: usize) -> Option<ChEntry> {
    (slot < v.s).then(|| entry_at(v.chars, slot))
}

/// [`get`] for a loop over the slots that tests a filter: with `named`, the
/// filter names the battlefield ([`Filter::only_zone`]), `None` for an entry
/// without that bit in its signature, which the filter does not pass (CR 400.1).
/// One byte read: most cards of a game are in a library.
///
/// [`Filter::only_zone`]: gx_prog::filter::Filter::only_zone
#[inline]
pub fn get_named(v: &View<'_>, named: bool, slot: usize) -> Option<ChEntry> {
    let at = ChEntry::SIZE * slot + sig::ZONE as usize / 8;
    let here = || v.chars.get(at).copied().unwrap_or(0) & ce::part::zone_bit::BATTLEFIELD != 0;
    (!named || here()).then(|| get(v, slot)).flatten()
}

/// `e` as it was on the battlefield: its signature's zone byte and its
/// "on the battlefield" status bit (14) set. A count of what was attached to a source that is gone reads
/// an object that has left since as it last stood (CR 608.2h).
pub fn as_on_battlefield(mut e: ChEntry) -> ChEntry {
    let mut s = sig_of(&e);
    set_field(
        &mut s,
        sig::ZONE,
        8,
        u64::from(ce::part::zone_bit::BATTLEFIELD),
    );
    let st = field(s, sig::STATUS, 16) | 1 << 14;
    set_field(&mut s, sig::STATUS, 16, st);
    e.signature = s.to_le_bytes();
    e
}

/// The zone byte (one-hot zone bits, 02-signature) of slot `slot` in `chars`
/// (`0` for a slot never built).
#[inline]
pub(crate) fn zone_of(chars: &[u8], slot: usize) -> u8 {
    codec::zone_at(chars, slot)
}

/// The entry a 56-byte copy holds (an LKI record's `chars_copy`, D17).
pub fn from_bytes(b: &[u8]) -> ChEntry {
    entry_at(b, 0)
}

/// `e` as an object the player `seat` controls (CR 108.4).
pub fn controlled_by(e: &mut ChEntry, seat: u8) {
    e.set_controller(seat);
    let mut s = sig_of(e);
    set_field(&mut s, sig::CTL, 8, 1 << (seat & 7));
    e.signature = s.to_le_bytes();
}

/// The entry of an object of which no more is known than these (CR 608.2h): its `copy` word, the
/// type bits, the colours, the controller and whether it was a spell, else a permanent. Every other
/// field is zero.
pub fn remembered(copy: u32, types: u16, colours: u8, controller: u8, spell: bool) -> ChEntry {
    let mut e = from_bytes(&[0; ChEntry::SIZE]);
    let mut s = 0;
    set_field(&mut s, sig::TYPES, 16, u64::from(types));
    set_field(&mut s, sig::COLOURS, 8, u64::from(colours));
    set_field(&mut s, sig::CTL, 8, 1 << (controller & 7));
    let zone = if spell {
        ce::part::zone_bit::STACK
    } else {
        ce::part::zone_bit::BATTLEFIELD
    };
    set_field(&mut s, sig::ZONE, 8, u64::from(zone));
    e.signature = s.to_le_bytes();
    e.copy = copy;
    e.bits_controller = controller;
    e
}

/// Whether `e` is the entry of an object on the stack.
pub fn was_spell(e: &ChEntry) -> bool {
    field(sig_of(e), sig::ZONE, 8) as u8 == ce::part::zone_bit::STACK
}

/// Card type bit of a creature (02-signature bit order).
const CREATURE: u16 = 1 << 3;

/// Toughness after layer 7 (CR 613.4; 704.5f, 704.5g read it); 0 for no
/// value (CR 208.5), as for a noncreature object (CR 208.3).
#[inline]
pub fn toughness(v: &View<'_>, slot: usize) -> Option<i16> {
    codec::size_at(v, slot, true)
}

/// Power after layer 7; 0 for no value (CR 208.5, 208.3).
#[inline]
pub fn power(v: &View<'_>, slot: usize) -> Option<i16> {
    codec::size_at(v, slot, false)
}

/// The power (or, with `tough`, the toughness) entry `e` has: 0 for a noncreature on the
/// battlefield, which has none; elsewhere the one printed on it (CR 208.3). `e` may be a
/// live entry or a held copy, which keeps the types and the zone the object last had.
#[inline]
pub fn size_of(e: &ChEntry, tough: bool) -> i16 {
    const ON_BATTLEFIELD: u16 = 1 << 14;
    // Engine point (CR 208.3): the size is read whatever the types.
    if types(e) & CREATURE == 0
        && status(e) & ON_BATTLEFIELD != 0
        && !gx_state::mutant::on("noncreature-size-read")
    {
        return 0;
    }
    if tough { e.toughness } else { e.power }
}

/// Card types after layer 4 (02-signature bit order).
#[inline]
pub fn types(e: &ChEntry) -> u16 {
    field(sig_of(e), sig::TYPES, 16) as u16
}

/// Signature status bits (02-signature `status`: bit 13 card, bit 14 permanent).
#[inline]
pub fn status(e: &ChEntry) -> u16 {
    field(sig_of(e), sig::STATUS, 16) as u16
}

/// Colours after layer 5.
#[inline]
pub fn colours(e: &ChEntry) -> u8 {
    field(sig_of(e), sig::COLOURS, 8) as u8
}

/// Keywords after layer 6 (48 bits).
#[inline]
pub fn keywords(e: &ChEntry) -> u64 {
    field(sig_of(e), sig::KEYWORDS, 48)
}

/// The (epoch, `gen`) pair a reader keeps to tell whether a slot changed (06 "Data").
#[inline]
pub fn version(v: &View<'_>, slot: usize) -> (u32, u16) {
    (
        v.view_generation(derive::CHARS_EPOCH),
        codec::gen_at(v, slot),
    )
}

/// Pulls `chars` current (and `ce` before it).
#[inline]
pub fn pull<G, D, P, W>(g: &G, d: &mut D, p: &P, w: &mut W) -> Result<Pull, DeriveError>
where
    G: Source + ?Sized,
    D: Buffer + ?Sized,
    P: Program,
    W: Work + ?Sized,
{
    derive::pull(g, d, p, w, ID)
}

// ---------------------------------------------------------------- walk

/// Who controls effect `e` (the record's controller, or the source's chars controller).
fn effect_controller(f: &Facts<'_>, walk: &[ChEntry], e: &CeEntry) -> u8 {
    controller_of(f, e, |s| walk.get(s).map_or(0, |w| w.controller()))
}

/// [`effect_controller`] where `of` says who controls the object in a slot.
#[inline]
fn controller_of(f: &Facts<'_>, e: &CeEntry, of: impl FnOnce(usize) -> u8) -> u8 {
    // Engine point (CR 109.5): wrong, "you" of a resolved effect is its source's controller now.
    if e.record != ce::NO_RECORD && !gx_state::mutant::on("live-effect-follows-its-source") {
        return f.ce.get(e.record as usize).map_or(0, |r| r.controller());
    }
    of(e.src as u16 as usize)
}

struct Walk<'w, 'f> {
    f: &'w Facts<'f>,
    prog: &'w dyn Program,
    walk: &'w mut [ChEntry],
    chars: &'w [u8],
    started: &'w mut [u32],
    sets: &'w mut [u32],
    /// Slot-set words below `derived`'s slot high-water mark
    /// (`stride.min(high().div_ceil(32))`), bounding every member scan.
    words: usize,
    /// Full `S/32` stride of fixed sets in `sets` and locked sets in `f.locked`.
    stride: usize,
    /// Effect ids holding a fixed member set, by set index - 1.
    fixed: [u16; 63],
    nfixed: usize,
    /// The names stickers made in this walk ([`ce::sticker::name`]).
    names: Option<ce::sticker::Made>,
    /// Whether any static's scope carries a program filter, read once per
    /// walk (06 "Static scopes").
    pfs: bool,
    /// Effects whose multi-part condition failed at its first layer, so no
    /// later part applies (CR 611.3a, 613.6).
    declined: [u16; 16],
    ndeclined: usize,
    /// Layer-6 grant records this walk makes, in walk order (06 "Granted
    /// abilities"): word 0 is the count. A full table is a counted capacity
    /// stall.
    grants: &'w mut [u32],
    made: walk_made::Buf<'w>,
    /// The last source whose chosen marks a program filter read, and its
    /// marks: the links pool does not change during a walk, so one lookup per
    /// source serves every slot its scope tests (CR 607.2).
    chosen_memo: core::cell::Cell<Option<(u32, chosen::Marks)>>,
    /// The last plain count of layer 7, for every seat ([`scope::count::BySeat`]).
    count_memo: core::cell::Cell<Option<scope::count::BySeat>>,
    /// Each seat's last count of layer 7 with a subtype.
    subtype_memo: [core::cell::Cell<scope::count::OfSubtype>; 8],
    /// The battlefield segment's slots as a set, built once per walk: the
    /// only slots a filtered scope can reach (CR 611.3a).
    bf: [u32; MAX_WORDS],
    /// Whether R holds no battlefield slot: then no filtered scope has a member.
    off_field: bool,
    /// Whether a member of R may have a keyword counter (CR 122.1b): until a
    /// pass over R finds none (`keyword_counters`).
    keyword_cells: bool,
    /// What a trace reads off the walk ([`layer6_trace`], [`base_size`]).
    /// `None` on every refresh path.
    visit: Option<trace::Visit<'w>>,
}

/// The members an effect keeps from its first part on (CR 613.6).
#[derive(Clone, Copy)]
enum Fixed {
    /// A member set, by index in `Walk::sets`.
    Set(usize),
    /// One object.
    Object(usize),
}

impl Walk<'_, '_> {
    /// After layer 7b, tells a [`base_size`] trace the size its slot has, and keeps every size a
    /// filter may ask for (CR 208.4b).
    #[inline]
    fn note_base_after(&mut self, l: u8) -> Result<(), DeriveError> {
        if l != layer::L7B {
            return Ok(());
        }
        if self.prog.rare() & gx_prog::rare::BASE_SIZE != 0 {
            let set = self.sets.get(..self.words).unwrap_or(&[]);
            granted::note_sizes(self.grants, self.prog, self.walk, set)?;
        }
        if let Some(trace::Visit::Base(target, out)) = self.visit.as_mut() {
            trace::note_base(self.walk, *target, out);
        }
        Ok(())
    }

    /// Entry of slot `si`: walked if in R, else committed `chars`.
    #[inline]
    pub(super) fn entry(&self, si: usize) -> Option<ChEntry> {
        if derive::has(self.sets.get(..self.words).unwrap_or(&[]), si) {
            self.walk.get(si).copied()
        } else {
            (si < self.walk.len()).then(|| entry_at(self.chars, si))
        }
    }

    #[inline]
    pub(super) fn entries(&self) -> scope::entries::Entries<'_> {
        let r = self.sets.get(..self.words).unwrap_or(&[]);
        scope::entries::Entries::Walk(self.walk, self.chars, r, self.grants)
    }

    /// The members of `e`'s effect, once it has started (CR 613.6); `None` before, and for an
    /// effect whose scope is read anew.
    fn fixed(&self, e: &CeEntry) -> Option<Fixed> {
        if !derive::has(self.started, e.effect as usize) {
            return None;
        }
        let sets = self.fixed.get(..self.nfixed)?;
        match sets.iter().position(|&x| x == e.effect) {
            Some(i) => Some(Fixed::Set(i + 1)),
            None => self.own_object(e).map(Fixed::Object),
        }
    }

    /// The set of member set `k`, below the walk's words.
    fn fixed_words(&self, k: usize) -> Option<&[u32]> {
        self.sets.get(k * self.stride..k * self.stride + self.words)
    }

    /// Whether `o` is a member of `fixed`.
    pub(super) fn fixed_has(&self, fixed: Fixed, o: usize) -> bool {
        match fixed {
            Fixed::Set(k) => self.fixed_words(k).is_some_and(|s| derive::has(s, o)),
            Fixed::Object(own) => own == o,
        }
    }

    /// The one object an ability granted to it reaches by all its parts (CR 113.10a): such an
    /// effect needs no member set, however many objects have the ability.
    fn own_object(&self, e: &CeEntry) -> Option<usize> {
        let granted = flag::GRANTED | flag::MULTI;
        if e.flags & granted != granted || e.scope != gx_state::event::emit::ce_scope::NONE {
            return None;
        }
        let gs = self.prog.granted_static(e.routine)?;
        let own =
            |j| ce::part_of(self.prog, e.routine, j).is_none_or(|p| p.filter.self_only || p.cda);
        (0..gs.parts)
            .all(own)
            .then(|| self.f.resolve(e.src))
            .flatten()
    }

    /// Keeps `mem`, the members of `e` as its first part applies, for its later parts (CR 613.6).
    /// An effect that reaches its own object alone is remembered by the entry; one whose object is
    /// no member at its first part keeps its empty set.
    fn keep_members(&mut self, e: &CeEntry, mem: &[u32]) -> Result<(), DeriveError> {
        let named =
            |o| self.fixed_words(0).is_some_and(|r| !derive::has(r, o)) || derive::has(mem, o);
        if self.own_object(e).is_some_and(named) {
            return Ok(());
        }
        if self.nfixed + usize::from(self.made.sets) >= self.fixed.len() {
            return Err(DeriveError::Capacity(ID));
        }
        let k = self.nfixed + 1;
        let dst = self
            .sets
            .get_mut(k * self.stride..k * self.stride + mem.len())
            .ok_or(DeriveError::Mismatch)?;
        dst.copy_from_slice(mem);
        if let Some(slot) = self.fixed.get_mut(self.nfixed) {
            *slot = e.effect;
        }
        self.nfixed += 1;
        Ok(())
    }

    /// The part `p` of a name sticker's entry `e` with the name its object has with it (CR 612.9).
    #[cold]
    #[inline(never)]
    fn stickered_name(&mut self, p: &Part, e: &CeEntry) -> Result<Part, DeriveError> {
        let of = self.f.resolve(e.src).and_then(|si| self.walk.get(si));
        let Some(now) = of.map(|x| x.name) else {
            return Ok(*p);
        };
        let name = ce::sticker::name((self.f, self.prog), &mut self.names, e.text_map, now)?;
        Ok(Part {
            arg: name.into(),
            ..*p
        })
    }

    /// Applies `e` to its members in R. More than 63 started multi-part
    /// effects is a capacity stall (06 "Cost and allocation", F7).
    fn apply_entry(&mut self, e: &CeEntry, mem_buf: &mut [u32]) -> Result<(), DeriveError> {
        let Some(mut p) = self.part_reaching(e).filter(|_| !apply::effect_dropped(e)) else {
            return Ok(());
        };
        // CR 122.1j: the hone effect is +1/+0 per counter; the build carries
        // the count in `value` and the part reads it as its first register.
        let hone = e.routine == ce::BUILTIN_HONE_ROUTINE;
        p.from_regs |= hone;
        if !self.live(e) {
            self.note_declined(e)?;
            return Ok(());
        }
        let started = derive::has(self.started, e.effect as usize);
        let fixed = self.fixed(e);
        // CR 611.2c: locked-scope records (`e.scope != NONE`) already keep
        // immutable members in `e.scope` or `f.locked`; only dynamic-scope
        // multi-part effects need per-walk fixed-member storage (CR 613.6).
        let record_new = !started
            && e.flags & flag::MULTI != 0
            && e.scope == gx_state::event::emit::ce_scope::NONE;
        let w = self.words;
        let mem = mem_buf.get_mut(..w).ok_or(DeriveError::Mismatch)?;
        mem.fill(0);
        self.members(e, &p, fixed, mem);
        if record_new {
            self.keep_members(e, mem)?;
        }
        // One branch per entry, not per member: the trace reports a layer-6
        // entry once, with the member set the walk fixed for it (613.6).
        if e.layer == layer::L6
            && let Some(trace::Visit::Layer6(target, visit)) = self.visit.as_mut()
        {
            visit(L6Step::new(&p, derive::has(mem, *target), (e.src, e.ts)));
        }
        let ctl = effect_controller(self.f, self.walk, e);
        if p.op.is_pt_count() || p.op.is_of_set() {
            match p.op {
                Op::GrantActivatedOf => self.grant_of_set(&p, mem, ctl, e)?,
                Op::GrantKeywordsOf => self.grant_keywords_of(&p, mem, ctl, e)?,
                _ => self.apply_mod_pt_count(&p, mem, ctl, e),
            }
            derive::put(self.started, e.effect as usize, true);
            return Ok(());
        }
        let regs = if hone {
            Some([
                if gx_state::mutant::on("hone-count-forced-to-one") {
                    1
                } else {
                    e.value
                },
                0,
                0,
            ])
        } else {
            (e.record != ce::NO_RECORD)
                .then(|| self.f.ce.get(e.record as usize).map(|r| r.regs))
                .flatten()
        };
        // CR 113.10, 613.1f: layer 6's one grant op and its removal, decided
        // once per entry so a member loop over any other entry pays one test.
        // None is a removal (113.10b); the recording stays out of `apply`, so
        // the trial apply (`chars::dep`) never acts on it.
        // CR 607.2a, 607.2d, 613.1d-f, 613.4b: resolve linked/choice parts once.
        let Some((p, prot_marks)) = ce::linked::part_of(self.f, self.prog, e.src, &p)
            .and_then(|p| chosen::resolve_part(self.f, e.src, &p, ctl))
        else {
            derive::put(self.started, e.effect as usize, true);
            return Ok(());
        };
        let p = match (p.op, e.text_map) {
            (Op::SetName, 1..) => self.stickered_name(&p, e)?,
            _ => p,
        };
        let grants = granted::grant_for(self.prog, p.op, p.arg as u16, (e.src, e.ts));
        let prot =
            matches!(p.op, Op::AddKeywords | Op::RemoveKeywords) && p.arg & kw::PROTECTION != 0;
        let pr = prot.then(|| {
            let id = (p.op == Op::AddKeywords).then(|| keyword::granted_filter_id(p.arg));
            let kept = granted::Kept::of(self.prog, id.flatten(), e.src);
            let named = |m| {
                let seat = granted::seat_named(self.prog, id.flatten(), Some(m), ctl);
                (m, seat)
            };
            (p.op, p.arg, prot_marks.map(named), kept)
        });
        let named = granted::quality(p.op, p.arg);
        for o in derive::members(mem) {
            let Some(x) = self.walk.get_mut(o) else {
                continue;
            };
            let named = named.map(|q| (q, has(x, kw::HEXPROOF_FROM)));
            match (p.op, regs) {
                (Op::Copy, Some(r)) => copy::apply(self.prog, self.f, (Some(o), x), r),
                (Op::Copy, None) => {}
                (Op::SetTypes | Op::RemoveTypes, _) => {
                    apply(&p, x, (ctl, self.f.left), regs);
                    subtype::retain_fitting(self.prog, x, types(x));
                }
                (op, _) if subtype::is_op(op) => {
                    subtype::apply(self.prog, x, &subtype::with_regs(&p, regs))?;
                }
                _ => apply(&p, x, (ctl, self.f.left), regs),
            }
            granted::record(self.grants, o, grants, pr, named)?;
        }
        if grants.is_some() {
            self.on_grant_op(p.op, p.arg as u16, mem, e.ts)?;
        }
        derive::put(self.started, e.effect as usize, true);
        Ok(())
    }
}

/// Refreshes `chars` over R (06 "The walk over R"). Returns |R|.
pub(crate) fn refresh(r: &mut Refresh<'_, '_, '_>) -> Result<u32, DeriveError> {
    let n_entries = ce::count_raw(r.parts.ce_orders);
    let unbuilt = (0..n_entries).any(|i| !layer::built(ce::layer_at(r.parts.ce_entries, i)));
    if unbuilt {
        return Err(DeriveError::NotBuilt(ID));
    }
    // `CHANGED` is cleared only once the walk succeeds, so a failed walk
    // retries in full (F18).
    let changed = ce::changed(r.parts.ce_orders);
    let wide = r.full || ce::wide(r.parts.ce_orders);
    let reach = wide.then(|| seed::widen_wide(r));
    let seeded = seed(r, reach);
    let all = seeded.all;
    if r.full {
        // Rebuilt from zero: every entry may differ from what `sba_cand` read.
        r.parts.dr.set_all_chars_moved();
        for which in 0..gx_state::event::emit::OWED_VIEWS {
            r.parts.dr.set_all_owed(which);
        }
    }
    let s = r.parts.dr.s;
    let words = s / 32;
    if let Some(n) = r.work.grants.first_mut() {
        *n = 0;
    }
    let mut count = 0;
    for &si in seeded.patch.iter().take(seeded.patches) {
        patch_status(r, usize::from(si));
        count += 1;
    }
    let mut moved = r.full;
    // R empty: a status-only change, or an entry added with nothing to reach.
    if seeded.nonempty {
        // Does the pool hold a granted chain? A game with no grant reads this
        // one word and then touches neither the pool nor a slot's link (06
        // "Granted abilities").
        let pool = granted::high_water(r.parts.chars_spill) != 0;
        let keep_links = pool && !r.full;
        let hi = r.parts.dr.high();
        let r_words = words.min(hi.div_ceil(32));
        count += seed_walk(r, n_entries, r_words, hi);
        if n_entries != 0 {
            r.work.started.fill(0);
        }
        let list = seeded.list.get(..seeded.listed).unwrap_or(&[]);
        walk_layers(r, n_entries, words, r_words, list, None)?;
        if changed {
            ce::take_changed(r.parts.ce_orders, s);
        }
        // R's members are below `derived`'s mark (REVIEW F23).
        for k in 0..r_words {
            let word = r.work.sets.get(k).copied().unwrap_or(0);
            for si in derive::members(&[word]).map(|b| 32 * k + b) {
                moved |= commit(r, si, keep_links);
                if !all {
                    r.parts.dr.take_slot(si, r.take_slot);
                }
            }
        }
        moved |= granted::after_commit(r, pool)?;
    } else if changed {
        ce::take_changed(r.parts.ce_orders, s);
    }
    if all {
        // R was every slot: take over the `chars` dirty summary in one pass
        // (the set of slots `chars` has something to read in, 06
        // "Incremental behaviour").
        r.parts.dr.take_chars_slots(r.take_slot);
    }
    // Dependents stamp the output generation (derive::CHARS_OUT): bumped
    // only when some entry's chars field moved.
    if moved {
        r.parts.dr.bump_view(derive::CHARS_OUT);
    }
    Ok(count)
}

/// Small per-walk member buffer cap (up to 512 live slots, covering 2P and 4P
/// games) to avoid zeroing all `MAX_WORDS` (160 bytes) on every walk.
const SMALL_WORDS: usize = 16;

pub(super) fn walk_layers<'a>(
    r: &'a mut Refresh<'_, '_, '_>,
    n_entries: usize,
    stride: usize,
    r_words: usize,
    _rlist: &[u16],
    mut visit: Option<trace::Visit<'a>>,
) -> Result<(), DeriveError> {
    // No `ce` entries: only layer 6's keyword counters and layer 7c's P/T
    // counters can apply, without zeroing `Walk.fixed` or a member buffer.
    if n_entries == 0 {
        if r.prog.has_copy_abilities() {
            let set = r.work.sets.get(..r_words).unwrap_or(&[]);
            copy::give_abilities(
                r.facts,
                r.prog,
                (&*r.work.walk, set),
                r.work.grants,
                visit.as_mut(),
            )?;
        }
        if r.facts.any_part() {
            let set = r.work.sets.get(..r_words).unwrap_or(&[]);
            granted::components(
                (r.facts, r.prog),
                (&*r.work.walk, set),
                r.work.grants,
                visit.as_mut(),
            )?;
        }
        if let Some(trace::Visit::Base(target, out)) = visit {
            trace::note_base(r.work.walk, target, out);
        }
        let set = r.work.sets.get(..r_words).unwrap_or(&[]);
        if r.prog.rare() & gx_prog::rare::BASE_SIZE != 0 {
            granted::note_sizes(r.work.grants, r.prog, r.work.walk, set)?;
        }
        keyword_counters_pass(r.facts, r.work.walk, set, 0, u64::from(u32::MAX) + 1);
        counter_pt_pass(r.facts, r.work.walk, set);
        return Ok(());
    }
    let mut w = Walk {
        f: r.facts,
        prog: r.prog,
        walk: &mut *r.work.walk,
        chars: &*r.parts.chars,
        started: &mut *r.work.started,
        sets: &mut *r.work.sets,
        words: r_words,
        stride,
        fixed: [0; 63],
        nfixed: 0,
        names: None,
        pfs: r.prog.has_part_filters(),
        declined: [0; 16],
        ndeclined: 0,
        grants: &mut *r.work.grants,
        made: walk_made::Buf::new(&mut *r.work.walk_made),
        chosen_memo: core::cell::Cell::new(None),
        count_memo: core::cell::Cell::new(None),
        subtype_memo: [const { core::cell::Cell::new(None) }; 8],
        bf: [0; MAX_WORDS],
        off_field: false,
        keyword_cells: true,
        visit,
    };
    {
        let f = r.facts;
        let field = gx_state::zone::battlefield(f.n);
        for &si in gx_state::zone::segment(f.order, f.zones, f.index, field) {
            if usize::from(si) < 32 * r_words {
                derive::put(&mut w.bf, usize::from(si), true);
            }
        }
        let r = w.sets.get(..r_words).unwrap_or(&[]);
        w.off_field = r.iter().zip(&w.bf).all(|(a, b)| a & b == 0);
    }
    // CR 611.3a: a scope whose filter names the stack or a graveyard reaches R's
    // slots there, so R with no battlefield slot may still have a member.
    if w.off_field && w.pfs && names_a_zone(r.prog, r.parts.ce_entries, n_entries) {
        w.off_field = false;
    }
    let (o, e) = (&*r.parts.ce_orders, &*r.parts.ce_entries);
    if r_words <= SMALL_WORDS {
        let mut small = [0u32; SMALL_WORDS];
        walk_entries(&mut w, o, e, n_entries, &mut small)
    } else {
        let mut big = [0u32; MAX_WORDS];
        walk_entries(&mut w, o, e, n_entries, &mut big)
    }
}

/// Whether some static entry's program filter names a zone (CR 611.3a): its scope
/// is not the battlefield's alone.
fn names_a_zone(prog: &dyn Program, ents: &[u8], n: usize) -> bool {
    (0..n).any(|i| {
        let e = ce::entry_from_bytes(ents.get(CeEntry::SIZE * i..).unwrap_or(&[]));
        e.record == ce::NO_RECORD && scope::reaches_zones(prog.part_filter(e.routine, e.part))
    })
}

/// Sublayer 1a: applies the leading copy entries (CR 613.2a) and returns how
/// many there are. Engine point (CR 613.2a): they apply newest first.
fn copy_pass(
    w: &mut Walk<'_, '_>,
    ce_entries: &[u8],
    n_entries: usize,
    mem: &mut [u32],
) -> Result<usize, DeriveError> {
    let mut n = 0;
    while n < n_entries && ce::layer_at(ce_entries, n) == layer::L1A {
        n += 1;
    }
    let newest = gx_state::mutant::on("copy-latest-first");
    for k in 0..n {
        let at = CeEntry::SIZE * if newest { n - 1 - k } else { k };
        let e = ce::entry_from_bytes(ce_entries.get(at..).unwrap_or(&[]));
        w.apply_entry(&e, mem)?;
    }
    if w.prog.has_copy_abilities() {
        let set = w.sets.get(..w.words).unwrap_or(&[]);
        copy::give_abilities(w.f, w.prog, (w.walk, set), w.grants, w.visit.as_mut())?;
    }
    if w.f.any_part() {
        let set = w.sets.get(..w.words).unwrap_or(&[]);
        granted::components((w.f, w.prog), (w.walk, set), w.grants, w.visit.as_mut())?;
    }
    Ok(n)
}

fn walk_entries(
    w: &mut Walk<'_, '_>,
    ce_orders: &[u8],
    ce_entries: &[u8],
    n_entries: usize,
    mem: &mut [u32],
) -> Result<(), DeriveError> {
    // Entries are in walk order, layer first (`ce` sorts them), so each
    // layer's entries are one run and one sweep decodes each entry once.
    // Sublayer 1a (CR 613.2a): copy entries sort first, in timestamp order
    // (613.7); that pass stops at the first entry of a later layer.
    let mut next = copy_pass(w, ce_entries, n_entries, mem)?;
    let special = ce::special(ce_orders);
    let head_flags = ce::flags(ce_orders);
    let has_grants = walk_made::prep(w, head_flags, ce_entries, n_entries)?;
    let dep_mask = special & dep::MASK;
    let dep_layers = if dep_mask == 0 {
        0
    } else {
        dep::layers(dep_mask)
    } | (u16::from(head_flags & ce::head::KEYWORD_SCOPE != 0) << layer::L6);
    for l in layer::WALK {
        // Keyword counters are layer-6 effects at their own timestamps (CR
        // 613.1f, 613.7c): those older than an entry apply before it.
        let mut kw_from = 0u64;
        // Characteristic-defining abilities of layers 4, 5 and 7a go first
        // within their layer (CR 613.3).
        if matches!(l, layer::L4 | layer::L5 | layer::L7A) {
            cda::apply(w, l);
        }
        // CR 613.8a: layer dependency order when `ce` flags a pair, or at layer
        // 6 when a counter on R gives a keyword a scope reads (`dep::needs_counter_order`).
        if dep_layers != 0
            && dep_layers & (1u16 << l) != 0
            && (l != layer::L6
                || dep_mask & ce::head::special::ABILITY_REACHED != 0
                || dep::needs_counter_order(w, ce_entries, next, n_entries))
        {
            next = dep::order(w, l, ce_entries, (next, n_entries), &mut kw_from, mem)?;
        } else if w.made.needs_merge(l, has_grants) {
            walk_made::walk_layer(w, l, ce_entries, (&mut next, n_entries), &mut kw_from, mem)?;
        }
        while next < n_entries && ce::layer_at(ce_entries, next) <= l {
            let at = CeEntry::SIZE * next;
            let e = ce::entry_from_bytes(ce_entries.get(at..).unwrap_or(&[]));
            next += 1;
            // CDAs apply first whatever their timestamps (CR 613.3), so
            // only a non-CDA entry moves the counters' window (F14).
            if l == layer::L6 && e.flags & ce::flag::CDA == 0 {
                w.keyword_counters(kw_from, u64::from(e.ts));
                kw_from = kw_from.max(u64::from(e.ts));
            }
            w.apply_entry(&e, mem)?;
        }
        if l == layer::L6 {
            w.keyword_counters(kw_from, u64::from(u32::MAX) + 1);
        }
        w.note_base_after(l)?;
        if l == layer::L7C {
            w.counter_pt();
        }
    }
    // Rules effects, after the last layer (CR 613.11): the last sweep, over
    // the rule entries only, when the program has a rule.
    if w.made.needs_rules(w.prog.has_rules(), has_grants) {
        walk_made::walk_rules(w, ce_entries, &mut next, n_entries, mem)?;
        while next < n_entries {
            let at = CeEntry::SIZE * next;
            let e = ce::entry_from_bytes(ce_entries.get(at..).unwrap_or(&[]));
            next += 1;
            w.apply_entry(&e, mem)?;
        }
    }
    Ok(())
}
