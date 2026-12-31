//! `gx-core::control::cast::resolving`: a cast during a resolution (CR
//! 608.2g, 118.9).
//!
//! Design: [05-cast-resolve.md, "Cast during resolution"](../../../../../docs/hld/05-cast-resolve.md).

use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;

use gx_state::event::emit::{
    close_mark_logged,
    stack_word::{self, MAX_TARGETS},
};
use gx_state::journal::{MarkHandle, MarkOps, pool};

use super::super::{Ctx, Flow, FrameRef, GameStore, StepError};
use super::{FLAGS, MARK, N_TGT, begin, stage};

/// `Cast` frame `flags` bits (05-cast-frame.toml: no_stack, free, as_flash).
pub mod flag {
    /// Cast without paying its mana cost (CR 118.9).
    pub const FREE: u8 = 2;
    /// `CastCommitted` waits in a `Replace` frame (D4): the
    /// next entry at 601.2i only closes the mark.
    pub const COMMITTED: u8 = 8;
    /// The cast used its face's own permission to be cast as though it had
    /// flash for a surcharge (CR 601.3c, 702.8a): stage `TOTAL` adds it
    /// (`cast::flash_for`).
    pub const FLASH_FOR: u8 = 4;
    /// `PushSpell` was proposed (601.2a): a re-entry after a `Replace`
    /// frame only reads where the card went.
    pub const PUSHED: u8 = 16;
    /// A copy's new targets (CR 707.10c): the frame starts at 601.2c and
    /// ends after 601.2e with no payment and no `CastCommitted` (707.10).
    pub const NEW_TARGETS: u8 = 32;
    /// In a [`NEW_TARGETS`] frame of a spell that is not a copy: a target was
    /// already illegal as the frame opened, so the player may keep it (CR
    /// 115.7d) and 601.2e is not asked of the whole. The bit is
    /// [`COMMITTED`]'s, which such a frame never reaches.
    pub const STALE_TARGET: u8 = COMMITTED;
    /// In a [`NEW_TARGETS`] frame: the target has to become another one (CR 115.7a). The bit
    /// is [`FLASH_FOR`]'s, which such a frame never reads.
    pub const MUST_CHANGE: u8 = FLASH_FOR;
    /// In a [`NEW_TARGETS`] frame: a pick of its run word took another target than it had (CR 115.7d, 115.7e). The
    /// bit is [`ALT_ASKED`]'s, which only the stages before 601.2c read and write; such a frame starts at 601.2c.
    pub const TARGET_CHANGED: u8 = ALT_ASKED;
    /// The gift was asked (CR 601.2b): the answer is on the stack object's
    /// facts word (D-ARCH1), never asked again.
    pub const GIFT_ASKED: u8 = 64;
    /// The alternative-cost question was asked (CR 601.2b): the answer is
    /// [`ALT`] when the alternative was taken, else the printed cost.
    pub const ALT_ASKED: u8 = 1;
    /// The caster pays the alternative cost instead of the printed mana cost
    /// (CR 118.9): stage `TOTAL` locks the record's `pips`, stage `COSTS` pays
    /// the record's `alt` leg, and `COMMIT` designates `facts::id::ALT_COST`.
    pub const ALT: u8 = 128;
}

/// A cast during a resolution (CR 608.2g; 05 "Cast during resolution"):
/// the routine's `CAST` op has picked `card`, so no 601.3 timing test
/// applies. Opens the undo mark and pushes the `Cast` frame above the
/// `Resolve` frame; with `free` the mana cost is not paid (118.9). At
/// `CastCommitted` the frame pops back to `Resolve` with no priority.
pub fn begin_resolving<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    card: ObjRef,
    free: bool,
) -> Result<(), StepError> {
    begin_resolving_face(cx, seat, card, (free, false), 0, 0)
}

/// Casts `card` as `face` in `mode` during a resolution (CR 608.2g, 709.3,
/// 716.3, 712.8b): [`begin_resolving`] for the face the routine's `CAST` chose.
pub fn begin_resolving_as<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    card: ObjRef,
    (free, any_type): (bool, bool),
    face: u8,
    mode: u8,
) -> Result<(), StepError> {
    begin_resolving_face(cx, seat, card, (free, any_type), face, mode)
}

