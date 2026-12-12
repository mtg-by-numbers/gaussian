//! `gx-core::control::cast::origin::top_permit`: the static play permissions of
//! a seat (CR 601.3, 118.9, 305.2, 205.2a, 609.4b): cast spells from the top
//! of the library ([`TOP`]), cast spells from the hand without paying their
//! mana costs ([`FREE_HAND`]) and, each turn, play a land and cast one
//! permanent spell of each permanent type from the graveyard
//! ([`GRAVE_TYPE`]). A once-each-turn rule (`kind::PLAY_LIMITED`, module
//! `each_turn`) casts one spell each turn from any of the three zones.
//!
//! Each is a player rule (`gx_prog::player_rule::kind`) of a permanent the
//! seat controls, found by one walk of the battlefield ([`Permits::of`]); a
//! program with none (`Program::has_play_permits` false) pays that one flag
//! test per listing and nothing else.
//!
//! **The listing** adds a cast operand per offer: the library's top card with
//! mode [`TOP`] when a rule's filter passes its printed face, a hand card
//! with mode [`FREE_HAND`] when a free rule's filter does (a cast of its
//! printed cost stays offered beside it), and a graveyard permanent card with
//! mode [`GRAVE_TYPE`], one operand per permanent type of the card whose
//! allowance this turn is unspent, the type in the operand's face nibble
//! (CR 205.2a: a card with several types is cast as one of them, the
//! caster's choice). Each shares the printed cast's tests with the cost the
//! permission names ([`super::printed_testable`]): the priced total is the
//! card's own cost, with every coloured pip made generic for mana of any type
//! (CR 609.4b), or nothing (CR 118.9; an additional cost still applies).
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

use gx_prog::player_rule::{PlayerRule, kind, limited, permit};
use gx_prog::spell::{GENERIC, Pips};
use gx_prog::subtype_kinds::ty;
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::store::d13_multiplayer::SeatHeader;
use gx_state::zone::{self, status};
use gx_view::chars::{self, ch_flag};
use gx_view::derive::{Buffer, Program, View, ViewId};

use super::super::{Listing, SlotWalk, header_byte, operand};
use super::{FREE_HAND, GRAVE_TYPE, TOP, TOP_GRANT, printed_testable};
use crate::control::{Ctx, GameStore, StepError};
use crate::cost::WidePips;
use crate::legal::{Sink, class, code};
use crate::marks::{link::PERMIT_TYPES as TYPES, used_rows};

/// Most permission sources one listing keeps.
const MAX: usize = 8;

/// The permanent card types a spell may be cast as, in the order of the
/// per-turn allowance's bits and the operand's face nibble.
const TYPES_OF: [u16; 5] = [
    ty::ARTIFACT,
    ty::BATTLE,
    ty::CREATURE,
    ty::ENCHANTMENT,
    ty::PLANESWALKER,
];

/// A permanent that grants one permission: its object, and its rule by place
/// in the program (the `idx`th player rule of `(card, face)`), with the
/// rule's kind and count kept beside it for the walks that test only those.
/// A copy of the rule would carry its whole filter, so [`Permits::NONE`] would
/// be kilobytes zeroed at every listing.
#[derive(Clone, Copy)]
struct Src {
    obj: ObjRef,
    seat: u8,
    kind: u8,
    n: u8,
    face: u8,
    idx: u8,
    card: u16,
}

impl Src {
    const NONE: Src = Src {
        obj: ObjRef::NONE,
        seat: 0,
        kind: kind::NONE,
        n: 0,
        face: 0,
        idx: 0,
        card: 0,
    };

    /// The rule this permission grants, read from the program that listed
    /// it (a rule the program no longer has grants nothing).
    fn rule<'p>(&self, prog: &'p dyn Program) -> &'p PlayerRule {
        prog.player_rules(self.card, self.face)
            .get(usize::from(self.idx))
            .unwrap_or(&PlayerRule::NONE)
    }
}

