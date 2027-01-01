//! `gx-core::control::cast`: Cast (CR 601, 605).
//!
//! Design: [05-cast-resolve.md](../../../../docs/hld/05-cast-resolve.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).
//!
//! The `Cast` frame (05-cast-frame.toml) runs CR 601.2a to 601.2i as stages
//! in the header's pc. [`begin`] opens the journal's undo mark first, then
//! pushes the frame, so a rollback removes the frame, the spell's move to
//! the stack and every payment together (CR 601.2, 734; D6):
//!
//! | pc | stage | CR |
//! |---|---|---|
//! | 0 | propose: `PushSpell` | 601.2a |
//! | 1 | announce: modes, alternative and additional costs (none read yet) | 601.2b |
//! | 2 | targets: one `Choose`-class decision per target, posed by this frame; each written by `StackWord` | 601.2c |
//! | 4 | check: every target still legal, else rollback | 601.2e |
//! | 5 | total: the locked cost into the cost plan's pips | 601.2f |
//! | 6 | mana window: mana abilities, then pay | 601.2g, 605.3a |
//! | 7 | pay: the pool pays the plan, else rollback | 601.2h |
//! | 8 | become cast: `CastCommitted`, close the mark, priority to the caster | 601.2i, 117.3c |
//! | 9 | costs: the non-mana leg of an alternative, additional, kicker or spliced cost (run after 7, before 8) | 601.2b, 601.2h, 702.33a |
//!
//! Stage 6 is the mana window (601.2g): when the caster has a mana ability
//! (the compile-time bit, 605.1a) it may activate, a `Choose`-class decision
//! lists those abilities (class `MANA`) and, once the pool pays the locked
//! total, `DONE`; each activation runs in an `Activate` frame above this one
//! (605.3b). [`list`] is the priority listing's direct scan, standing in for
//! `cast_cand`; it and the frame call the same tests ([`castable`], `mana::plan`,
//! `target::legal`), so a listed cast reaches stage 8 whenever its targets exist.

use core::mem::offset_of;

use gx_prog::spell::{Pips, Spell};
use gx_state::event::emit::close_mark_logged;
use gx_state::event::{EmitStore, Event, EventKind as K, stack_word};
use gx_state::journal::{FullLog, Journal, MarkHandle};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::store::d04_control_stack::{FrameHeader, FramePriority};
use gx_state::store::d05_cast_resolve::CastFrame;
use gx_state::store::d13_multiplayer::SeatHeader;
use gx_state::zone;

use super::{Ask, Ctx, Decision, DecisionKind, Flow, FrameKind, FrameRef, GameStore, StepError};
use crate::legal::{Sink, arg_of, class, class_of, code};
use crate::{cost, mana, target};

mod affinity;
pub(in crate::control) mod announce;
pub mod autopay;
pub(super) mod ban;
mod behold_leg;
mod blight_leg;
pub mod candidates;
pub(crate) mod chooser;
pub mod convoke;
pub(crate) mod cost_link;
mod cost_x;
pub(super) mod costmods;
pub(crate) mod costs;
pub(crate) mod count;
pub mod delve;
pub(in crate::control) mod divide;
mod facedown;
pub(in crate::control) mod faces;
mod flash;
mod flash_for;
mod flex;
mod forage_leg;
mod fused_cost;
mod gift;
mod kick;
pub(crate) mod legend;
mod list_help;
mod mode_cost;
pub(crate) mod modes;
mod must;
pub(crate) mod noted;
pub(in crate::control) mod on_stack;
pub(crate) mod origin;
pub(crate) mod origin_sig;
pub mod paid_cost;
pub(crate) mod paid_object;
mod per_target;
pub(crate) mod places;
mod price;
pub(super) mod question;
mod required_cost;
pub(crate) mod reserve;
pub(crate) mod run;
pub(in crate::control) mod several;
pub(super) mod shared;
pub(crate) mod splice;
mod splice_legs;
pub(crate) mod suspend;
pub(super) mod tap_leg;
mod target_pay;
mod targets;
mod timing;
pub(super) mod total;
pub(crate) mod turn_bound;
mod twice;
mod walk;
mod x_leg;
use announce::{Announce, announce_answer, announce_list, announcing};
pub use announce::{mode_of, share_of, unkicked_mask};
pub use autopay::autopay_on;
pub(crate) use faces::options as face_options;
pub use faces::{arg as operand, split};
pub use list_help::list;
pub(in crate::control) use list_help::{Reads, list_with_afford, relist_moved, walk_of};
pub(crate) use origin::inactive_alt_mask;
pub use origin::ruled::would_auto_take;
pub(in crate::control) use origin::top_permit::spend_sources;
pub(in crate::control) use origin::{ruled::RecAt, spend::Spend};
pub(super) use required_cost::additional_leg;
pub use required_cost::{UNSAID, nth_way, way_of};
pub(crate) use targets::code_of;
pub use targets::{targets_of, targets_run};
use timing::{header_byte, main_phase, stack_empty};
pub(super) use total::spent_as;
mod begin;
mod resolving;
mod until_cast;
pub use begin::{Ready, begin, chosen, open, push_spell};
pub(crate) use resolving::face_payable;
pub(super) use resolving::keep_unlisted;
pub use resolving::{
    begin_must_change, begin_new_targets, begin_resolving, begin_resolving_as,
    begin_resolving_madness, begin_resolving_transformed, flag,
};

pub(in crate::control) use walk::SlotWalk;

