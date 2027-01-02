//! `gx-core::control::cast::list_help`: priority cast listing and slot-order
//! merge helpers (CR 601.2b, 903.8, 716.3d).
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md).

use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

use gx_prog::spell::{Pips, Spell};

use super::super::activate::Left;
use super::super::player_rules::{self, Sources};
use super::super::question::{ask, reach};
use super::super::{Ctx, GameStore, StepError, commander};
use core::mem::offset_of;

use gx_state::store::d13_multiplayer::SeatHeader;

use super::EMPTY_SUPPLY;
use super::{
    Listing, SlotWalk, ban, castable_in, convoke, costmods, faces, flash, header_byte, main_phase,
    operand, origin, stack_empty,
};
use crate::legal::{Held, Sink, class, code};
use crate::mana;

/// 7-slot spill cache beside `Listing::paid` (8 slots total, stack only).
/// Allocated on demand only once a second distinct `(card, face)` is seen,
/// so 1-card or single-copy hands pay zero initialization or scan overhead.
#[derive(Clone, Copy)]
pub(super) struct PaidSpill {
    entries: [u32; 7],
    len: u8,
    next: u8,
}

impl PaidSpill {
    #[inline(always)]
    pub(super) const fn new() -> Self {
        Self {
            entries: [0; 7],
            len: 0,
            next: 0,
        }
    }

    #[inline(always)]
    const fn key(card: u16, face: u8) -> u32 {
        (card as u32) << 8 | face as u32
    }

    #[inline(never)]
    pub(super) fn get(&self, card: u16, face: u8) -> Option<bool> {
        let k = Self::key(card, face);
        let n = usize::from(self.len).min(7);
        for &e in self.entries.get(..n).unwrap_or(&[]) {
            if e & 0x00ff_ffff == k {
                return Some(e >> 24 != 0);
            }
        }
        None
    }

    #[inline(always)]
    pub(super) fn push(&mut self, card: u16, face: u8, ok: bool) {
        let k = Self::key(card, face);
        let v = k | (u32::from(ok) << 24);
        let n = usize::from(self.len).min(7);
        for e in self.entries.get_mut(..n).unwrap_or(&mut []) {
            if *e & 0x00ff_ffff == k {
                *e = v;
                return;
            }
        }
        let at = usize::from(self.next) % 7;
        if let Some(slot) = self.entries.get_mut(at) {
            *slot = v;
        }
        if self.len < 7 {
            self.len += 1;
        }
        self.next = (at as u8 + 1) % 7;
    }

    #[inline(always)]
    pub(super) fn update(&mut self, card: u16, face: u8, ok: bool) -> bool {
        let k = Self::key(card, face);
        let v = k | (u32::from(ok) << 24);
        let n = usize::from(self.len).min(7);
        for e in self.entries.get_mut(..n).unwrap_or(&mut []) {
            if *e & 0x00ff_ffff == k {
                *e = v;
                return true;
            }
        }
        false
    }
}

/// Shared state passed by one pointer from `list_both` / `list_with_afford`
/// into `list_printed` / `list_with` (keeps `list_with` at 4 register args).
pub(super) struct Shared<'a> {
    pub(super) held: Option<&'a mut Held>,
    pub(super) rules: Option<&'a Sources>,
    pub(super) active: Option<&'a mut Option<costmods::Active>>,
    pub(super) af: Option<&'a mut super::super::activate::Afford>,
    pub(super) keep: bool,
}

impl Shared<'_> {
    #[inline(always)]
    pub(super) fn take_into<const MODS: bool, const FLEX: bool, const CASTING: bool>(
        &mut self,
        memo: &mut Listing<MODS, FLEX>,
    ) {
        if CASTING && let Some(found) = self.rules {
            memo.sources = Some(*found);
        }
        if MODS && let Some(act) = self.active.as_deref_mut() {
            memo.active = act.take();
        }
        if let Some(af) = self.af.as_deref_mut() {
            memo.take_afford(af);
        }
    }

    #[inline(always)]
    pub(super) fn return_from<const MODS: bool, const FLEX: bool>(
        &mut self,
        memo: &mut Listing<MODS, FLEX>,
        cond_read: bool,
        always_af: bool,
    ) {
        if MODS
            && let Some(act) = self.active.as_deref_mut()
            && memo.active.is_some()
        {
            *act = memo.active.take();
        }
        if (always_af || self.keep || cond_read)
            && let Some(af) = self.af.as_deref_mut()
        {
            memo.return_afford(af, cond_read);
        }
    }
}

mod hold;
pub(in crate::control) use hold::Reads;
pub(super) use hold::{YardHold, cells_only, moved_differs};
pub(in crate::control) use hold::{relist_moved, walk_of};