/// Whether `seat` can legally and affordably cast `card` as `(face, mode)`
/// during a resolution under `flags` (`exec::cast_flag`, CR 601.2, 608.2g,
/// 118.6, 118.9d, 205.4e, 702.35a, 702.61a).
pub(crate) fn face_payable<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    card: ObjRef,
    flags: u16,
    (face, mode): (u8, u8),
) -> Result<bool, StepError> {
    use crate::exec::cast_flag;
    use gx_prog::spell::Timing;
    use gx_state::zone::status;
    use gx_view::ce::part::layout;

    if gx_state::store::resolve(cx.g.regions().slots, card).is_none()
        || crate::control::priority::split_second(cx)
    {
        return Ok(false);
    }
    if flags & cast_flag::MADNESS != 0 {
        return super::origin::madness::payable(cx, seat, card.slot, (face, mode));
    }
    let prog = cx.env.derive.prog;
    let Some(slot) = cx.g.regions().slots.get(usize::from(card.slot)).copied() else {
        return Ok(false);
    };
    let face = if flags & cast_flag::TRANSFORMED != 0 {
        if slot.status & (status::TOKEN | status::COPY) != 0
            || prog.layout(slot.card) != layout::TRANSFORMING
            || prog.face(slot.card, 1).types & super::UNCASTABLE != 0
        {
            return Ok(false);
        }
        1
    } else {
        face
    };
    let free = flags & cast_flag::FREE != 0;
    let Some(mut spell) = super::faces::spell_at(cx.g, prog, card.slot, face) else {
        return Ok(false);
    };
    // CR 305.9: a card of an uncastable type cannot be cast.
    if prog.face(slot.card, face).types & super::UNCASTABLE != 0 {
        return Ok(false);
    }
    // CR 608.2g: timing restrictions are ignored during resolution.
    spell.timing = Timing::Instant;
    if free {
        // CR 118.9, 107.3b: mana cost is skipped and X must be 0; additional
        // costs and battlefield cost increases still apply (CR 118.9d).
        spell.cost = [0; 8];
        spell.x = 0;
    }
    // CR 101.2, 601.3: "can't" beats the instruction to cast it.
    let from =
        crate::target::code_of(slot.zone, cx.g.regions().n).unwrap_or(crate::exec::zone_code::HAND);
    let any_type = !free && flags & cast_flag::ANY_TYPE != 0;
    let leave = super::Spend::of(any_type, false);
    let was = core::mem::replace(&mut cx.env.spend_for, leave);
    let said = super::ban::casting(
        cx,
        seat,
        (card.slot, slot.card, face, mode, from),
        spell.x != 0,
        |cx| {
            let at = (card.slot, slot.card);
            super::origin::testable(cx, seat, at, &spell, !free, face)
        },
    );
    cx.env.spend_for = was;
    said
}

/// Casts `card` transformed during a resolution (CR 310.12b, 712.8a, 608.2g):
/// face 1 with `cast_as::TRANSFORMED`, skipping mana cost when `free`.
pub fn begin_resolving_transformed<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    card: ObjRef,
    free: bool,
) -> Result<(), StepError> {
    use gx_state::event::emit::cast_as;
    use gx_state::zone::status;
    use gx_view::ce::part::layout;
    let ok =
        cx.g.regions()
            .slots
            .get(usize::from(card.slot))
            .is_some_and(|s| {
                s.status & (status::TOKEN | status::COPY) == 0
                    && cx.env.derive.prog.layout(s.card) == layout::TRANSFORMING
                    && cx.env.derive.prog.face(s.card, 1).types & super::UNCASTABLE == 0
            });
    if !ok {
        return Ok(());
    }
    begin_resolving_face(cx, seat, card, (free, false), 1, cast_as::TRANSFORMED)
}

