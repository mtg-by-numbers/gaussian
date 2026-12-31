//! `gx-core::control::cast::list_help::hold`: the graveyard cards a cast from
//! the graveyard holds back from the cost legs of its caster's mana abilities
//! while the listing tests it (CR 601.2a, 601.2g-h, 118.3, 702.138a).
//!
//! A spell is on the stack before any mana ability is activated or cost paid,
//! so no mana ability may exile the card being cast. Its own cost may exile
//! other cards of that graveyard too (escape): each card is paid once, so a
//! mana ability may not also exile those. The listing walks one potential for
//! all its tests; a cast that holds cards back some leg looked at is tested
//! against a walk without them ([`Listing::hold`]).
//!
//! Cost: a graveyard cast without an escape exile holds back its one card,
//! tested with one bit of the walk's [`Met`]; the slot sets of an escape
//! exile ([`Listing::reserve`]) are read only on that cast's own cold path.
//!
//! The card is on the stack before any mana ability is activated, so an
//! activation condition is read without it in the graveyard (CR 601.2a,
//! 601.2g, 602.5b): a creature whose power counts the graveyard's creature
//! cards is smaller. A listing whose walk read some condition ([`Met::cond`])
//! is walked again with the card put on the stack under an undo mark
//! (`on_stack::put`), the way the cast frame moves it, and taken back
//! ([`Listing::walk_moved`]). A walk that read none tests one more bool, and
//! only where it would otherwise return.
//!
//! A cast from a hand is the same (#6492): a creature whose power counts the
//! hand's cards is smaller once the card has left it. The priority listing
//! tests the sticky `Env::cond_read` once after its casts; only when it is set
//! does [`relist_moved`] confirm that the cast listing's own potential read a
//! condition and, if so, list again from the decision's start, each hand card
//! against a walk with it on the stack ([`Listing::hold_moved`]). The cast
//! listing itself is the code it was: a listing that read no condition pays
//! one bool test per priority decision.
//!
//! The move changes the walk only through what the walk reads (#6575): a count
//! of the hand or of exile, a graveyard total, a mana amount or branch
//! counted from the game, or the empty stack a sorcery-speed mana ability
//! needs ([`Met::always`]); on a board that reads a hand or the stack
//! (`on_stack::board_reads`, the header bit the target test reads), the
//! characteristics a part reading them writes; or the card itself, taken by a
//! cost leg ([`Met::took_slot`]). When the board's only such part is a counted
//! power, a walk whose conditions and cost-leg tests read no power (a count of
//! artifacts, a land type, what a land could produce: [`Met::fields`]) and that
//! read nothing else unnoted ([`Met::reads_unnoted`]) is the walk with the card moved, so no card
//! is moved for it, and a decision with no card to move is not listed again
//! ([`hand_differs`]).
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md).

use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::zone;

use super::super::super::activate::{
    Afford, HandFor, Met, PlainMemo, SLOT_WORDS, SkipSlots, bits, held, pays_again,
    potential_cells_only, try_potential_into_without_life,
};
use super::super::super::question::offered::With;
use super::super::super::{
    Ctx, GameStore, StepError, commander,
    question::{ask, offered},
};
use super::super::candidates::feasible::x;
use super::super::{Listing, RecAt, SlotWalk, Way, castable_card, faces, on_stack, operand, twice};
use super::Shared;
use crate::legal::{Held, Sink, class, code};
use crate::mana;
use gx_prog::spell::{Leg, Pips};

/// After the priority listing's casts (`priority::enumerate_with_afford`):
/// when some activation condition was read (`Env::cond_read`, sticky, so it
/// may have been read before this decision) and the cast potential in `af`
/// confirms it, the decision is listed again from its start (CR 601.2a,
/// 601.2g): the pass, suspend and mana abilities as before (split second is
/// off here), then the casts with each hand card on the stack
/// ([`list_moved`]). The activations follow in the caller, as before.
#[inline(always)]
pub(in crate::control) fn relist_moved<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (stack_empty, has_mana): (bool, bool),
    sink: &mut Sink,
    af: &mut Afford,
) -> Result<bool, StepError> {
    if !cx.env.cond_read {
        return Ok(false);
    }
    relist_read(cx, seat, (stack_empty, has_mana), sink, af)
}

