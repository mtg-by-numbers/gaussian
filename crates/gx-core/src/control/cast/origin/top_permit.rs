//! `gx-core::control::cast::origin::top_permit`: the static play permissions of
//! a seat (CR 601.3, 118.9, 305.2, 205.2a, 609.4b): cast spells from the top
//! of the library ([`TOP`]), cast spells from the hand without paying their
//! mana costs ([`FREE_HAND`]) and, each turn, play a land and cast one
//! permanent spell of each permanent type from the graveyard
//! ([`GRAVE_TYPE`]). A once-each-turn rule (`kind::PLAY_LIMITED`, module
//! `each_turn`) casts one spell each turn from any of the three zones, and may say what it costs (module `cost`).
//!
//! Each is a player rule (`gx_prog::player_rule::kind`) of a permanent the
//! seat controls, found by a walk of the battlefield (`each_listed`, `each_walk`),
//! with one walk more for each 16 permissions after the first; a program with
//! none (`Program::has_play_permits` false) pays that one flag test per listing
//! and nothing else.
//!
//! **The listing** adds a cast operand per offer: the library's top card with
//! mode [`TOP`] when a rule's filter passes its printed face, a hand card
//! with mode [`FREE_HAND`] when a free rule's filter does (a cast of its
//! printed cost stays offered beside it), and a graveyard permanent card with
//! mode [`GRAVE_TYPE`], one operand per permanent type of the card whose
//! allowance this turn is unspent, the type in the operand's face nibble
//! (CR 205.2a: a card with several types is cast as one of them, the
//! caster's choice). Each shares the printed cast's tests with the cost the
//! permission names ([`super::printed_testable`]): the card's own, or nothing
//! (CR 118.9; an additional cost still applies). How mana may be spent on a
//! cast is one question for every price of every cast (module `any_type`; CR
//! 609.4b), and changes no cost, only what pays the total.
//!
//! A card of another layout is cast as any face its hand cast offers, when the
//! permission's filter passes that face (module `faces`; CR 601.3e, 709.3).
//!
//! The top card's face-down cast, when it has one, is tested by itself and as
//! the face-down spell (module `down`; CR 708.4, 601.3e).
//!
//! **The allowance** of a [`GRAVE_TYPE`] rule is a per-turn link row on its
//! source permanent ([`TYPES`], `marks::link::PERMIT_TYPES`), the bits of the
//! types already used; the cast writes it as it begins ([`burn`]), under the
//! cast's undo mark, so a cast that is reversed gives the allowance back. A
//! turn's end frees every per-turn row (CR 514.2).
//!
//! **A land** from the library's top or the graveyard is a land play
//! (CR 305.1, 305.2): `control::land` asks [`lands`] and [`land_ok`] (module
//! `lands`), and the play counts against the turn's land plays.
//!
//! Cost: `Program::has_play_permits` false is one flag per listing; else the
//! listing's one walk for player rules (`Listing::sources`), then a test per
//! card and permission. A listing writes nothing, so its cards share the walk.
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md#algorithms).

use core::mem::offset_of;
use core::ops::ControlFlow;

use gx_prog::player_rule::{PlayerRule, enters, kind, limited, permit, yards};
use gx_prog::spell::Pips;
use gx_prog::subtype_kinds::ty;
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::store::d06_layers::ChEntry;
use gx_state::store::d13_multiplayer::SeatHeader;
use gx_state::zone::{self, status};
use gx_view::chars;
use gx_view::derive::{Buffer, Program, Source, View, ViewId};

use super::super::{Listing, SlotWalk, header_byte, operand};
use super::spend::Spend;
use super::{FREE_HAND, GRAVE_TYPE, TOP, own_ways, printed_testable};
use crate::control::{Ctx, GameStore, StepError, player_rules};
use crate::legal::{Sink, class, code};
use crate::marks::{link::PERMIT_TYPES as TYPES, used_rows};

/// The bit of the per-turn allowance row the land of a graveyard permission
/// spends (CR 305.2), above the [`TYPES_OF`] bits and below the limited rules'.
const LAND_BIT: u16 = 1 << 5;

/// Stack page size for [`each_walk_rest`]; not a limit.
const PAGE: usize = 16;

/// How many raw permissions the `permits-cut-unasked` mutant stops after.
const MUTANT_CUT: usize = 8;

/// The permanent card types a spell may be cast as, in the order of the
/// per-turn allowance's bits and the operand's face nibble.
const TYPES_OF: [u16; 5] = [
    ty::ARTIFACT,
    ty::BATTLE,
    ty::CREATURE,
    ty::ENCHANTMENT,
    ty::PLANESWALKER,
];

/// The operand mode of a top-of-library cast by a permission with an entering rider
/// ([`enters::TAPPED`], [`enters::FINALITY`], [`enters::INTO_EXILE`], [`enters::CREATURE_PLUS`]): it is the
/// operand's free mode nibble, rewritten to [`TOP`] by [`faces::begin`], and is no `cast_as` value.
pub(in crate::control::cast) const RIDER: u8 = 7;

/// Which top-of-library cast way is used, for [`enters_for`]: a cast that reads no `PLAY_FROM_TOP`
/// permission (`Own`: a limited or granting cast), the plain `top` way, or the [`RIDER`] way.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::control::cast) enum Way {
    Own,
    Plain,
    Rider,
}

/// A permanent that grants one permission: its object, and its rule by place
/// in the program (the `idx`th player rule of `(card, face)`), with the
/// rule's kind and count kept beside it for the walks that test only those.
/// A copy of the rule would carry its whole filter.
#[derive(Clone, Copy)]
pub(super) struct Src {
    pub(super) obj: ObjRef,
    kind: u8,
    pub(super) n: u8,
    pub(super) face: u8,
    pub(super) idx: u8,
    pub(super) card: u16,
    /// The count the rule's filter compares with ([`counted`]), as the walk comes to it.
    number: i16,
}

