//! `gx-core::control::cast::origin::top_permit::each_turn`: the cast of a
//! [`kind::PLAY_LIMITED`] rule, one spell each turn from the graveyard, the
//! hand (for free) or the top of the library (CR 118.9, 601.3, 514.2, 400.7).
//!
//! The cast is the zone's own mode ([`GRAVE_TYPE`], [`FREE_HAND`] or [`TOP`])
//! with the face nibble [`FACE`] (the card's mana cost) or [`FREE_FACE`] (no
//! mana cost paid), past the nibbles the other permissions use.
//!
//! **The use** is a bit of the source permanent's per-turn row ([`TYPES`],
//! `marks::link::PERMIT_TYPES`) above the type bits, one per rule of its face:
//! [`burn`] writes it as the cast begins, under the cast's undo mark, so a
//! reversed cast gives it back; a turn's end frees the row (CR 514.2); a source
//! that left and came back is a new object with a new row (CR 400.7). Two
//! sources give two uses, and where rules that differ both cover a card the
//! player announces which one they use ([`burn`], CR 601.2a). A rule for any
//! number of spells (`limited::ANY_NUMBER`) spends nothing. A rule whose spells cost something (module `cost`) is one
//! the player announces so too, among those they can pay for.
//!
//! A [`kind::PLAY_FROM_YARDS`] rule is the same for one spell each turn out of every player's graveyard,
//! at its mana cost.

use core::mem::offset_of;
use core::ops::ControlFlow;

use gx_prog::player_rule::{PlayerRule, enters, kind, limited, yards};
use gx_prog::spell::Spell;
use gx_state::event::emit::act_kind;
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::store::d06_layers::ChEntry;
use gx_state::store::d13_multiplayer::SeatHeader;
use gx_state::zone;
use gx_view::ce::part::layout;
use gx_view::derive::{Buffer, Program, ViewId};

use super::super::ruled::RecAt;
use super::{
    FREE_HAND, GRAVE_TYPE, Kinds, Src, TOP, TYPES, castable, cost, down, each_listed, each_walk,
    entry_as, faces, header_byte, passes_at, spent_of,
};
use crate::act::acts_on;
use crate::control::cast::{Listing, OBJ, PART, SEAT, facedown, flag, operand, price};
use crate::control::step::propose_one;
use crate::control::{Ctx, FrameRef, GameStore, StepError};
use crate::legal::operand::OBJECT_BASE;
use crate::legal::{Sink, arg_of, class, class_of, code};

/// The operand's face nibble of a cast for the card's mana cost.
pub(super) const FACE: u8 = 8;
/// The operand's face nibble of a cast without paying the mana cost (CR 118.9).
pub(super) const FREE_FACE: u8 = 9;
/// The mark `begin` leaves for [`burn`]: this bit, and the free bit below it.
pub(super) const BURN: u8 = 0x80;

/// The use bit of rule `idx` of a face in its source's row.
pub(in crate::control::cast::origin) fn bit(idx: u8) -> u16 {
    1 << (8 + u32::from(idx.min(7)))
}

/// The zone bits of another player's graveyard, which no [`limited`] rule names: a [`kind::PLAY_FROM_YARDS`] rule
/// alone reaches it.
const OTHERS_YARD: u8 = 0x40;

/// What a cast operand of mode `cast_as` and face nibble `face` makes of its
/// frame, when the face nibble names a limited cast: the face (0), the mark
/// for [`burn`], the frame's first flags and the mode.
pub(super) const fn begin(face: u8, cast_as: u8) -> Option<(u8, u8, u8, u8)> {
    if face < FACE || !matches!(cast_as, GRAVE_TYPE | FREE_HAND | TOP) {
        return None;
    }
    let free = face == FREE_FACE;
    Some((
        0,
        BURN | free as u8,
        if free { flag::FREE } else { 0 },
        cast_as,
    ))
}

/// The permission zone bits of the zone `z` of `seat`, and the cast mode of
/// a card there.
fn zone_of(z: u8, seat: u8, seats: usize) -> Option<(u8, u8)> {
    let n = usize::from(seat);
    if z == zone::library(n) {
        Some((limited::TOP, TOP))
    } else if z == zone::hand(n) {
        Some((limited::HAND, FREE_HAND))
    } else if z == zone::graveyard(n) {
        Some((limited::GRAVE, GRAVE_TYPE))
    } else if (0..seats).any(|p| z == zone::graveyard(p)) {
        Some((OTHERS_YARD, GRAVE_TYPE))
    } else {
        None
    }
}