/// [`relist_moved`] once a condition was read.
#[cold]
#[inline(never)]
fn relist_read<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (stack_empty, has_mana): (bool, bool),
    sink: &mut Sink,
    af: &mut Afford,
) -> Result<bool, StepError> {
    if !potential_reads_cond(cx, seat, af) || !hand_differs(cx, seat, af) {
        return Ok(false);
    }
    cx.env.listing_memo.1 = 0;
    cx.env.judge.again();
    // A priority decision's sink is fresh when it begins (`legal::Sink::all`,
    // `head`, `nth`).
    (sink.n, sink.last, sink.found, sink.disorder) = (0, None, None, 0);
    sink.push(code(class::PASS, 0));
    super::super::super::special::suspend::list(cx, seat, stack_empty, sink)?;
    if has_mana {
        super::super::super::activate::try_list_with(cx, seat, class::MANA, sink, af)?;
    }
    super::list_opt::<_, _, _, _, true>(cx, seat, sink, Some(af), true);
    Ok(true)
}

/// Whether `seat`'s potential walk reads an activation condition: the
/// `Met::cond` of the walk `af` holds, or of a walk made now. Clears the
/// sticky `Env::cond_read` first, so a read before this decision costs one
/// confirmation, not a listing.
fn potential_reads_cond<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    af: &mut Afford,
) -> bool {
    cx.env.cond_read = false;
    if let Some((pot, met, exact)) = af.take_pot() {
        let cond = met.cond;
        af.put_pot(pot, met, exact);
        return cond;
    }
    let mut s = mana::Supply::of([0; gx_state::event::mana::CELLS]);
    let mut met = Met::new();
    let Ok(exact) =
        super::super::super::activate::try_potential_met(cx, seat, &mut s, &mut met, None)
    else {
        return true;
    };
    let cond = met.cond;
    af.put_pot(s, met, exact);
    cond
}

/// Whether some card in `seat`'s hand has a walk with it on the stack that may
/// differ from the walk `af` holds ([`moved_differs`]). True when `af` holds no
/// walk.
fn hand_differs<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    af: &mut Afford,
) -> bool {
    let Some((pot, met, exact)) = af.take_pot() else {
        return true;
    };
    let r = cx.g.regions();
    let hand = zone::segment(r.order, r.zones, r.index, zone::hand(usize::from(seat)));
    // A failed read is answered by the move, which reads it again.
    let differs = hand.iter().any(|&slot| met.took_slot(slot))
        || moved_differs(cx, seat, &met).unwrap_or(true);
    af.put_pot(pot, met, exact);
    differs
}

/// Whether the move of a card from the hand of `seat` to the stack may change what the
/// walk `met` read (CR 601.2a, 602.5b): something the move changes whatever
/// the board reads ([`Met::always`]: a count of a hand or of exile, a graveyard
/// total, a counted mana amount or branch, a sorcery-speed timing), or, on a board that reads a hand or
/// the stack, a characteristic a part reading them writes
/// (`gx_view::chars::hand_stack_writes`). Only a counted power or toughness is
/// told apart: the walk reads the sources' types, abilities and controller
/// without noting them, so any other write may change it. A power is read by a
/// condition or a cost leg's ready test that notes it ([`Met::fields`]: a total
/// power or a power filter, not a count of artifacts or a land type) or by a
/// read the walk does not note ([`Met::reads_unnoted`]). The card a cost leg looked at is the
/// caller's test ([`Met::took_slot`]).
pub(in crate::control::cast) fn moved_differs<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    met: &Met,
) -> Result<bool, StepError> {
    use gx_state::event::chars_field::CHARS_PT;
    if met.always {
        return Ok(true);
    }
    let w = on_stack::writes(cx, seat)?;
    Ok(w & !CHARS_PT != 0 || w != 0 && met.reads_unnoted() || met.fields & w != 0)
}

/// `list_with`, or with `MOVED` [`list_moved`]: what the cast dispatch
/// (`list_opt` down to `list_other`) calls for one listing.
#[inline(always)]
pub(super) fn list_one<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    const MODS: bool,
    const FLEX: bool,
    const CASTING: bool,
    const MOVED: bool,
    const SHARED: bool,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    sink: &mut Sink,
    shared: Option<&mut Shared<'_>>,
) -> bool {
    if MOVED {
        list_moved::<_, _, _, _, MODS, FLEX, CASTING>(cx, seat, sink, shared)
    } else {
        super::list_with::<_, _, _, _, MODS, FLEX, CASTING, SHARED>(cx, seat, sink, shared)
    }
}

