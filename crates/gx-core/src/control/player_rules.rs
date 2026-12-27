//! `gx-core::control::player_rules`: the player rules of a seat that are
//! active on the battlefield, or on an emblem (CR 402.2, 305.2, 601.3e, 702.11c, 114.4).
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md) ("Player rules").
//!
//! [`active`] walks the battlefield and the command zone's emblems once when `Program::has_player_rules()` is
//! true (one program flag when false), keeping phased-in permanents the seat
//! controls that have not lost all abilities (CR 613.1f, 702.26b), read
//! through `chars::ability_face` and the layer-2 controller. It yields the
//! rules of one kind as they stand at that moment: the readers (the maximum
//! hand size, the land limit, cast timing and player hexproof) each take one
//! walk instead of scanning the battlefield again. A legal listing asks about
//! many cards and writes nothing between them: it keeps one [`Sources`], the
//! permanents whose rules are active, and each reader filters that.

use gx_prog::filter::FilterCx;
use gx_prog::player_rule::{self, PlayerRule};
use gx_state::event::EmitStore;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::store::d06_layers::CeRecord;
use gx_state::zone::{self, status};
use gx_view::ce::part::{GrantedStatic, layer};
use gx_view::chars::{self, ch_flag};
use gx_view::derive::{Buffer, Program, View, ViewId};

use super::{Ctx, GameStore, StepError};

/// Most active player-rule records collected from one battlefield.
const MAX_ACTIVE: usize = 32;

/// Most permanents [`Sources`] holds; a seat with more is walked for each
/// question. Small, since every listing fills and copies the rows.
const MAX_SOURCES: usize = 16;

/// Sentinel face value marking `card` as a granted-static routine id
/// (`Program::granted_static`; CR 113.10, 613.1f).
pub(in crate::control) const GRANTED_FACE: u8 = u8::MAX;

/// The player-rule slice of `(card, face)`, dispatching granted statics via
/// [`GRANTED_FACE`].
#[inline]
pub(in crate::control) fn rules_of(prog: &dyn Program, card: u16, face: u8) -> &[PlayerRule] {
    if face == GRANTED_FACE {
        prog.granted_static(card).map_or(&[], |g| g.player_rules)
    } else {
        prog.player_rules(card, face)
    }
}

/// Where one active rule sits: `rules_of(prog, card, face)[idx]`. The
/// rule itself is read back from the program, so a row costs three bytes.
#[derive(Clone, Copy, Default)]
struct Hit {
    card: u16,
    face: u8,
    idx: u8,
}

/// The active rules of one kind, in battlefield order (`active`).
pub struct Active<'a> {
    prog: &'a dyn Program,
    rows: [Hit; MAX_ACTIVE],
    n: usize,
    i: usize,
}

impl Iterator for Active<'_> {
    type Item = PlayerRule;

    fn next(&mut self) -> Option<PlayerRule> {
        while let (true, Some(&h)) = (self.i < self.n, self.rows.get(self.i)) {
            self.i += 1;
            if let Some(r) = rules_of(self.prog, h.card, h.face).get(usize::from(h.idx)) {
                return Some(*r);
            }
        }
        None
    }
}

/// The rules of `kind` that `seat` has now (CR 402.2, 305.2, 601.3e,
/// 702.11c): one battlefield walk, nothing at all when the program has no
/// player rule.
pub fn active<'c, J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &'c mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    kind: u8,
) -> Result<Active<'c>, StepError> {
    let prog = cx.env.derive.prog;
    if !prog.has_player_rules() {
        return Ok(empty(prog));
    }
    cx.pull(ViewId::Chars)?;
    Ok(collect(prog, cx.g, &cx.d.view(), seat, kind))
}

