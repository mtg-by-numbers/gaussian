//! What the conditions on the battlefield could feel of a payment, told in one walk (CR 601.2g,
//! 611.3a).
//!
//! [`super::changes`] says it of one sort of change and stops there; who needs several sorts asks here.

use gx_prog::filter::Filter;
use gx_prog::op::spec::facet;
use gx_prog::spell::tally;
use gx_state::journal::{FullLog, Journal};
use gx_state::mutant::trial::{self, Forgets};
use gx_state::rng::ChanceSource;
use gx_state::zone;
use gx_view::ce::part::{Op, Part, Static, static_cond as cond};
use gx_view::chars::ch_flag;
use gx_view::derive::{Buffer, Program};
use gx_view::{ce, chars, repl_index};

use super::super::super::{Ctx, GameStore};
use super::{by, of_static, untap_step};

/// The bits of `want` ([`super::by`]) that a condition of a permanent reads, or an effect on what is
/// tapped, while `seat` pays: each bit as [`super::changes`] tells it, and no more once all are found.
pub(in crate::control) fn felt<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    want: u8,
) -> u8 {
    let (v, prog) = (cx.d.view(), cx.env.derive.prog);
    // Such an effect is on what is tapped, and could be on anything then: but it reads no hand.
    let scoped = ce::status_scoped(&v) && ce::tap_scoped(&v, prog);
    let mut found = if scoped { want & !by::HAND } else { 0 };
    if found == want {
        return want;
    }
    let copies = chars::copies(v.ce_orders);
    let r = cx.g.regions();
    let field = zone::segment(r.order, r.zones, r.index, zone::battlefield(r.n));
    for &si in field {
        let at = usize::from(si);
        let Some(s) = r.slots.get(at) else { continue };
        let Some(id) = chars::ability_face(prog, copies, s, v.chars, at) else {
            continue;
        };
        for (i, st) in (0u8..).zip(prog.statics(id.0, id.1)) {
            let of = of_static(prog, id, i, s.controller() != seat);
            let could = (of | unnamed(prog, id, (i, st), of)) & want & !found;
            if could != 0 && !untap_step(prog, st) {
                found |= could;
            }
        }
        let row = |f| repl_index::program::cond_row(f).is_some();
        for d in prog
            .repl_defs(id.0, id.1)
            .iter()
            .filter(|d| row(d.affected))
        {
            // What is replaced is asked of each event, but where a hand is read as the board stands.
            let cant = d.class == repl_index::class::CANT;
            found |= if cant { want } else { want & by::HAND };
        }
        if found == want {
            break;
        }
    }
    found
}

/// What could change a condition of which `of` says that something not named there can: every sort of
/// change, but a tap only where the condition reads what is tapped, or nothing says what it reads. A
/// size or a name hangs on a tap through another condition alone, which the walk finds by itself.
fn unnamed(prog: &dyn Program, (card, face): (u16, u8), (i, st): (u8, &Static), of: u8) -> u8 {
    if of & by::OTHER == 0 || trial::forgets(Forgets::Unnamed) || fights(prog, st) {
        return 0;
    }
    if prog.static_cond(card, face, i) == cond::TURN_HISTORY {
        // While a cost is paid no spell is cast, no target is chosen and no ability goes on the stack
        // (CR 601.2g, 605.3a, 605.3b): a count of those is left out, or every row would be open
        // beside a permanent that asks whether a spell was cast this turn.
        let id = prog.static_cond_arg(card, face, i).0;
        return if STILL.contains(&id) { 0 } else { u8::MAX };
    }
    let taps = |f: &Filter| (f.self_reads | f.ctx_reads) & facet::TAPPED != 0;
    if prog.static_cond_filter(card, face, i).is_none_or(taps) {
        u8::MAX
    } else {
        !by::TAP
    }
}

/// Whether static ability `s` says only how its objects attack and block: no cost and no mana ability
/// reads that (CR 506.1, 605.1a).
fn fights(prog: &dyn Program, s: &Static) -> bool {
    let spare = u64::from(ch_flag::spare::IGNORE_DEFENDER) << ch_flag::RULE_SPARE_SHIFT;
    let rules = u64::from(ch_flag::RULE_BITS >> 4) | spare;
    let is = |p: Part| p.op == Op::Rule && p.arg & !rules == 0;
    s.parts != 0 && (0..s.parts).all(|k| prog.part(s.routine, k).is_some_and(is))
}

/// The counts of this turn that no payment changes.
const STILL: [u16; 6] = [
    tally::CASTS,
    tally::NONCREATURE_SPELLS_CAST,
    tally::INSTANT_SORCERY_SPELLS_CAST,
    tally::CAST_FROM_YARD,
    tally::ACTIVATED_FROM_YARD,
    tally::CRIMES,
];