/// Appends `seat`'s cast actions, `code(CAST, operand(slot, face, mode))`
/// ascending, to a priority decision's list (05: `legal` lists from
/// `cast_cand`; this direct scan stands in until it is built). One walk in
/// slot order over the hand, the seat's commanders in the command zone
/// (903.8) and, with faces, its cards on an adventure in exile (716.3d):
/// the codes ascend across zones (B-F17), every card is offered however
/// large the hand (audit W4B-12), and each slot is visited once (B-F52).
pub fn list<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    sink: &mut Sink,
) {
    list_opt::<_, _, _, _, false>(cx, seat, sink, None, false);
}

/// [`list`] sharing a caller-owned [`Afford`](super::super::activate::Afford)
/// potential cache across listings on the same board. When `keep` is false (no
/// activation listing follows), skips writing `Listing`'s potential back.
pub(in crate::control) fn list_with_afford<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    sink: &mut Sink,
    af: &mut super::super::activate::Afford,
    keep: bool,
) {
    list_opt::<_, _, _, _, false>(cx, seat, sink, Some(af), keep);
}

/// Every listing of casts: without the ones a "can't cast" rule covers (CR
/// 601.3; [`ban::list`]), read for a program that has such a permanent.
#[inline(always)]
fn list_opt<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource, const MOVED: bool>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    sink: &mut Sink,
    af: Option<&mut super::super::activate::Afford>,
    keep: bool,
) {
    if cx.env.derive.prog.rare() & gx_prog::rare::CAST_BAN != 0 {
        return ban::list(cx, seat, sink, af, |cx, seat, sink, af| {
            list_unbanned::<_, _, _, _, MOVED>(cx, seat, sink, af, true);
        });
    }
    list_unbanned::<_, _, _, _, MOVED>(cx, seat, sink, af, keep);
}

/// [`list_opt`] with no rule against a cast.
#[inline(always)]
fn list_unbanned<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    const MOVED: bool,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    sink: &mut Sink,
    af: Option<&mut super::super::activate::Afford>,
    keep: bool,
) {
    if cx.env.has_casting
        || cx.env.derive.prog.has_aftermath()
        || cx.env.derive.prog.has_play_permits()
        || origin::turn_permit::any(cx.g, cx.env.derive.prog, seat)
        || origin::exile_permit::any(cx.g)
    {
        return list_both::<_, _, _, _, MOVED>(cx, seat, sink, af, keep);
    }
    if let Some(af) = af {
        let mut sh = Shared {
            held: None,
            rules: None,
            active: None,
            af: Some(af),
            keep,
        };
        list_printed::<_, _, _, _, MOVED>(cx, seat, sink, Some(&mut sh));
    } else {
        list_printed::<_, _, _, _, MOVED>(cx, seat, sink, None);
    }
}

/// [`list`] with the casts by another way or from another zone: those first,
/// held, then the printed ones, which take the held ones in by slot. Out of
/// line, so a listing without such casts makes no room for either.
#[inline(never)]
fn list_both<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource, const MOVED: bool>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    sink: &mut Sink,
    mut af: Option<&mut super::super::activate::Afford>,
    keep: bool,
) {
    let mut other = Held::new();
    // The player rules and active cost modifiers the first of the two listings
    // finds serve the second: nothing writes the store between them.
    let mut rules = None;
    let mut active = None;
    if other.fill(|s| origin::list(cx, seat, s, &mut rules, &mut active, af.as_deref_mut())) {
        let held = (!other.is_empty()).then_some(&mut other);
        let mut sh = Shared {
            held,
            rules: rules.as_ref(),
            active: Some(&mut active),
            af,
            keep,
        };
        if list_printed::<_, _, _, _, MOVED>(cx, seat, sink, Some(&mut sh)) {
            other.flush(u32::MAX, sink);
        }
    } else {
        let mut sh = Shared {
            held: None,
            rules: rules.as_ref(),
            active: Some(&mut active),
            af: af.as_deref_mut(),
            keep: true,
        };
        list_printed::<_, _, _, _, MOVED>(cx, seat, sink, Some(&mut sh));
        origin::list(cx, seat, sink, &mut rules, &mut active, af);
    }
}

/// The printed casts of [`list`], merged with the `held` ones; false when the
/// sink takes no more. `rules` is what the first listing found: only the copies
/// for a program with casting records take it over (nearly every real deck has
/// such a card), so the others stay the code they were and walk for themselves.
#[inline(always)]
fn list_printed<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    const MOVED: bool,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    sink: &mut Sink,
    shared: Option<&mut Shared<'_>>,
) -> bool {
    if cx.env.flex_pips || cx.env.has_casting {
        list_other::<_, _, _, _, MOVED>(cx, seat, sink, shared)
    } else if cx.env.derive.prog.has_cost_mods() {
        hold::list_one::<_, _, _, _, true, false, false, MOVED, true>(cx, seat, sink, shared)
    } else if shared.is_some() {
        hold::list_one::<_, _, _, _, false, false, false, MOVED, true>(cx, seat, sink, shared)
    } else {
        hold::list_one::<_, _, _, _, false, false, false, MOVED, false>(cx, seat, sink, None)
    }
}