const H: usize = FrameHeader::SIZE;
const OBJ: usize = offset_of!(CastFrame, obj);
const SEAT: usize = offset_of!(CastFrame, seat);
const CURSOR: usize = offset_of!(CastFrame, cursor);
const N_TGT: usize = offset_of!(CastFrame, n_tgt);
const MARK: usize = offset_of!(CastFrame, mark);
const PLAN: usize = offset_of!(CastFrame, plan);
const PART: usize = offset_of!(CastFrame, part);
/// The frame's `flags` byte.
const FLAGS: usize = offset_of!(CastFrame, flags);
const MODES: usize = offset_of!(CastFrame, modes);
const FROM: usize = offset_of!(CastFrame, from);
/// The frame's `face` and `cast_as` bytes, read as one u16 (PushSpell's `c`).
const FACE: usize = offset_of!(CastFrame, face);
/// Modes a mode word can name (`1 << v`), below the mark of a word that is a fact of the cast.
const MAX_MODES: u32 = 30;
const _: () = assert!(1 << MAX_MODES == gx_state::event::stack_word::AS_CAST);
/// The cost plan's `x` (05-cost-plan.toml): 601.2b and a power cost write it.
pub(super) const X_AT: usize = PLAN + 14;
/// The cost plan's `addl` (05-cost-plan.toml: optional additional costs, 601.2b).
const ADDL_AT: usize = PLAN + 18;

/// Stage numbers in the frame header's pc.
pub mod stage {
    /// 601.2a.
    pub const PROPOSE: u16 = 0;
    /// 601.2b: modes, then X.
    pub const ANNOUNCE: u16 = 1;
    /// 601.2c.
    pub const TARGETS: u16 = 2;
    /// 601.2d: one share per target.
    pub const DIVIDE: u16 = 3;
    /// 601.2e.
    pub const CHECK: u16 = 4;
    /// 601.2f.
    pub const TOTAL: u16 = 5;
    /// 601.2g: the mana window.
    pub const MANA: u16 = 6;
    /// 601.2h.
    pub const PAY: u16 = 7;
    /// 601.2i.
    pub const COMMIT: u16 = 8;
    /// 601.2b, 601.2h: the cost's non-mana parts, between `PAY` and
    /// `COMMIT`: mana abilities come before any part is paid (601.2g).
    pub const COSTS: u16 = 9;
}

/// A target code's operand: seat `s` is `s`, slot `i` is `i + 16`.
const SLOT_BASE: u32 = crate::legal::operand::OBJECT_BASE;

fn spell_of<'p, G: EmitStore>(
    g: &mut G,
    prog: &'p dyn gx_view::derive::Program,
    slot: u16,
) -> Option<Spell<'p>> {
    origin::madness::spell_of(g, prog, slot)
}

/// [`spell_of`] for the frame's context: the madness `{X}` read only when the
/// program has a madness card (`Env::has_madness`), and with what its permission has it cost more.
#[inline(always)]
pub(in crate::control::cast) fn spell_for<
    'p,
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    prog: &'p dyn gx_view::derive::Program,
    f: FrameRef,
    slot: u16,
) -> Option<Spell<'p>> {
    let mut spell = if cx.env.has_madness {
        spell_of(cx.g, prog, slot)
    } else {
        plain_spell_of(cx.g, prog, slot)
    };
    if let Some(s) = &mut spell {
        origin::top_permit::cost::raise(cx, f, s);
    }
    spell
}

/// The frame's spell: at `stage::PROPOSE` the face named by `face` (601.2a).
fn frame_spell<'p, J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, 'p, J, L, G, C>,
    f: FrameRef,
    slot: u16,
    face: u32,
) -> Option<Spell<'p>> {
    let prog = cx.env.derive.prog;
    if f.pc != stage::PROPOSE {
        spell_for(cx, prog, f, slot)
    } else if cx.env.has_madness {
        origin::madness::spell_at(cx.g, prog, slot, face)
    } else {
        faces::spell_at(cx.g, prog, slot, face as u8)
    }
}

/// [`spell_of`] for a program with no madness card (`Env::has_madness` false).
fn plain_spell_of<'p, G: EmitStore>(
    g: &mut G,
    prog: &'p dyn gx_view::derive::Program,
    slot: u16,
) -> Option<Spell<'p>> {
    let (at, cast_as) = {
        let s = g.regions().slots.get(slot as usize)?;
        if s.stack_source != 0 {
            return ability_effect(prog, s);
        }
        ((s.card, s.face), s.cast_as)
    };
    facedown::cast_spell(prog, at, cast_as)
}

/// The effect of the ability on the stack `s`, whose targets a frame asks again
/// (CR 115.7, 707.10c): an ability has no card of its own to read a spell from.
#[cold]
#[inline(never)]
fn ability_effect<'p>(
    prog: &'p dyn gx_view::derive::Program,
    s: &gx_state::store::d01_store_identity_zones::Slot,
) -> Option<Spell<'p>> {
    // Engine point (CR 707.10c): wrong, an ability's copy keeps its targets, asks nothing.
    if gx_state::mutant::on("ability-new-targets-skipped") {
        return None;
    }
    super::resolve::effect_of(prog, s)
}

/// The controller of stack object `o` (the caster, 601.2a).
fn controller<G: EmitStore>(g: &mut G, o: ObjRef) -> u8 {
    g.regions()
        .slots
        .get(usize::from(o.slot))
        .map_or(0, |s| s.controller())
}

/// The cost `spell` locks at 601.2f before cost statics (`costmods`): its mana cost and
/// additional cost, less `red`, the spell's own reduction ([`origin::own_reduction`]).
pub fn locked_total(spell: &Spell<'_>, red: &Pips) -> Pips {
    cost::total(&spell.cost, &[spell.additional], &[0; 8], red)
}

/// Whether `seat` may cast the card in `slot` now: in its hand, a spell,
/// timing (CR 117.1a, 307.5), a legal candidate for every target
/// (CR 601.2c) and a payable total (CR 601.2g). The listing and the frame
/// share it (05 "no dead end").
pub fn castable<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
) -> Result<bool, StepError> {
    if cx.env.has_casting {
        castable_with::<_, _, _, _, true>(cx, seat, slot)
    } else {
        castable_with::<_, _, _, _, false>(cx, seat, slot)
    }
}

