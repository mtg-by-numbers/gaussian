//! `gx-core::control::player_rules`: the player rules of a seat that are
//! active on the battlefield (CR 402.2, 305.2, 601.3e, 702.11c).
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md) ("Player rules").
//!
//! [`active`] walks the battlefield once when `Program::has_player_rules()` is
//! true (one program flag when false), keeping phased-in permanents the seat
//! controls that have not lost all abilities (CR 613.1f, 702.26b), read
//! through `chars::ability_face` and the layer-2 controller. It yields the
//! rules of one kind as they stand at that moment: the readers (the maximum
//! hand size, the land limit, cast timing and player hexproof) each take one
//! walk instead of scanning the battlefield again.

use gx_prog::player_rule::{self, PlayerRule};
use gx_state::event::EmitStore;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::zone::{self, status};
use gx_view::chars::{self, ch_flag};
use gx_view::derive::{Buffer, Program, View, ViewId};

use super::{Ctx, GameStore, StepError};

/// Most active player-rule records collected from one battlefield.
const MAX_ACTIVE: usize = 32;

/// Where one active rule sits: `Program::player_rules(card, face)[idx]`. The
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
            if let Some(r) = self
                .prog
                .player_rules(h.card, h.face)
                .get(usize::from(h.idx))
            {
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
    let copies = chars::copies(v.ce_orders);
    let r = g.regions();
    let bf = zone::battlefield(r.n);
    for &si in zone::segment(r.order, r.zones, r.index, bf) {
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
        if list.is_empty()
            || (gx_state::event::emit::class_level(s.ctl_base) > 1
                && gx_state::mutant::on("class-unbarred-lapses"))
        {
            continue;
        }
        let Some(e) = chars::get(v, usize::from(si)) else {
            continue;
        };
        if (e.flags & ch_flag::LOST_ALL != 0
            && !gx_state::mutant::on("player-rule-ignores-layer-six"))
            || e.controller() != seat
        {
            continue;
        }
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
    }
    out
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

/// Whether `seat` has any rule of `kind` now.
pub fn any<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    kind: u8,
) -> Result<bool, StepError> {
    Ok(active(cx, seat, kind)?.next().is_some())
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
    any(cx, to, player_rule::kind::HEXPROOF)
}