/// The play permissions `seat` has now, one per rule of its permanents
/// (CR 601.3, 604.1).
pub(super) struct Permits {
    n: usize,
    src: [Src; MAX],
}

impl Permits {
    const NONE: Permits = Permits {
        n: 0,
        src: [Src::NONE; MAX],
    };

    /// The permissions of `seat`: one walk of the battlefield over phased-in
    /// permanents it controls that have not lost all abilities (CR 613.1f,
    /// 702.26b), as `control::player_rules` reads them.
    fn of<G: EmitStore + ?Sized>(
        prog: &dyn Program,
        g: &mut G,
        v: &View<'_>,
        who: Option<u8>,
    ) -> Permits {
        let mut out = Permits::NONE;
        let copies = chars::copies(v.ce_orders);
        let r = g.regions();
        for &si in zone::segment(r.order, r.zones, r.index, zone::battlefield(r.n)) {
            let Some(s) = r.slots.get(usize::from(si)) else {
                break;
            };
            if s.status & status::PHASED_OUT != 0 {
                continue;
            }
            let Some((card, face)) = chars::ability_face(prog, copies, s, v.chars, usize::from(si))
            else {
                continue;
            };
            let list = prog.player_rules(card, face);
            if !list.iter().any(|x| kind::is_permit(x.kind)) {
                continue;
            }
            let Some(e) = chars::get(v, usize::from(si)) else {
                continue;
            };
            let seat = e.controller();
            if e.flags & ch_flag::LOST_ALL != 0 || who.is_some_and(|w| w != seat) {
                continue;
            }
            let obj = ObjRef {
                slot: si,
                incarnation: s.incarnation,
            };
            out.add(obj, seat, (card, face), list);
        }
        out
    }

    /// Keeps each permission among `list`, the player rules of `(card, face)`
    /// on the permanent `obj`, by its place in the list; past [`MAX`]
    /// sources the rest are dropped.
    fn add(&mut self, obj: ObjRef, seat: u8, (card, face): (u16, u8), list: &[PlayerRule]) {
        for (i, rule) in list.iter().enumerate() {
            if kind::is_permit(rule.kind) {
                self.push(obj, seat, (card, face), i, rule);
            }
        }
    }

    /// Keeps the permission `rule`, the `i`th player rule of `(card, face)`.
    fn push(&mut self, obj: ObjRef, seat: u8, at: (u16, u8), i: usize, rule: &PlayerRule) {
        let (Ok(idx), Some(src)) = (u8::try_from(i), self.src.get_mut(self.n)) else {
            return;
        };
        *src = Src {
            obj,
            seat,
            kind: rule.kind,
            n: rule.n,
            face: at.1,
            idx,
            card: at.0,
        };
        self.n += 1;
    }

    /// The permissions of kind `k`.
    fn of_kind(&self, k: u8) -> impl Iterator<Item = &Src> {
        self.src.iter().take(self.n).filter(move |s| s.kind == k)
    }

    fn any(&self, k: u8) -> bool {
        self.of_kind(k).next().is_some()
    }
}

/// The permissions of `seat` a listing reads: from the player rules it holds
/// (`Listing::sources`), or [`gather`]ed when those are more than it keeps. A
/// program with play permissions (`Program::has_play_permits`) says that it has
/// player rules too (`Program::has_player_rules`): they are some of them.
fn listed<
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
) -> Result<Permits, StepError> {
    let prog = cx.env.derive.prog;
    if !prog.has_play_permits() {
        return Ok(Permits::NONE);
    }
    let Some(rules) = memo.sources(cx, seat)?.rules(prog) else {
        return gather(cx, seat);
    };
    let mut out = Permits::NONE;
    let slots = cx.g.regions().slots;
    for (s, i, rule) in rules.filter(|(_, _, r)| kind::is_permit(r.kind)) {
        let obj = ObjRef {
            slot: s.slot,
            incarnation: slots.get(usize::from(s.slot)).map_or(0, |x| x.incarnation),
        };
        out.push(obj, seat, (s.card, s.face), i, rule);
    }
    Ok(out)
}