/// [`list`] for a program with hybrid or Phyrexian pips, or with casting
/// records: out of line, so the ordinary listing is the code it was before
/// they existed.
#[inline(never)]
fn list_other<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource, const MOVED: bool>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    sink: &mut Sink,
    shared: Option<&mut Shared<'_>>,
) -> bool {
    let mods = cx.env.derive.prog.has_cost_mods();
    match (mods, cx.env.flex_pips, cx.env.has_casting) {
        (false, false, _) => {
            hold::list_one::<_, _, _, _, false, false, true, MOVED, true>(cx, seat, sink, shared)
        }
        (true, false, _) => {
            hold::list_one::<_, _, _, _, true, false, true, MOVED, true>(cx, seat, sink, shared)
        }
        (false, true, false) => {
            hold::list_one::<_, _, _, _, false, true, false, MOVED, true>(cx, seat, sink, shared)
        }
        (true, true, false) => {
            hold::list_one::<_, _, _, _, true, true, false, MOVED, true>(cx, seat, sink, shared)
        }
        (false, true, true) => {
            hold::list_one::<_, _, _, _, false, true, true, MOVED, true>(cx, seat, sink, shared)
        }
        (true, true, true) => {
            hold::list_one::<_, _, _, _, true, true, true, MOVED, true>(cx, seat, sink, shared)
        }
    }
}

/// [`list`] over a fresh [`Listing`].
#[inline(never)]
fn list_with<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    const MODS: bool,
    const FLEX: bool,
    const CASTING: bool,
    const SHARED: bool,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    sink: &mut Sink,
    mut shared: Option<&mut Shared<'_>>,
) -> bool {
    let faced = cx.env.derive.prog.features().faces;
    let mut walk = SlotWalk::empty();
    walk.add_hand(cx.g, seat);
    commander::add_in_command(cx.g, seat, &mut walk);
    if faced {
        faces::adventures(cx.g, seat, &mut walk);
    }
    if walk.is_empty() {
        return true;
    }
    let mut memo = Listing::<MODS, FLEX>::new();
    if SHARED && let Some(sh) = shared.as_deref_mut() {
        sh.take_into::<MODS, FLEX, CASTING>(&mut memo);
    }
    let mut ok = true;
    while let Some(slot) = walk.pop() {
        if SHARED
            && let Some(h) = shared.as_deref_mut().and_then(|s| s.held.as_deref_mut())
            && !h.flush(code(class::CAST, operand(slot, 0, 0)), sink)
        {
            ok = false;
            break;
        }
        let more = if faced && !CASTING {
            faces::list_card_lean::<_, _, _, _, MODS, FLEX>(cx, seat, slot, sink, &mut memo)
        } else if faced {
            faces::list_card::<_, _, _, _, MODS, FLEX, CASTING>(cx, seat, slot, sink, &mut memo)
        } else {
            !castable_in::<_, _, _, _, MODS, FLEX, CASTING>(cx, seat, slot, 0, &mut memo)
                .unwrap_or(false)
                || sink.push(code(class::CAST, operand(slot, 0, 0)))
        };
        if !more {
            ok = false;
            break;
        }
    }
    if SHARED && let Some(sh) = shared {
        sh.return_from(&mut memo, cx.env.cond_read, false);
    }
    ok
}

/// More help than any total asks for: how much of it there is was not counted.
const MANY: u32 = 1 << 16;