/// `list_with` with each card in a hand tested against a walk with it on the
/// stack ([`Listing::hold_moved`], CR 601.2a, 601.2g); the potential is the
/// full walk `af` holds, or one walked now. False when the sink takes no more.
#[cold]
#[inline(never)]
fn list_moved<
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
    sink: &mut Sink,
    mut shared: Option<&mut Shared<'_>>,
) -> bool {
    let mut memo = Listing::<MODS, FLEX>::new();
    if let Some(sh) = shared.as_deref_mut() {
        sh.take_into::<MODS, FLEX, CASTING>(&mut memo);
    }
    if memo.met.is_none() && memo.fill_pot_full(cx, seat).is_err() {
        (memo.full, memo.met) = (None, None);
    }
    let held = shared.as_deref_mut().and_then(|s| s.held.as_deref_mut());
    let ok = moved_slots::<_, _, _, _, MODS, FLEX, CASTING>(cx, seat, sink, held, &mut memo);
    if let Some(sh) = shared {
        sh.return_from(&mut memo, cx.env.cond_read, true);
    }
    ok
}

/// [`list_moved`]'s walk over the listing's slots.
#[inline(always)]
fn moved_slots<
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
    sink: &mut Sink,
    mut held: Option<&mut Held>,
    memo: &mut Listing<MODS, FLEX>,
) -> bool {
    let faced = cx.env.derive.prog.features().faces;
    let wide = memo.moved_differs(cx, seat);
    let mut walk = SlotWalk::empty();
    walk_of(cx, seat, faced, &mut walk);
    while let Some(slot) = walk.pop() {
        if let Some(h) = held.as_deref_mut()
            && !h.flush(code(class::CAST, operand(slot, 0, 0)), sink)
        {
            return false;
        }
        let (_, in_hand, _) = faces::read_card(cx.g, seat, slot);
        let moved = if in_hand {
            memo.hold_moved(cx, seat, slot, wide)
        } else {
            Ok(false)
        };
        // A pay answer kept for a copy belongs to the walk it was read from.
        if in_hand {
            memo.clear_paid();
        }
        // A card whose moved walk failed lists nothing, as a failed test does.
        let more = moved.is_err()
            || list_slot::<_, _, _, _, MODS, FLEX, CASTING>(cx, seat, slot, sink, memo, faced);
        if in_hand {
            memo.release();
            memo.clear_paid();
        }
        if !more {
            return false;
        }
    }
    true
}

/// Adds the slots `list_with` walks to `walk`: `seat`'s hand, its
/// commanders in the command zone, and with faces its cards on an adventure.
#[inline(always)]
pub(in crate::control) fn walk_of<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    faced: bool,
    walk: &mut SlotWalk,
) {
    walk.add_hand(cx.g, seat);
    let mut command = commander::next_in_command(cx.g, seat, None);
    while let Some(c) = command {
        walk.insert(c);
        command = commander::next_in_command(cx.g, seat, Some(c));
    }
    if faced {
        faces::adventures(cx.g, seat, walk);
    }
}

/// Appends the cast actions of the card in `slot`, as `list_with` does;
/// false when the sink takes no more.
#[inline(always)]
fn list_slot<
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
    sink: &mut Sink,
    memo: &mut Listing<MODS, FLEX>,
    faced: bool,
) -> bool {
    // `list_card`, `castable_card`: what `list_card_lean` and `castable_in`
    // call, so that each stays the code it was where `list_with` calls it.
    if faced {
        faces::list_card::<_, _, _, _, MODS, FLEX, CASTING>(cx, seat, slot, sink, memo)
    } else {
        let (card, in_hand, _) = faces::read_card(cx.g, seat, slot);
        !castable_card::<_, _, _, _, MODS, FLEX, CASTING>(cx, seat, slot, (card, in_hand), 0, memo)
            .unwrap_or(false)
            || sink.push(code(class::CAST, operand(slot, 0, 0)))
    }
}

/// The cast listing's cells-only walk of `seat`'s mana (`activate::potential_cells_only`),
/// refused when it read an activation condition in a program with casting
/// records (`Env::cond_read`, `Env::has_casting`): a cast from the graveyard
/// is then walked with its card on the stack, which only the full walk's
/// [`Listing::hold_back`] does (CR 601.2a, 602.5b). A program without casting
/// records walks as before.
#[inline]
pub(in crate::control::cast) fn cells_only<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    cells: &mut [u32; gx_state::event::mana::CELLS],
    memo: Option<&mut PlainMemo>,
) -> Result<bool, StepError> {
    if !cx.env.has_casting {
        return potential_cells_only(cx, seat, cells, memo);
    }
    let outer = core::mem::take(&mut cx.env.cond_read);
    let ok = potential_cells_only(cx, seat, cells, memo);
    let read = core::mem::replace(&mut cx.env.cond_read, outer);
    cx.env.cond_read |= read;
    Ok(ok? && !(read && !reads_in_yard()))
}

/// False. The wrong engine (point `listing-reads-condition-in-yard`) reads
/// every condition with the card cast still in the graveyard.
#[inline(always)]
fn reads_in_yard() -> bool {
    gx_state::mutant::on("listing-reads-condition-in-yard")
}