/// [`castable`] for a program with casting records (`CASTING`) or none.
fn castable_with<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    const CASTING: bool,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
) -> Result<bool, StepError> {
    // 601.2f, 118.7: a program with cost modifiers has its own listing.
    let prog = cx.env.derive.prog;
    match (prog.has_cost_mods(), cx.env.flex_pips) {
        (false, false) => {
            one_listing::<_, _, _, _, false, false, CASTING>(cx, seat, slot, 0, &mut Listing::new())
        }
        (true, false) => {
            one_listing::<_, _, _, _, true, false, CASTING>(cx, seat, slot, 0, &mut Listing::new())
        }
        (false, true) => {
            one_listing::<_, _, _, _, false, true, CASTING>(cx, seat, slot, 0, &mut Listing::new())
        }
        (true, true) => {
            one_listing::<_, _, _, _, true, true, CASTING>(cx, seat, slot, 0, &mut Listing::new())
        }
    }
}

static EMPTY_SUPPLY: mana::Supply = mana::Supply::of([0; gx_state::event::mana::CELLS]);

/// A way to cast that is not the printed cast from a hand.
#[derive(Clone, Copy)]
pub(in crate::control) enum Way {
    /// The face's alternative cost.
    Alternative,
    /// The cost at that place, which a rule gives (CR 118.9): the `.1`-th of them, counted from 1; 0 for the one of
    /// the permission the card is cast by.
    Given(origin::ruled::RecAt, u8),
    /// A permission of a graveyard card: the face and the mode of its cast code (CR 702.34a, 702.127a).
    Yard(u8, u8),
}

impl Way {
    /// The hybrid and Phyrexian symbols of the cost that a cast of `card` this way pays, `face` the
    /// one with the alternative cost ([`flex::symbols`]).
    fn symbols(
        self,
        prog: &dyn gx_view::derive::Program,
        (card, face): (u16, u8),
    ) -> &[gx_prog::spell::FlexPip] {
        let ((face, mode), alt) = match self {
            Self::Given(at, _) => return origin::ruled::symbols(prog, at),
            Self::Alternative => ((face, 0), true),
            Self::Yard(face, mode) => (question::named(face, mode), false),
        };
        flex::symbols(prog, (card, face, mode), alt)
    }
}

/// What one listing computes once (audit W4B-3, W4B-5): the seat's mana
/// potential, and whether the last card's locked total was payable from it,
/// keyed by its card and face (a hand often holds copies of one card).
struct Listing<const MODS: bool, const FLEX: bool> {
    cells: Option<[u32; gx_state::event::mana::CELLS]>,
    full: Option<mana::Supply>,
    met: Option<super::activate::Met>,
    exact: bool,
    paid: Option<(u16, u8, bool)>,
    paid_more: Option<list_help::PaidSpill>,
    seats_only: Option<(u16, u8)>,
    active: Option<costmods::Active>,
    tried: bool,
    window: Option<(bool, bool)>,
    no_perm: Option<bool>,
    sources: Option<super::player_rules::Sources>,
    plain: Option<super::activate::PlainMemo>,
    /// The graveyard cards a cast being tested holds back: no cost leg of a
    /// mana ability may count the card cast or the cards its cost exiles (CR
    /// 601.2a, 601.2h, 702.138a; `origin::printed_testable_for`).
    yard: Option<list_help::YardHold>,
    /// The listing's own potential, `met` and `exact` while a walk without
    /// [`yard`](Self::yard) stands in for them (`Listing::hold_back`).
    shared: Option<(mana::Supply, super::activate::Met, bool)>,
    /// Whether some face was paid for with symbols or with help an effect grants ([`twice`]).
    helped: bool,
    /// The way being tested, where it is not the printed cast: what the judge is asked about
    /// (`Listing::asks`).
    way: Option<Way>,
    /// How the permission of the cast being tested lets mana be spent on it (CR 609.4b): one that is held on
    /// a card in exile; the rules over the seat's casts are asked beside it (`top_permit::listed`).
    held: Spend,
    /// The mana that the permission of the cast being tested has it cost more, for whichever of the card's costs
    /// (CR 118.9d, 601.2f).
    more: Pips,
    /// The price of the cast being tested where the judge finds none itself: from a zone it does not read, kicked, or as
    /// something resolves ([`twice::placed`]).
    placed: Option<Placed>,
    /// The cast is tested with a kicker paid, for whatever cost (CR 702.33d).
    kicked: bool,
}

/// What a cast costs, as its test has it ([`Listing::placed`]).
#[derive(Clone, Copy)]
struct Placed {
    /// The cost of the way it is cast, and what is beside it.
    cost: Pips,
    more: Pips,
    /// Whether that is the printed cost.
    printed: bool,
    /// The cost has an X, whose least value with a target the judge does not know.
    x: bool,
    /// Whether it is kicked: the part of the kicker that is no mana is [`origin::kick_part`].
    kicked: bool,
}

impl Placed {
    fn of(spell: &Spell<'_>, printed: bool, kicked: bool) -> Self {
        Self {
            cost: spell.cost,
            more: spell.additional,
            printed,
            x: spell.x != 0,
            kicked,
        }
    }
}

impl<const MODS: bool, const FLEX: bool> Listing<MODS, FLEX> {
    /// Nothing computed yet: writes only `None` tags, zeroing no `Supply`.
    #[inline]
    fn new() -> Self {
        Self {
            cells: None,
            full: None,
            met: None,
            exact: true,
            paid: None,
            paid_more: None,
            seats_only: None,
            active: None,
            tried: false,
            window: None,
            no_perm: None,
            sources: None,
            plain: None,
            yard: None,
            shared: None,
            helped: false,
            way: None,
            held: Spend::No,
            more: [0; 8],
            placed: None,
            kicked: false,
        }
    }

