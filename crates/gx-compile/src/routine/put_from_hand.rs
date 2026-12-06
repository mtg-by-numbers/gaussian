//! `gx-compile::routine::put_from_hand`: putting cards from a hand onto the
//! battlefield (CR 608.2d, 400.6, 614.1d).
//!
//! | IR | Ops | CR |
//! |---|---|---|
//! | `PutFromHand { filter, upto: 1, tapped }` | `CHOOSE_HAND r0, #f, ctx.controller`; `BATCH_OPEN`; `FOR_EACH_IN r1, s0, #end`; `PUT_ONTO_BATTLEFIELD r1, ctx.controller, #tapped`; `NEXT`; `BATCH_CLOSE` | 608.2d, 400.6, 614.1d |
//! | `ChooseCards { player, set: hand or graveyard, n, upto, to: Some(zone) }` ([`cards`]) | `ADD rK, seat, #word`; `CHOOSE_HAND r0, #f, rK`; `MOVE_SET s0, #zone, #cause` | 608.2d, 400.3, 609.3 |
//! | the same, `to: None` (the battlefield) | `ADD rK, seat, #word`; `CHOOSE_HAND r0, #f, rK`, then the put loop above | 608.2d, 110.2a, 614.1d |
//!
//! `CHOOSE_HAND` poses an `OBJECT` choice at the chooser's own hand (the
//! `HAND_ZONE` flag, `min` 0, so "you may" may choose none: CR 608.2d) and
//! delivers the pick into set register `s0`. The put is one batch, so several
//! cards enter together; the entry itself is `PUT_ONTO_BATTLEFIELD`, which
//! stages one `ZoneMove` through `act`, under the ability controller's
//! control (CR 110.2a) and tapped when `tapped` (CR 614.1d: the move carries
//! `enter_face::TAPPED`, so no "becomes tapped" event occurs).
//!
//! When an earlier line already names `s0`, the pick goes to the first set
//! register no line names (`sacrifice::free_set`), so an earlier
//! instruction's set is never overwritten (CR 608.2c).
//!
//! `CHOOSE_HAND`'s seat operand carries a count word above the seat
//! ([`choose_word`]): `n` in bits 8-12, "up to" in bit 13 and "from the
//! graveyard" in bit 14; a word of 0 is the one optional card of a hand. The
//! chosen cards move as one batch (`MOVE_SET`), exiled cards with the exile
//! cause (CR 406.7). Several cards put into a library together are ordered by
//! their owner (CR 401.4), a choice the engine does not pose, so `n` above 1
//! into a library refuses `engine:order of chosen cards in a library`.
//!
//! Refusals: `engine:put from hand in a mana ability`, `engine:put from hand
//! in a batch` (a suspension would split the batch, D4), `engine:put from
//! hand count` (not exactly one card), and `engine:put from hand beside a set
//! register` from [`free_set`](super::sacrifice::free_set) when every set
//! register is named.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::{Compiled, Text, filter_ref_regs, player, sacrifice};
use crate::filter::Refusal;
use gx_ir::effect::{ChooseCards, Destination};
use gx_ir::filter::{Filter, ObjSet, PlayerRef, Zone};

/// The most cards one `CHOOSE_HAND` picks (bits 8-12 of its seat word).
const CHOOSE_N_MAX: u8 = 31;
/// The seat word's "up to" bit: the chooser may pick fewer (gx-core
/// `exec::choice`).
const UPTO: u32 = 1 << 13;
/// The seat word's zone bit: the chooser's graveyard, not their hand.
const GRAVEYARD: u32 = 1 << 14;
/// The seat word's set bit: only the cards a set register holds (gx-core
/// `exec::choice`), in the chooser's graveyard.
const AMONG_SET: u32 = 1 << 15;

/// `CHOOSE_HAND`'s count word for `n` cards, `upto`, from the graveyard when
/// `grave`.
const fn choose_word(n: u8, upto: bool, grave: bool) -> u32 {
    (n as u32) << 8 | if upto { UPTO } else { 0 } | if grave { GRAVEYARD } else { 0 }
}

/// The `MOVE_SET` zone and cause operands of `d` (gx-core `exec::codes`).
fn set_move(d: Destination, n: u8, c: &mut Compiled) -> Result<(u16, u8), Refusal> {
    if n > 1
        && matches!(
            d,
            Destination::LibraryTop | Destination::LibraryBottom | Destination::LibraryFromTop(_)
        )
    {
        return Err("engine:order of chosen cards in a library".into());
    }
    Ok(match d {
        Destination::Hand => (1, 0),
        Destination::Graveyard => (3, 0),
        Destination::Exile => (5, 3),
        Destination::LibraryTop => {
            c.library = true;
            (0, 0)
        }
        Destination::LibraryBottom => {
            c.library = true;
            (256, 0)
        }
        _ => return Err("engine:choose cards destination".into()),
    })
}