/// Casts `card` as `face` during the resolution of its madness trigger,
/// paying its madness cost rather than its mana cost (CR 702.35a, 702.35b,
/// 118.9; 608.2g: no timing test). The cast-as mode [`super::origin::MADNESS`]
/// makes stage `TOTAL` lock that cost (`origin::base`). A card whose cost, with
/// its targets, cannot be paid is not cast (05 "no dead end"), and the
/// trigger then puts it into its owner's graveyard. So is a card cast for the cost that an effect names
/// ([`Env::cost_for`](super::super::Env::cost_for)), which `begin::open` writes into the frame.
pub fn begin_resolving_madness<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    card: ObjRef,
    face: u8,
    mode: u8,
) -> Result<(), StepError> {
    use gx_state::event::emit::cast_as;
    if gx_state::store::resolve(cx.g.regions().slots, card).is_none()
        || crate::control::priority::split_second(cx)
        || !super::origin::madness::payable(cx, seat, card.slot, (face, mode))?
    {
        return Ok(());
    }
    let mut r = begin::prepare(cx, seat, super::faces::arg(card.slot, face, mode))?;
    // A half or an inset keeps its own mode, and the frame says what it is cast for.
    match cx.env.cost_for {
        Some(_) => {}
        None if mode == cast_as::NORMAL => r.cast_as = super::origin::MADNESS,
        None => r.price |= super::price::MIRACLE,
    }
    begin::open(cx, r)
}

fn begin_resolving_face<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    card: ObjRef,
    (free, any_type): (bool, bool),
    face: u8,
    mode: u8,
) -> Result<(), StepError> {
    let flags = (u16::from(free) * crate::exec::cast_flag::FREE)
        | (u16::from(any_type) * crate::exec::cast_flag::ANY_TYPE);
    if !face_payable(cx, seat, card, flags, (face, mode))? {
        return Ok(());
    }
    // The flags go into the frame with its push: no write after the mark
    // opens can fail and leave it open (F24).
    let mut r = begin::prepare(cx, seat, super::faces::arg(card.slot, face, mode))?;
    if free {
        r.flags = flag::FREE;
    } else if any_type {
        if mode == gx_state::event::emit::cast_as::NORMAL {
            r.cast_as = super::origin::exile_permit::HELD_CAST_AS;
        } else {
            r.price |= super::price::ANY_TYPE;
        }
    }
    begin::open(cx, r)
}

/// CR 707.10c: the controller of copy `copy` may choose new targets. A
/// `Cast` frame with [`flag::NEW_TARGETS`] opens its undo mark and poses
/// the 601.2c target decisions over the copy's run, whose current targets
/// are among the candidates when still legal; it never moves the copy,
/// asks for no payment and emits no `CastCommitted`, so the copy is not
/// cast (707.10). A target left illegal rolls the choices back to the
/// copied ones.
pub fn begin_new_targets<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    copy: ObjRef,
) -> Result<(), StepError> {
    open_new_targets(cx, seat, copy, 0)
}

/// [`begin_new_targets`] for a spell or ability whose one target `seat` has to change to
/// another legal one (CR 115.7a); with no other, nothing is asked and it keeps the one it has.
pub fn begin_must_change<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    spell: ObjRef,
) -> Result<(), StepError> {
    if super::must::another(cx, spell, seat)? {
        open_new_targets(cx, seat, spell, flag::MUST_CHANGE)
    } else {
        Ok(())
    }
}

/// Whether the frame at `at` has to change the target (CR 115.7a).
pub(super) fn must_change<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: usize,
) -> bool {
    const BOTH: u8 = flag::NEW_TARGETS | flag::MUST_CHANGE;
    cx.read(at + FLAGS, 1) as u8 & BOTH == BOTH
}