    #[inline(always)]
    pub(super) fn get_paid(&self, card: u16, face: u8) -> Option<bool> {
        if let Some((c, f, ok)) = self.paid {
            if (c, f) == (card, face) {
                return Some(ok);
            }
            if let Some(more) = &self.paid_more {
                return more.get(card, face);
            }
        }
        None
    }

    /// [`get_paid`](Self::get_paid) for one more copy, but for one that has an answer of its own.
    #[inline(always)]
    fn answered(&self, own: bool, (card, face): (u16, u8)) -> Option<bool> {
        if own { None } else { self.get_paid(card, face) }
    }

    #[inline(always)]
    pub(super) fn note_paid(&mut self, card: u16, face: u8, ok: bool) {
        if let Some(prev) = self.paid
            && (prev.0, prev.1) != (card, face)
        {
            self.spill_paid(prev);
        }
        self.paid = Some((card, face, ok));
    }

    #[cold]
    #[inline(never)]
    fn spill_paid(&mut self, prev: (u16, u8, bool)) {
        self.paid_more
            .get_or_insert_with(list_help::PaidSpill::new)
            .push(prev.0, prev.1, prev.2);
    }

    #[cold]
    #[inline(never)]
    pub(super) fn set_paid(&mut self, card: u16, face: u8, ok: bool) {
        if let Some((c, f, cur)) = &mut self.paid
            && (*c, *f) == (card, face)
        {
            *cur = ok;
            return;
        }
        if let Some(more) = &mut self.paid_more
            && more.update(card, face, ok)
        {
            return;
        }
        self.note_paid(card, face, ok);
    }

    #[inline(always)]
    pub(super) fn clear_paid(&mut self) {
        self.paid = None;
        self.paid_more = None;
    }

    #[inline(always)]
    pub(super) fn save_paid(&self) -> (Option<(u16, u8, bool)>, Option<list_help::PaidSpill>) {
        (self.paid, self.paid_more)
    }

    #[inline(always)]
    pub(super) fn restore_paid(
        &mut self,
        saved: (Option<(u16, u8, bool)>, Option<list_help::PaidSpill>),
    ) {
        (self.paid, self.paid_more) = saved;
    }

    #[inline]
    pub(super) fn has_pot(&self) -> bool {
        self.cells.is_some() || self.full.is_some()
    }

    #[inline]
    pub(super) fn fill_pot<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &mut self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        seat: u8,
    ) -> Result<(), StepError> {
        let cells = self.cells.insert([0u32; gx_state::event::mana::CELLS]);
        match list_help::cells_only(cx, seat, cells, self.plain.as_mut()) {
            Ok(true) => Ok(()),
            Ok(false) => {
                self.cells = None;
                self.fill_pot_full(cx, seat)
            }
            Err(e) => {
                self.cells = None;
                Err(e)
            }
        }
    }

    /// [`pays`](Self::pays), or, when the listing's walk gave a life-cost mana
    /// ability less life than it could use or chose what a tap leg took, by a
    /// walk for this payment alone (`activate::pays_again`, CR 119.4, 605.3a).
    #[inline(always)]
    pub(super) fn pays_at<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        seat: u8,
        pips: &Pips,
        admit: u128,
    ) -> Result<bool, StepError> {
        Ok(self.pays(pips, admit)
            || (self.met.as_ref().is_some_and(|m| m.walks_again())
                && self.pays_held(cx, seat, pips, admit)?))
    }

    #[inline(always)]
    pub(super) fn pays(&self, pips: &Pips, admit: u128) -> bool {
        if let Some(c) = &self.cells {
            mana::pays_cells(c, pips, admit)
        } else if let Some(s) = &self.full {
            mana::pays(s, pips, admit)
        } else {
            false
        }
    }
}

/// [`castable`] with the seat's mana potential computed at most once per
/// listing, not once per hand card, and the payability of the same card's
/// locked total reused ([`Listing`]).
#[inline(always)]
fn castable_in<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    const MODS: bool,
    const FLEX: bool,
    const CASTING: bool,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    face: u8,
    memo: &mut Listing<MODS, FLEX>,
) -> Result<bool, StepError> {
    let (card, in_hand, _) = faces::read_card(cx.g, seat, slot);
    castable_card::<_, _, _, _, MODS, FLEX, CASTING>(cx, seat, slot, (card, in_hand), face, memo)
}

/// Card types that are never cast (02 type bits): conspiracy, land, phenomenon,
/// plane, scheme, vanguard (CR 305.9, 311.2, 312.2, 313.2, 314.2, 315.3).
pub(crate) const UNCASTABLE: u16 = 1 << 2 | 1 << 8 | 1 << 9 | 1 << 10 | 1 << 12 | 1 << 14;

/// The spell of the `Cast` frame `f` and its caster.
pub(super) fn frame_spell_of<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> (ObjRef, u8) {
    (obj(cx, f), cx.read(f.at as usize + SEAT, 1) as u8)
}

pub(in crate::control) fn obj<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> ObjRef {
    ObjRef::from_u32(cx.read(f.at as usize + OBJ, 4) as u32)
}

/// Rolls the cast back to its mark (CR 601.2, 734.1): the frame, the spell's
/// move and every payment are undone; the seat keeps priority.
pub fn abandon<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<Flow, StepError> {
    let h = MarkHandle(cx.read(f.at as usize + MARK, 4) as u32);
    super::leave::back_to(cx, h)?;
    // Engine point (CR 734.2): the seat whose cast was reversed loses priority.
    if gx_state::mutant::on("reversal-passes-priority") {
        let seat = cx.read(f.at as usize + SEAT, 1) as u8;
        super::priority::pass_after_reversal(cx, seat)?;
    }
    Ok(Flow::Continue)
}