impl Src {
    const NONE: Src = Src {
        obj: ObjRef::NONE,
        kind: kind::NONE,
        n: 0,
        face: 0,
        idx: 0,
        card: 0,
        number: 0,
    };

    /// The rule this permission grants, read from the program that listed
    /// it (a rule the program no longer has grants nothing).
    fn rule<'p>(&self, prog: &'p dyn Program) -> &'p PlayerRule {
        crate::control::player_rules::rules_of(prog, self.card, self.face)
            .get(usize::from(self.idx))
            .unwrap_or(&PlayerRule::NONE)
    }
}

/// The bit of every player's graveyard among the zones of the limited casts ([`Kinds::add`]).
const YARDS: u8 = 8;

/// Which kinds of static play permissions `seat` holds now, one bit per kind.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct Kinds(u8);

impl Kinds {
    pub(super) const NONE: Kinds = Kinds(0);
    pub(super) const TOP: u8 = 1 << 0;
    pub(super) const FREE_HAND: u8 = 1 << 1;
    pub(super) const GRAVE_TYPE: u8 = 1 << 2;
    pub(super) const LIMITED: u8 = 1 << 3;

    pub(super) fn is_empty(self) -> bool {
        self.0 == 0
    }
    pub(super) const fn when(self, cond: bool) -> Self {
        if cond { self } else { Self::NONE }
    }
    pub(super) fn has(self, bit: u8) -> bool {
        self.0 & bit != 0
    }
    fn add(&mut self, s: &Src, lim_zones: &mut u8) {
        match s.kind {
            kind::PLAY_FROM_TOP => {
                self.0 |= Self::TOP;
            }
            kind::CAST_FROM_HAND_FREE => self.0 |= Self::FREE_HAND,
            kind::PLAY_FROM_GRAVE_PER_TYPE => self.0 |= Self::GRAVE_TYPE,
            kind::PLAY_LIMITED => {
                self.0 |= Self::LIMITED;
                *lim_zones |= match limited::zone(s.n) {
                    limited::TOP => 1,
                    limited::HAND => 2,
                    _ => 4,
                };
            }
            kind::PLAY_FROM_YARDS if s.n & yards::LAND == 0 => {
                self.0 |= Self::LIMITED;
                *lim_zones |= YARDS;
            }
            _ => {}
        }
    }
}

/// Engine point (CR 601.3, 611.3a): wrong, permissions past the first eight raw ones are unasked.
fn cut_unasked() -> bool {
    gx_state::mutant::on("permits-cut-unasked")
}

#[inline]
fn make_src(slot: u16, inc: u16, at: (u16, u8), i: usize, r: &PlayerRule) -> Option<Src> {
    Some(Src {
        obj: ObjRef {
            slot,
            incarnation: inc,
        },
        kind: r.kind,
        n: r.n,
        face: at.1,
        idx: u8::try_from(i).ok()?,
        card: at.0,
        number: 0,
    })
}

#[inline]
fn walk_raw<G: EmitStore + Source + ?Sized>(
    prog: &dyn Program,
    g: &mut G,
    v: &View<'_>,
    (seat, wide): (u8, bool),
    want: &impl Fn(&PlayerRule) -> bool,
    mut on: impl FnMut(usize, Src),
) -> usize {
    let (cut, mut seen, mut raw) = (cut_unasked(), 0usize, 0usize);
    let mut each = |(slot, own): (u16, bool), at: (u16, u8), list: &[PlayerRule]| {
        let mine = |r: &PlayerRule| match wide {
            true => kind::is_permit(r.what()) && r.binds(own),
            false => kind::is_permit(r.kind),
        };
        for (i, r) in list.iter().enumerate().filter(|(_, r)| mine(r)) {
            if cut && raw >= MUTANT_CUT {
                return;
            }
            raw += 1;
            if want(r)
                && let Some(src) = make_src(slot, 0, at, i, r)
            {
                on(seen, src);
                seen += 1;
            }
        }
    };
    if wide {
        player_rules::walk_all(prog, g, v, seat, |x, list| {
            each((x.slot, x.own), x.at, list);
        });
    } else {
        player_rules::walk(prog, g, v, seat, |slot, at, list| {
            each((slot, true), at, list);
        });
    }
    seen
}

/// Calls `f` with each active play permission of `seat` admitted by `want` in battlefield order,
/// stopping on `Break`. Fast path keeps only `Option<Src>` (no array); streams any remainder in
/// [`PAGE`]-sized batches with no upper limit (CR 601.3).
pub(super) fn each_walk<G: EmitStore + Source + ?Sized, B>(
    prog: &dyn Program,
    g: &mut G,
    v: &View<'_>,
    seat: u8,
    want: impl Fn(&PlayerRule) -> bool,
    f: impl FnMut(&mut G, &Src) -> ControlFlow<B>,
) -> ControlFlow<B> {
    each_bound(prog, g, v, (seat, false), want, f)
}

/// [`each_walk`], `wide` with those that another player's permanent gives `seat` too (CR 109.5, 102.3).
pub(super) fn each_bound<G: EmitStore + Source + ?Sized, B>(
    prog: &dyn Program,
    g: &mut G,
    v: &View<'_>,
    (seat, wide): (u8, bool),
    want: impl Fn(&PlayerRule) -> bool,
    mut f: impl FnMut(&mut G, &Src) -> ControlFlow<B>,
) -> ControlFlow<B> {
    let mut first = None;
    let seen = walk_raw(prog, g, v, (seat, wide), &want, |k, s| {
        if k == 0 {
            first = Some(s);
        }
    });
    let Some(mut src) = first else {
        return ControlFlow::Continue(());
    };
    src.obj.incarnation = g
        .regions()
        .slots
        .get(usize::from(src.obj.slot))
        .map_or(0, |x| x.incarnation);
    if asked(prog, g, v, seat, &mut src)
        && let ControlFlow::Break(b) = f(g, &src)
    {
        return ControlFlow::Break(b);
    }
    if seen <= 1 {
        ControlFlow::Continue(())
    } else {
        each_walk_rest(prog, g, v, (seat, wide), &want, f)
    }
}