/// What the permanents cast by the permission of `s` enter with (`gx_prog::player_rule::enters`): the counter
/// that depends on the spell's kind only for a creature spell (CR 614.1c).
fn enters_of(prog: &dyn Program, s: &Src, creature: bool) -> u8 {
    super::super::rider::permit_enters(all_of(prog, s), creature)
}

/// All that the rules beside the permission of `s` say goes with its spells.
pub(super) fn all_of(prog: &dyn Program, s: &Src) -> u8 {
    let rules = crate::control::player_rules::rules_of(prog, s.card, s.face).iter();
    let beside = rules.filter(|r| r.kind == kind::PLAY_LIMITED_ENTERS);
    beside.fold(0, |n, r| n | r.n)
}

/// Whether a trigger of the permanent of `s` hears that its permission is used.
pub(super) fn is_heard(prog: &dyn Program, s: &Src) -> bool {
    s.kind == kind::PLAY_LIMITED && all_of(prog, s) & enters::HEARD != 0
}

/// `seat` used the permission of `src` for `card`, which the permanent's trigger hears (CR 603.12); it is put on
/// the stack after the card is cast or played (CR 603.3).
pub(super) fn heard<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (src, card): (ObjRef, u32),
) -> Result<(), StepError> {
    // Engine point (CR 603.12): wrong, nothing hears that a permission was used.
    if acts_on::heard(cx.env.derive.prog) && !gx_state::mutant::on("permission-used-unheard") {
        let at = cx.g.regions().control.top;
        let ev = acts_on::event(act_kind::PERMISSION_USED, seat, (src.to_u32(), card));
        propose_one(cx, at, ev)?;
    }
    Ok(())
}

/// Whether a spell cast from the top of the library by the permission of `s` may be cast as though it had flash
/// (CR 601.3e).
pub(super) fn flashes(prog: &dyn Program, s: &Src) -> bool {
    all_of(prog, s) & enters::FLASH != 0 && !gx_state::mutant::on("top-permit-no-flash")
}

/// The wrong engine offers the cast on any turn.
fn any_turn() -> bool {
    gx_state::mutant::on("limited-permit-any-turn")
}

fn want_limited(r: &PlayerRule, zbits: u8, free: bool, mine: bool, any_turn: bool) -> bool {
    if r.kind == kind::PLAY_FROM_YARDS {
        // Engine point (CR 601.3): wrong, the permission is of its player's own graveyard.
        let reached = zbits == OTHERS_YARD && !gx_state::mutant::on("yards-permit-of-ones-own");
        return !free && r.n & yards::LAND == 0 && (reached || zbits == limited::GRAVE);
    }
    r.kind == kind::PLAY_LIMITED
        && limited::zone(r.n) == zbits
        && (r.n & limited::FREE != 0) == free
        && (mine || any_turn || r.n & limited::YOUR_TURN == 0)
}

fn usable<G: EmitStore + ?Sized>(
    (prog, g): (&dyn Program, &mut G),
    seat: u8,
    (at, entry): ((u16, u16, u8), Option<ChEntry>),
    face_down: bool,
    s: &Src,
) -> Option<Option<u16>> {
    // The wrong engine counts every cast as a use.
    let counts = s.n & limited::ANY_NUMBER == 0 || gx_state::mutant::on("unlimited-permit-burned");
    let row = if counts {
        let v = spent_of(g, s.obj);
        if v & bit(s.idx) != 0 {
            return None;
        }
        Some(v | bit(s.idx))
    } else {
        None
    };
    let ok = if face_down {
        down::covers(prog, g, seat, (at.0, at.1, entry), s)
    } else {
        passes_at(prog, g, seat, at, entry, s)
    };
    ok.then_some(row)
}

/// In the mark [`begin`] leaves for `burn`: the spell is cast converted (face 1, CR 702.162a).
pub(super) const CONVERTED_MARK: u8 = 0x20;

/// What the rules with an unspent use that cover a card let it be cast for: its own cost, and the costs of those whose
/// spells have one ([`cost`]), each that differs once.
#[derive(Clone, Copy)]
pub(super) struct Offers {
    pub(super) own: bool,
    costs: [Option<RecAt>; MOST_COSTS],
}

