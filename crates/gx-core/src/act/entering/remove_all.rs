//! Layer-6 `CeOp::RemoveAll` projection on entering and transforming permanents
//! (07 "Algorithms", CR 614.12, 613.1, 114.4, 701.27i, 712.6d).
//! Cost: [`check`] pulls `ViewId::Ce` and tests `ce::has_remove_all` first.

use gx_prog::filter::{self as pf, ALL_CREATURE_TYPES, Candidate, FilterCx, ObjectSubtypes};
use gx_prog::subtype_kinds::ty as sub_ty;
use gx_state::event::emit::{
    CREATE_COPY, CREATE_EXTRA, CREATE_TOKEN, ce_scope, enter_face, host_seat,
};
use gx_state::event::{EmitStore, Event, Regions};
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::store::d06_layers::CeEntry;
use gx_state::store::d13_multiplayer::SeatHeader;
use gx_state::store::{self, ObjRef};
use gx_state::zone::{self, Cause, status};
use gx_view::ce;
use gx_view::ce::part::{Op, Part, Program, Rel, copy_val, layer, zone_bit};
use gx_view::chars::{self, ch_flag, kw};
use gx_view::derive::{Buffer, PullCx, Source, View, ViewId};
use gx_view::emblem;

use crate::replace::ReplError;

use super::exceptions::Exceptions;

mod ordered;
mod project_own;
use project_own::{Own, due, entering_counters, flush_own};

/// What is asked of everything that reaches one entering permanent.
struct Cx<'a> {
    prog: &'a dyn Program,
    ch: &'a View<'a>,
    /// Its slot and its move.
    si: usize,
    ev: &'a Event,
    /// The seats that have left.
    left: u8,
    /// The rows of its own effects of the batch ([`super::changed`]), and the whole batch.
    added: &'a [Event],
    staged: &'a [Event],
    /// Whether the program has part filters at all.
    pfs: bool,
}

/// The entering permanent as far as the layers have made it, and what its effects fixed on the way.
#[derive(Clone)]
struct Made {
    ent: Prospective,
    multi: MultiTrack,
    own: Own,
    /// Whether an effect of another has taken all its abilities (CR 305.7, 613.1f).
    lost: bool,
}

/// A part as it meets what enters: whether it applies, its controller and its registers.
type Met = (Part, bool, u8, Option<[i16; 3]>);

/// Prospective battlefield characteristics of an entering permanent, face down
/// included (CR 614.12, 708.2a).
#[derive(Clone)]
struct Prospective {
    types: u16,
    subtypes: ObjectSubtypes,
    changeling: bool,
    ctl: u8,
    commander: bool,
    /// The facts word it keeps from its spell, or from its own other face.
    facts: u64,
    on_bf: bool,
    sig: u128,
    power: i16,
    toughness: i16,
    mana_value: u8,
    obj: u32,
    card: u16,
    face: u8,
    /// Its copiable values, exceptions included (`copy_val`).
    copy: u32,
    /// The counters it enters with by itself, which no row of the batch puts yet.
    with: super::grant::Counters,
    /// Whether its counters were asked for.
    counted: core::cell::Cell<bool>,
}

/// What enters, its slot and the batch it enters in, whose rows hold its counters.
type Entrant<'a> = (&'a Prospective, usize, &'a [Event]);

/// Source details resolved for one live `ce` entry (static or `CeRecord`).
struct EntrySource<'a> {
    slot: Option<&'a Slot>,
    you: u8,
    regs: Option<[i16; 3]>,
}

/// Fixed-member tracking for multi-part continuous effects (`ce::flag::MULTI`)
/// across layers for a single prospective permanent (CR 613.6).
#[derive(Clone)]
struct MultiTrack {
    ids: [u16; 64],
    you: [u8; 64],
    matched: u64,
    n: usize,
}

impl MultiTrack {
    const EMPTY: Self = Self {
        ids: [0; 64],
        you: [0; 64],
        matched: 0,
        n: 0,
    };

    fn lookup(&self, effect: u16) -> Option<(bool, u8)> {
        let slice = self.ids.get(..self.n)?;
        let k = slice.iter().position(|&id| id == effect)?;
        let matched = self.matched & (1u64 << k) != 0;
        let you = self.you.get(k).copied().unwrap_or(0);
        Some((matched, you))
    }