/// The same walk from an already pulled `chars` view and a store: a
/// resolution reads a rule through [`crate::exec`], where no [`Ctx`] is in
/// scope. Only a program with a player rule reaches the walk.
pub(crate) fn collect<'a, G: EmitStore + ?Sized>(
    prog: &'a dyn Program,
    g: &mut G,
    v: &View<'_>,
    seat: u8,
    kind: u8,
) -> Active<'a> {
    let mut out = empty(prog);
    if !prog.has_player_rules() {
        return out;
    }
    walk(prog, g, v, seat, |_, (card, face), list| {
        for (idx, rule) in list.iter().enumerate() {
            if rule.kind != kind {
                continue;
            }
            let Some(slot) = out.rows.get_mut(out.n) else {
                break;
            };
            *slot = Hit {
                card,
                face,
                idx: idx as u8,
            };
            out.n += 1;
        }
    });
    out
}

/// Calls `each` for every effect that gives `seat` a rule ([`seat_statics`]), then for every
/// permanent and then every emblem (CR 114.4) whose player rules `seat` has now, in zone order,
/// with its slot, the card and face whose rules count and their list (never empty): phased in, the seat the layer-2
/// controller, its abilities not all lost (CR 613.1f, 702.26b).
pub(in crate::control) fn walk<G: EmitStore + ?Sized>(
    prog: &dyn Program,
    g: &mut G,
    v: &View<'_>,
    seat: u8,
    mut each: impl FnMut(u16, (u16, u8), &[PlayerRule]),
) {
    let r = g.regions();
    let field = zone::segment(r.order, r.zones, r.index, zone::battlefield(r.n));
    let command = zone::segment(r.order, r.zones, r.index, zone::command(r.n));
    if can_give(prog) {
        seat_statics(prog, (r.ce, r.ce_free), seat)
            .filter(|(_, _, g)| !g.player_rules.is_empty())
            .for_each(|(slot, routine, g)| each(slot, (routine, GRANTED_FACE), g.player_rules));
    }
    if field.is_empty() && command.is_empty() {
        return;
    }
    let copies = chars::copies(v.ce_orders);
    let has_grants = given(prog, v);
    let mask = (!copies && !has_grants)
        .then(|| prog.card_masks().map(|m| m.player_rules))
        .flatten();
    for &si in field.iter().chain(command) {
        let Some(s) = r.slots.get(usize::from(si)) else {
            break;
        };
        // An emblem's or a conspiracy's abilities work in the command zone; a commander's there do not.
        if s.status & status::PHASED_OUT != 0
            || mask.is_some_and(|b| !gx_view::ce::part::CardMasks::has(b, s.card))
            || !(s.zone == zone::battlefield(r.n) || gx_view::emblem::commands(s, prog, r.n))
        {
            continue;
        }
        let idx = usize::from(si);
        if chars::controller_at(v, idx) != Some(seat) {
            continue;
        }
        let lost = chars::flags_at(v.chars, idx) & ch_flag::LOST_ALL != 0
            && !gx_state::mutant::on("player-rule-ignores-layer-six");
        if !lost && let Some((card, face)) = chars::ability_face(prog, copies, s, v.chars, idx) {
            let list = prog.player_rules(card, face);
            let list = chars::rules_active(prog, s.ctl_base, (card, face), list);
            if !list.is_empty()
                && !(gx_state::event::emit::class_level(s.ctl_base) > 1
                    && gx_state::mutant::on("class-unbarred-lapses"))
            {
                each(si, (card, face), list);
            }
        }
        if has_grants {
            for_granted(prog, v, idx, |routine, list| {
                each(si, (routine, GRANTED_FACE), list);
            });
        }
    }
}

/// The static abilities about players that effects give `seat` now (CR 611.2a, 611.2c): the slot of
/// the source, the routine and what it says. An effect is the player's, not its source's: it stands
/// until its duration ends, whatever becomes of the object that made it.
pub(in crate::control) fn seat_statics<'p>(
    prog: &'p dyn Program,
    (ce, free): (&[CeRecord], &[u32]),
    seat: u8,
) -> impl Iterator<Item = (u16, u16, GrantedStatic<'p>)> {
    let none = super::step::none_used(free, ce.len());
    let live = move |k: usize| free.get(k / 32).is_some_and(|w| w & 1 << (k % 32) == 0);
    let recs = ce.iter().enumerate().take(if none { 0 } else { ce.len() });
    // Wrong on purpose under the mutant: the rule is the effect's controller's.
    let whose = |c: &CeRecord| match gx_state::mutant::on("seat-rule-is-its-makers") {
        true => i16::from(c.controller()),
        false => c.regs[2],
    };
    recs.filter(move |(k, c)| c.layer == layer::PLAYER && whose(c) == i16::from(seat) && live(*k))
        .filter_map(move |(_, c)| {
            let routine = prog.part(c.routine, c.part)?.arg as u16;
            Some((
                ObjRef::from_u32(c.src).slot,
                routine,
                prog.granted_static(routine)?,
            ))
        })
}

