//! `gx-core::control::cast::origin::top_permit::look`: the look at the top card
//! of the library that a static permission gives its seat (CR 401.5, 701.20), and the cards that players
//! play with revealed (`kind::SHOWN`; CR 401.5, 402.3): the one place that shows cards for a static.
//!
//! Design: [05-cast-resolve.md](../../../../../../../docs/hld/05-cast-resolve.md#algorithms).

use gx_prog::player_rule::{PlayerRule, ban, gate, kind, permit, shown};
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::zone;
use gx_view::derive::{Buffer, Program, Source, View, ViewId};

use super::{Permits, Src};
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
    let given = player_rules::seats_have(prog, (r.ce, r.ce_free));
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
    // Named here, before a seat gets priority: a listing would leave the ninth out in silence (D6).
    if sight.over {
        return Err(super::too_many());
    }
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
            show(cx, (zone::library(seat), 0), top, &mut batch)?;
        }
        if sight.hands & bit != 0 {
            let mut at = 0;
            while show(cx, (zone::hand(seat), at), shown, &mut batch)? {
                at += 1;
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
    // Engine point (CR 611.3a): wrong, a permission is there although its condition does not hold.
    if gx_state::mutant::on("permit-condition-ignored") {
        return true;
    }
    gate::index(s.n).is_none_or(|k| {
        prog.repl_cond(s.card, s.face, k).is_some_and(|(c, _)| {
            crate::trigger::cond::holds_view(g, v, prog, c, seat, s.obj.to_u32())
        })
    })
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
    /// A seat has more different permissions than a list holds.
    over: bool,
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
            let (mut gated, mut permits) = (false, 0);
            player_rules::walk(prog, g, v, seat, |_, _, list| {
                for rule in list {
                    permits += usize::from(kind::is_permit(rule.kind));
                    if kind::is_permit(rule.kind) && gate::index(rule.n).is_some() {
                        gated = true;
                    } else {
                        out.add(rule, seat, n as u8);
                    }
                }
            });
            // The walk holds the store: a permission under a condition is asked after it.
            if gated || permits > super::MAX {
                let held = Permits::of(prog, g, v, seat);
                out.over |= held.over;
                for s in held.of_kind(kind::PLAY_FROM_TOP) {
                    out.add(s.rule(prog), seat, n as u8);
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
        if rule.kind != kind::SHOWN {
            return;
        }
        // Engine point (CR 401.5, 402.3): wrong, only the controller's own cards are shown.
        let own = gx_state::mutant::on("shown-cards-are-the-controllers");
        let whom = (0..n)
            .filter(|&s| {
                if own {
                    s == seat
                } else {
                    ban::binds(rule.n, seat, s)
                }
            })
            .fold(0, |m, s| m | 1 << s);
        if rule.n & shown::ALONE != 0 {
            self.looks |= whom;
        } else if rule.n & shown::HAND != 0 {
            self.hands |= whom;
        } else {
            self.tops |= whom;
        }
    }
}

/// Shows card `at` of zone `z` to the seats of `want` that do not know it yet; false when the zone has no
/// such card. Every seat sees it as revealed (CR 701.20a), one seat by a look.
fn show<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (z, at): (u8, usize),
    want: u32,
    batch: &mut Option<u16>,
) -> Result<bool, StepError> {
    let r = cx.g.regions();
    let all = (1u32 << r.n) - 1;
    let card = zone::segment(r.order, r.zones, r.index, z)
        .get(at)
        .and_then(|&slot| Some((slot, r.slots.get(usize::from(slot))?)));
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