    fn record(&mut self, effect: u16, matched: bool, you: u8) {
        let k = self.n;
        if let (Some(id_slot), Some(you_slot)) = (self.ids.get_mut(k), self.you.get_mut(k)) {
            *id_slot = effect;
            *you_slot = you;
            if matched {
                self.matched |= 1u64 << k;
            }
            self.n = k + 1;
        }
    }
}

#[inline]
const fn seat_bit(seat: u8) -> u8 {
    if seat < 8 { 1u8 << seat } else { 0 }
}

#[inline]
fn field(s: u128, at: u32, bits: u32) -> u64 {
    ((s >> at) & ((1u128 << bits) - 1)) as u64
}

#[inline]
fn set_field(s: &mut u128, at: u32, bits: u32, v: u64) {
    let m = ((1u128 << bits) - 1) << at;
    *s = (*s & !m) | (((v as u128) << at) & m);
}

/// Unpacked entering permanent metadata from a `ZoneMove` event.
struct EnterInfo {
    card: u16,
    face: u8,
    ctl: u8,
    owner: u8,
    is_token: bool,
    is_copy: bool,
    /// The one card or token it is, by the face that will be up, whatever it copies.
    shown: (u16, u8),
    /// For a `SetFace` with `SAME_FACE_FLAG`, whether the permanent will have its back face up.
    same_turn_back: Option<bool>,
    tapped: bool,
    commander: bool,
    prev_inc: u16,
}

/// The slot, the face a meld or copy names for it, and that copy's exceptions.
type Shown = (usize, Option<(u16, u8)>, Exceptions);

/// [`Shown`], and the counters it enters with by itself that no row of the batch puts yet (CR 614.12).
pub(super) type Target = (usize, Option<(u16, u8)>, Exceptions, super::grant::Counters);

fn enter_info<B: ?Sized>(
    r: &Regions<'_, B>,
    (si, mf, ..): Target,
    ev: &Event,
) -> Option<EnterInfo> {
    if ev.cause == Cause::Create as u8 {
        let (card, face, ctl) = (ev.b as u16, (ev.b >> 16) as u8, super::own::create_ctl(ev));
        return Some(EnterInfo {
            card,
            face,
            ctl,
            owner: ctl,
            is_token: ev.flags() & CREATE_TOKEN != 0,
            is_copy: ev.flags() & CREATE_EXTRA == CREATE_COPY,
            shown: (card, face),
            same_turn_back: None,
            tapped: ev.flags() & enter_face::CREATE_TAPPED != 0,
            commander: false,
            prev_inc: r.slots.get(si).map_or(0, |s| s.incarnation),
        });
    }
    let slot = r.slots.get(si)?;
    let (owner, turn) = (
        slot.owner(),
        ev.kind == gx_state::event::EventKind::SetFace as u8,
    );
    let ctl = if turn {
        slot.controller()
    } else if gx_state::mutant::on("entering-read-under-owner") && slot.zone != zone::stack(r.n) {
        // Engine point (CR 614.12, 110.2a, wrong): the owner's, whoever the effect names.
        owner
    } else {
        super::grant::enters_under(r.n, slot, ev)
    };
    let same_turn = turn && ev.flags() & gx_state::event::emit::face_change::SAME_FACE_FLAG != 0;
    let (card, face) = mf.unwrap_or((slot.card, super::enter_face_of(ev, slot)));
    Some(EnterInfo {
        card,
        face,
        ctl,
        owner,
        is_token: slot.status & status::TOKEN != 0,
        is_copy: slot.status & status::COPY != 0,
        shown: (
            slot.card,
            if turn {
                face
            } else {
                super::enter_face_of(ev, slot)
            },
        ),
        same_turn_back: same_turn.then_some(ev.c() != 0),
        tapped: if turn {
            slot.status & status::TAPPED != 0
        } else {
            ev.b & enter_face::TAPPED != 0
        },
        commander: chars::is_commander(slot),
        prev_inc: ObjRef::from_u32(ev.a).incarnation,
    })
}

/// Whether an entering or transforming permanent is a transformed permanent (CR 701.27h, 707.8a).
fn entering_transformed(
    prog: &dyn Program,
    patches: &[gx_state::store::d11_copy_faces::Patch],
    info: &EnterInfo,
    made: Exceptions,
) -> bool {
    if let Some(back) = info.same_turn_back {
        return back;
    }
    if info.is_token && made.id() != 0 {
        let single = match made.over(patches, |all| chars::face_mark_of(all, made.id())) {
            gx_prog::copy::SAME_FACES_BACK => return true,
            gx_prog::copy::SAME_FACES => return false,
            gx_prog::copy::SINGLE_FACED => true,
            _ => false,
        };
        return chars::is_transformed(prog, info.shown, single);
    }
    chars::is_transformed(prog, info.shown, false)
}