/// The frame of [`begin_new_targets`], with `extra` in its flags.
fn open_new_targets<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    copy: ObjRef,
    extra: u8,
) -> Result<(), StepError> {
    if gx_state::store::resolve(cx.g.regions().slots, copy).is_none()
        || gx_state::mutant::on("new-targets-skipped")
    {
        return Ok(());
    }
    let prog = cx.env.derive.prog;
    let spell = super::spell_of(cx.g, prog, copy.slot);
    let (face, have) =
        cx.g.regions()
            .slots
            .get(usize::from(copy.slot))
            .map_or((0, None), |s| (s.face, stack_word::run(s.targets_at)));
    // CR 115.7, 707.10: a stack object whose targets are renewed already has
    // its targets run allocated (carrying spliced targets, kicks or gift); fall
    // back to the spell's own count only when no run exists yet.
    let n = have.map_or_else(
        || {
            let kicks = super::announce::kicks_of(cx.g, copy);
            spell.as_ref().map_or(0, |s| {
                let n = super::announce::targets_for(s, kicks);
                if s.gift && !super::gift::promised(cx.g, copy) {
                    return n.min(super::gift::target_count(s, false));
                }
                n
            })
        },
        |(_, have)| have,
    );
    // CR 707.10c, 608.2b: a copy with a target and no legal object to aim
    // at has no choice to pose: it keeps its targets and resolution treats
    // the illegal one as 608.2b says. No frame, no mark.
    // A copy keeps its modes (CR 707.10), so only those modes' targets are
    // new ones (CR 700.2c), from the first of them.
    let mut start = 0;
    let mut stale = false;
    if let Some(spell) = &spell {
        let by = super::controller(cx.g, copy);
        if !super::modes::feasible_copy(cx, prog, spell, copy, by)? {
            return Ok(());
        }
        start = super::modes::range_with(cx.g, prog, spell, copy, cx.env.has_casting).start();
        // Engine point (CR 115.7d): an old illegal target is judged as a new one.
        stale = !super::modes::targets_legal(cx, copy, spell)?
            && !gx_state::mutant::on("new-targets-reject-stale");
    }
    // The flag goes into the frame with its push (F24).
    let mut r = begin::prepare(cx, seat, super::faces::arg(copy.slot, face, 0))?;
    r.flags = flag::NEW_TARGETS | extra | if stale { flag::STALE_TARGET } else { 0 };
    begin::open(cx, r)?;
    // The frame is open with its mark: a refusal of either write below
    // takes both back (D6; the rollback removes the frame, cast.rs).
    if let Err(e) = new_targets_stage(cx, n, start) {
        let top = cx.top().ok_or(StepError::NoGame)?;
        let h = MarkHandle(cx.read(top.at as usize + MARK, 4) as u32);
        crate::rollback::to_mark::<J, L, G>(cx.g, cx.d, cx.log, h)?;
        return Err(e);
    }
    Ok(())
}

/// [`begin_new_targets`]'s two writes into the open frame: the target count
/// (and where the cursor starts) and the 601.2c stage.
fn new_targets_stage<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    n: usize,
    start: usize,
) -> Result<(), StepError> {
    let top = cx.top().ok_or(StepError::NoGame)?;
    cx.set(top.at as usize + N_TGT, 1, n as u64)?;
    cx.set(top.at as usize + super::CURSOR, 1, start as u64)?;
    let pc = if gx_state::mutant::on("new-targets-asks-mode") {
        stage::ANNOUNCE
    } else {
        stage::TARGETS
    };
    cx.set_pc(top.at, pc)
}

/// Whether the frame at `at` chooses new targets (CR 115.7, 707.10c): for a
/// copy, or for a spell already on the stack. Either may leave a target as it
/// is (115.7d; 115.7a-c leave one that is not changed).
pub(super) fn renews_targets<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: usize,
) -> bool {
    cx.read(at + FLAGS, 1) as u8 & flag::NEW_TARGETS != 0
}

/// Whether the frame at `at` is a copy's new targets (CR 707.10c): the stack
/// object `o` is a copy.
fn copys_new_targets<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: ObjRef,
) -> bool {
    cx.g.regions()
        .slots
        .get(usize::from(o.slot))
        .is_some_and(|s| s.status & gx_state::zone::status::COPY != 0)
}