#[cold]
#[inline(never)]
fn each_walk_rest<G: EmitStore + Source + ?Sized, B>(
    prog: &dyn Program,
    g: &mut G,
    v: &View<'_>,
    (seat, wide): (u8, bool),
    want: &impl Fn(&PlayerRule) -> bool,
    mut f: impl FnMut(&mut G, &Src) -> ControlFlow<B>,
) -> ControlFlow<B> {
    let mut from = 1usize;
    loop {
        let (mut page, mut n) = ([Src::NONE; PAGE], 0usize);
        let seen = walk_raw(prog, g, v, (seat, wide), want, |k, s| {
            if let Some(d) = k.checked_sub(from).and_then(|j| page.get_mut(j)) {
                *d = s;
                n += 1;
            }
        });
        let slots = g.regions().slots;
        for s in page.iter_mut().take(n) {
            s.obj.incarnation = slots
                .get(usize::from(s.obj.slot))
                .map_or(0, |x| x.incarnation);
        }
        for s in page.iter_mut().take(n) {
            if asked(prog, g, v, seat, s)
                && let ControlFlow::Break(b) = f(g, s)
            {
                return ControlFlow::Break(b);
            }
        }
        if seen <= from + n {
            return ControlFlow::Continue(());
        }
        from += n;
    }
}

/// Whether the permission `src` holds for `seat` ([`look::holds`]); the count its filter compares with
/// is read here, where the derived characteristics are at hand.
#[inline]
fn asked<G: EmitStore + Source + ?Sized>(
    prog: &dyn Program,
    g: &mut G,
    v: &View<'_>,
    seat: u8,
    src: &mut Src,
) -> bool {
    if src.rule(prog).filter.needs & gx_prog::filter::needs::OPERANDS != 0 {
        src.number = counted(prog, g, v, seat, src);
    }
    look::holds(prog, g, v, seat, src)
}

/// The number of objects the filter of `src`'s rule compares with ("mana value less than or equal to the
/// number of creatures you control"), counted now for `seat` (CR 601.3, 107.1a); 0 for a filter with none.
#[cold]
#[inline(never)]
fn counted<G: EmitStore + Source + ?Sized>(
    prog: &dyn Program,
    g: &mut G,
    v: &View<'_>,
    seat: u8,
    src: &Src,
) -> i16 {
    use gx_prog::filter::operand::kind::COUNT;
    let f = &src.rule(prog).filter;
    let mut ops = f.ops.iter().take(usize::from(f.ops_n));
    let Some(o) = ops.find(|o| o.kind == COUNT) else {
        return 0;
    };
    // Engine point (CR 601.3): wrong, the count is taken for 0.
    if gx_state::mutant::on("permit-count-reads-zero") {
        return 0;
    }
    let fx = gx_prog::filter::FilterCx {
        controller: seat,
        source: src.obj.to_u32(),
        ..gx_prog::filter::FilterCx::EMPTY
    };
    let who = crate::filter_cx::read::whose(g.regions().slots, &fx);
    let n = chars::count::count(prog, &g.facts(), v, o.arg, o.ext, who);
    n.clamp(0, i32::from(i16::MAX)) as i16
}

/// Calls `f` with each active play permission of `seat` admitted by `want`, reading from
/// `Listing::sources` in one pass with no pool cap, or [`each_walk`] when `Sources` overflowed.
fn each_listed<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    const MODS: bool,
    const FLEX: bool,
    B,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    memo: &mut Listing<MODS, FLEX>,
    seat: u8,
    want: impl Fn(&PlayerRule) -> bool,
    mut f: impl FnMut(&mut G, &Src) -> ControlFlow<B>,
) -> ControlFlow<B> {
    let prog = cx.env.derive.prog;
    if !prog.has_play_permits() {
        return ControlFlow::Continue(());
    }
    let Ok(found) = memo.sources(cx, seat) else {
        return ControlFlow::Continue(());
    };
    if found.is_empty() {
        return ControlFlow::Continue(());
    }
    let v = cx.d.view();
    let Some(rules) = found.rules(prog) else {
        return each_walk(prog, cx.g, &v, seat, want, f);
    };
    let (cut, mut raw) = (cut_unasked(), 0usize);
    for (s, i, r) in rules.filter(|(_, _, r)| kind::is_permit(r.kind)) {
        if cut && raw >= MUTANT_CUT {
            break;
        }
        raw += 1;
        if !want(r) {
            continue;
        }
        let inc =
            cx.g.regions()
                .slots
                .get(usize::from(s.slot))
                .map_or(0, |x| x.incarnation);
        if let Some(mut src) = make_src(s.slot, inc, (s.card, s.face), i, r)
            && asked(prog, cx.g, &v, seat, &mut src)
            && let ControlFlow::Break(b) = f(cx.g, &src)
        {
            return ControlFlow::Break(b);
        }
    }
    ControlFlow::Continue(())
}

/// The entry a permission filter reads for the card in `slot` cast by `seat` as its face `face`:
/// what the spell would be ([`super::super::costmods::as_spell`]), or the card's own, whose size and
/// subtypes are those of the spell too; that one is its front face's (CR 712.8a), so a further face
/// is read as printed.
pub(super) fn entry_as<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (slot, face): (u16, u8),
) -> Option<ChEntry> {
    let own = |cx: &Ctx<'_, '_, J, L, G, C>| chars::get(&cx.d.view(), usize::from(slot));
    super::super::costmods::as_spell(cx, seat, (slot, face), None)
        .or_else(|| (face == 0).then(|| own(cx)).flatten())
}

/// The card types of the spell that `seat` would cast the card `(slot, card)` as, with its face
/// `face` up (CR 205.2a, 601.3e).
fn types_as<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (slot, card, face): (u16, u16, u8),
) -> u16 {
    super::super::costmods::as_spell(cx, seat, (slot, face), None).map_or_else(
        || cx.env.derive.prog.face(card, face).types,
        |e| chars::types(&e),
    )
}