/// Builds the entering permanent's prospective battlefield characteristics for
/// normal moves and `Cause::Create` token copies (CR 614.12, 707.2, 110.2a,
/// 608.3, 712.6d), of a face-down profile too (708.2a). `None` for an out-of-range slot.
fn prospective<G: EmitStore + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    target: Target,
    ev: &Event,
) -> Option<Prospective> {
    let (r, si) = (g.regions(), target.0);
    let info = enter_info(&r, target, ev)?;
    // CR 707.9b, 707.9d, 614.12: a copy's exceptions are part of the values it enters with.
    let made = if gx_state::mutant::on("repl-entering-read-drops-exceptions") {
        Exceptions::NONE
    } else {
        target.2
    };
    let v = copy_val::pack(info.card, info.face, made.id());
    let (printed, subtypes) = made.over(r.patches, |all| chars::values_patched(prog, all, v));
    // CR 712.6d, 710.1c: a back face's mana value comes from its front face's mana cost, but not
    // where it is another permanent's that this one enters as a copy of.
    let mana_value = if target.1.is_some() {
        printed.mana_value
    } else {
        made.over(r.patches, |all| chars::own_mana_value(prog, all, v))
    };
    let mut st = 1u64 << pf::status::PERMANENT;
    if info.tapped {
        st |= 1u64 << pf::status::TAPPED;
    }
    if info.is_token {
        st |= 1u64 << pf::status::TOKEN;
    }
    if info.is_copy {
        st |= 1u64 << 5; // 02-signature status bit 5: copy
    }
    if entering_transformed(prog, r.patches, &info, made) {
        st |= 1u64 << pf::status::TRANSFORMED;
    }
    if !info.is_token && !info.is_copy {
        st |= 1u64 << pf::status::CARD;
    }
    let sig = u128::from(printed.types) << pf::sig::TYPES
        | u128::from(printed.supertypes) << pf::sig::SUPER
        | u128::from(chars::colour_byte(u64::from(printed.colours))) << pf::sig::COLOURS
        | u128::from(seat_bit(info.ctl)) << pf::sig::CTL
        | u128::from(seat_bit(info.owner)) << pf::sig::OWNER
        | u128::from(zone_bit::BATTLEFIELD) << pf::sig::ZONE
        | u128::from(st) << pf::sig::STATUS
        | u128::from(printed.keywords & ((1u64 << 48) - 1)) << pf::sig::KEYWORDS;
    let turn = ev.kind == gx_state::event::EventKind::SetFace as u8;
    let obj = if turn {
        ev.a
    } else {
        ObjRef {
            slot: si as u16,
            incarnation: zone::next_incarnation(info.prev_inc),
        }
        .to_u32()
    };
    // CR 400.7, 614.12: a resolving spell from the stack carries `facts::ALT` onto the
    // permanent it becomes, and a permanent transforming in place keeps its own facts word.
    let kept = ev.cause != Cause::Create as u8
        && (turn || r.slots.get(si).is_some_and(|s| s.zone == zone::stack(r.n)));
    let facts = r.facts.get(si).copied().filter(|_| kept).unwrap_or(0);
    Some(Prospective {
        types: printed.types,
        subtypes,
        changeling: chars::every_creature_type(&printed),
        ctl: info.ctl,
        commander: info.commander,
        facts,
        on_bf: turn,
        sig,
        power: printed.power,
        toughness: printed.toughness,
        mana_value,
        obj,
        card: info.card,
        face: info.face,
        copy: v,
        with: target.3,
        counted: core::cell::Cell::new(false),
    })
}