/// The graveyard cards one cast holds back: the card cast, and the exile of
/// its own escape cost when [`Listing::reserve`] named one.
#[derive(Clone, Copy)]
pub(in crate::control::cast) struct YardHold {
    /// The card being cast.
    slot: u16,
    /// How many cards the escape cost exiles, and the graveyard cards it may
    /// exile; `None` for every other graveyard cast.
    esc: Option<(u16, [u32; SLOT_WORDS])>,
}

/// The cast card `slot` and `n` of the cards `among`: first the cards no leg
/// of the walk `met` looked at, which change nothing, then the rest in slot
/// order. Without the cards the cost exiles a mana ability may exile only
/// what is left (CR 118.3, 601.2h).
#[cold]
fn choose(
    slot: u16,
    (n, among): (u16, &[u32; SLOT_WORDS]),
    met: Option<&Met>,
) -> [u32; SLOT_WORDS] {
    let mut skip = [0u32; SLOT_WORDS];
    set(&mut skip, slot);
    // The wrong engine (point `escape-exiles-pay-mana`) lets a mana ability
    // exile the cards the escape cost exiles.
    let mut left = if gx_state::mutant::on("escape-exiles-pay-mana") {
        0
    } else {
        n
    };
    for looked in [false, true] {
        for c in bits(among) {
            if left == 0 {
                break;
            }
            if c != slot && !has(&skip, c) && met.is_some_and(|m| m.saw(c)) == looked {
                set(&mut skip, c);
                left -= 1;
            }
        }
    }
    skip
}

fn set(s: &mut [u32; SLOT_WORDS], slot: u16) {
    if let Some(w) = s.get_mut(usize::from(slot) / 32) {
        *w |= 1 << (slot % 32);
    }
}

fn has(s: &[u32; SLOT_WORDS], slot: u16) -> bool {
    s.get(usize::from(slot) / 32)
        .is_some_and(|w| w & (1 << (slot % 32)) != 0)
}

/// What [`Listing::ask_for`] gives back to [`Listing::asked_for`]: what the
/// mana was for before, whether a walk without held cards stood in then, and whether an effect
/// reaches the card in its zone, so that its answer is its own.
pub(in crate::control::cast) type Asked = (HandFor, bool, bool);

/// The board on which the payment judge reads the mana abilities for a cast that has not begun
/// ([`Listing::reads`], which alone makes one, so that nobody asks without that test).
#[derive(Clone, Copy)]
pub(in crate::control) struct Reads {
    moved: bool,
}

impl Reads {
    /// Whether the card is on the stack there.
    pub(in crate::control) const fn moved(self) -> bool {
        self.moved
    }
}

impl<const MODS: bool, const FLEX: bool> Listing<MODS, FLEX> {
    /// The cast of the card in `slot` as `face` is what the mana is for until
    /// [`Self::asked_for`] (`activate::held`, CR 601.2a, 601.2h): the listing's
    /// walk stands aside for one that keeps the hand cards it needs, when a leg
    /// looked at one. A walk made while it is tested does the same.
    #[inline(always)]
    pub(in crate::control::cast) fn ask_for<
        J: Journal,
        L: FullLog + ?Sized,
        G: GameStore,
        C: ChanceSource,
    >(
        &mut self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        seat: u8,
        slot: u16,
        face: u8,
    ) -> Result<Asked, StepError> {
        let was = core::mem::replace(&mut cx.env.hand_for, HandFor::Cast { slot, face });
        let stands = self.shared.is_some();
        // CR 613.1: where an effect reaches the card, what another copy's test kept is not its answer.
        let own = super::super::costmods::as_spell(cx, seat, (slot, face), None).is_some();
        if own {
            self.clear_paid();
        }
        if self.legs_looked()
            && let Err(e) = self.hold_hand(cx, seat)
        {
            self.asked_for(cx, (was, stands, own));
            return Err(e);
        }
        Ok((was, stands, own))
    }

    /// Whether a leg of the listing's own full walk looked at anything.
    #[inline(always)]
    pub(in crate::control::cast) fn legs_looked(&self) -> bool {
        self.met.as_ref().is_some_and(Met::looked_any)
    }

    /// Ends [`Self::ask_for`].
    #[inline(always)]
    pub(in crate::control::cast) fn asked_for<
        J: Journal,
        L: FullLog + ?Sized,
        G: GameStore,
        C: ChanceSource,
    >(
        &mut self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        (was, stands, own): Asked,
    ) {
        cx.env.hand_for = was;
        if own {
            self.clear_paid();
        }
        if !stands && self.shared.is_some() {
            self.release();
            self.clear_paid();
        }
    }