/// Whether `card` (and its derived entry `entry`, when known) passes
/// `src`'s permission filter as `seat`'s spell (CR 601.3, 607.2, 702.73a).
fn passes<G: EmitStore + ?Sized>(
    prog: &dyn Program,
    g: &mut G,
    seat: u8,
    card: u16,
    entry: Option<ChEntry>,
    src: &Src,
) -> bool {
    passes_face(prog, g, seat, (card, 0), entry, src)
}
/// [`passes`] of face `face` of `card` alone: what it would be played as (CR 712.9).
fn passes_face<G: EmitStore + ?Sized>(
    prog: &dyn Program,
    g: &mut G,
    seat: u8,
    (card, face): (u16, u8),
    entry: Option<ChEntry>,
    src: &Src,
) -> bool {
    let filter = &src.rule(prog).filter;
    let cand = super::super::costmods::filter_candidate(prog, seat, (card, face), entry, filter);
    passes_as(prog, g, seat, cand, src)
}

/// [`passes_face`] of a spell cast from a zone, `from` with the card's owner (CR 601.2a, 108.3).
pub(super) fn passes_from<G: EmitStore + ?Sized>(
    prog: &dyn Program,
    g: &mut G,
    seat: u8,
    (id, from): ((u16, u8), Option<(u8, u8)>),
    entry: Option<ChEntry>,
    src: &Src,
) -> bool {
    let filter = &src.rule(prog).filter;
    let mut cand = super::super::costmods::filter_candidate(prog, seat, id, entry, filter);
    if let Some((zone, owner)) = from.filter(|_| filter.reads_cast_from()) {
        // Engine point (CR 601.2a): wrong, every spell is cast from a hand.
        let zone = match gx_state::mutant::on("given-cost-zone-unread") {
            true => crate::exec::zone_code::HAND,
            false => zone,
        };
        cand.sig = super::super::origin_sig::with_origin(cand.sig, zone, Some(owner));
    }
    passes_as(prog, g, seat, cand, src)
}

/// [`passes_face`] of the card in `slot`, with what happened to it this turn (CR 404.1).
fn passes_at<G: EmitStore + ?Sized>(
    prog: &dyn Program,
    g: &mut G,
    seat: u8,
    (slot, card, face): (u16, u16, u8),
    entry: Option<gx_state::store::d06_layers::ChEntry>,
    src: &Src,
) -> bool {
    let filter = &src.rule(prog).filter;
    let mut cand =
        super::super::costmods::filter_candidate(prog, seat, (card, face), entry, filter);
    // Engine point (CR 601.3e): wrong, nobody looks at the spell's own text.
    if filter.reads_printed() && !gx_state::mutant::on("permit-spell-text-unread") {
        cand.printed = prog.printed_abilities(card, face) & gx_prog::filter::atom::printed::CYCLING;
    }
    // Engine point (CR 404.1): wrong, nothing is known of how the card came there.
    if !gx_state::mutant::on("limited-permit-forgets-the-arrival") {
        crate::facts::fill_turn_history(&mut cand, filter, &g.regions(), usize::from(slot));
    }
    passes_as(prog, g, seat, cand, src)
}

/// What the [`kind::PLOTS_TOP`] rules of `seat` say of the card in `slot`, on top of its library: the bits of
/// [`plots`](gx_prog::player_rule::plots) that hold (CR 116.2k, 702.170a).
#[cold]
#[inline(never)]
pub(in crate::control) fn plots<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
) -> Result<u8, StepError> {
    use gx_prog::player_rule::plots::MAY;
    let card = cx.g.regions().slots.get(usize::from(slot)).map(|s| s.card);
    let card = card.ok_or(StepError::OutOfRange)?;
    cx.pull(ViewId::Chars)?;
    let (prog, v) = (cx.env.derive.prog, cx.d.view());
    let entry = chars::get(&v, usize::from(slot));
    let mut says = 0;
    let _ = each_walk(
        prog,
        cx.g,
        &v,
        seat,
        |r| r.kind == kind::PLOTS_TOP,
        |g, src| {
            if src.n != MAY || passes_at(prog, g, seat, (slot, card, 0), entry, src) {
                says |= src.n;
            }
            ControlFlow::<()>::Continue(())
        },
    );
    Ok(says)
}

/// Whether the spell `cand` of `seat` passes `src`'s permission filter, with
/// the choices and counters of the permanent that grants it (CR 601.3, 607.2).
fn passes_as<G: EmitStore + ?Sized>(
    prog: &dyn Program,
    g: &mut G,
    seat: u8,
    mut cand: gx_prog::filter::Candidate,
    src: &Src,
) -> bool {
    let rule = src.rule(prog);
    let mut fx = gx_prog::filter::FilterCx {
        controller: seat,
        ..gx_prog::filter::FilterCx::default()
    };
    if rule.filter.reads_chosen() {
        let r = g.regions();
        let chosen = crate::chosen::marks_of(&crate::chosen::choices(&r), src.obj.to_u32());
        crate::chosen::set_cx(&mut fx, chosen);
        if fx.chosen_type != 0 && !prog.is_creature_subtype(fx.chosen_type) {
            for cell in &mut cand.subtypes {
                if *cell == gx_prog::filter::ALL_CREATURE_SUBTYPE {
                    *cell = 0;
                }
            }
        }
    }
    if rule.filter.needs & gx_prog::filter::needs::OPERANDS != 0 {
        crate::filter_cx::read::fill_counters(g, &rule.filter, &mut fx, src.obj);
        let counts = |o: &gx_prog::filter::Operand| o.kind == gx_prog::filter::operand::kind::COUNT;
        // The compiler lets one count into a permission's filter (`gx-compile` `m1p_permit`).
        match rule.filter.ops.iter().position(counts) {
            Some(0) => fx.x = src.number,
            Some(_) => fx.x1 = src.number,
            None => {}
        }
    }
    gx_prog::filter::test(&rule.filter, &cand, &fx)
}