/// The most costs of permissions that [`Offers`] tells apart: past them the card is offered for the first.
const MOST_COSTS: usize = 8;

impl Offers {
    const NONE: Self = Self {
        own: false,
        costs: [None; MOST_COSTS],
    };

    /// Those of the rules for the zone `zbits`, `free` or not, for the spell `at` with its entry, `face_down` or not.
    fn of<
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
        (at, entry, face_down): ((u16, u16, u8), Option<ChEntry>, bool),
        (zbits, free): (u8, bool),
    ) -> Self {
        let prog = cx.env.derive.prog;
        let mut out = Self::NONE;
        let (mine, any) = (
            header_byte(cx.g, offset_of!(SeatHeader, active)) == seat,
            any_turn(),
        );
        let costs = &mut out.costs;
        let own = each_listed(
            cx,
            memo,
            seat,
            |r| want_limited(r, zbits, free, mine, any),
            |g, s| {
                if usable((prog, g), seat, (at, entry), face_down, s).is_none() {
                    return ControlFlow::Continue(());
                }
                let Some(c) = cost::of(prog, s) else {
                    return ControlFlow::Break(());
                };
                let same = |x: &Option<RecAt>| x.is_none_or(|x| x.of(prog) == c.of(prog));
                if let Some(to) = costs.iter_mut().find(|x| same(x)) {
                    to.get_or_insert(c);
                }
                ControlFlow::Continue(())
            },
        );
        out.own = own.is_break();
        out
    }

    /// Whether `test`, which gets each cost in turn, holds of one.
    pub(super) fn any(&self, mut test: impl FnMut(RecAt) -> Result<bool, StepError>) -> bool {
        let mut costs = self.costs.iter().flatten();
        costs.any(|c| test(*c).unwrap_or(false))
    }
}

/// What the rules with an unspent use let `seat` cast `card` face down for, now (CR 601.3,
/// 708.4). A rule that lets a card be cast without paying its mana cost is none: that and the {3} of the face-down cast
/// are both alternative costs (CR 118.9a). So is a cost rather than the mana cost: [`super::cost::castable`] says so.
pub(super) fn down_offers<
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
    (slot, card): (u16, u16),
) -> Offers {
    let r = cx.g.regions();
    let z = r.slots.get(usize::from(slot)).map(|s| s.zone);
    let Some((zbits, _)) = z.and_then(|z| zone_of(z, seat, r.n)) else {
        return Offers::NONE;
    };
    let entry = down::entry(cx, seat, (slot, card));
    let id = ((slot, card, 0), entry, true);
    Offers::of(cx, memo, seat, id, (zbits, false))
}

/// Whether a non-free rule with an unspent use lets `seat` cast face `face` of `(slot, card)` from
/// its zone now (CR 601.3, 601.3e, 702.162a): returns `(covered, flash, counts)` where `counts` is
/// whether the matching rule has a limited use that must be burned, and the costs beside the spell's own of the rules
/// that have one, each with whether it gives flash (CR 118.9d). A cost rather than the mana cost is none: the
/// converted one is an alternative cost already (CR 118.9a).
pub(super) fn covers_face_listed<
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
) -> ((bool, bool, bool), Beside) {
    let prog = cx.env.derive.prog;
    let mut beside: Beside = [None; MOST_COSTS];
    let r = cx.g.regions();
    let z = r.slots.get(usize::from(slot)).map(|s| s.zone);
    let Some((zbits, _)) = z.and_then(|z| zone_of(z, seat, r.n)) else {
        return ((false, false, false), beside);
    };
    let entry = entry_as(cx, seat, (slot, face));
    let (mine, any) = (
        header_byte(cx.g, offset_of!(SeatHeader, active)) == seat,
        any_turn(),
    );
    let (mut hit, mut flash, mut free_use) = (false, false, false);
    let _ = each_listed(
        cx,
        memo,
        seat,
        |r| want_limited(r, zbits, false, mine, any),
        |g, s| {
            if let Some(row) = usable((prog, g), seat, ((slot, card, face), entry), false, s) {
                if let Some(c) = cost::of(prog, s) {
                    let one = (c, flashes(prog, s));
                    let same = |x: &Option<(RecAt, bool)>| {
                        x.is_none_or(|x| x.0.of(prog) == c.of(prog) && x.1 == one.1)
                    };
                    if with_converted(prog, c)
                        && let Some(to) = beside.iter_mut().find(|x| same(x))
                    {
                        to.get_or_insert(one);
                    }
                    return ControlFlow::Continue(());
                }
                hit = true;
                flash |= flashes(prog, s);
                free_use |= row.is_none();
                if flash && free_use {
                    return ControlFlow::Break(());
                }
            }
            ControlFlow::Continue(())
        },
    );
    ((hit, flash, hit && !free_use), beside)
}