/// Whether an effect gives some seat a static ability now ([`seat_statics`]).
pub(in crate::control) fn seats_have(
    prog: &dyn Program,
    (ce, free): (&[CeRecord], &[u32]),
) -> bool {
    let live = |k: usize| free.get(k / 32).is_some_and(|w| w & 1 << (k % 32) == 0);
    can_give(prog)
        && !super::step::none_used(free, ce.len())
        && ce
            .iter()
            .enumerate()
            .any(|(k, c)| c.layer == layer::PLAYER && live(k))
}

/// Whether the program has a static to give that is no layer part: a rule about a player, or a way
/// to cast its card (CR 113.10).
#[inline]
pub(in crate::control) fn can_give(prog: &dyn Program) -> bool {
    prog.side_flags() & gx_prog::side::flag(gx_prog::side::GIVEN_RULES) != 0
}

/// Whether some object may be given a static that is a rule about its controller (CR 113.10): a
/// program whose given statics have none, and a board that gives none, answers from one bit.
#[inline]
pub(in crate::control) fn given(prog: &dyn Program, v: &View<'_>) -> bool {
    can_give(prog) && chars::granted_high_water(v.chars_spill) != 0
}

/// Whether a static that is a rule about a player may be given now, to some player or to some
/// object (CR 611.2a, 113.10): no walk of the battlefield.
pub(in crate::control) fn gives_now<G: EmitStore + ?Sized>(
    prog: &dyn Program,
    g: &mut G,
    v: &View<'_>,
) -> bool {
    let r = g.regions();
    given(prog, v)
        || can_give(prog)
            && !super::step::none_used(r.ce_free, r.ce.len())
            && r.ce.iter().enumerate().any(|(k, c)| {
                let free = |w: &u32| w & 1 << (k % 32) != 0;
                c.layer == layer::PLAYER && !r.ce_free.get(k / 32).is_none_or(free)
            })
}

/// Calls `each` for every granted static on slot `idx` that carries player rules.
pub(in crate::control) fn for_granted(
    prog: &dyn Program,
    v: &View<'_>,
    idx: usize,
    mut each: impl FnMut(u16, &[PlayerRule]),
) {
    let Some(ch) = chars::get(v, idx).filter(|c| c.granted != 0) else {
        return;
    };
    for routine in chars::granted_routines(v.chars_spill, ch.spill, ch.granted) {
        let glist = prog
            .granted_static(routine)
            .map_or(&[][..], |g| g.player_rules);
        if !glist.is_empty() {
            each(routine, glist);
        }
    }
}

/// One permanent whose player rules are active: its slot, and the card and face
/// they are read from.
#[derive(Clone, Copy, Default)]
pub(crate) struct Source {
    /// The permanent's slot.
    pub(crate) slot: u16,
    /// `Program::player_rules(card, face)` are its rules.
    pub(crate) card: u16,
    /// Their face.
    pub(crate) face: u8,
    /// How many of them work, from the first (CR 717.2a, 720.3c; [`chars::rules_active`]).
    working: u8,
}

/// The permanents whose player rules a seat has, of every kind, in
/// battlefield order: one walk, for a caller with several questions about one
/// board. It stays right until the store is written.
#[derive(Clone, Copy)]
pub(crate) struct Sources {
    rows: [Source; MAX_SOURCES],
    n: u8,
    over: bool,
}