/// What is left of mana cost `cost` in a cast without paying it (CR 118.9): nothing; additional
/// costs still apply.
pub(super) fn unpaid(cost: Pips) -> Pips {
    if gx_state::mutant::on("permit-free-keeps-cost") {
        cost
    } else {
        [0; 8]
    }
}

/// `cost` before its reductions, as it is: the mana that may be spent on it changes no cost (CR 601.2f, 609.4b).
pub(in crate::control::cast) fn unreduced(cost: Pips, spend: Spend) -> Pips {
    // Engine point (CR 601.2f, 609.4b): wrong, what pays the cost changes it before it is reduced.
    if gx_state::mutant::on("any-mana-changes-the-cost") {
        let (cost, _) = crate::mana::any::plain(&cost, spend.admit());
        return cost.saturating_pips();
    }
    cost
}

/// Adds to `walk` the slots `seat` may cast from by a static play permission, and returns
/// which permission kinds are active; [`Kinds::NONE`] when none.
pub(super) fn offers<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    const MODS: bool,
    const FLEX: bool,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    memo: &mut Listing<MODS, FLEX>,
    walk: &mut SlotWalk,
) -> Kinds {
    let prog = cx.env.derive.prog;
    if !prog.has_play_permits() {
        return Kinds::NONE;
    }
    let (mut kinds, mut lim_zones) = (Kinds::NONE, 0u8);
    let _ = each_listed(
        cx,
        memo,
        seat,
        |_| true,
        |_, s| {
            kinds.add(s, &mut lim_zones);
            ControlFlow::<()>::Continue(())
        },
    );
    if !kinds.has(Kinds::TOP | Kinds::FREE_HAND | Kinds::GRAVE_TYPE | Kinds::LIMITED) {
        return Kinds::NONE;
    }
    let r = cx.g.regions();
    let slots = |z: u8| zone::segment(r.order, r.zones, r.index, z);
    let card_of = |si: u16| {
        r.slots
            .get(usize::from(si))
            .filter(|x| x.status & (status::TOKEN | status::COPY) == 0)
            .map(|x| x.card)
    };
    let n = usize::from(seat);
    let library = (zone::library(n), r.n);
    if let Some(s) = zone::cards(r.order, r.zones, r.index, r.slots, library).next()
        && (kinds.has(Kinds::TOP) || (lim_zones & 1 != 0 && card_of(s).is_some()))
    {
        walk.insert(s);
    }
    if kinds.has(Kinds::FREE_HAND) || lim_zones & 2 != 0 {
        for &s in slots(zone::hand(n)) {
            if kinds.has(Kinds::FREE_HAND) || card_of(s).is_some() {
                walk.insert(s);
            }
        }
    }
    // Under an effect that reaches cards off the battlefield, the types are asked card by card.
    let any = prog.side_flags() & gx_prog::side::flag(gx_prog::side::ZONE_SCOPE) != 0;
    if lim_zones & 4 != 0 || kinds.has(Kinds::GRAVE_TYPE) {
        for &s in slots(zone::graveyard(n)) {
            if card_of(s).is_some_and(|c| lim_zones & 4 != 0 || any || faces::permanent(prog, c)) {
                walk.insert(s);
            }
        }
    }
    every_yard(&*cx.g, lim_zones, walk);
    kinds
}

/// Inserts the cards of every player's graveyard, where some rule reaches them ([`YARDS`] in `zones`).
fn every_yard<G: EmitStore + ?Sized>(g: &G, zones: u8, walk: &mut SlotWalk) {
    if zones & YARDS == 0 {
        return;
    }
    let r = g.regions_ref();
    for &s in (0..r.n).flat_map(|p| zone::segment(r.order, r.zones, r.index, zone::graveyard(p))) {
        let card = |x: &gx_state::store::d01_store_identity_zones::Slot| {
            x.status & (status::TOKEN | status::COPY) == 0
        };
        if r.slots.get(usize::from(s)).is_some_and(card) {
            walk.insert(s);
        }
    }
}

/// The types of a spell of the types `types` that its caster may use by an
/// unspent allowance now, as bits of [`TYPES_OF`]'s indices.
fn open_types_listed<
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
    types: u16,
) -> u8 {
    let want = TYPES_OF
        .iter()
        .enumerate()
        .fold(0u8, |m, (i, t)| m | if types & t != 0 { 1 << i } else { 0 });
    if want == 0 {
        return 0;
    }
    let mut out = 0u8;
    let _ = each_listed(
        cx,
        memo,
        seat,
        |r| r.kind == kind::PLAY_FROM_GRAVE_PER_TYPE,
        |g, src| {
            let used = spent_of(g, src.obj);
            for i in 0..TYPES_OF.len() {
                if want & (1 << i) != 0 && used & (1 << i) == 0 {
                    out |= 1 << i;
                }
            }
            if out == want {
                ControlFlow::Break(())
            } else {
                ControlFlow::Continue(())
            }
        },
    );
    out
}

/// The per-turn allowance bits already spent by `obj` this turn (CR 601.3).
pub(super) fn spent_of<G: EmitStore + ?Sized>(g: &mut G, obj: ObjRef) -> u16 {
    let owner = obj.to_u32();
    let r = g.regions();
    for i in used_rows(r.links_free, r.links.len()) {
        if let Some(rec) = r.links.get(i)
            && rec.link == TYPES
            && rec.owner == owner
        {
            return rec.value;
        }
    }
    0
}

/// Pushes the cast codes of the offered card `(slot, card)`, ascending by
/// mode (CR 601.3, 118.9): `false` when the sink is full. A stall while
/// testing one card under-lists it, as the casting records' listing does.
pub(super) fn offer<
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
    sink: &mut Sink,
    memo: &mut Listing<MODS, FLEX>,
    kinds: Kinds,
) -> bool {
    push(cx, seat, at, sink, memo, kinds)
        && (cx.env.derive.prog.layout(at.1) == gx_view::ce::part::layout::NORMAL
            || faces::push(cx, seat, at, sink, memo, kinds))
        && each_turn::push(cx, seat, at, sink, memo, kinds)
}