/// The costs beside the spell's own that rules ask for, each with whether its rule gives flash.
pub(super) type Beside = [Option<(RecAt, bool)>; MOST_COSTS];

/// Whether the cost `c` of a permission can stand with a converted cast: it is beside the spell's own, not rather than
/// the mana cost (CR 118.9a, 118.9d).
fn with_converted(prog: &dyn Program, c: RecAt) -> bool {
    // Engine point (CR 118.9a): wrong, a permission with another alternative cost lets the card be cast converted.
    c.of(prog).is_some_and(|c| c.added())
        || gx_state::mutant::on("mtmte-beside-another-alternative")
}

/// Whether `(slot, card)` can be cast converted for one of the costs `beside`.
pub(super) fn converted_beside<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    const MODS: bool,
    const FLEX: bool,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    at: (u16, u16),
    memo: &mut Listing<MODS, FLEX>,
    beside: &Beside,
) -> bool {
    let mut each = beside.iter().flatten();
    each.any(|&c| converted_for_cost(cx, seat, at, memo, c).unwrap_or(false))
}

/// Whether `(slot, card)` can be cast converted, `flash` or not, for the cost `c` beside ([`cost::castable`]).
fn converted_for_cost<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    const MODS: bool,
    const FLEX: bool,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (slot, card): (u16, u16),
    memo: &mut Listing<MODS, FLEX>,
    (c, flash): (RecAt, bool),
) -> Result<bool, StepError> {
    use super::super::disturb;
    let Some(spell) = cx.env.derive.prog.spell(card, disturb::FACE) else {
        return Ok(false);
    };
    let test = |cx: &mut Ctx<'_, '_, J, L, G, C>, memo: &mut Listing<MODS, FLEX>, _: &Spell<'_>| {
        disturb::converted_castable_in_zone(cx, seat, (slot, card), (false, flash), memo)
            .unwrap_or(false)
    };
    cost::castable(
        cx,
        seat,
        (slot, card, disturb::FACE),
        (&spell, false),
        memo,
        (c, test),
    )
}

/// Pushes the limited casts of the offered card `(slot, card)` (CR 118.9,
/// 601.3): the cast for its mana cost and the free one, each when a source's
/// use is unspent. `false` when the sink is full.
pub(super) fn push<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    const MODS: bool,
    const FLEX: bool,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (slot, card): (u16, u16),
    sink: &mut Sink,
    memo: &mut Listing<MODS, FLEX>,
    kinds: Kinds,
) -> bool {
    if !kinds.has(Kinds::LIMITED) {
        return true;
    }
    let prog = cx.env.derive.prog;
    let whole = !faces::only_halves(prog, card);
    if whole
        && !face(
            cx,
            seat,
            (slot, card, 0),
            (FACE, Some(FREE_FACE)),
            sink,
            memo,
        )
    {
        return false;
    }
    if prog.layout(card) == layout::NORMAL {
        return true;
    }
    let z = cx.g.regions().slots.get(usize::from(slot)).map(|s| s.zone);
    let n = cx.g.regions().n;
    let yard = (0..n).any(|p| z == Some(zone::graveyard(p)));
    for (i, f, _) in faces::others(prog, (card, yard)) {
        // CR 702.102a: fused only from a hand.
        if f == 0 && z != Some(zone::hand(usize::from(seat))) {
            continue;
        }
        let free = (!faces::at_own_cost(prog, card, true)).then(|| faces::limited(i, true));
        let codes = (faces::limited(i, false), free);
        if !face(cx, seat, (slot, card, f), codes, sink, memo) {
            return false;
        }
    }
    true
}