    /// `test` with the cost leg `l` of the way the card is cast paid too, past
    /// its face's own additional cost (retrace, jump-start, a flashback or
    /// alternative cost): the hand cards it takes pay for no mana (CR 601.2h,
    /// 118.3). A walk that stood in for the listing's is walked again.
    #[cold]
    #[inline(never)]
    pub(in crate::control::cast) fn with_leg<
        J: Journal,
        L: FullLog + ?Sized,
        G: GameStore,
        C: ChanceSource,
    >(
        &mut self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        (seat, slot, face): (u8, u16, u8),
        l: &Leg,
        test: impl FnOnce(&mut Ctx<'_, '_, J, L, G, C>, &mut Self) -> Result<bool, StepError>,
    ) -> Result<bool, StepError> {
        if !held::wants_hand(l.kind) {
            return test(cx, self);
        }
        let h = held::cast_with(cx, seat, (slot, face), Some(*l))?;
        let (outer, yard) = (self.shared.take(), self.yard);
        let from = cx.g.regions().slots.get(usize::from(slot)).map(|s| s.zone);
        let ok = held::keeping(cx, (slot, h), |cx| {
            if outer.is_some() && yard.is_some() {
                self.walk_moved(cx, seat, None)
            } else if from == Some(zone::graveyard(usize::from(seat))) {
                // Its test holds the card itself back too ([`Self::hold`]).
                Ok(())
            } else {
                self.hold_hand(cx, seat)
            }
            .and_then(|()| test(cx, self))
        });
        self.release();
        (self.shared, self.yard) = (outer, yard);
        self.clear_paid();
        let ok = ok?;
        // CR 601.2a: a walk that `test` was the first to make still counts the card that is cast.
        if !ok {
            self.hold_hand(cx, seat)?;
        }
        Ok(ok)
    }

    /// Puts a walk that keeps the hand cards the cast asked about needs in place
    /// of the listing's own full one, when a leg of that looked at one. A pay
    /// answer kept for a copy belongs to the walk it was read from.
    #[inline(never)]
    pub(in crate::control::cast) fn hold_hand<
        J: Journal,
        L: FullLog + ?Sized,
        G: GameStore,
        C: ChanceSource,
    >(
        &mut self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        seat: u8,
    ) -> Result<(), StepError> {
        let Some(m) = self.met.as_ref() else {
            return Ok(());
        };
        if self.shared.is_some() || self.cells.is_some() || !held::differs(cx, seat, m)? {
            return Ok(());
        }
        self.clear_paid();
        self.walk_without(cx, seat, [None::<u16>, None])
    }

    /// Notes that the next [`Self::hold`] of `slot` holds back `n` of the
    /// graveyard cards `among` too, which the cast's own cost exiles (CR
    /// 702.138a, 601.2h). [`Self::release`] ends it.
    #[inline]
    pub(in crate::control::cast) fn reserve(
        &mut self,
        slot: u16,
        among: [u32; SLOT_WORDS],
        n: u16,
    ) {
        self.yard = Some(YardHold {
            slot,
            esc: Some((n, among)),
        });
    }

    /// Holds the graveyard card in `slot` back from the cost legs of `seat`'s
    /// mana abilities while its cast is tested: it is on the stack before any
    /// mana ability is activated or cost paid (CR 601.2a, 601.2g-h, 118.3).
    /// So are the cards a [`Self::reserve`] of `slot` names.
    /// [`Self::release`] gives the listing its own potential back.
    #[inline]
    pub(in crate::control::cast) fn hold<
        J: Journal,
        L: FullLog + ?Sized,
        G: GameStore,
        C: ChanceSource,
    >(
        &mut self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        seat: u8,
        slot: u16,
    ) -> Result<(), StepError> {
        if self.yard.as_ref().is_none_or(|h| h.slot != slot) {
            self.yard = Some(YardHold { slot, esc: None });
        }
        self.hold_back(cx, seat)
    }

    /// [`moved_differs`] for the listing's own full walk: true when it holds
    /// none or the test fails, so the card is moved.
    pub(in crate::control::cast) fn moved_differs<
        J: Journal,
        L: FullLog + ?Sized,
        G: GameStore,
        C: ChanceSource,
    >(
        &self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        seat: u8,
    ) -> bool {
        self.met
            .as_ref()
            .is_none_or(|m| moved_differs(cx, seat, m).unwrap_or(true))
    }