/// Whether the rules beside the `PLAY_FROM_TOP` permission of `s` have its permanent enter with a rider
/// (CR 614.1c, 614.1d, 614.1a).
pub(super) fn has_rider(prog: &dyn Program, s: &Src) -> bool {
    each_turn::all_of(prog, s)
        & (enters::TAPPED | enters::FINALITY | enters::INTO_EXILE | enters::CREATURE_PLUS)
        != 0
}

/// What the rules beside the `PLAY_FROM_TOP` permission that lets `seat` cast `face` of `(slot, card)` have its
/// permanent enter with (`gx_prog::player_rule::enters`, CR 614.1c, 614.1d): the counter on a creature spell only.
/// `way` is the cast's way: the plain `top` way reads only the permissions without an entering rider where any
/// passes, and the one with it where none does; the [`RIDER`] way only the one with it; [`Way::Own`] none, as a
/// limited or granting cast reads its own permission (CR 601.3b).
/// A program with no play permission pays one `Program::has_play_permits` test here and nothing else.
pub(in crate::control::cast) fn enters_for<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (slot, card, face): (u16, u16, u8),
    way: Way,
) -> Result<u8, StepError> {
    let prog = cx.env.derive.prog;
    if !prog.has_play_permits() {
        return Ok(0);
    }
    // Engine point (CR 601.3b, 614.1c): wrong, the rider of every passing permission is added.
    let all = gx_state::mutant::on("permit-riders-of-all");
    if way == Way::Own && !all {
        return Ok(0);
    }
    cx.pull(ViewId::Chars)?;
    let entry = entry_as(cx, seat, (slot, face));
    let creature = prog.face(card, face).types & ty::CREATURE != 0;
    let (mut plain, mut rider) = (false, 0u8);
    let _ = each_walk(
        prog,
        cx.g,
        &cx.d.view(),
        seat,
        |r| r.kind == kind::PLAY_FROM_TOP && r.n & permit::GRANT_HASTE == 0,
        |g, s| {
            if passes_face(prog, g, seat, (card, face), entry, s) {
                let bits = super::rider::permit_enters(each_turn::all_of(prog, s), creature)
                    & (enters::TAPPED
                        | enters::FINALITY
                        | enters::INTO_EXILE
                        | enters::CREATURE_PLUS);
                if all || has_rider(prog, s) {
                    rider |= bits;
                } else {
                    plain = true;
                }
            }
            ControlFlow::<()>::Continue(())
        },
    );
    Ok(if all || way == Way::Rider || !plain {
        rider
    } else {
        0
    })
}

/// Whether a `PLAY_FROM_TOP` rule of `seat`'s covers `(slot, card)`: one with no entering rider, one
/// with one, whether one that grants a keyword does, and whether one that lets the spell be cast as
/// though it had flash does.
fn top_match<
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
) -> (bool, bool, bool, bool) {
    let prog = cx.env.derive.prog;
    let entry = entry_as(cx, seat, (slot, 0));
    let (mut plain, mut ride, mut grants, mut flash) = (false, false, false, false);
    let _ = each_listed(
        cx,
        memo,
        seat,
        |r| r.kind == kind::PLAY_FROM_TOP,
        |g, s| {
            if passes(prog, g, seat, card, entry, s) {
                if s.n & permit::GRANT_HASTE != 0 {
                    grants = true;
                } else if has_rider(prog, s) {
                    ride = true;
                } else {
                    plain = true;
                }
                flash |= each_turn::flashes(prog, s);
            }
            if plain && ride && flash && grants {
                ControlFlow::Break(())
            } else {
                ControlFlow::Continue(())
            }
        },
    );
    (plain, ride, grants, flash)
}

/// Whether a static `PLAY_FROM_TOP` rule covers face `face` of `(slot, card)`, and whether any
/// matching rule grants flash (CR 702.162a, 601.3e).
fn converted_top_match<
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
) -> (bool, bool) {
    let prog = cx.env.derive.prog;
    let entry = entry_as(cx, seat, (slot, face));
    let (mut hit, mut flash) = (false, false);
    let _ = each_listed(
        cx,
        memo,
        seat,
        |r| r.kind == kind::PLAY_FROM_TOP && r.n & permit::GRANT_HASTE == 0,
        |g, s| {
            if passes_face(prog, g, seat, (card, face), entry, s) {
                hit = true;
                flash |= each_turn::flashes(prog, s);
                if flash {
                    return ControlFlow::Break(());
                }
            }
            ControlFlow::Continue(())
        },
    );
    (hit, flash)
}

/// Pushes the `TRANSFORMED` cast operands for `(slot, face)` across plain, limited, and per-type
/// graveyard allowances; `false` when the sink is full.
fn push_converted(
    sink: &mut Sink,
    (slot, face): (u16, u8),
    (plain, limited, open): (bool, bool, u8),
) -> bool {
    let one = |nibble: u8| {
        code(
            class::CAST,
            operand(slot, nibble, gx_state::event::emit::cast_as::TRANSFORMED),
        )
    };
    if plain && !sink.push(one(face)) {
        return false;
    }
    if limited && !sink.push(one(down::TURN_FACE)) {
        return false;
    }
    for i in 0..TYPES_OF.len() as u8 {
        if open & (1 << i) != 0 && !sink.push(one(down::TYPE_FACES + i)) {
            return false;
        }
    }
    true
}

/// The allowances by type that `seat` may use now for `face` of `(slot, card)` in its graveyard, in its own turn alone
/// ([`open_types_listed`]).
fn converted_open<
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
    at: (u16, u16, u8),
) -> u8 {
    if header_byte(cx.g, offset_of!(SeatHeader, active)) != seat {
        return 0;
    }
    let types = types_as(cx, seat, at);
    open_types_listed(cx, memo, seat, types)
}