/// The permissions `seat` has now: none, with no walk, for a program with no
/// play permission.
fn gather<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
) -> Result<Permits, StepError> {
    let prog = cx.env.derive.prog;
    if !prog.has_play_permits() {
        return Ok(Permits::NONE);
    }
    cx.pull(ViewId::Chars)?;
    Ok(Permits::of(prog, cx.g, &cx.d.view(), Some(seat)))
}

/// Whether `card` (and its derived CDA entry `entry`, when known) passes
/// `src`'s permission filter as `seat`'s spell (CR 601.3, 607.2, 702.73a).
fn passes<G: EmitStore + ?Sized>(
    prog: &dyn Program,
    g: &mut G,
    seat: u8,
    card: u16,
    entry: Option<gx_state::store::d06_layers::ChEntry>,
    src: &Src,
) -> bool {
    let rule = src.rule(prog);
    let mut cand =
        super::super::costmods::filter_candidate(prog, seat, (card, 0), entry, &rule.filter);
    let mut fx = gx_prog::filter::FilterCx {
        controller: seat,
        ..gx_prog::filter::FilterCx::default()
    };
    if rule.filter.reads_chosen() {
        let r = g.regions();
        let chosen = crate::chosen::marks_in(r.links, r.links_free, src.obj.to_u32());
        crate::chosen::set_cx(&mut fx, chosen);
        if fx.chosen_type != 0 && !prog.is_creature_subtype(fx.chosen_type) {
            for cell in &mut cand.subtypes {
                if *cell == gx_prog::filter::ALL_CREATURE_SUBTYPE {
                    *cell = 0;
                }
            }
        }
    }
    gx_prog::filter::test(&rule.filter, &cand, &fx)
}

fn any_mana_off() -> bool {
    gx_state::mutant::on("permit-any-mana-ignored")
}

/// `cost` with every coloured and colourless pip made generic (CR 609.4b: mana
/// of any type pays any of them); snow pips stay, they ask for a snow source.
pub(in crate::control::cast) fn generic(cost: Pips) -> Pips {
    if any_mana_off() {
        return cost;
    }
    let mut out = cost;
    let mut sum = 0u8;
    for (i, p) in out.iter_mut().enumerate() {
        if i != gx_prog::spell::SNOW && i != GENERIC {
            sum = sum.saturating_add(core::mem::take(p));
        }
    }
    if let Some(g) = out.get_mut(GENERIC) {
        *g = g.saturating_add(sum);
    }
    out
}

/// [`generic`] over a 16-bit generic pip count (CR 609.4b, 107.3a).
pub(in crate::control::cast) fn generic_wide(mut cost: WidePips) -> WidePips {
    if !any_mana_off() {
        for p in cost.typed.iter_mut().take(gx_prog::spell::SNOW) {
            cost.generic = cost.generic.saturating_add(u16::from(core::mem::take(p)));
        }
    }
    cost
}

/// What a listing offers: the slots with a play permission and the
/// permissions behind them.
pub(super) struct Offers {
    pub(super) walk: SlotWalk,
    permits: Permits,
}