/// [`push`] of the card `(slot, card)` as its face `f`, under the operand's face nibbles `codes`:
/// for its cost, and free where that may be.
fn face<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    const MODS: bool,
    const FLEX: bool,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (slot, card, f): (u16, u16, u8),
    codes: (u8, Option<u8>),
    sink: &mut Sink,
    memo: &mut Listing<MODS, FLEX>,
) -> bool {
    let prog = cx.env.derive.prog;
    let Some((zbits, mode)) =
        cx.g.regions()
            .slots
            .get(usize::from(slot))
            .map(|s| s.zone)
            .and_then(|z| zone_of(z, seat, cx.g.regions().n))
    else {
        return true;
    };
    let Some(spell) = prog.spell(card, f) else {
        return true;
    };
    let entry = entry_as(cx, seat, (slot, f));
    for (free, nibble) in [(false, Some(codes.0)), (true, codes.1)] {
        let Some(nibble) = nibble else {
            continue;
        };
        let id = (slot, card, f);
        let offers = Offers::of(cx, memo, seat, (id, entry, false), (zbits, free));
        // CR 118.9: no mana cost is paid; additional costs still apply. A card with no mana cost may be cast so
        // too (CR 118.6a). Engine point: wrong, it may not.
        let mut priced = spell;
        if free {
            if prog.face(card, f).no_cost
                && gx_state::mutant::on("no-mana-cost-not-cast-free-once-a-turn")
            {
                continue;
            }
            priced.cost = [0; 8];
        }
        if (offers.own && own_castable(cx, seat, id, (&priced, free), memo)
            || offers.any(|c| for_cost(cx, seat, id, &priced, memo, c)))
            && !sink.push(code(class::CAST, operand(slot, nibble, mode)))
        {
            return false;
        }
    }
    true
}

/// Whether the card can be cast for its own cost, `spell`, or `free`.
fn own_castable<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    const MODS: bool,
    const FLEX: bool,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    id: (u16, u16, u8),
    (spell, free): (&Spell<'_>, bool),
    memo: &mut Listing<MODS, FLEX>,
) -> bool {
    castable(cx, seat, id, spell, memo, !free)
}

/// Whether the card can be cast for the cost `c` of a permission ([`cost::castable`]).
fn for_cost<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    const MODS: bool,
    const FLEX: bool,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    id: (u16, u16, u8),
    spell: &Spell<'_>,
    memo: &mut Listing<MODS, FLEX>,
    c: RecAt,
) -> Result<bool, StepError> {
    let test =
        |cx: &mut Ctx<'_, '_, J, L, G, C>, memo: &mut Listing<MODS, FLEX>, spell: &Spell<'_>| {
            own_castable(cx, seat, id, (spell, false), memo)
        };
    cost::castable(cx, seat, id, (spell, false), memo, (c, test))
}

/// The most sources one question names.
const MOST: usize = 16;

/// A use the cast being opened can spend: its source, which rule of which
/// card's face it is, and the source's row once spent.
#[derive(Clone, Copy)]
struct Use {
    src: ObjRef,
    /// Its place among the source's own entries of the list.
    nth: u8,
    /// The source's row once spent; none for a permission that counts no use.
    row: Option<u16>,
    /// What the spell's permanent enters with (`player_rule::enters`).
    enters: u8,
    /// What the spell costs, if not its own cost alone ([`cost`]).
    cost: Option<RecAt>,
}

impl Use {
    const NONE: Self = Self {
        src: ObjRef::NONE,
        nth: 0,
        row: None,
        enters: 0,
        cost: None,
    };

    /// What `CHOOSE` names it by: the source as an object is named, and above
    /// the slot bits which of its rules (0 first).
    fn choice(self) -> u32 {
        OBJECT_BASE + u32::from(self.src.slot) + (u32::from(self.nth) << 12)
    }
}