/// Pushes the More Than Meets the Eye converted cast of `(slot, card)` for every static play
/// permission kind in `kinds` (`Kinds::TOP`, `Kinds::GRAVE_TYPE`, `Kinds::LIMITED`; `Kinds::FREE_HAND`
/// is an alternative cost and cannot combine under CR 118.9a) that covers its back face (CR 702.162a,
/// 601.3e); `false` when the sink is full.
#[cold]
#[inline(never)]
pub(super) fn converted<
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
    let z = cx.g.regions().slots.get(usize::from(slot)).map(|s| s.zone);
    let n = usize::from(seat);
    let face = super::disturb::FACE;

    let (top_hit, top_flash) = if z == Some(zone::library(n)) && kinds.has(Kinds::TOP) {
        converted_top_match(cx, memo, seat, (slot, card, face))
    } else {
        (false, false)
    };
    let open = if z == Some(zone::graveyard(n)) && kinds.has(Kinds::GRAVE_TYPE) {
        converted_open(cx, memo, seat, (slot, card, face))
    } else {
        0
    };
    let ((lim_hit, lim_flash, lim_counts), beside) = if kinds.has(Kinds::LIMITED) {
        each_turn::covers_face_listed(cx, memo, seat, (slot, card, face))
    } else {
        ((false, false, false), [None; _])
    };
    if !top_hit && open == 0 && !lim_hit && beside.iter().all(Option::is_none) {
        return true;
    }

    let ok =
        super::disturb::converted_castable_in_zone(cx, seat, (slot, card), (false, false), memo)
            .unwrap_or(false);
    let ok_flash = !ok
        && (top_flash || lim_flash)
        && super::disturb::converted_castable_in_zone(cx, seat, (slot, card), (false, true), memo)
            .unwrap_or(false);
    let top_ok = top_hit && (ok || top_flash && ok_flash);
    let lim_ok = lim_hit && (ok || lim_flash && ok_flash);
    // CR 118.9d: the cost that a rule has beside the spell's own is paid with the converted one. The code says that a
    // rule's cost is taken, also where the rule counts no use.
    let limited =
        lim_ok && lim_counts || each_turn::converted_beside(cx, seat, (slot, card), memo, &beside);
    push_converted(
        sink,
        (slot, face),
        (
            top_ok || lim_ok && !lim_counts,
            limited,
            if ok { open } else { 0 },
        ),
    )
}

/// The casts of the rules that are not once each turn ([`each_turn`]).
fn push<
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
    let prog = cx.env.derive.prog;
    let z = cx.g.regions().slots.get(usize::from(slot)).map(|s| s.zone);
    let n = usize::from(seat);
    if z == Some(zone::library(n))
        && kinds.has(Kinds::TOP | Kinds::LIMITED)
        && !down::push(cx, seat, (slot, card), sink, memo, kinds)
    {
        return false;
    }
    if z == Some(zone::library(n)) && kinds.has(Kinds::TOP) {
        let Some(spell) = prog.spell(card, 0) else {
            return true;
        };
        let (plain, ride, grants, flash) = top_match(cx, memo, seat, (slot, card));
        // The wrong engine offers the card whatever the filter says.
        let hit = plain || ride || gx_state::mutant::on("permit-top-ignores-filter");
        if !(hit || grants) {
            return true;
        }
        // The printed hybrid and Phyrexian symbols are paid as the cost's own (CR 107.4e).
        let own = !gx_state::mutant::on("permit-top-skips-flex");
        let ok = castable(cx, seat, (slot, card, 0), &spell, memo, own);
        // CR 601.3e: a rule with flash opens the time of its own cast alone.
        let hit =
            hit && (ok || flash && castable(cx, seat, (slot, card, 0), &quick(spell), memo, own));
        // CR 601.3b: when both a permission with an entering rider and one without pass, the ways are
        // offered apart: `top` uses the one without, `RIDER` the one with.
        let apart = plain && ride && hit;
        // CR 611.2c: a rule that grants a keyword is cast in its own mode.
        return (!hit || sink.push(code(class::CAST, operand(slot, 0, TOP))))
            && (!(ok && grants) || sink.push(code(class::CAST, operand(slot, grant::FACE, TOP))))
            && (!apart || sink.push(code(class::CAST, operand(slot, 0, RIDER))));
    }
    if z == Some(zone::hand(n)) && kinds.has(Kinds::FREE_HAND) {
        let Some(mut spell) = prog.spell(card, 0) else {
            return true;
        };
        let entry = entry_as(cx, seat, (slot, 0));
        let hit = each_listed(
            cx,
            memo,
            seat,
            |r| r.kind == kind::CAST_FROM_HAND_FREE,
            |g, s| {
                if passes(prog, g, seat, card, entry, s) {
                    ControlFlow::Break(())
                } else {
                    ControlFlow::Continue(())
                }
            },
        );
        if !hit.is_break() {
            return true;
        }
        spell.cost = unpaid(spell.cost);
        let ok = castable(cx, seat, (slot, card, 0), &spell, memo, false);
        return !ok || sink.push(code(class::CAST, operand(slot, 0, FREE_HAND)));
    }
    if z == Some(zone::graveyard(n)) && kinds.has(Kinds::GRAVE_TYPE) {
        // CR 601.3: during each of the seat's own turns.
        if header_byte(cx.g, offset_of!(SeatHeader, active)) != seat {
            return true;
        }
        let Some(spell) = prog.spell(card, 0) else {
            return true;
        };
        let types = types_as(cx, seat, (slot, card, 0));
        let open = open_types_listed(cx, memo, seat, types);
        if open == 0 || !castable(cx, seat, (slot, card, 0), &spell, memo, true) {
            return true;
        }
        // CR 205.2a: one operand per type the caster may choose.
        for i in 0..TYPES_OF.len() as u8 {
            if open & (1 << i) != 0 && !sink.push(code(class::CAST, operand(slot, i, GRAVE_TYPE))) {
                return false;
            }
        }
    }
    true
}