/// Whether `ent` passes an entry's optional program filter `f` (CR 613.6, 614.12).
fn part_filter_ok<B: ?Sized>(
    prog: &dyn Program,
    r: &Regions<'_, B>,
    (e, src_slot, you): (&CeEntry, Option<&Slot>, u8),
    (ent, si, staged): Entrant<'_>,
    f: &pf::Filter,
) -> bool {
    let cand = Candidate {
        sig: ent.sig,
        power: ent.power,
        toughness: ent.toughness,
        mana_value: ent.mana_value,
        subtypes: if f.reads_subtypes() {
            chars::filter_subtypes(prog, ent.subtypes, ent.changeling, f)
        } else {
            [0; pf::OBJECT_SUBTYPE_CELLS]
        },
        obj: ent.obj,
        commander: f.reads_commander() && ent.commander,
        // A prospective permanent is not attacking (CR 508.1b).
        defender: 0,
        // CR 614.12, 122.1: the counters it enters with, as far as the batch says them. Engine point: none.
        counters: if f.reads_counters()
            && !gx_state::mutant::on("entering-counters-unread-by-a-scope")
        {
            entering_counters(
                (r.slots, r.counter_spill),
                si,
                ent,
                f.counter_kind(),
                staged,
            )
        } else {
            0
        },
        printed: 0,
        turn_history: 0,
        attached_to: 0,
        // These sites compile no name, worn or family atom.
        ..Candidate::default()
    };
    let attached = src_slot
        .filter(|_| f.reads_attached())
        .map(|s| s.attached)
        // CR 303.4, 702.5d: a player host has no slot to resolve; the enchanted-player test reads
        // it as it is, as the layer walk does (`gx-view::chars::scope`).
        .filter(|&a| {
            a != 0
                && (store::resolve(r.slots, ObjRef::from_u32(a)).is_some()
                    || host_seat(a).is_some()
                        // Engine point (CR 614.12, wrong): an effect of an enchanted player's
                        // Aura does not reach what enters.
                        && !gx_state::mutant::on("entering-player-host-unread"))
        })
        .unwrap_or(0);
    let mut cx = FilterCx {
        controller: you,
        source: e.src,
        attached,
        source_card: 0,
        protector: crate::chosen::protector_of(r.slots, e.src),
        ..FilterCx::default()
    };
    // CR 607.2: the static's own choice, which only a chosen-type or
    // chosen-colour atom reads.
    if f.reads_chosen() {
        crate::chosen::set_cx(
            &mut cx,
            crate::chosen::marks_of(&crate::chosen::choices(r), e.src),
        );
    }
    pf::test(f, &cand, &cx)
}

/// Resolves a static `CeEntry`'s source when it is live, functions in its zone
/// (battlefield permanent or command-zone emblem, CR 114.4, 604.5), is phased
/// in and face up, is not slot `si`, and (in
/// Layer 6) still has its abilities; returns `(src_slot, controller)`.
fn active_source<'a, B: ?Sized>(
    prog: &dyn Program,
    r: &'a Regions<'_, B>,
    ch: &View<'_>,
    si: usize,
    e: &CeEntry,
) -> Option<(&'a Slot, u8)> {
    let src_si = usize::from(store::resolve(r.slots, ObjRef::from_u32(e.src))?);
    if src_si == si {
        return None;
    }
    let src_slot = r.slots.get(src_si)?;
    if !emblem::functions(src_slot, prog, r.n)
        || src_slot.status & (status::PHASED_OUT | status::FACE_DOWN) != 0
    {
        return None;
    }
    if e.zones != 0 && e.zones & ce::zone_bit_of(src_slot.zone, r.n) == 0 {
        return None;
    }
    let src_ch = chars::get(ch, src_si)?;
    // CR 613.1d-f: Layer 2/4/5 statics apply before Layer 6 ability removal;
    // Layer 6 statics require the source to still have its abilities.
    if e.layer >= layer::L6 && src_ch.flags & ch_flag::LOST_ALL != 0 {
        return None;
    }
    Some((src_slot, src_ch.controller()))
}

/// Resolves liveness, source slot, controller, and record registers for a
/// static or dynamic `CeRecord` entry.
fn resolve_source<'a, B: ?Sized>(
    prog: &dyn Program,
    r: &'a Regions<'_, B>,
    ch: &View<'_>,
    si: usize,
    e: &CeEntry,
) -> Option<EntrySource<'a>> {
    if e.record == ce::NO_RECORD {
        let (slot, you) = active_source(prog, r, ch, si, e)?;
        return Some(EntrySource {
            slot: Some(slot),
            you,
            regs: None,
        });
    }
    let rec_i = usize::from(e.record);
    if zone::bit(r.ce_free, rec_i) {
        return None;
    }
    let rec = r.ce.get(rec_i)?;
    let slot =
        store::resolve(r.slots, ObjRef::from_u32(e.src)).and_then(|s| r.slots.get(usize::from(s)));
    Some(EntrySource {
        slot,
        you: rec.controller(),
        regs: Some(rec.regs),
    })
}