/// The permissions that differ for the limited cast of the card `obj`, still in
/// its zone, the one list of them (CR 601.3). Each source that counts a use is
/// one, also a copy of another: the one may leave and the other stay. Those
/// that count none differ only in what the permanent enters with, and one of
/// them is better than a use spent for the same.
fn uses<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    obj: ObjRef,
    mark: u8,
) -> Result<([Use; MOST], usize), StepError> {
    let (mut list, mut n) = ([Use::NONE; MOST], 0);
    let prog = cx.env.derive.prog;
    // The wrong engine never records the use it spends.
    if !prog.has_play_permits() || gx_state::mutant::on("limited-permit-never-burned") {
        return Ok((list, n));
    }
    let Some((card, z)) =
        cx.g.regions()
            .slots
            .get(usize::from(obj.slot))
            .map(|s| (s.card, s.zone))
    else {
        return Ok((list, n));
    };
    let Some((zbits, _)) = zone_of(z, seat, cx.g.regions().n) else {
        return Ok((list, n));
    };
    cx.pull(ViewId::Chars)?;
    let f = if mark & CONVERTED_MARK != 0 {
        super::super::disturb::FACE
    } else {
        faces::marked(
            prog,
            (card, matches!(zbits, limited::GRAVE | OTHERS_YARD)),
            mark,
        )
    };
    let (mine, any) = (
        header_byte(cx.g, offset_of!(SeatHeader, active)) == seat,
        any_turn(),
    );
    let (free, face_down) = (mark & 1 != 0, mark & down::MARK != 0);
    let entry = if face_down {
        down::entry(cx, seat, (obj.slot, card))
    } else {
        entry_as(cx, seat, (obj.slot, f))
    };
    // Stops only where no other permission could differ.
    let _ = each_walk(
        prog,
        cx.g,
        &cx.d.view(),
        seat,
        |r| want_limited(r, zbits, free, mine, any),
        |g, s| {
            if let Some(row) = usable((prog, g), seat, ((obj.slot, card, f), entry), face_down, s) {
                let creature = prog.face(card, f).types & crate::control::combat::ty::CREATURE != 0;
                let enters = enters_of(prog, s, creature);
                let cost = cost::of(prog, s);
                if mark & CONVERTED_MARK != 0 && cost.is_some_and(|c| !with_converted(prog, c)) {
                    return ControlFlow::Continue(());
                }
                let costs = |u: &Use| u.cost.map(|c| c.of(prog)) == cost.map(|c| c.of(prog));
                let held = list.get(..n).unwrap_or_default();
                let nth = held.iter().filter(|u| u.src == s.obj).count() as u8;
                let same =
                    |u: &Use| u.enters == enters && u.row.is_none() && row.is_none() && costs(u);
                if !held.iter().any(same)
                    && let Some(to) = list.get_mut(n)
                {
                    *to = Use {
                        src: s.obj,
                        nth,
                        row,
                        enters,
                        cost,
                    };
                    n += 1;
                }
            }
            ControlFlow::<()>::Continue(())
        },
    );
    n = drop_dominated(&mut list, n);
    if n > 1 && list.iter().any(|u| u.cost.is_some()) {
        n = drop_unpaid(cx, seat, ((obj.slot, card, f), mark), &mut list, n);
    }
    Ok((list, n))
}

/// The first `n` of `list` without those whose cost, or the spell's own, cannot be paid (CR 601.2b, 118.3): their
/// number.
#[cold]
#[inline(never)]
fn drop_unpaid<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (id, mark): ((u16, u16, u8), u8),
    list: &mut [Use; MOST],
    n: usize,
) -> usize {
    let prog = cx.env.derive.prog;
    let (free, face_down) = (mark & 1 != 0, mark & down::MARK != 0);
    let converted = mark & CONVERTED_MARK != 0;
    let spell = match face_down {
        true => down::spell(prog, id.1),
        false => prog.spell(id.1, id.2),
    };
    let Some(mut spell) = spell else { return n };
    if free {
        spell.cost = [0; 8];
    }
    let mut kept = 0;
    for i in 0..n {
        let Some(&u) = list.get(i) else { break };
        let memo = &mut Listing::<true, true>::new();
        let at = (id.0, id.1);
        let ok = match (u.cost, face_down) {
            // The listing asked about the time.
            (None, false) if converted => {
                let how = (false, true);
                super::super::disturb::converted_castable_in_zone(cx, seat, at, how, memo)
                    .unwrap_or(false)
            }
            (Some(c), false) if converted => {
                converted_for_cost(cx, seat, at, memo, (c, true)).unwrap_or(false)
            }
            (None, true) => facedown::castable(cx, seat, (id.0, id.1), memo),
            (None, false) => own_castable(cx, seat, id, (&spell, free), memo),
            (Some(c), true) => down::for_cost(cx, seat, (id.0, id.1), memo, c).unwrap_or(false),
            (Some(c), false) => for_cost(cx, seat, id, &spell, memo, c).unwrap_or(false),
        };
        if ok && let Some(to) = list.get_mut(kept) {
            *to = u;
            kept += 1;
        }
    }
    kept
}