/// The `Cast` frame's handler: runs the stage in its pc.
#[inline(never)]
pub fn run<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<Flow, StepError> {
    let at = f.at as usize;
    let seat = cx.read(at + SEAT, 1) as u8;
    let prog = cx.env.derive.prog;
    let o = obj(cx, f);
    // 601.2a: before the spell moves, the frame names the face cast.
    let face = cx.read(at + FACE, 2) as u32;
    let mut spell = frame_spell(cx, f, o.slot, face);
    if let Some(s) = &mut spell {
        origin::own_x(cx.g, prog, o.slot, s);
    }
    let Some(spell) = spell else {
        return abandon(cx, f);
    };
    match f.pc {
        // CR 601.2a: which permission is used is announced first.
        stage::PROPOSE if cx.read(at + PART, 1) != 0 => Ok(ask(seat)),
        stage::PROPOSE => propose(cx, f, o, &spell, seat),
        stage::ANNOUNCE => {
            if let Some(flow) = origin::announce(cx, f, o, &spell)? {
                return Ok(flow);
            }
            if cx.read(at + PART, 1) == 0
                && let Some(flow) = kick::advance(cx, f, o, &spell, seat)?
            {
                return Ok(flow);
            }
            if let Some(flow) = gift::advance(cx, f, &spell, seat)? {
                return Ok(flow);
            }
            let part = cx.read(at + PART, 1) as u8;
            if announcing(&spell, part, x_leg::announces_frame(cx, f, o.slot)).is_some()
                || flex::pending(cx, f, o).is_some()
            {
                return Ok(ask(modes::chooser::asked(cx, f, (&spell, part), seat)));
            }
            splice::Ops(cx).advance_or_targets(f, seat)
        }
        stage::DIVIDE => {
            let i = cx.read(at + CURSOR, 1) as usize;
            if let Some(next) = divide::next(cx.g, (prog, cx.env.has_casting), &spell, o, i) {
                if next != i {
                    cx.set(at + CURSOR, 1, next as u64)?;
                }
                return Ok(ask(seat));
            }
            cx.set_pc(f.at, stage::CHECK).map(|()| Flow::Continue)
        }
        stage::TARGETS => modes::targets_stage(cx, f, o, &spell, seat),
        stage::CHECK => {
            if let Some(flow) = resolving::check(cx, f, o, &spell)? {
                return Ok(flow);
            }
            // CR 601.2e: a legend that is gone, or a rule against such a spell.
            let from = cx.read(at + FROM, 1) as u8;
            if !legend::slot_allowed(cx, o.slot, seat)? || !ban::allows(cx, o, seat, from)? {
                return abandon(cx, f);
            }
            // CR 601.2c, 603.2: they are targets now, before a cost can take one of them, or what
            // hears it, away. The triggers wait inside the cast's mark, which undoes them with it.
            crate::trigger::becomes_target::chosen(cx, o, seat)?;
            cx.set_pc(f.at, stage::TOTAL).map(|()| Flow::Continue)
        }
        stage::TOTAL => total::total(cx, f, o, &spell),
        stage::COSTS => cx.costing(f, |cx| costs::run(cx, f, o, seat)),
        stage::MANA => {
            total::respend(cx, f)?;
            pay::open(cx, f, seat)
        }
        stage::PAY => {
            // CR 118.3a, 601.2h: the caster says which mana is spent.
            if super::spend::asks(cx, f)?
                && flex::can_pay_owed(cx, f, seat)
                && super::question::packed::window::payable(cx, f) != Some(false)
            {
                return Ok(ask(seat));
            }
            pay_pool(cx, f, (o, seat))
        }
        stage::COMMIT => commit(cx, f, (o, &spell), seat),
        _ => Err(StepError::BadFrame(f.at)),
    }
}

/// Pays the mana of the cast in frame `f` from the pool (CR 601.2h). What delve pays after the other parts is left
/// out of it ([`delve::after`]).
fn pay_pool<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (o, seat): (ObjRef, u8),
) -> Result<Flow, StepError> {
    let (mut t, mut later) = (cx.read_plan(f.at as usize), 0);
    let admit = super::admit::admit(cx, f)?;
    let mut paid = mana::pay_cells(cx, seat, &t, admit)?;
    if paid.is_none()
        && let Some(n) = delve::after::owed(cx, f, seat)?
    {
        (t.generic, later) = (t.generic - n, n);
        paid = mana::pay_cells(cx, seat, &t, admit)?;
    }
    let Some(paid) = paid else {
        return abandon(cx, f);
    };
    delve::after::settle(cx, f, later)?;
    paid_mana(cx, f, (o, seat), paid)
}

/// What the mana spent on the spell leaves behind, then the stage after it (CR 601.2h).
fn paid_mana<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (o, seat): (ObjRef, u8),
    (cells, take): mana::Paid,
) -> Result<Flow, StepError> {
    mana::rider::record_spent(cx, o, &cells, &take)?;
    if cx.env.derive.prog.has_mana_spent() {
        mana::spent::record(cx, o, &cells, &take)?;
    }
    // CR 700.14: mana spent on a spell counts toward expending.
    let paid = take.iter().map(|&n| u32::from(n)).sum();
    crate::trigger::expend::record(cx, seat, paid)?;
    costs::after_pay(cx, f, o)
}

/// Pays with the mana the caster's answer `action` names (CR 118.3a, 601.2h).
fn pay_as_said<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    action: u32,
) -> Result<(), StepError> {
    let way = super::spend::answered(cx, f, action)?;
    let (o, seat) = frame_spell_of(cx, f);
    let cells = mana::pool(cx.g, seat);
    let paid = mana::spend(cx, seat, (cells, way))?;
    delve::after::settle(cx, f, 0)?;
    paid_mana(cx, f, (o, seat), paid).map(|_| ())
}