/// Strips subtypes that no longer fit `ent.types` and clears changeling once
/// `ent` is no longer a creature or kindred (CR 205.1a, 205.1b, 205.3d).
fn retain_fitting(prog: &dyn Program, ent: &mut Prospective) {
    if ent.types & (sub_ty::CREATURE | sub_ty::KINDRED) == 0 {
        ent.changeling = false;
    }
    for c in ent.subtypes.iter_mut().filter(|c| **c != 0) {
        let kind = prog.subtype_types(*c);
        if kind != 0 && kind & ent.types == 0 {
            *c = 0;
        }
    }
}

/// Clears the subtypes replaced by `Op::SetSubtypes` (mirroring
/// `gx-view::chars::subtype::clear_for_set`, CR 205.1a, 205.3d).
fn clear_for_set(prog: &dyn Program, ent: &mut Prospective, ids: [u16; 4], all: bool) {
    let set_kinds: u16 = if all {
        sub_ty::CREATURE | sub_ty::KINDRED
    } else {
        ids.into_iter()
            .filter(|&i| i != 0)
            .fold(0u16, |acc, id| acc | prog.subtype_types(id))
    };
    if set_kinds == 0 {
        ent.subtypes = [0; pf::OBJECT_SUBTYPE_CELLS];
        ent.changeling = false;
        return;
    }
    let replace_kinds = set_kinds & ent.types;
    for c in ent.subtypes.iter_mut() {
        if *c != 0 && prog.subtype_types(*c) & replace_kinds != 0 {
            *c = 0;
        }
    }
    if replace_kinds & (sub_ty::CREATURE | sub_ty::KINDRED) != 0 {
        ent.changeling = false;
    }
}

/// Appends each non-zero id in `ids` whose subtype kind fits `ent.types`.
fn add_subtype_ids(prog: &dyn Program, ent: &mut Prospective, ids: [u16; 4]) {
    for id in ids.into_iter().filter(|&i| i != 0) {
        if ent.subtypes.contains(&id) {
            continue;
        }
        let kind = prog.subtype_types(id);
        if kind != 0 && kind & ent.types == 0 {
            continue;
        }
        if let Some(free) = ent.subtypes.iter_mut().find(|c| **c == 0) {
            *free = id;
        }
    }
}

/// Applies a Layer 4 subtype op to `ent` (mirroring `gx-view::chars::subtype::apply`).
fn apply_subtypes(prog: &dyn Program, ent: &mut Prospective, part: &Part) {
    let can_all = ent.types & (sub_ty::CREATURE | sub_ty::KINDRED) != 0;
    let all = part.arg == ALL_CREATURE_TYPES;
    let ids = if all {
        [0u16; 4]
    } else {
        [
            part.arg as u16,
            (part.arg >> 16) as u16,
            (part.arg >> 32) as u16,
            (part.arg >> 48) as u16,
        ]
    };
    match part.op {
        Op::SetSubtypes => {
            clear_for_set(prog, ent, ids, all);
            if all && can_all {
                ent.changeling = true;
            }
        }
        Op::SetCreatureSubtypes if can_all => {
            for id in ent
                .subtypes
                .iter_mut()
                .filter(|id| prog.subtype_types(**id) & (sub_ty::CREATURE | sub_ty::KINDRED) != 0)
            {
                *id = 0;
            }
            ent.changeling = all;
        }
        Op::ClearLandSubtypes if ent.types & sub_ty::LAND != 0 => {
            for id in ent
                .subtypes
                .iter_mut()
                .filter(|id| **id != 0 && prog.subtype_types(**id) & sub_ty::LAND != 0)
            {
                *id = 0;
            }
        }
        Op::AddSubtypes if all && can_all => ent.changeling = true,
        Op::RemoveSubtypes => {
            if all {
                ent.changeling = false;
            }
            for c in ent
                .subtypes
                .iter_mut()
                .filter(|c| **c != 0 && ids.contains(c))
            {
                *c = 0;
            }
            return;
        }
        _ => {}
    }
    add_subtype_ids(prog, ent, ids);
}