/// CR 707.10c, 115.7d: the answer that leaves target `i` of the spell `o` as
/// it is, when the frame at `at` chooses new targets for it and it has one
/// there: the seat or the slot + 16 its stored target names. The player may
/// leave a target unchanged even if it is illegal, so the answer is offered
/// beside the legal candidates and taken without the legality test.
pub(super) fn kept_answer<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: usize,
    o: ObjRef,
    i: usize,
) -> Result<Option<u32>, StepError> {
    if !renews_targets(cx, at)
        || must_change(cx, at)
        || gx_state::mutant::on("copy-target-must-change")
    {
        return Ok(None);
    }
    let v = super::targets_of(cx.g, o, i + 1).get(i).copied();
    let Some(v) = v.filter(|&v| v != crate::exec::UNCHOSEN) else {
        return Ok(None);
    };
    // Whether it has to change reads what the targets are (CR 115.7d).
    cx.pull(gx_view::derive::ViewId::Chars)?;
    if super::shared::has_to_change(cx, o, i) {
        return Ok(None);
    }
    let seats = cx.seats() as u32;
    Ok(Some(if v < seats {
        v
    } else {
        super::SLOT_BASE + u32::from(ObjRef::from_u32(v).slot)
    }))
}

/// The target decision's candidates for target `i` of `o` (CR 601.2c): the
/// listed legal ones, and for a copy's new targets the one it has (707.10c): in
/// the list while legal, else `DONE` keeps it.
pub(super) fn list_keeping<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: usize,
    (o, i): (ObjRef, usize),
    (specs, lookahead, by): (&[gx_prog::spell::Target], bool, u8),
    sink: &mut crate::legal::Sink,
) -> Result<(), StepError> {
    use super::candidates::feasible::joint;
    use crate::legal::{class, code};
    // A word in the filter form (#6522): its later places read the earlier targets.
    let fw =
        joint::filter_word(specs, i).filter(|_| !super::candidates::total::has_cap(cx, o.slot, i));
    // CR 115.3, 115.7: the one it has is not offered again once the copy has
    // chosen it for an earlier target of the same word.
    let mut keep = kept_answer(cx, at, o, i)?;
    if keep.is_some() && !gx_state::mutant::on("copy-kept-target-may-repeat") {
        // Engine point (CR 115.3, 707.10c): a place of a filter-form word may keep the
        // target an earlier place of its word now names.
        let word = fw.filter(|_| !gx_state::mutant::on("copy-filter-place-keeps-repeat"));
        if joint::code_repeats(cx, o, i)
            || word.is_some_and(|(lo, _)| joint::word_repeats(cx, o, (lo, i)))
        {
            keep = None;
        }
    }
    // CR 115.3, 601.2c: a change never leaves a later place of the word with no answer.
    if keep.is_some() && place_must_keep(cx, (o, i), (specs, by), fw)? {
        if !keeps_by_done_taken(cx, o.slot, i) {
            sink.push(super::candidates::upto::DONE);
        }
        return Ok(());
    }
    // The margin above judges a filter-form word's places, so the joint lookahead (which
    // asks a later place to change even when it may keep a target that left) is not read.
    let lookahead = lookahead && fw.is_none();
    let each = |c| {
        // The one it has is listed here while it is legal (CR 115.1).
        if keep == Some(c) {
            keep = None;
        }
        sink.push(code(class::CHOOSE, c));
        true
    };
    // A word "from a single graveyard" judges its later places itself.
    let mask = super::candidates::upto::mask_of(cx, o.slot);
    if let Some(word) = super::shared::word(specs, mask, i) {
        super::shared::list(cx, (o, i), (specs, word), each)?;
    } else {
        super::candidates::listed(cx, (specs, i), (o.slot, lookahead), (by, 0), each)?;
    }
    // CR 707.10c, 608.2b: one that is no longer legal (it left, say) is kept
    // by `DONE`, never listed as a target (the contract's `TARGET` row).
    if keep.is_some() && !keeps_by_done_taken(cx, o.slot, i) {
        sink.push(super::candidates::upto::DONE);
    }
    Ok(())
}