impl<const MODS: bool, const FLEX: bool> Listing<MODS, FLEX> {
    /// The hybrid and Phyrexian symbols of the cost that is asked about: the printed one of face `face`
    /// of `card`, or that of the other way to cast it ([`Self::way`]).
    #[inline]
    pub(super) fn symbols<'p>(
        &self,
        prog: &'p dyn gx_view::derive::Program,
        (card, face): (u16, u8),
        printed: bool,
    ) -> &'p [gx_prog::spell::FlexPip] {
        match self.way {
            _ if printed && FLEX => prog.flex_pips(card, face),
            Some(way) if !printed => way.symbols(prog, (card, face)),
            _ => &[],
        }
    }

    #[cold]
    #[inline(never)]
    pub(super) fn take_afford(&mut self, af: &mut super::super::activate::Afford) {
        if af.plain.is_some() {
            self.plain = af.plain.take();
        }
        if let Some((pot, met, exact)) = af.take_pot() {
            self.full = Some(pot);
            self.met = Some(met);
            self.exact = exact;
        }
    }

    #[cold]
    #[inline(never)]
    pub(super) fn return_afford(
        &mut self,
        af: &mut super::super::activate::Afford,
        cond_read: bool,
    ) {
        if self.plain.is_some() {
            af.plain = self.plain.take();
        }
        if self.met.is_some()
            && let (Some(pot), Some(met)) = (self.full.take(), self.met.take())
        {
            af.put_pot(pot, met, self.exact);
        } else if !cond_read && let Some(cells) = self.cells.take() {
            let pot = mana::Supply::of(cells);
            let exact = super::super::activate::Afford::exact_of(&pot, 0, 0);
            let mut met = super::super::activate::Met::new();
            met.note_plain();
            met.left_out = Left::unless(exact);
            af.put_pot(pot, met, exact);
        }
    }

    #[cold]
    #[inline(never)]
    pub(super) fn fill_pot_full<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &mut self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        seat: u8,
    ) -> Result<(), StepError> {
        let s = self
            .full
            .insert(mana::Supply::of([0; gx_state::event::mana::CELLS]));
        let met = self.met.insert(super::super::activate::Met::new());
        let plain = self
            .plain
            .get_or_insert_with(super::super::activate::PlainMemo::new);
        // The listing's own walk is for every card: what one cast keeps is
        // left out of the walk that stands in for it.
        let asked =
            core::mem::replace(&mut cx.env.hand_for, super::super::activate::HandFor::Frame);
        let exact = super::super::activate::try_potential_met(cx, seat, s, met, Some(plain));
        cx.env.hand_for = asked;
        self.exact = exact?;
        if self.yard.is_some() {
            self.hold_back(cx, seat)
        } else if self.legs_looked() {
            self.hold_hand(cx, seat)
        } else {
            Ok(())
        }
    }

    /// Whether `seat` may cast `asked`, a sorcery-timed spell without printed
    /// flash or a face-down spell, now (CR 307.5, 117.1a, 601.3e, 702.8a): its own
    /// main phase with an empty stack, or a permission ([`flash::ok_from`]).
    /// The window (active seat, stack, step) and the program's
    /// `has_player_rules` are read once per listing: nothing in a listing
    /// writes the store, and a program fact does not change, so each later
    /// card reads what the first one did. A permission is looked for exactly
    /// when the window is shut and the program has player rules, the only case
    /// in which there can be one, in the listing's own [`sources`](Self::sources).
    #[inline]
    pub(super) fn sorcery_ok<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &mut self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        seat: u8,
        asked: flash::Asked,
    ) -> Result<bool, StepError> {
        let (open, rules) = self.window(cx, seat);
        if open || !rules {
            return Ok(open);
        }
        self.flash_ok(cx, seat, asked)
    }

    /// Whether a permission covers the card outside the window. Out of line, so
    /// that the common answers above stay inlined in the listing.
    #[inline(never)]
    fn flash_ok<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &mut self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        seat: u8,
        asked: flash::Asked,
    ) -> Result<bool, StepError> {
        let found = self.sources(cx, seat)?;
        flash::ok_from(cx, found, seat, asked)
    }

    /// The permanents whose player rules `seat` has, walked for on the first
    /// ask and kept: nothing in a listing writes the store, so each later card
    /// would find the same ones. A stalled pull keeps nothing.
    #[inline]
    pub(super) fn sources<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &mut self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        seat: u8,
    ) -> Result<&Sources, StepError> {
        match &mut self.sources {
            Some(found) => Ok(found),
            none => Ok(none.insert(player_rules::sources(cx, seat)?)),
        }
    }

    #[inline]
    pub(super) fn sorcery_shut<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &mut self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        seat: u8,
    ) -> bool {
        let (open, rules) = self.window(cx, seat);
        if open {
            return false;
        }
        if !rules {
            return true;
        }
        if !(MODS || FLEX) {
            return false;
        }
        if let Some(shut) = self.no_perm {
            return shut;
        }
        self.no_permission(cx, seat)
    }

    /// Whether nothing can let `seat` cast at instant timing (CR 601.3e): no
    /// permanent whose player rules it has, no effect that may give its cards flash, and no flash an
    /// effect gave it for the turn (611.2a), whose source may have left, as when it was sacrificed
    /// to pay the cost (#6027). Cached in `self.no_perm` for the rest of the listing.
    #[cold]
    #[inline(never)]
    fn no_permission<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &mut self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        seat: u8,
    ) -> bool {
        let shut = self.sources(cx, seat).is_ok_and(Sources::is_empty)
            && !flash::turn_any(cx.g, cx.env.derive.prog, seat)
            && !flash::may_be_given(cx.env.derive.prog);
        self.no_perm = Some(shut);
        shut
    }

    /// The window (active seat, stack, step) and `has_flash_for`, read
    /// on the listing's first ask and kept: nothing in a listing writes them.
    #[inline]
    fn window<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &mut self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        seat: u8,
    ) -> (bool, bool) {
        match self.window {
            Some(w) => w,
            // Engine point (CR 117.1a, 301.1, 302.1, 303.1): a spell that is
            // not an instant may be cast whenever its caster has priority.
            None => *self.window.insert((
                (header_byte(cx.g, offset_of!(SeatHeader, active)) == seat
                    && stack_empty(cx.g)
                    && main_phase(cx.g))
                    || gx_state::mutant::on("non-instant-any-time"),
                cx.env.derive.prog.has_flash_for(),
            )),
        }
    }

    /// Whether the listing's walk gave something to one cost that another could use, or left a source
    /// out: the payment judge could then say yes (`question::ask::worth`).
    pub(in crate::control::cast) fn contested(&self) -> bool {
        self.met.as_ref().is_some_and(|m| m.wants())
    }

    /// Whether the payment judge is worth asking about the total `t`, paid with the mana that `admit`
    /// says (`question::ask::worth`).
    pub(super) fn worth<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &mut self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        t: (&Pips, u128),
    ) -> bool {
        if self.met.as_ref().is_none_or(|m| !m.wants()) {
            return self.open(t);
        }
        self.supply();
        let t = as_mana(t);
        let of = self.full.as_ref().zip(self.met.as_mut());
        of.is_some_and(|(pot, met)| ask::worth(met) && reach::within(cx, (pot, met, 0), &t))
    }

    /// Whether the count ended early over the mana abilities that cost mana, so that its no to the total `t` is
    /// none (CR 601.2g, 605.3a).
    fn open(&self, (t, admit): (&Pips, u128)) -> bool {
        // Engine point (wrong): what the count did not find to its end cannot be paid.
        self.feeds()
            && !gx_state::mutant::on("listing-early-end-is-a-no")
            && self
                .full
                .as_ref()
                .is_some_and(|pot| mana::told(pot, t, admit) == mana::Told::Open)
    }

    /// Whether some mana ability of the walk costs mana.
    fn feeds(&self) -> bool {
        self.full.as_ref().is_some_and(|s| s.coupled.len != 0)
    }

    /// Whether the total `t` could be reached at all with `helpers` objects that help to pay
    /// (`Env::helpers`), each for one mana, twice the sources where the cast delves. With no
    /// mana to share them with, the walk's own count of the helpers is right.
    fn helps<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &mut self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        t: (&Pips, u128),
        (helpers, delves): (u32, bool),
    ) -> bool {
        // The walk over plain sources alone notes nothing: no cost of theirs looked at anything.
        let contested = self.met.as_ref().map_or(0, |m| m.contested());
        let units = self.supply().units();
        if units == 0 && contested == 0 && !delves {
            return false;
        }
        // What a mana ability's cost took could help instead, and a source given up for mana can
        // feed the delve too.
        let more = contested + if delves { units } else { 0 };
        let help = helpers.saturating_add(more);
        let t = as_mana(t);
        let of = self.full.as_ref().zip(self.met.as_mut());
        of.is_none_or(|(pot, met)| help > MANY || reach::within(cx, (pot, met, help), &t))
    }

    #[cold]
    #[inline(never)]
    pub(super) fn supply(&mut self) -> &mana::Supply {
        if self.full.is_none() {
            let c = self
                .cells
                .take()
                .unwrap_or([0; gx_state::event::mana::CELLS]);
            self.full = Some(mana::Supply::of(c));
        }
        self.full.as_ref().unwrap_or(&EMPTY_SUPPLY)
    }
}