impl Sources {
    /// Whether no permanent with a player rule was found (and the table did not overflow).
    #[inline]
    pub(crate) fn is_empty(&self) -> bool {
        self.n == 0 && !self.over
    }

    /// Each active rule with its source and its place in the source's list,
    /// in battlefield order; `None` when the seat has more such permanents
    /// than fit, and the caller must walk for itself.
    pub(crate) fn rules<'a>(
        &'a self,
        prog: &'a dyn Program,
    ) -> Option<impl Iterator<Item = (Source, usize, &'a PlayerRule)>> {
        let rows = self.rows.get(..usize::from(self.n))?;
        (!self.over).then(|| {
            rows.iter().flat_map(move |s| {
                let list = rules_of(prog, s.card, s.face).iter().enumerate();
                let list = list.take(usize::from(s.working));
                list.map(move |(i, r)| (*s, i, r))
            })
        })
    }
}

/// The [`Sources`] of `seat` now: one battlefield walk, none at all when the
/// program has no player rule.
pub(crate) fn sources<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
) -> Result<Sources, StepError> {
    let mut out = Sources {
        rows: [Source::default(); MAX_SOURCES],
        n: 0,
        over: false,
    };
    let prog = cx.env.derive.prog;
    if !prog.has_player_rules() {
        return Ok(out);
    }
    cx.pull(ViewId::Chars)?;
    walk(
        prog,
        cx.g,
        &cx.d.view(),
        seat,
        |slot, (card, face), list| match out.rows.get_mut(usize::from(out.n)) {
            Some(row) => {
                *row = Source {
                    slot,
                    card,
                    face,
                    working: u8::try_from(list.len()).unwrap_or(u8::MAX),
                };
                out.n += 1;
            }
            None => out.over = true,
        },
    );
    Ok(out)
}

/// A walk that reads nothing: the program has no player rule.
fn empty(prog: &dyn Program) -> Active<'_> {
    Active {
        prog,
        rows: [Hit::default(); MAX_ACTIVE],
        n: 0,
        i: 0,
    }
}

/// Whether `seat` has no maximum hand size now (CR 402.2): a permanent's rule,
/// or one an effect gave it for the rest of the game (CR 611.2a).
pub fn no_max_hand<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
) -> Result<bool, StepError> {
    let kind = player_rule::kind::NO_MAX_HAND;
    if cx.env.derive.prog.has_turn_rules() && crate::marks::turn_rule::game(cx.g, seat, kind) {
        return Ok(true);
    }
    any(cx, seat, kind)
}

/// Whether `seat` has any rule of `kind` now.
pub fn any<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    kind: u8,
) -> Result<bool, StepError> {
    Ok(active(cx, seat, kind)?.next().is_some())
}

/// Calls `each` with the slot of every permanent of `seat` that its controller may choose not to
/// untap (CR 502.3, 611.3a). No walk for a program without a player rule.
pub(crate) fn keep_tapped<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    mut each: impl FnMut(u16),
) -> Result<(), StepError> {
    let prog = cx.env.derive.prog;
    if !prog.has_player_rules() {
        return Ok(());
    }
    cx.pull(ViewId::Chars)?;
    walk(prog, cx.g, &cx.d.view(), seat, |slot, _, list| {
        if list
            .iter()
            .any(|r| r.kind == player_rule::kind::KEEP_TAPPED)
        {
            each(slot);
        }
    });
    Ok(())
}

/// Whether `seat` has a rule that untaps permanents of its own in each other player's untap step
/// (CR 502.3), whichever they are and whether or not its condition holds now.
pub(crate) fn untaps_in_others<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
) -> Result<bool, StepError> {
    Ok(active(cx, seat, player_rule::kind::UNTAP_OTHERS)?
        .next()
        .is_some())
}

/// Whether a rule of `seat` untaps its permanent `o` in each other player's untap step (CR 502.3):
/// one whose filter `o` passes, that always holds or whose condition holds now (CR 611.3a).
pub(crate) fn untaps_others<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    o: ObjRef,
) -> Result<bool, StepError> {
    cx.pull(ViewId::Chars)?;
    let mut from = 0;
    loop {
        let (names, n) = untaps_page(cx, seat, o, from);
        // Engine point (CR 502.3): wrong, only the first rules of a seat are read.
        if names || n < MAX_ACTIVE || gx_state::mutant::on("untap-others-first-rules-only") {
            return Ok(names);
        }
        from += n;
    }
}