    /// Which board the payment judge reads for the cast of the card in `slot` that has not begun
    /// (`question::ask::cast`): the one with the card on the stack where a condition the listing's
    /// own walk read can change with that ([`moved_differs`]). `None`: not now. A card in a hand is
    /// then tested again with the walk for it ([`Self::hold_moved`], CR 601.2a).
    #[cold]
    pub(in crate::control::cast) fn reads<
        J: Journal,
        L: FullLog + ?Sized,
        G: GameStore,
        C: ChanceSource,
    >(
        &self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        (seat, slot): (u8, u16),
    ) -> Option<Reads> {
        let own = self.shared.as_ref().map(|(_, m, _)| m);
        let met = own.or(self.met.as_ref());
        let differs = met.is_some_and(|m| m.cond && moved_differs(cx, seat, m).unwrap_or(true));
        let held = cx.g.regions().slots.get(usize::from(slot)).map(|s| s.zone);
        let in_hand = held == Some(zone::hand(usize::from(seat)));
        let again = own.is_none() && differs && in_hand;
        // What the costs take can read what the move changes too, and no walk notes that of the
        // cast's own (CR 601.2h).
        let costs = in_hand && on_stack::board_reads(cx).unwrap_or(true);
        (!again).then_some(Reads {
            moved: costs || own.is_some() && differs,
        })
    }

    /// Whether the judge says that face `face` of the card in `slot` can be cast, `at` the total of
    /// one with `{X}`, a mode or a cheaper target (`question::ask::cast`), and whether it is not the printed
    /// one with the least X. Not asked twice at one price: two
    /// tests of one cast ask, of its required cost and of its mana, and two targets can cost the same.
    #[cold]
    pub(in crate::control::cast) fn asks<
        J: Journal,
        L: FullLog + ?Sized,
        G: GameStore,
        C: ChanceSource,
    >(
        &mut self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        (seat, slot, face): (u8, u16, u8),
        at: Option<(&Pips, bool)>,
    ) -> bool {
        // The listing's own walk says whether the card is tested again ([`Self::reads`]).
        if self.met.is_none() {
            self.cells = None;
            if self.fill_pot_full(cx, seat).is_err() {
                (self.full, self.met) = (None, None);
                return false;
            }
        }
        let Some(board) = self.reads(cx, (seat, slot)) else {
            return false;
        };
        // CR 601.2a, 601.2f: at the price its test has, where that is not one the search finds itself.
        if let Some(said) = twice::placed(cx, self, (seat, slot, face)) {
            return said;
        }
        let own = matches!(self.way, None | Some(Way::Yard(..)));
        let with = With {
            // CR 107.3b: with another cost paid X is 0.
            x: if own {
                least_x(cx, (seat, slot, face))
            } else {
                0
            },
            total: at.and_then(|(t, told)| told.then_some(*t)),
        };
        let at = at.map(|(t, _)| t);
        let said = match self.way {
            // Engine point (wrong): the older judge alone lists a spell with X.
            _ if at.is_some() && gx_state::mutant::on("listed-x-not-searched") => None,
            None => offered::cast(cx, seat, (slot, face, 0), with),
            Some(Way::Yard(f, mode)) => offered::cast(cx, seat, (slot, f, mode), with),
            Some(Way::Alternative) => offered::alternative(cx, seat, (slot, face), 0, with),
            Some(Way::Given(at, n)) => given(cx, seat, (slot, face), (at, n), with),
        };
        if let Some(said) = said {
            return said;
        }
        // An alternative cost is read with the card where it is.
        match self.way {
            None => ask::cast(cx, seat, (slot, face), at, board),
            Some(Way::Yard(f, mode)) => ask::from_yard(cx, seat, (slot, f, mode), at, board),
            Some(Way::Alternative) => {
                !board.moved() && ask::alternative(cx, seat, (slot, face), at)
            }
            // The walk's own answer stands.
            Some(Way::Given(..)) => false,
        }
    }

    /// Whether the judge surely says that the card in `slot` cannot be cast the way [`Self::way`] names, from the
    /// graveyard (`question::ask::yard_lost`) or, as `face`, for its alternative cost or one that a rule gives.
    #[cold]
    #[inline(never)]
    pub(in crate::control::cast) fn denied<
        J: Journal,
        L: FullLog + ?Sized,
        G: GameStore,
        C: ChanceSource,
    >(
        &mut self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        (seat, slot, face): (u8, u16, u8),
    ) -> bool {
        match self.way {
            Some(Way::Yard(f, mode)) => {
                let said = offered::cast(cx, seat, (slot, f, mode), With::default());
                said.map_or_else(|| ask::yard_lost(cx, seat, (slot, f, mode)), |ok| !ok)
            }
            Some(Way::Alternative) => {
                offered::alternative(cx, seat, (slot, face), 0, With::default()) == Some(false)
            }
            Some(Way::Given(at, n)) => {
                given(cx, seat, (slot, face), (at, n), With::default()) == Some(false)
            }
            _ => false,
        }
    }