/// The total `t` as mana pays it that `admit` lets it be paid with (CR 609.4b): the most it can be.
fn as_mana((t, admit): (&Pips, u128)) -> Pips {
    mana::any::plain(t, admit).0.saturating_pips()
}

/// Whether the listing holds its potential, trying the cells-only walk once
/// first when it does not, so that [`pay_first`] can run before any target
/// search. Only the cells-only walk is tried here, never the full one: it
/// moves no counter (`env.mana_approx` counts only in the full walk), and it
/// is tried only while `SbaCand` (with `Ce` and `Chars`, its closure) is
/// fresh, as the priority listing's pull leaves it, so its pulls of those
/// views do nothing; it pulls `TrigIndex` only for a program with mana
/// triggers, for which it returns at once, and nothing in the listing writes
/// the store. Should it fail or need the full walk anyway, nothing is kept and
/// the listing goes on as before: targets first, then `fill_pot` (which walks
/// the cells again, then the full potential), so the full walk runs, and
/// counts, exactly where it did.
#[inline]
pub(super) fn cells_first<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    const MODS: bool,
    const FLEX: bool,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    memo: &mut Listing<MODS, FLEX>,
    seat: u8,
    x: bool,
) -> bool {
    // An {X} spell is priced by its target search (`feasible_priced`, CR
    // 601.2f), so it must search before it pays: it never pays first.
    if x {
        return false;
    }
    if memo.has_pot() || memo.tried {
        return memo.has_pot();
    }
    // Only over fresh views: then the walk's pulls of them change nothing.
    if !gx_view::derive::fresh_or_answered(&*cx.d, gx_view::derive::ViewId::SbaCand) {
        return false;
    }
    memo.tried = true;
    let cells = memo.cells.insert([0u32; gx_state::event::mana::CELLS]);
    if matches!(cells_only(cx, seat, cells, memo.plain.as_mut()), Ok(true)) {
        return true;
    }
    memo.cells = None;
    false
}