/// Whether place `i` of the copy `o` may only keep the target it holds (CR 115.3, 601.2c,
/// 707.10c; #6506): the run's margin (`cast::run::must_keep`) over the required places of
/// its word, when they share one spec. A later place that an earlier one displaced (took
/// the target it holds) must change, so the later places can all be answered while the
/// displaced ones are no more than the legal targets no place holds. Only a change from a
/// target that is not legal lowers that margin, by one: such a place changes while the
/// margin is above 0, and else is kept as it is, unasked (`nothing_to_choose`). A word in
/// the filter form (`fw`, `joint::filter_word`; #6522) is judged the same way, by the spec
/// of its first place.
fn place_must_keep<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (o, i): (ObjRef, usize),
    (specs, by): (&[gx_prog::spell::Target], u8),
    fw: Option<(usize, usize)>,
) -> Result<bool, StepError> {
    use super::candidates::upto;
    // Engine point (CR 115.3, 707.10c): a place may take the last target a later place
    // could move to, and that place is then posed with no answer.
    if gx_state::mutant::on("copy-place-strands-later") {
        return Ok(false);
    }
    let mask = upto::mask_of(cx, o.slot);
    let (lo, hi) = fw.unwrap_or_else(|| {
        let mut lo = i;
        while lo > 0 && upto::continues(mask, lo) {
            lo -= 1;
        }
        (lo, upto::word_end(mask, i, specs.len().min(8)))
    });
    let Some(spec) = specs.get(lo) else {
        return Ok(false);
    };
    let word = specs.get(lo..hi).unwrap_or(&[]);
    if hi - lo < 2
        || fw.is_none()
            && (spec.filter.needs & gx_prog::filter::needs::TARGETS != 0
                || word.iter().any(|t| t != spec))
    {
        return Ok(false);
    }
    // The values the places hold, and the codes a listing gives them.
    let ts = super::targets_of(cx.g, o, hi);
    let mut codes = [None; 8];
    for (c, &v) in codes.iter_mut().zip(&ts).take(hi) {
        *c = super::code_of(cx.g, v);
    }
    let earlier = ts.get(lo..i).unwrap_or(&[]);
    let (mut displaced, mut held) = (0usize, [None; 8]);
    // An "up to" place in use counts too: new targets are as many as the old (CR 115.7d).
    for k in i + 1..hi {
        let v = ts.get(k).copied().unwrap_or(crate::exec::UNCHOSEN);
        displaced += usize::from(v != crate::exec::UNCHOSEN && earlier.contains(&v));
        if let (Some(h), Some(&c)) = (held.get_mut(k), codes.get(k)) {
            *h = c;
        }
    }
    let live = codes.get(i).copied().flatten();
    let taken = codes.get(lo..i).unwrap_or(&[]);
    let (mut legal, mut spare) = (false, 0usize);
    super::candidates::candidates(cx, spec, o.slot, (by, 0), |c| {
        legal |= live == Some(c);
        let free = live != Some(c) && !taken.contains(&Some(c)) && !held.contains(&Some(c));
        spare += usize::from(free);
        true
    })?;
    Ok(!legal && displaced >= spare)
}

/// Whether `DONE` at target `i` of the stack object in `slot` is already an
/// "up to" answer (listed by `offer_done`) and so cannot also mean keeping.
fn keeps_by_done_taken<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
    i: usize,
) -> bool {
    let mask = super::candidates::upto::mask_of(cx, slot);
    super::candidates::upto::optional(mask, i)
}

/// CR 707.10c: answers `DONE` at a copy's new targets as keeping the target
/// it has (see [`done_keeps`]): the cursor moves on. False (no change) for any other answer.
pub(super) fn keep_by_done<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    action: u32,
) -> Result<bool, StepError> {
    let (at, o) = (f.at as usize, super::obj(cx, f));
    let i = cx.read(at + super::CURSOR, 1) as usize;
    if action != super::candidates::upto::DONE || f.pc != stage::TARGETS || !renews_targets(cx, at)
    {
        return Ok(false);
    }
    // CR 115.7d: the rest of a word does not stay as it is once its first target left it.
    if done_tears(cx, at, o, i)? {
        return Err(StepError::OutOfRange);
    }
    if !done_keeps(cx, at, o, i)? {
        return Ok(false);
    }
    cx.set(at + super::CURSOR, 1, i as u64 + 1)?;
    Ok(true)
}