/// Applies a matched Layer 2/4/5/6 part to `ent`; returns `true` when
/// `Op::RemoveAll` removes all abilities in Layer 6 (CR 613.1, 614.12).
fn apply_part(
    prog: &dyn Program,
    ent: &mut Prospective,
    part: &Part,
    (you, left): (u8, u8),
    regs: Option<[i16; 3]>,
) -> bool {
    match part.op {
        Op::Control => {
            // "The monarch" is asked of what a permanent is attached to alone, which nothing entering is.
            if let Some(seat) = part.control_seat(you, regs)
                && left & seat_bit(seat) == 0
            {
                ent.ctl = seat;
                set_field(&mut ent.sig, pf::sig::CTL, 8, u64::from(seat_bit(seat)));
            }
        }
        Op::AddTypes => {
            let t = field(ent.sig, pf::sig::TYPES, 24) | part.arg;
            set_field(&mut ent.sig, pf::sig::TYPES, 24, t);
            ent.types = t as u16;
        }
        Op::SetTypes => {
            set_field(&mut ent.sig, pf::sig::TYPES, 16, part.arg);
            ent.types = part.arg as u16;
            retain_fitting(prog, ent);
        }
        Op::RemoveTypes => {
            // Bits 16..24 name supertypes (CR 205.4b), as in `gx-view::chars::apply`.
            let t = field(ent.sig, pf::sig::TYPES, 24) & !part.arg;
            set_field(&mut ent.sig, pf::sig::TYPES, 24, t);
            ent.types = t as u16;
            retain_fitting(prog, ent);
        }
        Op::AddSubtypes
        | Op::RemoveSubtypes
        | Op::SetSubtypes
        | Op::SetCreatureSubtypes
        | Op::ClearLandSubtypes => {
            apply_subtypes(prog, ent, part);
            if chars::is_basic_land_set(prog, part)
                && ent.types & sub_ty::LAND != 0
                && !chars::keeps_abilities()
            {
                set_field(&mut ent.sig, pf::sig::KEYWORDS, 48, 0);
                return true;
            }
        }
        Op::AddColors => {
            let col = field(ent.sig, pf::sig::COLOURS, 8);
            set_field(
                &mut ent.sig,
                pf::sig::COLOURS,
                8,
                chars::colour_byte(col | part.arg),
            );
        }
        Op::SetColors => {
            set_field(
                &mut ent.sig,
                pf::sig::COLOURS,
                8,
                chars::colour_byte(part.arg),
            );
        }
        Op::AddKeywords => {
            let k = field(ent.sig, pf::sig::KEYWORDS, 48);
            set_field(&mut ent.sig, pf::sig::KEYWORDS, 48, k | part.arg);
        }
        Op::RemoveKeywords => {
            let k = field(ent.sig, pf::sig::KEYWORDS, 48);
            let drop = if part.arg & kw::HEXPROOF != 0 {
                part.arg | kw::HEXPROOF_FROM
            } else {
                part.arg
            };
            set_field(&mut ent.sig, pf::sig::KEYWORDS, 48, k & !drop);
        }
        Op::RemoveAll => return true,
        Op::SetPt if !part.from_regs => {
            ent.power = part.p;
            ent.toughness = part.t;
        }
        _ => {}
    }
    false
}