/// The plain path's test once the listing holds its potential, for a spell
/// with no {X} (for one, `feasible_priced` is `targets_feasible`): the pay test
/// first, a few compares, then the target search, which walks zones. The
/// answer is the conjunction [`castable_card`](super::castable_card) computes
/// in the other order: the pay test reads the seat's potential, the card and
/// face (never the slot or a target), the target search reads no pay state,
/// and an error from either lists nothing (the listing's `unwrap_or(false)`).
/// [`pays_plain`] keeps the pay answer in `memo.paid` for a later copy, as the other
/// order keeps it.
#[inline(always)]
pub(super) fn pay_first<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    const MODS: bool,
    const FLEX: bool,
    const CASTING: bool,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    memo: &mut Listing<MODS, FLEX>,
    seat: u8,
    (slot, card, face): (u16, u16, u8),
    spell: &Spell<'_>,
) -> Result<bool, StepError> {
    let red = origin::listed_reduction(cx, seat, slot, (card, face))?;
    let ok = pays_plain(cx, memo, seat, (slot, card, face), spell, &red)?;
    if !ok {
        return Ok(false);
    }
    let skip = origin::alt_skip::<CASTING>(cx.env.derive.prog, (card, face), spell);
    let there = super::on_stack::moves_targets(cx, spell, (slot, seat))?;
    super::on_stack::judged(cx, there, (slot, seat, face), |cx| {
        if CASTING && skip != 0 {
            return super::candidates::targets_skip(cx, spell, slot, seat, skip);
        }
        super::candidates::targets_feasible(cx, spell, slot, seat)
    })
}

/// Whether the payment judge says that the printed cast of face `face` of the card in `slot`,
/// of the locked total `t`, can be paid where the listing's walk does not (CR 601.2g, 601.2h;
/// `question::ask`): asked when some cost could need twice what the walk gave once. `grants` is
/// what lets other permanents help pay besides the card's own records (CR 702.51a).
#[inline(always)]
pub(super) fn judged<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    const MODS: bool,
    const FLEX: bool,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    memo: &mut Listing<MODS, FLEX>,
    seat: u8,
    (slot, card, face, grants): (u16, u16, u8, u8),
    (t, admit, told): (&Pips, u128, bool),
) -> bool {
    // Helpers were counted for a cast that something helps to pay, and for no other.
    (cx.env.helpers != u32::MAX || memo.feeds() || memo.met.as_ref().is_some_and(|m| m.wants()))
        && judged_slow(cx, memo, seat, (slot, card, face, grants), (t, admit, told))
}

#[cold]
#[inline(never)]
fn judged_slow<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    const MODS: bool,
    const FLEX: bool,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    memo: &mut Listing<MODS, FLEX>,
    seat: u8,
    (slot, card, face, grants): (u16, u16, u8, u8),
    (t, admit, told): (&Pips, u128, bool),
) -> bool {
    let helpers = core::mem::replace(&mut cx.env.helpers, u32::MAX);
    let prog = cx.env.derive.prog;
    let helped = convoke::TapPay::of(prog, (card, face), true, grants).has(prog, true);
    let granted_delve = grants & gx_prog::costmod::grant::DELVE != 0;
    let help = (
        helpers,
        super::delve::has_delve(prog, card, face) || granted_delve,
    );
    let worth = if helped {
        memo.helps(cx, (t, admit), help)
    } else {
        memo.worth(cx, (t, admit))
    };
    // CR 107.3a, 601.2c: `t` holds the least X with a target; the printed cost alone is X = 0. And
    // `told`: what a target takes off (CR 601.2f).
    let told = told && !gx_state::mutant::on("listing-judge-told-no-target-reduction")
        // CR 702.33a, 601.2f: `t` holds the kicker, or what a permission has the spell cost more, and the search has no price of
        // its own for those.
        || memo.placed.is_some_and(|p| p.kicked) && !super::twice::unkicked()
        || memo.more != [0; 8]
        // CR 700.2h, 601.2f: `t` holds the cost of the mode asked about.
        || cx.env.has_mode_costs
            && super::mode_cost::face(prog, card, face)
            && !gx_state::mutant::on("mode-cost-judge-unasked");
    let at = told
        || prog.spell(card, face).is_some_and(|s| s.x != 0)
            && !gx_state::mutant::on("listing-judge-asked-for-no-x");
    worth && memo.asks(cx, (seat, slot, face), at.then_some((t, told)))
}