/// CR 707.10c: a place of a copy's new targets for which nothing is listed keeps
/// what it has, and the cursor moves on. False (no change) for a frame that does not
/// choose new targets.
#[cold]
pub(in crate::control) fn keep_unlisted<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<bool, StepError> {
    let at = f.at as usize;
    if f.pc != stage::TARGETS || !renews_targets(cx, at) {
        return Ok(false);
    }
    let i = cx.read(at + super::CURSOR, 1);
    cx.set(at + super::CURSOR, 1, i + 1)?;
    Ok(true)
}

/// CR 707.10c, 115.7d: `DONE` answers target `i` of `o` as keeping the target
/// it has, and the next place is asked, when the frame at `at` chooses new
/// targets and the target is not listed: it is not legal. At an "up to" place
/// `DONE` otherwise leaves the rest of the word as it is.
pub(super) fn done_keeps<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: usize,
    o: ObjRef,
    i: usize,
) -> Result<bool, StepError> {
    let Some(kept) = kept_answer(cx, at, o, i)? else {
        return Ok(false);
    };
    if !keeps_by_done_taken(cx, o.slot, i) {
        return Ok(true);
    }
    let prog = cx.env.derive.prog;
    let spec = super::spell_of(cx.g, prog, o.slot).and_then(|s| s.targets.get(i).copied());
    let Some(spec) = spec else {
        return Ok(false);
    };
    let by = super::controller(cx.g, o);
    let mut legal = false;
    super::candidates::candidates(cx, &spec, o.slot, (by, 0), |c| {
        legal |= c == kept;
        true
    })?;
    Ok(!legal)
}

/// Whether `DONE` at the "up to" place `i` of `o`, which leaves the rest of its word as it is,
/// would leave a place the new targets before it made illegal (CR 115.3, 115.7d;
/// `cast::shared`). A target that was illegal already is kept alone ([`done_keeps`]).
pub(super) fn done_tears<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: usize,
    o: ObjRef,
    i: usize,
) -> Result<bool, StepError> {
    Ok(keeps_by_done_taken(cx, o.slot, i)
        && super::shared::rest_torn(cx, o, i)
        && !done_keeps(cx, at, o, i)?)
}

/// CR 707.10c: whether the copy `o`'s target at the frame's cursor has
/// nothing to choose: the one answer listed is the target it has, so leaving
/// it as it is is the only way to go on and no decision is posed. A target
/// with another answer (a legal one beside it, or an up-to target's `DONE`)
/// is asked as before; so is any target of a spell that is not a copy's
/// new targets.
pub(super) fn nothing_to_choose<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    o: ObjRef,
) -> Result<bool, StepError> {
    let at = f.at as usize;
    if !renews_targets(cx, at) || gx_state::mutant::on("copy-target-always-asked") {
        return Ok(false);
    }
    let i = cx.read(at + super::CURSOR, 1) as usize;
    let Some(kept) = kept_answer(cx, at, o, i)? else {
        return Ok(false);
    };
    let mut codes = [0u32; 2];
    let mut sink = crate::legal::Sink::all(&mut codes);
    super::enumerate(cx, f, crate::control::DecisionKind::Choose, &mut sink)?;
    let n = sink.count();
    Ok(n == 1
        && (codes[0] == crate::legal::code(crate::legal::class::CHOOSE, kept)
            || codes[0] == super::candidates::upto::DONE && done_keeps(cx, at, o, i)?))
}

/// Stage 4 (CR 601.2e) of a `Cast` frame over `o`: a copy's new targets end
/// here, each judged as it was chosen and the ones left as they were allowed
/// to be illegal (707.10c); a changed target (115.7a) rolls back to the old
/// one when illegal. `None` when the cast goes on to its payment.
pub(super) fn check<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    o: ObjRef,
    spell: &gx_prog::spell::Spell<'_>,
) -> Result<Option<Flow>, StepError> {
    let at = f.at as usize;
    let stale = renews_targets(cx, at) && cx.read(at + FLAGS, 1) as u8 & flag::STALE_TARGET != 0;
    if stale || renews_targets(cx, at) && copys_new_targets(cx, o) {
        return new_targets_chosen(cx, f).map(Some);
    }
    // CR 608.2b: each target was legal as it was chosen, and only a departure (CR 800.4a) changes one in
    // the middle of the cast. That is seen as the spell resolves, as of an activated ability.
    if !super::modes::targets_legal(cx, o, spell)? && !super::super::leave::gone_since(cx, at) {
        return super::abandon(cx, f).map(Some);
    }
    if cx.read(at + FLAGS, 1) as u8 & flag::NEW_TARGETS != 0 {
        return new_targets_chosen(cx, f).map(Some);
    }
    Ok(None)
}