/// The first `n` of `list` without those that spend a use for what another
/// gives without one: their number.
fn drop_dominated(list: &mut [Use; MOST], n: usize) -> usize {
    let mut kept = 0;
    for i in 0..n {
        let Some(&u) = list.get(i) else { break };
        let free = |o: &Use| o.row.is_none() && (o.enters, o.cost) == (u.enters, u.cost);
        if u.row.is_some() && list.iter().take(n).any(free) {
            continue;
        }
        if let Some(to) = list.get_mut(kept) {
            *to = u;
            kept += 1;
        }
    }
    kept
}

/// Takes the permission `u`: what the spell's permanent enters with goes in the
/// frame, and the use is written in its source's row, under the cast's undo
/// mark.
fn spend<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    u: Use,
    (seat, card): (u8, ObjRef),
) -> Result<(), StepError> {
    if u.enters & !enters::HEARD != 0 {
        price::give_enters(cx, u.enters & !enters::HEARD)?;
    }
    if u.enters & enters::HEARD != 0 {
        heard(cx, seat, (u.src, card.to_u32()))?;
    }
    if let Some(c) = u.cost {
        let f = cx.top().ok_or(StepError::OutOfRange)?;
        cost::take(cx, f, c)?;
    }
    let Some(row) = u.row else {
        return Ok(());
    };
    write_row(cx, u.src, row)
}

/// Writes the uses spent of the rules of `src` this turn, `row`.
pub(in crate::control::cast::origin) fn write_row<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    src: ObjRef,
    row: u16,
) -> Result<(), StepError> {
    let b = cx.batch()?;
    let ev = Event::new(K::LinkSet, b)
        .with_a(src.to_u32())
        .with_b(u32::from(TYPES) | (u32::from(row) << 16));
    cx.emit_with(&ev, &[])?;
    Ok(())
}

/// Spends the use of the cast just opened for `seat` of the card `obj` (CR
/// 118.9, 601.3); a cast that is reversed rolls it back with its undo mark.
/// Where permissions that differ cover it, the player announces which one
/// (601.2a): the frame keeps `mark`, and [`list`] asks before the card moves.
pub(super) fn burn<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    obj: ObjRef,
    mark: u8,
) -> Result<(), StepError> {
    let (list, n) = uses(cx, seat, obj, mark)?;
    // The wrong engine spends the first without asking.
    if n > 1 && !gx_state::mutant::on("permission-not-asked") {
        let at = usize::from(cx.g.regions().control.top);
        return cx.set(at + PART, 1, u64::from(mark));
    }
    match list.first() {
        Some(u) if n > 0 => spend(cx, *u, (seat, obj)),
        _ => Ok(()),
    }
}

/// What a question [`burn`] left in the frame at `f` is about: the caster, the
/// card and the mark.
fn asked<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> (u8, ObjRef, u8) {
    let at = f.at as usize;
    let seat = cx.read(at + SEAT, 1) as u8;
    let obj = ObjRef::from_u32(cx.read(at + OBJ, 4) as u32);
    (seat, obj, cx.read(at + PART, 1) as u8)
}

/// One `CHOOSE` for each permission the frame's cast may use ([`burn`]).
pub(in crate::control::cast) fn list<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    sink: &mut Sink,
) -> Result<(), StepError> {
    let (seat, obj, mark) = asked(cx, f);
    let (list, n) = uses(cx, seat, obj, mark)?;
    for u in list.iter().take(n) {
        if !sink.push(code(class::CHOOSE, u.choice())) {
            break;
        }
    }
    Ok(())
}

/// Spends the permission the answer `action` names ([`list`]); the cast goes on.
pub(in crate::control::cast) fn answer<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    action: u32,
) -> Result<(), StepError> {
    let (seat, obj, mark) = asked(cx, f);
    let (list, n) = uses(cx, seat, obj, mark)?;
    let named = |u: &&Use| class_of(action) == class::CHOOSE && u.choice() == arg_of(action);
    let Some(u) = list.iter().take(n).find(named) else {
        return Err(StepError::OutOfRange);
    };
    spend(cx, *u, (seat, obj))?;
    cx.set(f.at as usize + PART, 1, 0)
}