/// `spell` cast as though it had flash (CR 601.3e, 702.8a).
fn quick(mut spell: gx_prog::spell::Spell<'_>) -> gx_prog::spell::Spell<'_> {
    spell.timing = gx_prog::spell::Timing::Instant;
    spell
}

/// Whether the card may be cast now as the face `at` names by the permission, the printed cast's
/// tests with `spell`'s cost (CR 601.2f, 601.2g, 601.3): `own` when the permission leaves the cost to the card
/// ([`own_ways`]).
fn castable<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    const MODS: bool,
    const FLEX: bool,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (slot, card, face): (u16, u16, u8),
    spell: &gx_prog::spell::Spell<'_>,
    memo: &mut Listing<MODS, FLEX>,
    own: bool,
) -> bool {
    let printed = cx.env.derive.prog.face(card, face);
    if printed.types & super::super::UNCASTABLE != 0 {
        return false;
    }
    if own {
        return own_ways(cx, seat, (slot, card, face), spell, memo);
    }
    printed_testable(cx, seat, (slot, card), spell, memo, false, face).unwrap_or(false)
}

/// What a cast operand's face nibble and mode make of its frame: the face the
/// spell is cast as, the allowance type it spends (one more than its index in
/// [`TYPES_OF`], 0 for none) and the frame's first flags (CR 118.9: a free
/// cast pays no mana cost). A mode that is no play permission's keeps the
/// operand's face and flags nothing.
const fn begin(face: u8, cast_as: u8) -> (u8, u8, u8, u8) {
    // CR 118.9, 601.3: a once-each-turn rule's cast.
    if let Some(l) = each_turn::begin(face, cast_as) {
        return l;
    }
    // CR 708.4: a face-down cast from the graveyard names the rule it uses.
    if let Some(l) = down::begin(face, cast_as) {
        return l;
    }
    // CR 702.162a: a converted cast using a limited or per-type graveyard permission names what it burns.
    if cast_as == gx_state::event::emit::cast_as::TRANSFORMED {
        if face == down::TURN_FACE {
            return (
                super::disturb::FACE,
                each_turn::BURN | each_turn::CONVERTED_MARK,
                0,
                cast_as,
            );
        }
        if face >= down::TYPE_FACES && face <= down::TYPE_LAST {
            return (
                super::disturb::FACE,
                face - down::TYPE_FACES + 1,
                0,
                cast_as,
            );
        }
    }
    match cast_as {
        GRAVE_TYPE => (0, face.saturating_add(1), 0, cast_as),
        FREE_HAND => (face, 0, super::super::flag::FREE, cast_as),
        // CR 611.2c: the top cast of a permission that grants a keyword.
        TOP if face == grant::FACE => (0, grant::GIVES, 0, cast_as),
        _ => (face, 0, 0, cast_as),
    }
}

/// Whether `face`, the face nibble of a cast in mode `TRANSFORMED`, is a static
/// rule's converted cast: the once-each-turn allowance ([`down::TURN_FACE`]) or
/// the allowance of a permanent type ([`down::TYPE_FACES`] to [`down::TYPE_LAST`]).
/// The plain converted cast ([`super::disturb::FACE`]) is a permission row's too
/// when a mark names the card, so it is not decided here (CR 601.3).
pub(in crate::control) fn converted_rule_face(face: u8) -> bool {
    face == down::TURN_FACE || (down::TYPE_FACES..=down::TYPE_LAST).contains(&face)
}

/// Spends the allowance of the type `burn` names (`begin`'s second value) for
/// `seat`'s cast just opened (CR 601.3, 205.2a): the first permanent of the
/// seat with the permission and the type unspent takes the mark. A cast that
/// is reversed rolls it back with its undo mark.
pub(in crate::control::cast) fn burn<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    obj: ObjRef,
    burn: u8,
) -> Result<(), StepError> {
    let burn = down::spends(cx, obj, burn);
    if burn & 0x80 != 0 {
        return each_turn::burn(cx, seat, obj, burn);
    }
    let Some(i) = burn.checked_sub(1) else {
        return Ok(());
    };
    let prog = cx.env.derive.prog;
    // The wrong engine never records the allowance it spends.
    if !prog.has_play_permits() || gx_state::mutant::on("permit-grave-type-unspent") {
        return Ok(());
    }
    cx.pull(ViewId::Chars)?;
    let ControlFlow::Break((obj, value)) = each_walk(
        prog,
        cx.g,
        &cx.d.view(),
        seat,
        |r| r.kind == kind::PLAY_FROM_GRAVE_PER_TYPE,
        |g, s| {
            let v = spent_of(g, s.obj);
            if v & (1 << i) == 0 {
                ControlFlow::Break((s.obj, v | (1 << i)))
            } else {
                ControlFlow::Continue(())
            }
        },
    ) else {
        return Ok(());
    };
    let b = cx.batch()?;
    let ev = Event::new(K::LinkSet, b)
        .with_a(obj.to_u32())
        .with_b(u32::from(TYPES) | (u32::from(value) << 16));
    cx.emit_with(&ev, &[])?;
    Ok(())
}

mod down;
pub(super) use down::{for_cost as down_for_cost, yard as face_down};
pub(in crate::control::cast) mod faces;
pub(in crate::control::cast) mod grant;
pub(crate) use grant::live_source;
mod lands;
pub(in crate::control) use lands::{land_ok, lands, spend_land, uses};
mod look;
pub(in crate::control) use look::{look, look_between};
mod any_type;
pub(in crate::control::cast) mod cost;
pub(in crate::control::cast) mod each_turn;
pub(in crate::control) use any_type::sources as spend_sources;
pub(in crate::control::cast) use any_type::{how, let_by_effect, listed, on_stack};

#[cfg(test)]
mod tests;