/// The end of a copy's new targets, or of the new targets of a spell or ability
/// on the stack: the mark closes and the frame pops back to the `Resolve` frame,
/// whose routine goes on. A copy's targets are heard whole, as it is put on the
/// stack with them (CR 707.10c), of a changed spell's the ones it did not have
/// ([`newly_aimed`]). Neither is a crime (CR 700.13).
pub(super) fn new_targets_chosen<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<Flow, StepError> {
    let o = ObjRef::from_u32(cx.read(f.at as usize + super::OBJ, 4) as u32);
    let seat = cx.read(f.at as usize + super::SEAT, 1) as u8;
    let h = MarkHandle(cx.read(f.at as usize + MARK, 4) as u32);
    let copy = copys_new_targets(cx, o);
    // Read while the mark is open: its records are the old targets.
    let (aimed, n) = if copy {
        ([0; MAX_TARGETS], 0)
    } else {
        newly_aimed(cx, o, h)
    };
    close_mark_logged::<J, L, G>(cx.g, cx.log, h)
        .map_err(|e| StepError::Emit(gx_state::event::EmitError::Mark(e)))?;
    cx.pop()?;
    // Engine point (CR 700.13, 707.10): new targets are a crime like a cast's.
    if gx_state::mutant::on("new-targets-a-crime") {
        crate::trigger::becomes_target::targeted(cx, o, seat)?;
        return Ok(Flow::Continue);
    }
    if copy {
        crate::trigger::becomes_target::new_targets(cx, o, seat)?;
    } else if n != 0 {
        // Engine point (CR 702.21a): the player who chose stands for the
        // spell's controller.
        let by = if gx_state::mutant::on("changed-target-heard-by-chooser") {
            seat
        } else {
            super::controller(cx.g, o)
        };
        crate::trigger::becomes_target::changed(cx, o, by, aimed.get(..n).unwrap_or(&[]))?;
    }
    Ok(Flow::Continue)
}

/// The distinct objects and players the spell `o` targets now and did not when mark `h`
/// opened, before its new targets were chosen (CR 115.7), and how many: an
/// object that stays a target, at the same place or another, does not become
/// one. The old targets are the mark's own records, so no state holds them.
#[cold]
#[inline(never)]
fn newly_aimed<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: ObjRef,
    h: MarkHandle,
) -> ([u32; MAX_TARGETS], usize) {
    let (mut new, mut n) = ([0; MAX_TARGETS], 0);
    let r = cx.g.regions();
    let run = r
        .slots
        .get(usize::from(o.slot))
        .and_then(|s| gx_state::event::emit::stack_word::run(s.targets_at));
    let Some((first, count)) = run else {
        return (new, n);
    };
    let now = |i: usize| r.targets.get(i).map_or(0, |t| t.to_u32());
    // Engine points (CR 702.21a, 115.7d): a target left as it is becomes one
    // again; so does one whose old place was written before its new one.
    let kept_again = gx_state::mutant::on("kept-target-heard-again");
    let late = gx_state::mutant::on("traded-target-heard-again");
    for i in first..first + count {
        let v = now(i);
        let had = |j: usize| {
            let old = r.mb.word_at_mark(h, pool::TARGETS, j);
            old.filter(|_| !(late && j < i)).unwrap_or_else(|| now(j)) == v
        };
        if (kept_again || !(first..first + count).any(had))
            && !new.get(..n).unwrap_or(&[]).contains(&v)
            && let Some(dst) = new.get_mut(n)
        {
            *dst = v;
            n += 1;
        }
    }
    (new, n)
}