/// Whether `ent` currently matches `e`'s scope filter (types, controller
/// relation, and optional program filter).
fn scope_matches<B: ?Sized>(
    prog: &dyn Program,
    r: &Regions<'_, B>,
    pfs: bool,
    (e, part, src): (&CeEntry, &Part, &EntrySource<'_>),
    it: Entrant<'_>,
) -> bool {
    let ent = it.0;
    if part.filter.types_any != 0 && ent.types & part.filter.types_any == 0 {
        return false;
    }
    let ctl_ok = match part.filter.ctl {
        Rel::Any => true,
        Rel::You => ent.ctl == src.you,
        Rel::Opponent => ent.ctl != src.you,
    };
    ctl_ok
        && (!pfs
            || prog
                .part_filter(e.routine, e.part)
                .is_none_or(|f| part_filter_ok(prog, r, (e, src.slot, src.you), it, f)))
}

/// How live `ce` entry `e` meets `to` (CR 613.1, 614.12), `None` where it cannot reach it. An effect that
/// applied in an earlier layer, or did not, goes on so, and what is asked first is kept (CR 613.6). Whoever
/// calls has asked [`stands`] of one that is [`conditional`].
fn meets<B: ?Sized>(r: &Regions<'_, B>, cx: &Cx<'_>, to: &mut Made, e: &CeEntry) -> Option<Met> {
    let prog = cx.prog;
    if named(e) {
        return (e.scope == cx.ev.a).then(|| carried(r, cx, e)).flatten();
    }
    let part = ce::part_of(prog, e.routine, e.part).filter(|p| !of_one(p))?;
    let part = chars::chosen::part_of_in(&crate::chosen::choices(r), e.src, &part)?;
    let is_multi = e.flags & ce::flag::MULTI != 0;
    if is_multi && let Some((matched, you)) = to.multi.lookup(e.effect) {
        let regs = (e.record != ce::NO_RECORD)
            .then(|| r.ce.get(usize::from(e.record)).map(|rec| rec.regs))
            .flatten();
        return Some((part, matched, you, regs));
    }
    let src = resolve_source(prog, r, cx.ch, cx.si, e)?;
    let it = (&to.ent, cx.si, cx.staged);
    let matched = scope_matches(prog, r, cx.pfs, (e, &part, &src), it);
    if is_multi {
        to.multi.record(e.effect, matched, src.you);
    }
    Some((part, matched, src.you, src.regs))
}

/// Whether `e` is an effect of a scope with a condition, for [`stands`].
fn conditional(e: &CeEntry) -> bool {
    e.reserve != 0 && !named(e)
}

/// Whether [`conditional`] entry `e` may reach what enters and its condition holds ([`works`]).
fn stands<G: Source + ?Sized>(g: &G, cx: &Cx<'_>, e: &CeEntry) -> bool {
    ce::part_of(cx.prog, e.routine, e.part).is_some_and(|p| !of_one(&p))
        && works(g, cx.prog, cx.ch, e, cx.si)
}

/// Applies `met` to `to`; returns `true` when it takes all abilities.
fn apply_met(cx: &Cx<'_>, to: &mut Made, met: Option<Met>) -> bool {
    met.is_some_and(|(part, hit, you, regs)| {
        hit && apply_part(cx.prog, &mut to.ent, &part, (you, cx.left), regs)
    })
}

/// Fast gate: pulls `ce` and calls [`loses_abilities`] only when
/// `head::special::REMOVE_ALL` is set (CR 614.12).
#[inline]
pub(super) fn check<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    d: &mut G::Derived,
    pcx: &mut PullCx<'_>,
    (si, mf, made): Shown,
    at: (&Event, &[Event]),
) -> Result<bool, ReplError>
where
    G::Derived: Buffer,
{
    pcx.pull(&*g, d, ViewId::Ce).map_err(ReplError::Derive)?;
    if ce::has_remove_all(&d.view()) {
        loses_abilities(g, d, pcx, (si, mf, made, super::grant::NO_COUNTERS), at)
    } else {
        Ok(false)
    }
}

/// Whether an active layer-6 `Op::RemoveAll` continuous effect would remove all
/// abilities from the entering permanent in slot `si` as it enters under
/// `ZoneMove` `at.0`, after projecting existing Layer 2/4/5/6 effects (CR 614.12).
#[cold]
#[inline(never)]
pub(super) fn loses_abilities<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    d: &mut G::Derived,
    pcx: &mut PullCx<'_>,
    target: Target,
    at: (&Event, &[Event]),
) -> Result<bool, ReplError>
where
    G::Derived: Buffer,
{
    Ok(project(g, d, pcx, target, at)?.is_some_and(|(_, lost)| lost))
}

/// The characteristics an entering permanent has on the battlefield.
#[derive(Clone, Copy)]
pub(super) struct Projected {
    pub(super) types: u16,
    pub(super) subtypes: ObjectSubtypes,
    pub(super) changeling: bool,
    pub(super) sig: u128,
    pub(super) power: i16,
    pub(super) toughness: i16,
    pub(super) mana_value: u8,
    /// Whether some effect or condition asked for its counters.
    pub(super) counted: bool,
}

impl Projected {
    /// What `ent` has come to be; `lost`: it has no abilities.
    const fn of(ent: &Prospective, lost: bool) -> Self {
        Self {
            types: ent.types,
            subtypes: ent.subtypes,
            changeling: ent.changeling && !lost,
            sig: ent.sig,
            power: ent.power,
            toughness: ent.toughness,
            mana_value: ent.mana_value,
            counted: ent.counted.get(),
        }
    }
}

/// The entering permanent in slot `si` under `ZoneMove` `ev` as it would exist
/// on the battlefield after the existing Layer 2..=6 continuous effects, and
/// whether a layer-6 `RemoveAll` applies to it (CR 614.12, 701.7b, 613.1).
/// `None` for an out-of-range slot.
pub(super) fn project<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    d: &mut G::Derived,
    pcx: &mut PullCx<'_>,
    target: Target,
    (ev, staged): (&Event, &[Event]),
) -> Result<Option<(Projected, bool)>, ReplError>
where
    G::Derived: Buffer,
{
    pcx.pull(&*g, d, ViewId::Ce).map_err(ReplError::Derive)?;
    pcx.pull(&*g, d, ViewId::Chars).map_err(ReplError::Derive)?;
    Ok(project_in(g, pcx.prog, &d.view(), target, (ev, staged)))
}