/// Stage 0 (601.2a): `PushSpell` through `act`, then the card's new
/// object on the stack, the target count and the next stage.
fn propose<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    o: ObjRef,
    spell: &Spell<'_>,
    seat: u8,
) -> Result<Flow, StepError> {
    let at = f.at as usize;
    // 601.2a through `act` (D4), so
    // replacements and triggers see the move. [`flag::PUSHED`] is
    // set first: a proposal that waits in a `Replace` frame comes
    // back here and only reads the result.
    let fl = cx.read(at + FLAGS, 1) as u8;
    if fl & flag::PUSHED == 0 {
        cx.set(at + FLAGS, 1, u64::from(fl | flag::PUSHED))?;
        // 601.2a, 709.3, 712.8b, 716.3, 708.4, 702.168b: `c` is the face cast
        // (low 8), its cast-as mode (bits 8..15), and for `FACE_DOWN` its
        // face-down profile (bits 16..23), which the fold writes on the stack
        // object.
        let face = cx.read(at + FACE, 2) as u32;
        let profile = if (face >> 8) as u8 == gx_state::event::emit::cast_as::FACE_DOWN
            && !gx_state::mutant::on("disguise-cast-plain-profile")
        {
            let card =
                cx.g.regions()
                    .slots
                    .get(usize::from(o.slot))
                    .map_or(0, |s| s.card);
            u32::from(cx.env.derive.prog.face_down_profile(card))
        } else {
            0
        };
        let ev = Event::new(K::PushSpell, 0)
            .with_a(o.to_u32())
            .with_b(u32::from(spell.routine))
            .with_c(face | (profile << 16))
            .with_seat(seat);
        if begin::push_spell(cx, f.at, ev)? == super::step::Proposed::Suspended {
            return Ok(Flow::Continue);
        }
    }
    // The card on the stack is a new object (400.7): its slot's
    // incarnation now. A move replaced away is no cast.
    let r = cx.g.regions();
    let stack = zone::stack(r.n);
    let now = r.slots.get(usize::from(o.slot));
    let new = now.filter(|s| s.zone == stack).map(|s| ObjRef {
        slot: o.slot,
        incarnation: s.incarnation,
    });
    let in_junkyard = now.is_some_and(|s| s.zone == zone::junkyard(usize::from(s.owner())));
    let Some(new) = new else {
        // CR 718.6: the card is in a junkyard and stays there. It never was a spell: nothing is paid or cast.
        if in_junkyard {
            close(cx, f)?;
            return handed_back(cx, f, seat);
        }
        return abandon(cx, f);
    };
    // 601.2c, 702.174m: a gift-only target only follows a promise, which
    // stage 1 may still take; `gift::answer` writes the final count.
    if announce::check_order(spell).is_err() {
        abandon(cx, f)?;
        return Err(StepError::OutOfRange);
    }
    cx.set(at + OBJ, 4, u64::from(new.to_u32()))?;
    // CR 611.2c: the permission gives the spell haste.
    if price::gains_haste(cx, at) {
        mana::rider::gains_haste(cx, new)?;
    }
    price::mark_enters(cx, at, new)?;
    cx.set(at + N_TGT, 1, announce::targets_for(spell, 0) as u64)?;
    let next = splice::Ops(cx).next_stage(f, o, spell, seat)?;
    cx.set_pc(f.at, next)?;
    Ok(Flow::Continue)
}

/// 601.2i: `CastCommitted` through `act`, so cast triggers and
/// replacements see it (D4); the mark closes, the frame
/// pops, and the caster receives priority with the pass count reset (CR
/// 117.3c). A `CastCommitted` that waits on a choice sets
/// [`flag::COMMITTED`]; the next entry only closes the mark.
fn commit<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (o, spell): (ObjRef, &Spell<'_>),
    seat: u8,
) -> Result<Flow, StepError> {
    let at = f.at as usize;
    let fl = cx.read(at + FLAGS, 1) as u8;
    // Engine point (CR 118.5a): a spell whose total is {0} is put on the stack
    // but never finishes being cast: no `CastCommitted`.
    let uncast = fl & flag::COMMITTED == 0 && gx_state::mutant::on("zero-cost-spell-not-cast") && {
        let t = cx.read_plan(at);
        t.generic == 0 && t.typed == [0; 7]
    };
    // Engine point (CR 112.1b): the copy of a card, cast from exile, is never
    // finished being cast, so no cast trigger sees it.
    let uncast = uncast
        || (fl & flag::COMMITTED == 0
            && gx_state::mutant::on("card-copy-cast-not-a-cast")
            && (cx.read(at + FACE, 2) >> 8) as u8 == origin::EXILE_PERMIT
            && crate::marks::any_mark(cx.g, crate::marks::link::PREPARED_COPY));
    if fl & flag::COMMITTED == 0 && !uncast {
        // CR 601.2b, 118.9: a spell cast by its alternative cost designates
        // which one (D-ARCH1 rule 2); the stack object keeps it through the
        // carry mask when it resolves into a permanent. So does a spell that was
        // a foretold card, whatever it is cast for (CR 702.143c), or cast from a graveyard by its own
        // permission (CR 601.3).
        let given = origin::given::costed::mark(cx, at, o);
        if given.is_some_and(|cost| cost != 0)
            || given.is_none()
                && (fl & flag::ALT != 0
                    || origin::escape::cast_with(cx.g, cx.env.derive.prog, o)
                    || (cx.env.has_madness && origin::madness::cast_with(cx.g, o))
                    || origin::foretell::was(cx.g, o)
                    || (cx.read(at + FACE, 2) >> 8) as u8 == origin::YARD)
        {
            origin::designate_alt(cx, o, given)?;
        }
        flash_for::note(cx, o, fl)?;
        modes::several::as_cast(cx, spell, (o, seat))?;
        noted::write(cx, (o, seat))?;
        // `cause` is the zone the spell was cast from (03 `CastCommitted`).
        let from = origin::rebound::note(cx, at, o)?;
        origin::rebound::note_leaving(cx, f.below, (seat, o))?;
        let ev = Event::new(K::CastCommitted, 0)
            .with_a(o.to_u32())
            .with_cause(from);
        if super::step::propose_one(cx, f.at, ev)? == super::step::Proposed::Suspended {
            cx.set(at + FLAGS, 1, u64::from(fl | flag::COMMITTED))?;
            return Ok(Flow::Continue);
        }
    }
    let from_hand = cx.read(at + FROM, 1) as u8 == crate::exec::zone_code::HAND;
    until_cast::end(cx, o, from_hand)?;
    close(cx, f)?;
    crate::trigger::becomes_target::committed(cx, o, seat)?;
    mana::rider::triggers(cx, o, seat)?;
    handed_back(cx, f, seat)
}

