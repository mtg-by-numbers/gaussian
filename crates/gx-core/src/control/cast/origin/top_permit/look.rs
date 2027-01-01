//! `gx-core::control::cast::origin::top_permit::look`: the look at the top card
//! of the library that a static permission gives its seat (CR 401.5, 701.20), and the cards that players
//! play with revealed or others' face-down creatures that a player may look at (`kind::SHOWN`; CR 401.5,
//! 402.3, 708.5), or the cards in exile that one may look at (CR 406.3, 607.2a): the one place that shows
//! cards for a static.
//!
//! Design: [05-cast-resolve.md](../../../../../../../docs/hld/05-cast-resolve.md#algorithms).

use core::ops::ControlFlow;

use gx_prog::player_rule::{PlayerRule, gate, kind, permit, shown};
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::zone;
use gx_view::chars;
use gx_view::derive::{Buffer, Program, Source, View, ViewId};

use super::super::exile_rule::{names, nth_rule};
use super::Src;
use crate::control::combat::ty::CREATURE;
use crate::control::{Ctx, FrameKind, FrameRef, GameStore, StepError, player_rules};

/// The seats that look at the top card of their library now (CR 401.5, 701.20):
/// before a seat gets priority, each seat that has the permission
/// with the look bit learns the top card of its library, as a `LookAt` row to
/// that seat alone (the seat view and the blob redaction read the slot's
/// `known` mask, so they agree). The top card or the hand of a seat that plays with it revealed is a
/// `Reveal` row to every seat. While a spell is cast or a cost is paid no seat gets
/// priority, so the next card of the library is shown only after it (CR 401.5). A card the seats already know costs no
/// row; a program with no such rule pays one flag. What was seen stays known when the rule ends,
/// until the card moves or its library is shuffled.
#[inline]
pub(in crate::control) fn look<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> Result<(), StepError> {
    if cx.env.derive.prog.has_play_permits() {
        look_now(cx)
    } else {
        Ok(())
    }
}

/// [`look`] in a program with a rule that it reads. Out of line, so that a program without one pays
/// for the flag alone.
#[inline(never)]
fn look_now<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> Result<(), StepError> {
    let prog = cx.env.derive.prog;
    cx.pull(ViewId::Chars)?;
    let r = cx.g.regions();
    let bf = zone::segment(r.order, r.zones, r.index, zone::battlefield(r.n));
    let command = zone::segment(r.order, r.zones, r.index, zone::command(r.n));
    let given = player_rules::seats_have(prog, (r.ce, r.ce_free))
        || player_rules::given(prog, &cx.d.view());
    let rules_mask = prog.card_masks().map(|m| m.player_rules);
    // Fast scan when card_masks is available and no copy exists: skips constructing
    // the walk of each seat when no battlefield permanent has any player rule.
    if let Some(bits) = rules_mask
        && !gx_view::chars::copies(cx.d.view().ce_orders)
    {
        let any = given
            || bf.iter().chain(command).any(|&si| {
                r.slots.get(usize::from(si)).is_some_and(|s| {
                    s.status & zone::status::PHASED_OUT == 0
                        && gx_view::ce::part::CardMasks::has(bits, s.card)
                })
            });
        if !any {
            return Ok(());
        }
    }
    let n = cx.g.regions().n;
    let sight = Sight::of(prog, cx.g, &cx.d.view(), n);
    let all = (1u32 << n) - 1;
    let mut batch = None;
    for seat in 0..n {
        let bit = 1u32 << seat;
        // Engine point (CR 701.20a): wrong, a revealed card is seen by its owner alone.
        let alone = gx_state::mutant::on("shown-cards-seen-by-their-owner-alone");
        let shown = if alone { bit } else { all };
        let top = if sight.tops & bit != 0 {
            shown
        } else if sight.looks & bit == 0 {
            0
        } else if gx_state::mutant::on("permit-top-looked-by-all") {
            // The wrong engine shows the card to every seat.
            all
        } else {
            bit
        };
        if top != 0 {
            let r = cx.g.regions();
            let library = (zone::library(seat), r.n);
            // A token that was put there is none of its cards (CR 108.2b).
            let card = zone::cards(r.order, r.zones, r.index, r.slots, library).next();
            show(cx, card, top, &mut batch)?;
        }
        if sight.hands & bit != 0 {
            show_all(cx, zone::hand(seat), shown, &mut batch)?;
        }
    }
    if sight.faces != 0 {
        face_down(cx, sight.faces, &mut batch)?;
    }
    if sight.exiled != 0 {
        exiled(cx, sight.exiled, &mut batch)?;
    }
    Ok(())
}