/// Record `e` of the permanent spell that enters, which goes on applying to the permanent it becomes
/// (CR 400.7a, 614.12).
#[cold]
#[inline(never)]
fn carried<B: ?Sized>(r: &Regions<'_, B>, cx: &Cx<'_>, e: &CeEntry) -> Option<Met> {
    let spell = cx.ev.cause != Cause::Create as u8
        && r.slots
            .get(cx.si)
            .is_some_and(|s| s.zone == zone::stack(r.n));
    // Engine point (CR 400.7a, 614.12; wrong): what an effect made of the spell is not read.
    if !spell || e.layer < layer::L2 || gx_state::mutant::on("entry-reads-spell-effects-dropped") {
        return None;
    }
    let part = ce::entry_part(cx.prog, e)?;
    let part = chars::chosen::part_of_in(&crate::chosen::choices(r), e.src, &part)?;
    let src = resolve_source(cx.prog, r, cx.ch, cx.si, e)?;
    Some((part, true, src.you, src.regs))
}

/// Whether `part` reaches only its source or what that is attached to.
fn of_one(part: &Part) -> bool {
    part.filter.self_only || part.filter.attached || part.cda
}

/// Whether `e` reaches objects it names, or applies before layer 2: what enters is in no scope of it.
fn named(e: &CeEntry) -> bool {
    e.layer < layer::L2 || e.scope != ce_scope::NONE || e.flags & ce::flag::LOCKED != 0
}

/// Whether the condition of `e` holds, if it is a static of a permanent already there and not of the
/// one that enters as slot `si`: one whose condition fails makes no effect (CR 611.3a, 614.12).
fn works<G: Source + ?Sized>(
    g: &G,
    prog: &dyn Program,
    ch: &View<'_>,
    e: &CeEntry,
    si: usize,
) -> bool {
    e.record != ce::NO_RECORD
        || usize::from(e.src as u16) == si
        || chars::entered::exists(&g.facts(), prog, ch, e)
        // Engine point (CR 614.12, wrong): such a static is read without its condition.
        || gx_state::mutant::on("entering-meets-a-static-without-its-condition")
}

/// [`project`] over a view already pulled. `staged` is the batch, whose effects on the entering
/// permanent count ([`super::changed`]).
pub(super) fn project_in<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    ch: &View<'_>,
    target: Target,
    (ev, staged): (&Event, &[Event]),
) -> Option<(Projected, bool)> {
    let si = target.0;
    let ent = prospective(g, prog, target, ev)?;
    let left = g
        .regions()
        .header
        .seat_fields
        .get(core::mem::offset_of!(SeatHeader, left))
        .copied()
        .unwrap_or(0);
    let added = super::changed::span(staged, ev);
    let cx = &Cx {
        prog,
        ch,
        si,
        ev,
        left,
        added,
        staged,
        pfs: prog.has_part_filters(),
    };
    let to = &mut Made {
        ent,
        multi: MultiTrack::EMPTY,
        own: Own::NONE,
        lost: false,
    };
    let mut ordered = false;
    let mut r = g.regions();
    let mut i = 0;
    while i < ce::count(ch) {
        let at = i;
        i += 1;
        let Some(e) = ce::entry(ch, at) else {
            continue;
        };
        if e.layer > layer::L6 {
            break;
        }
        // CR 613.8: what its own effects make of its types decides what others do to it in layer 4.
        if e.layer == layer::L4 && !core::mem::replace(&mut ordered, true) {
            let next = ordered::layer(g, cx, to, at);
            r = g.regions();
            if let Some(next) = next {
                i = next;
                continue;
            }
        }
        let below = e.layer.saturating_sub(1);
        if due(added.is_empty(), to.own.upto, below) {
            flush_own(g, cx, to, below);
            r = g.regions();
        }
        if conditional(&e) {
            let holds = stands(g, cx, &e);
            r = g.regions();
            if !holds {
                continue;
            }
        }
        let met = meets(&r, cx, to, &e);
        to.lost |= apply_met(cx, to, met);
    }
    flush_own(g, cx, to, layer::L5);
    if !added.is_empty() {
        for p in super::changed::parts_in(prog, added) {
            if p.layer == layer::L6 || p.layer == layer::L7B {
                let you = to.ent.ctl;
                to.lost |= apply_part(prog, &mut to.ent, &p, (you, left), None);
            }
        }
    }
    Some((Projected::of(&to.ent, to.lost), to.lost))
}