/// Closes the cast's undo mark, so that nothing takes back what it did, and pops its frame `f`.
fn close<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<(), StepError> {
    let h = MarkHandle(cx.read(f.at as usize + MARK, 4) as u32);
    close_mark_logged::<J, L, G>(cx.g, cx.log, h)
        .map_err(|e| StepError::Emit(gx_state::event::EmitError::Mark(e)))?;
    cx.pop()?;
    Ok(())
}

/// What goes on once the frame `f` of a cast by `seat` is popped (CR 117.3c).
fn handed_back<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
) -> Result<Flow, StepError> {
    // 608.2g: cast during a resolution, it returns to the `Resolve` frame
    // with no priority; the routine goes on.
    if cx
        .frame(f.below)
        .is_some_and(|p| p.kind == FrameKind::Resolve)
    {
        return Ok(Flow::Continue);
    }
    if let Some(p) = cx.frame(f.below).filter(|p| p.kind == FrameKind::Priority) {
        let pa = p.at as usize;
        cx.set(pa + offset_of!(FramePriority, passes), 1, 0)?;
        cx.set(pa + offset_of!(FramePriority, flags), 1, 0)?;
    }
    let to = super::priority::after_cast(cx, seat);
    let b = cx.batch()?;
    cx.emit_with(&Event::new(K::PriorityTo, b).with_seat(to), &[])?;
    Ok(Flow::Continue)
}

/// The target decision's list: every legal candidate for the target at the
/// frame's cursor, ascending (seats, then slots + 16).
#[inline(never)]
pub fn enumerate<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    kind: DecisionKind,
    sink: &mut Sink,
) -> Result<(), StepError> {
    if kind != DecisionKind::Choose {
        return Ok(());
    }
    match f.pc {
        stage::MANA => return pay::window(cx, f, sink),
        stage::PAY => return super::spend::list(cx, f, sink),
        stage::COSTS => return cx.costing(f, |cx| costs::list(cx, f, sink)),
        stage::ANNOUNCE | stage::DIVIDE => return announce_list(cx, f, sink),
        stage::PROPOSE => return origin::top_permit::each_turn::list(cx, f, sink),
        stage::TOTAL => return origin::harmonize::list(cx, f, sink),
        stage::TARGETS => {}
        _ => return Ok(()),
    }
    enumerate_target(cx, f, sink)
}

/// Lists what `stage::TARGETS` of `f` asks (CR 601.2c): the opponents who may be named to
/// choose the target ([`chooser`]), else its legal targets.
#[inline(always)]
fn enumerate_target<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    sink: &mut Sink,
) -> Result<(), StepError> {
    if chooser::any(cx.env.derive.prog) {
        return enumerate_by_other(cx, f, sink);
    }
    offer_target(cx, f, sink)
}

/// [`enumerate_target`] in a game with a card whose target another player chooses.
#[cold]
#[inline(never)]
fn enumerate_by_other<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    sink: &mut Sink,
) -> Result<(), StepError> {
    if let Some(at) = chosen_at_cursor(cx, f)
        && let Some(seats) = name_from(cx, f, at)?
    {
        super::trigger::chooser::list(seats, sink);
        return Ok(());
    }
    offer_target(cx, f, sink)
}

/// The target at the cursor of `f`, where a player other than the caster chooses it. New
/// targets (CR 115.7, 707.10c) are all chosen by the player who changes them.
#[inline(always)]
fn chosen_by<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Option<chooser::Place> {
    if chooser::any(cx.env.derive.prog) {
        return chosen_at_cursor(cx, f);
    }
    None
}

/// [`chosen_by`] in a game with a card whose target another player chooses.
#[cold]
#[inline(never)]
fn chosen_at_cursor<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Option<chooser::Place> {
    let prog = cx.env.derive.prog;
    if resolving::renews_targets(cx, f.at as usize) {
        return None;
    }
    let (o, i) = (obj(cx, f), cx.read(f.at as usize + CURSOR, 1) as usize);
    chooser::place(prog, &spell_for(cx, prog, f, o.slot)?, o, i)
}

/// The seats the caster may name to choose the target at `at`, while it is to name one.
#[cold]
#[inline(never)]
fn name_from<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    at: chooser::Place,
) -> Result<Option<u8>, StepError> {
    let seat = cx.read(f.at as usize + SEAT, 1) as u8;
    chooser::name_from(cx, at, seat, |cx, sink| offer_target(cx, f, sink))
}