    /// Puts a walk of `seat`'s potential with the card in `slot` (in a hand,
    /// or an adventure in exile) on the stack in place of the listing's own full one, as
    /// [`Self::walk_moved`] does for a graveyard card: whether it stands in,
    /// which [`Self::release`] ends (CR 601.2a, 601.2g). False, with nothing
    /// walked, when the listing holds no full walk, when the move cannot change
    /// what the walk read (no cost leg looked at the card, and `wide`, the
    /// listing's [`Listing::moved_differs`], is false: the moved walk would be
    /// the listing's own), or in the wrong engine
    /// that reads the conditions with the card in the hand (point
    /// `listing-reads-condition-in-hand`).
    #[cold]
    #[inline(never)]
    pub(in crate::control::cast) fn hold_moved<
        J: Journal,
        L: FullLog + ?Sized,
        G: GameStore,
        C: ChanceSource,
    >(
        &mut self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        seat: u8,
        slot: u16,
        wide: bool,
    ) -> Result<bool, StepError> {
        let wrong = gx_state::mutant::on("listing-reads-condition-in-hand");
        if wrong || self.cells.is_some() || self.full.is_none() || self.shared.is_some() {
            return Ok(false);
        }
        if !wide && self.met.as_ref().is_some_and(|m| !m.took_slot(slot)) {
            return Ok(false);
        }
        self.yard = Some(YardHold { slot, esc: None });
        let was = core::mem::replace(&mut cx.env.hand_for, HandFor::Cast { slot, face: 0 });
        let walked = self.walk_moved(cx, seat, None);
        cx.env.hand_for = was;
        walked?;
        Ok(self.shared.is_some())
    }

    /// Puts a walk of `seat`'s potential without the held cards in place of
    /// the listing's own one, when that walk is filled and some mana ability's
    /// cost leg looked at a held card ([`Met::took_slot`], [`Met::took`]), or
    /// some ready test read an activation condition ([`Met::cond`]: then with
    /// the card cast on the stack, [`Self::walk_moved`]). Else the supply
    /// without them is the same one, and nothing is walked.
    #[cold]
    #[inline(never)]
    pub(in crate::control::cast) fn hold_back<
        J: Journal,
        L: FullLog + ?Sized,
        G: GameStore,
        C: ChanceSource,
    >(
        &mut self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        seat: u8,
    ) -> Result<(), StepError> {
        let (Some(h), Some(m)) = (self.yard.as_ref(), self.met.as_ref()) else {
            return Ok(());
        };
        if self.shared.is_some() || self.cells.is_some() {
            return Ok(());
        }
        let slot = h.slot;
        let esc = h
            .esc
            .as_ref()
            .map(|(n, among)| choose(slot, (*n, among), Some(m)));
        // Hand cards the cast's own cost takes are kept too (`activate::held`).
        let took = match &esc {
            None => m.took_slot(slot),
            Some(skip) => m.took(skip),
        } || held::differs(cx, seat, m)?;
        // The wrong engine (point `yard-cast-card-pays-mana`) lets a mana
        // ability's cost exile the very card being cast.
        if !took || gx_state::mutant::on("yard-cast-card-pays-mana") {
            if !m.cond || reads_in_yard() {
                return Ok(());
            }
            return self.walk_moved(cx, seat, esc);
        }
        if m.cond && !reads_in_yard() {
            return self.walk_moved(cx, seat, esc);
        }
        match esc {
            None => self.walk_without(cx, seat, [Some(slot), None]),
            Some(skip) => self.walk_without(cx, seat, skip),
        }
    }

    /// Walks `seat`'s potential without `skip` and puts it in place of the
    /// listing's own one, which [`Self::release`] restores.
    #[cold]
    #[inline(never)]
    fn walk_without<
        J: Journal,
        L: FullLog + ?Sized,
        G: GameStore,
        C: ChanceSource,
        S: SkipSlots,
    >(
        &mut self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        seat: u8,
        skip: S,
    ) -> Result<(), StepError> {
        let approx = cx.env.mana_approx;
        let mut s = mana::Supply::of([0; gx_state::event::mana::CELLS]);
        let mut met = Met::new();
        try_potential_into_without_life(
            cx,
            seat,
            (skip, None, None),
            (0, 0),
            (&mut s, Some(&mut met), self.plain.as_mut()),
        )?;
        let exact = Afford::exact_of(&s, approx, cx.env.mana_approx);
        if let (Some(pot), Some(m)) = (self.full.replace(s), self.met.replace(met)) {
            self.shared = Some((pot, m, core::mem::replace(&mut self.exact, exact)));
        }
        Ok(())
    }