/// Whether the listing's potential pays `t`, helped by what the card may tap (CR 702.51a), or
/// the judge says so ([`judged`]).
pub(super) fn pays_helped<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    const MODS: bool,
    const FLEX: bool,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    memo: &mut Listing<MODS, FLEX>,
    seat: u8,
    (slot, card, face): (u16, u16, u8),
    t: &Pips,
    admit: u128,
) -> Result<bool, StepError> {
    cx.env.helpers = u32::MAX;
    Ok(
        convoke::pays(cx, seat, (card, face), memo.supply(), t, admit)?
            || judged(cx, memo, seat, (slot, card, face, 0), (t, admit, false)),
    )
}

/// The plain path's pay test against the listing's filled potential: the
/// locked total (with the card's own reduction `red`) is payable under the
/// card's admission mask, or by convoke when the program casts by other ways.
/// Reads the card and face, never the slot, and keeps the answer in
/// `memo.paid` for a later copy of the same card and face.
#[inline(always)]
pub(super) fn pays_plain<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    const MODS: bool,
    const FLEX: bool,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    memo: &mut Listing<MODS, FLEX>,
    seat: u8,
    (slot, card, face): (u16, u16, u8),
    spell: &Spell<'_>,
    red: &Pips,
) -> Result<bool, StepError> {
    let any = origin::top_permit::listed(cx, memo, seat, (slot, card, face))?;
    let admit = super::super::admit::spell_to_be(cx, seat, (slot, card, face), None) | any.admit();
    let t = super::locked_total(spell, red);
    let ok = memo.pays_at(cx, seat, &t, admit)?
        || (cx.env.has_casting
            && convoke::pays_slow(cx, seat, (card, face), memo.supply(), &t, admit)?)
        || judged(cx, memo, seat, (slot, card, face, 0), (&t, admit, false));
    memo.note_paid(card, face, ok);
    Ok(ok)
}