/// Lists the legal targets at `stage::TARGETS` of `f` (CR 601.2c, 115.7).
#[inline(always)]
fn offer_target<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    sink: &mut Sink,
) -> Result<(), StepError> {
    let prog = cx.env.derive.prog;
    let o = obj(cx, f);
    let i = cx.read(f.at as usize + CURSOR, 1) as usize;
    let Some(spell) = spell_for(cx, prog, f, o.slot) else {
        return Ok(());
    };
    // CR 115.7a: another legal target, and no answer that keeps the one it has.
    if resolving::must_change(cx, f.at as usize) {
        let seat = cx.read(f.at as usize + SEAT, 1) as u8;
        return must::list(cx, (o, &spell), seat, i, sink);
    }
    // CR 601.2c, 107.3a: a word X bounds takes no `DONE` below X and no
    // target at X.
    if i >= spell.targets.len() {
        return splice::Ops(cx).enumerate_target(o, &spell, i, sink);
    }
    let bound = count::bound(cx, spell.routine, f.at as usize, i);
    let renews = resolving::renews_targets(cx, f.at as usize);
    if bound != count::Bound::Below
        && !(renews && resolving::done_tears(cx, f.at as usize, o, i)?)
        && !costmods::eased::last::offer_done(cx, f, (o, &spell), i, sink)?
    {
        return Ok(());
    }
    let seat = cx.read(f.at as usize + SEAT, 1) as u8;
    if bound == count::Bound::Capped
        || count::read_capped(cx, &spell, (o, seat, false), i)?
        || per_target::capped(cx, f, &spell, o)?
    {
        return Ok(());
    }
    let by = controller(cx.g, o);
    // CR 702.33g, 601.2c: a spell not kicked has no kicked-only target, so
    // a later one does not strand this choice.
    let specs = announce::active_targets(cx.g, &spell, o);
    // A view-pool stall reaches `step` counted, never a 0-option list (D5).
    // CR 601.2c, 700.2c: a modal spell chose its modes at 601.2b, so
    // look-ahead checks only the active targets of its chosen modes.
    let lookahead = !cx.env.has_casting || announce::lookahead(cx.g, prog, &spell, o, i);
    // CR 601.2c, 601.2h: a reduction read from a target offers only
    // the targets that keep the cast payable.
    // New targets of a copy cost nothing (CR 115.7, 707.10c).
    if !renews && target_pay::offer(cx, f, o, (&spell, (specs, i, lookahead)), sink)? {
        return Ok(());
    }
    // Decided once per listing: only new targets (CR 115.7, 707.10c)
    // may keep a target; every other cast lists as it always did.
    if renews {
        resolving::list_keeping(cx, f.at as usize, (o, i), (specs, lookahead, by), sink)
    } else {
        // CR 601.2c, 601.2f, 601.2h: not a target whose added cost cannot be paid.
        let place = (specs, i, lookahead, by);
        costmods::taxed::list(cx, f, (o, &spell), place, sink)
    }
}

/// Answers a target decision: the chosen target is written by `StackWord`
/// and the cursor moves on (CR 601.2c).
#[inline(never)]
pub fn resume<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    _d: Decision,
    action: u32,
) -> Result<(), StepError> {
    if f.pc == stage::MANA {
        return pay::answer(cx, f, action);
    }
    if f.pc == stage::PAY {
        return pay_as_said(cx, f, action);
    }
    if f.pc == stage::COSTS {
        return cx.costing(f, |cx| costs::answer(cx, f, action));
    }
    if f.pc == stage::TOTAL {
        return origin::harmonize::answer(cx, f, action);
    }
    if f.pc == stage::PROPOSE {
        return origin::top_permit::each_turn::answer(cx, f, action);
    }
    if matches!(f.pc, stage::ANNOUNCE | stage::DIVIDE) {
        return announce_answer(cx, f, action);
    }
    if resolving::keep_by_done(cx, f, action)? {
        return Ok(());
    }
    let by_other = chosen_by(cx, f);
    if let Some(at) = by_other
        && let Some(seats) = name_from(cx, f, at)?
    {
        return chooser::answer(cx, at, seats, action);
    }
    if class_of(action) != class::CHOOSE {
        return splice::Ops(cx).answer_done_or_upto(f.at as usize, OBJ, action);
    }
    let at = f.at as usize;
    let o = obj(cx, f);
    let i = cx.read(at + CURSOR, 1) as u8;
    let a = arg_of(action);
    let v = candidates::answered(cx, a, o.slot)?;
    let prog = cx.env.derive.prog;
    let spell = spell_for(cx, prog, f, o.slot);
    let spec = splice::spec_at(cx.g, prog, o, spell.as_ref(), usize::from(i));
    let Some(spec) = spec else {
        return Err(StepError::OutOfRange);
    };
    let seat = cx.read(at + SEAT, 1) as u8;
    if let Some(s) = spell
        && usize::from(i) < s.targets.len()
        && (count::bound(cx, s.routine, at, usize::from(i)) == count::Bound::Capped
            || count::read_capped(cx, &s, (o, seat, false), usize::from(i))?
            || per_target::capped(cx, f, &s, o)?)
    {
        return Err(StepError::OutOfRange);
    }
    let by = controller(cx.g, o);
    cx.pull(gx_view::derive::ViewId::Chars)?;
    let (source, colours, q) = candidates::resolve_source_pulled(cx, o.slot, 0);
    let ok = target::legal_from(cx, &spec, v, (by, source), colours, q)?
        && candidates::total::within_spell(cx, o, spell.as_ref(), (usize::from(i), v))?;
    // CR 707.10c: a target kept as it is (`DONE`) is answered before this.
    let repeats = usize::from(i) < spell.map_or(0, |s| s.targets.len())
        && candidates::feasible::joint::answer_repeats(cx, o, v, i);
    if !ok || repeats {
        return Err(StepError::OutOfRange);
    }
    let n = run::cast_count(cx, (o, spell.as_ref()), at)?;
    let b = cx.batch()?;
    let ev = Event::new(K::StackWord, b)
        .with_a(o.to_u32())
        .with_b(v)
        .with_c(stack_word::c(stack_word::TARGETS, i, n));
    cx.emit_with(&ev, &[])?;
    if let Some(at) = by_other {
        chooser::chosen(cx, at)?;
    }
    cx.set(at + CURSOR, 1, u64::from(i) + 1)
}

use super::pay;
pub use super::pay::ABANDON;
mod asked;
mod castable;
pub(super) use asked::ask;
pub use asked::{Asked, asked, asked_admit, asked_plan, asker, divide_at};
use castable::{castable_card, one_listing};