/// The slots `seat` may cast from by a static play permission, ascending, and
/// the permissions behind them (an empty walk when there is none).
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
) -> Offers {
    let mut walk = SlotWalk::empty();
    let permits = listed(cx, memo, seat).unwrap_or(Permits::NONE);
    if permits.n == 0 {
        return Offers { walk, permits };
    }
    let r = cx.g.regions();
    let slots = |z: u8| zone::segment(r.order, r.zones, r.index, z);
    let prog = cx.env.derive.prog;
    // CR 601.3: the top card of the library.
    if permits.any(kind::PLAY_FROM_TOP)
        && let Some(&s) = slots(zone::library(usize::from(seat))).first()
    {
        walk.insert(s);
    }
    // CR 118.9: every card of the hand.
    if permits.any(kind::CAST_FROM_HAND_FREE) {
        for &s in slots(zone::hand(usize::from(seat))) {
            walk.insert(s);
        }
    }
    // CR 601.3: a permanent card of the graveyard on the seat's own turn.
    if permits.any(kind::PLAY_FROM_GRAVE_PER_TYPE) {
        for &s in slots(zone::graveyard(usize::from(seat))) {
            let spell = r.slots.get(usize::from(s)).is_some_and(|x| {
                x.status & (status::TOKEN | status::COPY) == 0
                    && prog.face(x.card, 0).types & TYPES_OF.iter().fold(0, |a, t| a | t) != 0
            });
            if spell {
                walk.insert(s);
            }
        }
    }
    // CR 601.3, 118.9: the zones a once-each-turn rule casts from.
    for s in permits.of_kind(kind::PLAY_LIMITED) {
        let (z, own) = match s.n & limited::ZONE {
            limited::TOP => (zone::library(usize::from(seat)), false),
            limited::HAND => (zone::hand(usize::from(seat)), true),
            _ => (zone::graveyard(usize::from(seat)), true),
        };
        let all = slots(z);
        for &si in if own {
            all
        } else {
            all.get(..1).unwrap_or(all)
        } {
            let spell = r
                .slots
                .get(usize::from(si))
                .is_some_and(|x| x.status & (status::TOKEN | status::COPY) == 0);
            if spell {
                walk.insert(si);
            }
        }
    }
    Offers { walk, permits }
}

/// The types of the card `(card)` that `seat` may use by an unspent
/// allowance now, as bits of [`TYPES_OF`]'s indices.
fn open_types(prog: &dyn Program, card: u16, used: &[(ObjRef, u16)], p: &Permits) -> u8 {
    let types = prog.face(card, 0).types;
    let mut out = 0u8;
    for src in p.of_kind(kind::PLAY_FROM_GRAVE_PER_TYPE) {
        let spent = used
            .iter()
            .find(|(o, _)| *o == src.obj)
            .map_or(0, |&(_, v)| v);
        for (i, t) in TYPES_OF.iter().enumerate() {
            if types & t != 0 && spent & (1 << i) == 0 {
                out |= 1 << i;
            }
        }
    }
    out
}