/// Shows each face-down creature to the seats of `faces` (CR 708.5): one asks what the permanent is now,
/// and its controller knows it already. A phased-out one is treated as though it isn't there (CR 702.26b).
#[cold]
#[inline(never)]
fn face_down<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    faces: u32,
    batch: &mut Option<u16>,
) -> Result<(), StepError> {
    let n = cx.g.regions().n;
    let z = zone::battlefield(n);
    // Engine point (CR 708.5): wrong, every player looks at them.
    let by_all = gx_state::mutant::on("face-down-looked-at-by-all");
    let want = if by_all { (1 << n) - 1 } else { faces };
    for at in 0.. {
        let r = cx.g.regions();
        let Some(&slot) = zone::segment(r.order, r.zones, r.index, z).get(at) else {
            break;
        };
        let hidden = r.slots.get(usize::from(slot)).is_some_and(|x| {
            x.status & (zone::status::FACE_DOWN | zone::status::PHASED_OUT)
                == zone::status::FACE_DOWN
        });
        if hidden
            && chars::get(&cx.d.view(), usize::from(slot))
                .is_some_and(|e| chars::types(&e) & CREATURE != 0)
        {
            show(cx, Some(slot), want, batch)?;
        }
    }
    Ok(())
}

/// Shows each card in exile that a rule of a seat of `seats` names to that seat alone (CR 406.3, 607.2a). It
/// stays known when the rule ends, and the seat that has the permanent next sees it too.
#[cold]
#[inline(never)]
fn exiled<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seats: u32,
    batch: &mut Option<u16>,
) -> Result<(), StepError> {
    let n = cx.g.regions().n;
    let z = zone::exile(n);
    let is = |r: &PlayerRule| r.what() == kind::SHOWN && r.n & shown::EXILED != 0;
    // Engine point (CR 406.3): wrong, every player looks at them.
    let by_all = gx_state::mutant::on("exiled-looked-at-by-all");
    for seat in (0..n as u8).filter(|s| seats & 1 << s != 0) {
        let want = if by_all { (1 << n) - 1 } else { 1 << seat };
        let mut nth = 0;
        while let Some((r, src)) = nth_rule(cx, seat, nth, is) {
            nth += 1;
            for at in 0.. {
                let w = cx.g.regions();
                let Some(&slot) = zone::segment(w.order, w.zones, w.index, z).get(at) else {
                    break;
                };
                let known = w
                    .slots
                    .get(usize::from(slot))
                    .map_or(0, |s| u32::from(s.known));
                if known & want != want && names(cx, seat, (&r, src.obj), slot) {
                    show(cx, Some(slot), want, batch)?;
                }
            }
        }
    }
    Ok(())
}

/// [`look`] before a question that the frame `top` asks while no seat has priority, as in the middle of
/// a resolution. CR 401.5: while a spell is cast, an ability activated or a special action taken (each a
/// `Cast` or `Activate` frame, under what is asked for it), the next card stays unseen until it is done.
#[inline]
pub(in crate::control) fn look_between<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    top: FrameRef,
) -> Result<(), StepError> {
    if holds_back(top.kind) || !cx.env.derive.prog.has_play_permits() {
        return Ok(());
    }
    look_under(cx, top)
}

/// Whether the next top card stays unseen while a frame of the kind `k` is on the control stack.
fn holds_back(k: FrameKind) -> bool {
    // Engine point (CR 401.5): wrong, the next card is seen while a spell is being cast.
    matches!(k, FrameKind::Cast | FrameKind::Activate)
        && !gx_state::mutant::on("next-top-seen-during-a-cast")
}

/// [`look_between`] in a program with a play permission.
#[inline(never)]
fn look_under<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    top: FrameRef,
) -> Result<(), StepError> {
    let mut f = cx.frame(top.below);
    while let Some(x) = f {
        if holds_back(x.kind) {
            return Ok(());
        }
        f = cx.frame(x.below);
    }
    // Engine point (CR 401.5): wrong, a new top card is seen only when a seat gets priority.
    if gx_state::mutant::on("top-seen-only-at-priority") {
        return Ok(());
    }
    look_now(cx)
}