/// [`castable_card`](super::castable_card) for another copy of the card and
/// face whose answer the listing holds (CR 601.2c): `ok` is that answer and
/// whether the copy may be cast from where it lies. False when either is not;
/// true at once when the listing has found the spell's targets players only
/// (`Listing::seats_only`, [`super::candidates::seats_only`]), which reads the
/// program alone; else the target search for this slot
/// ([`super::candidates::targets_feasible`]).
#[inline]
pub(super) fn copy_again<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    const MODS: bool,
    const FLEX: bool,
    const CASTING: bool,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    memo: &mut Listing<MODS, FLEX>,
    seat: u8,
    (slot, card, face): (u16, u16, u8),
    ok: bool,
) -> Result<bool, StepError> {
    if !ok {
        return Ok(false);
    }
    if memo.seats_only == Some((card, face)) {
        return Ok(true);
    }
    let prog = cx.env.derive.prog;
    let Some(read) = prog.spell(card, face) else {
        return Ok(false);
    };
    let spell = super::fused_cost::listing(prog, card, face, &read).unwrap_or(read);
    if super::candidates::seats_only(&spell) {
        memo.seats_only = Some((card, face));
        return Ok(true);
    }
    let skip = if CASTING {
        origin::inactive_alt_mask_for(prog, card, face, false)
    } else {
        0
    };
    let there = super::on_stack::moves_targets(cx, &spell, (slot, seat))?;
    super::on_stack::judged(cx, there, (slot, seat, face), |cx| {
        super::candidates::feasible_at_some_x(cx, &spell, slot, seat, skip)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::control::{Env, StoreRng, activate::Afford, game};
    use gx_prog::casting::{Casting, flag as cf};
    use gx_prog::op::{assemble, d02_ir_program_filters::Op};
    use gx_prog::spell::{Ability, Spell, Timing};
    use gx_state::event::{Event, mana as unit};
    use gx_state::journal::Undo;
    use gx_state::zone::{self, Cause, Pos, pack_dest};
    use gx_state::{rng::Xoshiro256, scratch::n2::Scratch, store::n2};
    use gx_view::ce::part::{Face, Part, Program, Static};

    const U_WORD: [u32; 1] = [unit::word(unit::key(0, 1, unit::GENERIC), 1)];
    const FB: [Casting; 1] = [Casting {
        flags: cf::FLASHBACK,
        pips: [0, 1, 0, 0, 0, 0, 0, 1],
        ..Casting::NONE
    }];

    struct Book([Op; 3]);
    impl Program for Book {
        fn face(&self, _: u16, _: u8) -> Face {
            Face::default()
        }
        fn statics(&self, _: u16, _: u8) -> &[Static] {
            &[]
        }
        fn part(&self, _: u16, _: u8) -> Option<Part> {
            None
        }
        fn has_casting(&self) -> bool {
            true
        }
        fn features(&self) -> gx_view::ce::part::features::Features {
            gx_view::ce::part::features::Features {
                flex_mana: true,
                ..gx_view::ce::part::features::Features::NONE
            }
        }
        fn casting(&self, c: u16, f: u8) -> &[Casting] {
            if (c, f) == (2, 0) { &FB } else { &[] }
        }
        fn spell(&self, c: u16, f: u8) -> Option<Spell<'_>> {
            (f == 0 && (c == 2 || c == 3)).then_some(Spell {
                cost: [0, 1, 0, 0, 0, 0, 0, 0],
                timing: Timing::Instant,
                routine: c,
                ..Spell::EMPTY
            })
        }
        fn ability(&self, c: u16, f: u8, i: u8) -> Option<Ability<'_>> {
            (c == 1 && f == 0 && i == 0).then_some(Ability {
                mana: true,
                tap: true,
                effect: Spell {
                    ops: &self.0,
                    consts: &U_WORD,
                    routine: 10,
                    ..Spell::EMPTY
                },
                ..Ability::default()
            })
        }
        fn ability_by_routine(&self, r: u16) -> Option<Ability<'_>> {
            (r == 10).then(|| self.ability(1, 0, 0)).flatten()
        }
    }

    #[test]
    fn origin_list_shares_afford_and_matches_unshared_listing() {
        let mut ops = [Op::ZERO; 3];
        assemble("ADD_MANA ctx.controller, k0\nRET", &mut ops).unwrap();
        let book = Book(ops);
        let (mut g, mut d, mut x) = (n2::Store::EMPTY, n2::Derived::ZERO, Scratch::ZERO);
        g.set_rng(&Xoshiro256::from_seed(11));
        let (mut src, mut log) = (StoreRng, ());
        let mut env = Env::new(&mut src, &book, &mut x);
        let mut cx = Ctx::<Undo, (), n2::Store, StoreRng>::new(&mut g, &mut d, &mut log, &mut env);
        let deck = [1u16; 20];
        let setup = game::Setup {
            decks: &[&deck[..]; 2],
            life: 20,
            format: 0,
        };
        game::start_with(&mut cx, &setup, game::Options { autopay: false }).unwrap();
        let place = |cx: &mut Ctx<'_, '_, Undo, (), n2::Store, StoreRng>, s: u32, c: u16, z: u8| {
            let b = cx.batch().unwrap();
            let ev = Event::zone_move(b, s, pack_dest(z, Pos::Bottom), Cause::Create)
                .with_b(u32::from(c));
            let o = cx.emit_with(&ev, &[]).unwrap();
            let sl = &mut cx.g.slots[usize::from(o.slot)];
            sl.set_controller(0);
            sl.status &= !zone::status::SICK;
        };
        let run = |cx: &mut Ctx<'_, '_, Undo, (), n2::Store, StoreRng>, af: Option<&mut Afford>| {
            let mut buf = [0u32; 8];
            let n = {
                let mut sink = Sink::all(&mut buf);
                match af {
                    Some(a) => list_with_afford(cx, 0, &mut sink, a, true),
                    None => list(cx, 0, &mut sink),
                }
                sink.count() as usize
            };
            (buf, n)
        };
        place(&mut cx, 160, 1, zone::battlefield(2));
        place(&mut cx, 161, 2, zone::graveyard(0));
        place(&mut cx, 162, 3, zone::hand(0));

        let mut af = Afford::new();
        let (s1, sn1) = run(&mut cx, Some(&mut af));
        let (p1, pn1) = run(&mut cx, None);
        assert_eq!(&s1[..sn1], &p1[..pn1]);
        assert_eq!(&s1[..sn1], &[code(class::CAST, operand(162, 0, 0))]);
        assert!(
            af.take_pot().is_some(),
            "origin/list_with_afford caches pot"
        );

        place(&mut cx, 163, 1, zone::battlefield(2));
        let (p2, pn2) = run(&mut cx, None);
        let mut af2 = Afford::new();
        let (c2, cn2) = run(&mut cx, Some(&mut af2));
        let (w2, wn2) = run(&mut cx, Some(&mut af2));
        assert_eq!(&c2[..cn2], &p2[..pn2]);
        assert_eq!(&w2[..wn2], &p2[..pn2]);
        assert_eq!(
            &c2[..cn2],
            &[
                code(class::CAST, operand(161, 0, origin::FLASHBACK)),
                code(class::CAST, operand(162, 0, 0))
            ]
        );
    }
}