/// The per-turn allowance rows of the permanents in `p`: the types each has
/// spent this turn (CR 601.3).
fn spent<G: EmitStore + ?Sized>(g: &mut G, p: &Permits) -> [(ObjRef, u16); MAX] {
    let mut out = [(ObjRef::NONE, 0u16); MAX];
    for (o, s) in out.iter_mut().zip(p.src.iter().take(p.n)) {
        o.0 = s.obj;
    }
    let r = g.regions();
    for i in used_rows(r.links_free, r.links.len()) {
        let Some(rec) = r.links.get(i) else { continue };
        if rec.link != TYPES {
            continue;
        }
        for o in out.iter_mut().filter(|o| o.0.to_u32() == rec.owner) {
            o.1 = rec.value;
        }
    }
    out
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
    offers: &Offers,
) -> bool {
    push(cx, seat, at, sink, memo, offers) && each_turn::push(cx, seat, at, sink, memo, offers)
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
    offers: &Offers,
) -> bool {
    let prog = cx.env.derive.prog;
    let p = &offers.permits;
    let z = cx.g.regions().slots.get(usize::from(slot)).map(|s| s.zone);
    let n = usize::from(seat);
    if z == Some(zone::library(n)) {
        let Some(mut spell) = prog.spell(card, 0) else {
            return true;
        };
        let entry = chars::get(&cx.d.view(), usize::from(slot));
        let rules = p
            .of_kind(kind::PLAY_FROM_TOP)
            .filter(|s| passes(prog, cx.g, seat, card, entry, s));
        let mut any = false;
        let (mut hit, mut grants) = (false, false);
        for s in rules {
            hit |= s.n & permit::GRANT_HASTE == 0;
            grants |= s.n & permit::GRANT_HASTE != 0;
            any |= s.n & permit::ANY_MANA != 0;
        }
        // The wrong engine offers the card whatever the filter says.
        let hit = hit || gx_state::mutant::on("permit-top-ignores-filter");
        if !(hit || grants) || prog.face(card, 0).no_cost {
            return true;
        }
        if any {
            spell.cost = generic(spell.cost);
        }
        // The printed hybrid and Phyrexian symbols are paid as the cost's own,
        // with mana of any type when the rule says so (CR 609.4b, 107.4e).
        let printed_cost = !(any && gx_state::mutant::on("permit-top-skips-flex"));
        let ok = castable(cx, seat, (slot, card), &spell, memo, printed_cost);
        // CR 611.2c: a rule that grants a keyword is cast in its own mode.
        return !ok
            || (!hit || sink.push(code(class::CAST, operand(slot, 0, TOP))))
                && (!grants || sink.push(code(class::CAST, operand(slot, grant::FACE, TOP))));
    }
    if z == Some(zone::hand(n)) {
        let Some(mut spell) = prog.spell(card, 0) else {
            return true;
        };
        let entry = chars::get(&cx.d.view(), usize::from(slot));
        if !p
            .of_kind(kind::CAST_FROM_HAND_FREE)
            .any(|s| passes(prog, cx.g, seat, card, entry, s))
        {
            return true;
        }
        // CR 118.9: no mana cost is paid; additional costs still apply.
        if !gx_state::mutant::on("permit-free-keeps-cost") {
            spell.cost = [0; 8];
        }
        let ok = castable(cx, seat, (slot, card), &spell, memo, false);
        return !ok || sink.push(code(class::CAST, operand(slot, 0, FREE_HAND)));
    }
    if z == Some(zone::graveyard(n)) {
        // CR 601.3: during each of the seat's own turns.
        if header_byte(cx.g, offset_of!(SeatHeader, active)) != seat {
            return true;
        }
        let Some(spell) = prog.spell(card, 0) else {
            return true;
        };
        if prog.face(card, 0).no_cost {
            return true;
        }
        let used = spent(cx.g, p);
        let open = open_types(prog, card, &used, p);
        if open == 0 || !castable(cx, seat, (slot, card), &spell, memo, true) {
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

/// Whether the card may be cast now by the permission, the printed cast's
/// tests with `spell`'s cost (CR 601.2f, 601.2g, 601.3).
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
    at: (u16, u16),
    spell: &gx_prog::spell::Spell<'_>,
    memo: &mut Listing<MODS, FLEX>,
    printed_cost: bool,
) -> bool {
    let printed = cx.env.derive.prog.face(at.1, 0);
    if printed.types & super::super::UNCASTABLE != 0 {
        return false;
    }
    printed_testable(cx, seat, at, spell, memo, printed_cost, 0).unwrap_or(false)
}

/// What a cast operand's face nibble and mode make of its frame: the face the
/// spell is cast as, the allowance type it spends (one more than its index in
/// [`TYPES_OF`], 0 for none) and the frame's first flags (CR 118.9: a free
/// cast pays no mana cost). A mode that is no play permission's keeps the
/// operand's face and flags nothing.
pub(in crate::control::cast) const fn begin(face: u8, cast_as: u8) -> (u8, u8, u8, u8) {
    // CR 118.9, 601.3: a once-each-turn rule's cast.
    if let Some(l) = each_turn::begin(face, cast_as) {
        return l;
    }
    match cast_as {
        GRAVE_TYPE => (0, face.saturating_add(1), 0, cast_as),
        FREE_HAND => (face, 0, super::super::flag::FREE, cast_as),
        // CR 611.2c: the top cast of a permission that grants a keyword is
        // cast as the printed face, in its own mode.
        TOP if face == grant::FACE => (0, 0, 0, TOP_GRANT),
        _ => (face, 0, 0, cast_as),
    }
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
    if burn & 0x80 != 0 {
        return each_turn::burn(cx, seat, obj, burn);
    }
    let Some(i) = burn.checked_sub(1) else {
        return Ok(());
    };
    // The wrong engine never records the allowance it spends.
    if gx_state::mutant::on("permit-grave-type-unspent") {
        return Ok(());
    }
    let p = gather(cx, seat)?;
    let used = spent(cx.g, &p);
    let Some((obj, value)) = p.of_kind(kind::PLAY_FROM_GRAVE_PER_TYPE).find_map(|s| {
        let v = used
            .iter()
            .find(|(o, _)| *o == s.obj)
            .map_or(0, |&(_, v)| v);
        (v & (1 << i) == 0).then_some((s.obj, v | (1 << i)))
    }) else {
        return Ok(());
    };
    let b = cx.batch()?;
    let ev = Event::new(K::LinkSet, b)
        .with_a(obj.to_u32())
        .with_b(u32::from(TYPES) | (u32::from(value) << 16));
    cx.emit_with(&ev, &[])?;
    Ok(())
}

/// The total a cast locks when a rule lets mana of any type pay (CR 609.4b): a
/// `SPEND_ANY_TYPE` rule over the spell, or the any-type bit of the top
/// permission of a `TOP` cast. `t` with every coloured pip made generic; `t`
/// itself for any other cast.
pub(in crate::control::cast) fn any_mana<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: ObjRef,
    t: crate::cost::WidePips,
) -> Result<crate::cost::WidePips, StepError> {
    let Some((card, caster)) =
        cx.g.regions()
            .slots
            .get(usize::from(o.slot))
            .map(|s| (s.card, s.controller()))
    else {
        return Ok(t);
    };
    let any = spends_any(cx, caster, card)? || super::exile_permit::paid_any(cx.g, o.slot);
    Ok(if any { generic_wide(t) } else { t })
}

/// Whether `seat` may spend mana of any type on the spell `card` (CR 609.4b):
/// a `SPEND_ANY_TYPE` rule over it, or the any-type bit of a top permission
/// over it, from any zone: the front lowers a permanent's one static that both
/// lets creature spells be cast from the top and lets mana of any type pay for
/// creature spells to that permission, and the second half is not limited to
/// the top card.
pub(in crate::control::cast) fn spends_any<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    card: u16,
) -> Result<bool, StepError> {
    let p = gather(cx, seat)?;
    Ok(any_type(cx.env.derive.prog, cx.g, seat, card, &p))
}