/// Whether the condition of `seat`'s permission `s` holds now, or it has none (CR 611.3a).
pub(super) fn holds<G: EmitStore + Source + ?Sized>(
    prog: &dyn Program,
    g: &mut G,
    v: &View<'_>,
    seat: u8,
    s: &Src,
) -> bool {
    player_rules::stands(prog, g, v, (seat, s.obj.slot), (s.card, s.face), s.n)
}

/// What the player rules show now, a bit for each seat.
#[derive(Clone, Copy, Default)]
struct Sight {
    /// The seats that look at the top card of their library.
    looks: u32,
    /// The seats whose top card every player sees.
    tops: u32,
    /// The seats whose hand every player sees.
    hands: u32,
    /// The seats that look at the face-down creatures of others.
    faces: u32,
    /// The seats that look at cards in exile.
    exiled: u32,
}

impl Sight {
    fn of<G: EmitStore + Source + ?Sized>(
        prog: &dyn Program,
        g: &mut G,
        v: &View<'_>,
        n: usize,
    ) -> Self {
        let mut out = Self::default();
        for seat in 0..n as u8 {
            let mut gated_look = false;
            player_rules::walk(prog, g, v, seat, |_, _, list| {
                for rule in list {
                    if rule.kind == kind::PLAY_FROM_TOP
                        && rule.n & permit::LOOK != 0
                        && gate::index(rule.n).is_some()
                    {
                        gated_look = true;
                    } else {
                        out.add(rule, seat, n as u8);
                    }
                }
            });
            // The walk holds the store: a conditional look is asked after it,
            // only if the seat does not already have an unconditional one.
            if gated_look && out.looks & (1 << seat) == 0 {
                let hit = super::each_walk(
                    prog,
                    g,
                    v,
                    seat,
                    |r| {
                        r.kind == kind::PLAY_FROM_TOP
                            && r.n & permit::LOOK != 0
                            && gate::index(r.n).is_some()
                    },
                    |_, _| ControlFlow::Break(()),
                )
                .is_break();
                if hit {
                    out.looks |= 1 << seat;
                }
            }
        }
        out
    }

    /// Adds `rule`, which `seat` has.
    fn add(&mut self, rule: &PlayerRule, seat: u8, n: u8) {
        if rule.kind == kind::PLAY_FROM_TOP && rule.n & permit::LOOK != 0 {
            self.looks |= 1 << seat;
        }
        if rule.what() != kind::SHOWN {
            return;
        }
        // Engine point (CR 401.5, 402.3): wrong, only the controller's own cards are shown.
        let own = gx_state::mutant::on("shown-cards-are-the-controllers");
        let whom = (0..n)
            .filter(|&s| {
                if own {
                    s == seat
                } else {
                    rule.binds(s == seat)
                }
            })
            .fold(0, |m, s| m | 1 << s);
        if rule.n & shown::EXILED != 0 {
            self.exiled |= whom;
        } else if rule.n & shown::FACE_DOWN != 0 {
            self.faces |= whom;
        } else if rule.n & shown::ALONE != 0 {
            self.looks |= whom;
        } else if rule.n & shown::HAND != 0 {
            self.hands |= whom;
        } else {
            self.tops |= whom;
        }
    }
}

/// [`show`] for every card of zone `z`.
fn show_all<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    z: u8,
    want: u32,
    batch: &mut Option<u16>,
) -> Result<(), StepError> {
    for at in 0.. {
        let r = cx.g.regions();
        let slot = (zone::segment(r.order, r.zones, r.index, z).get(at)).copied();
        if !show(cx, slot, want, batch)? {
            break;
        }
    }
    Ok(())
}

/// Shows the card in `slot` to the seats of `want` that do not know it yet; false when there is none. Every
/// seat sees it as revealed (CR 701.20a), one seat by a look.
fn show<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: Option<u16>,
    want: u32,
    batch: &mut Option<u16>,
) -> Result<bool, StepError> {
    let r = cx.g.regions();
    let all = (1u32 << r.n) - 1;
    let card = slot.and_then(|slot| Some((slot, r.slots.get(usize::from(slot))?)));
    let Some((slot, x)) = card else {
        return Ok(false);
    };
    if u32::from(x.known) & want == want {
        return Ok(true);
    }
    let incarnation = x.incarnation;
    let b = match *batch {
        Some(b) => b,
        None => *batch.insert(cx.batch()?),
    };
    let k = if want == all { K::Reveal } else { K::LookAt };
    let obj = ObjRef { slot, incarnation }.to_u32();
    cx.emit(&Event::new(k, b).with_a(obj).with_b(want))?;
    Ok(true)
}