/// [`untaps_others`] of the at most [`MAX_ACTIVE`] rules of the seat after its first `from`, and how
/// many there were: a seat may have any number, one on each of its permanents.
fn untaps_page<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    o: ObjRef,
    from: usize,
) -> (bool, usize) {
    let kind = player_rule::kind::UNTAP_OTHERS;
    let prog = cx.env.derive.prog;
    let mut rows = [(0u16, Hit::default()); MAX_ACTIVE];
    let (mut n, mut seen) = (0, 0usize);
    let v = cx.d.view();
    walk(prog, cx.g, &v, seat, |slot, (card, face), list| {
        for (idx, _) in list.iter().enumerate().filter(|(_, r)| r.kind == kind) {
            if let Some(row) = seen.checked_sub(from).and_then(|k| rows.get_mut(k)) {
                let idx = idx as u8;
                *row = (slot, Hit { card, face, idx });
                n += 1;
            }
            seen += 1;
        }
    });
    let names = rows.iter().take(n).any(|&(slot, h)| {
        let Some(rule) = rules_of(prog, h.card, h.face).get(usize::from(h.idx)) else {
            return false;
        };
        let r = cx.g.regions();
        let Some(s) = r.slots.get(usize::from(slot)) else {
            return false;
        };
        let source = u32::from(slot) | u32::from(s.incarnation) << 16;
        let fcx = FilterCx {
            controller: seat,
            source,
            ..FilterCx::EMPTY
        };
        // Engine point (CR 502.3): wrong, which permanents the rule names is not looked at.
        let named = gx_state::mutant::on("untap-others-any-permanent")
            || super::combat::passes_in(&r, (&v, prog), &rule.filter, o, &fcx);
        named
            && (rule.n == 0
                || prog
                    .repl_cond(h.card, h.face, u16::from(rule.n) - 1)
                    .is_some_and(|(c, _)| {
                        crate::trigger::cond::holds_view(cx.g, &v, prog, c, seat, source)
                    }))
    });
    (names, n)
}

/// Whether seat `to` has hexproof against a spell or ability of seat `by`: an
/// opponent's spell or ability can't target it (CR 702.11c). Its own can.
pub fn hexproof<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    to: u8,
    by: u8,
) -> Result<bool, StepError> {
    if to == by {
        return Ok(false);
    }
    // CR 702.11c, 611.2a: an effect that gave the seat hexproof until end of
    // turn left a row (`marks::link::TURN_RULE`). `has_player_rules` also
    // holds for a program with such an effect, so this one flag read ends the
    // test for a program with neither, as it did before the turn rule.
    let prog = cx.env.derive.prog;
    if !prog.has_player_rules() {
        return Ok(false);
    }
    if prog.has_turn_rules() && turn_hexproof(cx.g, to) {
        return Ok(true);
    }
    any(cx, to, player_rule::kind::HEXPROOF)
}

/// Whether an effect gave seat `to` hexproof for this turn (CR 702.11c, 611.2a).
#[cold]
#[inline(never)]
fn turn_hexproof<G: EmitStore + ?Sized>(g: &mut G, to: u8) -> bool {
    // Wrong on purpose under a mutant: the rule is never read.
    if gx_state::mutant::on("turn-hexproof-ignored") {
        return false;
    }
    // Wrong on purpose under a mutant: the row's seat is ignored, so a grant
    // to one seat covers all.
    let seat = if gx_state::mutant::on("turn-hexproof-any-seat") {
        (0..8u8).find(|&s| crate::marks::turn_rule::sum(g, s, player_rule::kind::HEXPROOF) > 0)
    } else {
        Some(to)
    };
    seat.is_some_and(|s| crate::marks::turn_rule::sum(g, s, player_rule::kind::HEXPROOF) > 0)
}