/// [`spends_any`] under the permissions `p`.
fn any_type<G: EmitStore + ?Sized>(
    prog: &dyn Program,
    g: &mut G,
    seat: u8,
    card: u16,
    p: &Permits,
) -> bool {
    p.of_kind(kind::SPEND_ANY_TYPE)
        .any(|s| passes(prog, g, seat, card, None, s))
        || p.of_kind(kind::PLAY_FROM_TOP)
            .any(|s| s.n & permit::ANY_MANA != 0 && passes(prog, g, seat, card, None, s))
}

/// `spell` priced as the printed listing tests it: with every coloured pip
/// made generic when `seat` may spend mana of any type on `card` (CR 609.4b),
/// else `None`. One flag read for a program with no play permission.
pub(in crate::control::cast) fn listed_any<
    'a,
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
    card: u16,
    spell: &gx_prog::spell::Spell<'a>,
) -> Result<Option<gx_prog::spell::Spell<'a>>, StepError> {
    if !cx.env.derive.prog.has_play_permits() || !listed_spends_any(cx, memo, seat, card)? {
        return Ok(None);
    }
    let mut out = *spell;
    out.cost = generic(out.cost);
    Ok(Some(out))
}

/// [`spends_any`] under the permissions the listing holds. Out of line, so the
/// listing of a program with no play permission keeps no room for them.
#[inline(never)]
fn listed_spends_any<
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
    card: u16,
) -> Result<bool, StepError> {
    let p = listed(cx, memo, seat)?;
    Ok(any_type(cx.env.derive.prog, cx.g, seat, card, &p))
}

mod grant;
pub(in crate::control) use grant::entering;
mod lands;
pub(in crate::control) use lands::{land_ok, lands};
mod look;
pub(in crate::control) use look::look;
mod each_turn;

#[cfg(test)]
mod tests;