/// Compiles `x`: its player picks cards of their own hand or graveyard and
/// they move (CR 608.2d, 400.3); fewer candidates than `n` are all picked
/// (CR 609.3) unless "up to" lets the chooser stop.
pub(super) fn cards(x: &ChooseCards, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    if !c.adds.is_empty() {
        return Err("engine:choose cards in a mana ability".into());
    }
    if t.batched {
        return Err("engine:choose cards in a batch".into());
    }
    // CR 608.2c: "a creature card from among the cards milled this way".
    let (zone, filter, milled) = match &x.set {
        ObjSet::Zone { zone, filter, .. } => (*zone, filter, None),
        ObjSet::MovedWhere(k, f) if x.player == PlayerRef::You && t.this_way.yours(*k) => {
            (Zone::Graveyard, &**f, Some(sacrifice::moved_reg(*k, t)?))
        }
        ObjSet::MovedWhere(..) => return Err(sacrifice::THIS_WAY.into()),
        _ => return Err("engine:choose cards set".into()),
    };
    let grave = match zone {
        Zone::Hand => false,
        Zone::Graveyard => true,
        _ => return Err("engine:choose cards set".into()),
    };
    if x.n > CHOOSE_N_MAX {
        return Err("engine:choose cards count".into());
    }
    // CR 101.4: "each player" chooses in turn order and then the cards move
    // at once; a loop of choose-and-move would show each later chooser the
    // earlier moves.
    if matches!(x.player, PlayerRef::Bound(_)) {
        return Err("engine:each player chooses cards".into());
    }
    let to = x.to.map(|d| set_move(d, x.n, c)).transpose()?;
    let set_reg = match milled {
        Some(reg) => reg,
        None => sacrifice::free_set(t, "choose cards")?,
    };
    let f = filter_ref_regs(c, filter, t)?;
    let seat = player(&x.player, t)?;
    let k = t.reg()?;
    // Test-only wrong compiles (docs/hld/16-scenarios.md, "Oracle faces"):
    // the chooser's graveyard read as their hand, or one card for any count.
    let grave = grave && !crate::toggle::on("chosen-cards-from-hand");
    let n = if crate::toggle::on("chosen-cards-count-one") {
        1
    } else {
        x.n
    };
    let word = choose_word(n, x.upto, grave)
        | if milled.is_some() && !crate::toggle::on("milled-choice-any-card") {
            AMONG_SET
        } else {
            0
        };
    t.lines.push(format!("ADD r{k}, {seat}, #{word}"));
    t.lines.push(format!("CHOOSE_HAND r{set_reg}, {f}, r{k}"));
    match to {
        Some((zone, cause)) => {
            t.lines
                .push(format!("MOVE_SET s{set_reg}, #{zone}, #{cause}"));
            Ok(())
        }
        None => put_loop(set_reg, &seat, x.tapped, t),
    }
}

/// Compiles putting up to `upto` cards passing `filter` from hand into `t`.
pub(super) fn line(
    filter: &Filter,
    upto: u8,
    tapped: bool,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    if !c.adds.is_empty() {
        return Err("engine:put from hand in a mana ability".into());
    }
    if t.batched {
        return Err("engine:put from hand in a batch".into());
    }
    if upto != 1 {
        return Err("engine:put from hand count".into());
    }
    let set_reg = sacrifice::free_set(t, "put from hand")?;
    let f = filter_ref_regs(c, filter, t)?;
    let seat = player(&PlayerRef::You, t)?;
    t.lines.push(format!("CHOOSE_HAND r{set_reg}, {f}, {seat}"));
    put_loop(set_reg, &seat, tapped, t)
}

/// Puts the cards of set register `set_reg` onto the battlefield under
/// `seat`'s control as one batch, tapped when `tapped` (CR 110.2a, 614.1d).
fn put_loop(set_reg: u8, seat: &str, tapped: bool, t: &mut Text<'_>) -> Result<(), Refusal> {
    t.lines.push("BATCH_OPEN".into());
    let head = t.pc();
    t.lines.push(String::new());
    let r = t.reg()?;
    t.lines.push(format!(
        "PUT_ONTO_BATTLEFIELD r{r}, {seat}, #{}",
        u8::from(tapped)
    ));
    t.lines.push(format!("NEXT #{head}"));
    let end = t.pc();
    t.lines.push("BATCH_CLOSE".into());
    if let Some(l) = t.lines.get_mut(head) {
        *l = format!("FOR_EACH_IN r{r}, s{set_reg}, #{end}");
    }
    Ok(())
}