    /// [`Self::walk_without`] the held cards with the card cast put on the
    /// stack first, under an undo mark rolled back after the walk, as the cast
    /// frame moves it before any mana ability is activated (CR 601.2a, 601.2g,
    /// 602.5b). The spell is the card's own face where it lies, and its
    /// routine; `esc` is the escape exile's cards [`Self::hold_back`] chose.
    #[cold]
    #[inline(never)]
    fn walk_moved<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
        &mut self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        seat: u8,
        esc: Option<[u32; SLOT_WORDS]>,
    ) -> Result<(), StepError> {
        let Some(slot) = self.yard.as_ref().map(|h| h.slot) else {
            return Ok(());
        };
        let at =
            cx.g.regions()
                .slots
                .get(usize::from(slot))
                .map(|s| (s.card, s.face));
        let (card, face) = at.unwrap_or((0, 0));
        let prog = cx.env.derive.prog;
        let routine = prog.spell(card, face).map_or(0, |s| s.routine);
        let mark = on_stack::put(cx, (slot, seat), (routine, face));
        let walked = match mark {
            Some((_, Err(e))) => Err(e),
            _ => match esc {
                None => self.walk_without(cx, seat, [Some(slot), None]),
                Some(skip) => self.walk_without(cx, seat, skip),
            },
        };
        if let Some((h, _)) = mark {
            crate::control::real::taken_back(cx, h)?;
        }
        walked
    }

    /// `activate::pays_again` for the cast being tested, without the cards
    /// it holds back (none outside a hold), from what the listing's walk noted. The escape exile's cards are the ones [`Self::hold_back`] chose,
    /// from the listing's own walk.
    #[cold]
    #[inline(never)]
    pub(in crate::control::cast) fn pays_held<
        J: Journal,
        L: FullLog + ?Sized,
        G: GameStore,
        C: ChanceSource,
    >(
        &self,
        cx: &mut Ctx<'_, '_, J, L, G, C>,
        seat: u8,
        pips: &Pips,
        admit: u128,
    ) -> Result<bool, StepError> {
        let (again, Some(walked)) = ((pips, admit), self.met.as_ref()) else {
            return Ok(false);
        };
        let Some(h) = self.yard.as_ref() else {
            return pays_again(cx, (seat, [None::<u16>, None]), again, walked);
        };
        let Some((n, among)) = &h.esc else {
            return pays_again(cx, (seat, [Some(h.slot), None]), again, walked);
        };
        let met = match &self.shared {
            Some((_, m, _)) => Some(m),
            None if self.cells.is_some() => None,
            None => self.met.as_ref(),
        };
        let skip = choose(h.slot, (*n, among), met);
        pays_again(cx, (seat, skip), again, walked)
    }

    /// Ends [`Self::hold`]: the listing's own potential is back in place.
    #[inline]
    pub(in crate::control::cast) fn release(&mut self) {
        self.yard = None;
        if let Some((pot, met, exact)) = self.shared.take() {
            (self.full, self.met, self.exact) = (Some(pot), Some(met), exact);
        }
    }
}

/// Whether the cast of face `face` of the card in `slot` for the cost at `at` can be paid for: the `n`-th of those that
/// the rules for every spell give, or with 0 that of a permission or of an effect, the one way while it is asked about.
fn given<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (slot, face): (u16, u8),
    (at, n): (RecAt, u8),
    with: With,
) -> Option<bool> {
    if n != 0 {
        return offered::alternative(cx, seat, (slot, face), n, with);
    }
    let was = cx.env.cost_for.replace((slot, at));
    let said = offered::alternative(cx, seat, (slot, face), 1, with);
    cx.env.cost_for = was;
    said
}

/// The least X that the targets and the rules leave a cast of face `face` of the card in `slot`, 0 for one with no `{X}`
/// (CR 107.3a, 601.2c, 601.3a). The listing found one before it asks what the cast costs.
fn least_x<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot, face): (u8, u16, u8),
) -> u8 {
    let card = cx.g.regions().slots.get(usize::from(slot)).map(|s| s.card);
    let spell = card.and_then(|card| cx.env.derive.prog.spell(card, face));
    let least = spell.filter(|s| s.x != 0).map(|s| {
        let least = x::first(cx, &s, (slot, seat, 0), (false, false));
        least.ok().flatten().unwrap_or(0)
    });
    least.unwrap_or(0)
}
