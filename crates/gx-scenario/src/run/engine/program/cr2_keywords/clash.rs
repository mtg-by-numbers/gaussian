//! `gx-scenario::run::engine::program::cr2_keywords::clash`: the hand-written
//! routine of the `clash` word (CR 701.30). It is not compiled from IR: the
//! compiled one is `gx-compile::routine::clash`, the same steps. The caster
//! clashes with one opponent they choose (701.30b); the other players take no
//! part. The two clash in turn order from the active player (APNAP, 101.4):
//!
//! 1. the caster chooses the opponent (`CHOOSE_SEAT`, 701.30b);
//! 2. each of the two names its top card (`TAKE_TOP`) and reveals it
//!    (701.30a, 701.30c); the two mana values are kept;
//! 3. each of the two in turn order chooses whether to put their card on the
//!    bottom (`CHOOSE_MAY`), the cards chosen joining one set (701.30c);
//! 4. the set moves to the bottom of its owners' libraries in one batch;
//! 5. the caster gains 3 life if their mana value is greater (701.30d); a tie
//!    is won by nobody.
//!
//! The text uses `:label` lines and `@label` operands; [`build`] turns them
//! into op indices. The mutations (`mutant::cr2_keywords`) each remove or
//! change one step.

use crate::run::engine::mutant::cr2_keywords::M;
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;

/// The most ops a clash routine may hold.
const OPS: usize = 128;

/// The seats a table can hold.
const SEATS: u16 = 8;

/// `MOVE_SET`'s zone operand: the owner's library, at the bottom.
const LIBRARY_BOTTOM: u16 = 256;

/// The lines of the decision body for the card named in `s0`, for seat `r0`.
/// `id` makes its labels unique; `chooser` is the seat that answers.
fn decide(out: &mut Vec<String>, id: &str, chooser: &str, m: Option<M>) {
    out.push("TAKE_TOP s0, r0, #1".into());
    out.push(format!(":i{id} FOR_EACH_IN r1, s0, @e{id}"));
    if m != Some(M::ClashAlwaysBottoms) {
        out.push(format!("CHOOSE_MAY r5, {chooser}"));
        out.push(format!("JUMP_IF_NOT r5, @n{id}"));
    }
    if m != Some(M::ClashBottomIgnored) {
        out.push("SET_ADD s1, r1, #0".into());
    }
    if m == Some(M::ClashMovesEarly) {
        out.push(format!("MOVE_SET s1, #{LIBRARY_BOTTOM}, #0"));
    }
    out.push(format!(":n{id} NEXT @i{id}"));
    out.push(format!(":e{id}"));
}

/// The lines that leave the opponent's seat in `r7` (CR 701.30b): the caster
/// chooses one of the seats but their own, and a table with no opponent left
/// ends the routine. `ClashOpponentNotChosen` takes the first seat other than
/// the caster's instead.
fn opponent(v: &mut Vec<String>, m: Option<M>) {
    if m == Some(M::ClashOpponentNotChosen) {
        v.push("EQ r5, ctx.controller, #0".into());
        v.push("LOAD r7, #0".into());
        v.push("ADD r7, r7, r5".into());
        return;
    }
    // r3 = 2^controller, r4 = every seat's bit but the caster's.
    v.push("LOAD r3, #1".into());
    for k in 1..SEATS {
        v.push(format!("LT r6, ctx.controller, #{k}"));
        v.push("LOAD r5, #1".into());
        v.push("SUB r5, r5, r6".into());
        v.push("MUL r5, r5, r3".into());
        v.push("ADD r3, r3, r5".into());
    }
    v.push("LOAD r4, #255".into());
    v.push("SUB r4, r4, r3".into());
    // CHOOSE_SEAT's `who` packs the chooser, min 1 and max 1.
    v.push("LOAD r6, #256".into());
    v.push("MUL r6, r6, #257".into());
    v.push("ADD r6, r6, ctx.controller".into());
    v.push("CHOOSE_SEAT r7, r4, r6".into());
    v.push("JUMP_IF_NOT r7, @f".into());
    // The picked mask 2^s becomes the seat s: 7 less the seats whose bit is above it.
    v.push(format!("LOAD r5, #{}", SEATS - 1));
    for k in 1..SEATS {
        v.push(format!("LT r6, r7, #{}", 1u32 << k));
        v.push("SUB r5, r5, r6".into());
    }
    v.push("LOAD r7, r5".into());
}

/// Skips to `to` when seat `r0` is neither the caster nor the opponent in
/// `r7` (CR 701.30b): a seat outside the clash reveals and decides nothing.
fn only_the_two(v: &mut Vec<String>, to: &str, m: Option<M>) {
    if m == Some(M::ClashEveryone) {
        return;
    }
    v.push("EQ r2, r0, ctx.controller".into());
    v.push("EQ r6, r0, r7".into());
    v.push("ADD r2, r2, r6".into());
    v.push(format!("JUMP_IF_NOT r2, @{to}"));
}

/// The clash routine's lines, as mutation `m` writes them.
fn lines(m: Option<M>) -> Vec<String> {
    let mut v: Vec<String> = vec![":start".into()];
    if m != Some(M::ClashEveryone) {
        opponent(&mut v, m);
    }
    // 1. Reveal, and compare mana values, each kept plus 1: 0 is no card.
    v.push("LOAD r3, #0".into());
    v.push("LOAD r4, #0".into());
    v.push(":h1 FOR_EACH_SEAT r0, #0, @x1".into());
    only_the_two(&mut v, "e1", m);
    v.push("TAKE_TOP s0, r0, #1".into());
    v.push(":i1 FOR_EACH_IN r1, s0, @e1".into());
    if m != Some(M::ClashNotRevealed) {
        v.push("REVEAL r1, #15".into());
    }
    v.push("GET r2, r1, #3".into());
    v.push("EQ r6, r0, ctx.controller".into());
    v.push("JUMP_IF r6, @m1".into());
    v.push("ADD r2, r2, #1".into());
    v.push("MAX r3, r3, r2".into());
    v.push("JUMP @n1".into());
    v.push(":m1 ADD r4, r2, #1".into());
    v.push(":n1 NEXT @i1".into());
    v.push(":e1 NEXT @h1".into());
    v.push(":x1".into());
    // 2. Decide, in turn order.
    if m == Some(M::ClashControllerFirst) {
        // The caster decides first, then the other: not APNAP.
        v.push("LOAD r0, ctx.controller".into());
        decide(&mut v, "3", "r0", m);
        v.push(":h2 FOR_EACH_SEAT r0, #1, @x2".into());
        only_the_two(&mut v, "k2", m);
        decide(&mut v, "2", "r0", m);
        v.push(":k2 NEXT @h2".into());
        v.push(":x2".into());
    } else {
        v.push(":h2 FOR_EACH_SEAT r0, #0, @x2".into());
        only_the_two(&mut v, "k2", m);
        let chooser = if m == Some(M::ClashCasterDecides) {
            "ctx.controller"
        } else {
            "r0"
        };
        decide(&mut v, "2", chooser, m);
        v.push(":k2 NEXT @h2".into());
        v.push(":x2".into());
    }
    // 3. The chosen cards move together.
    v.push(format!("MOVE_SET s1, #{LIBRARY_BOTTOM}, #0"));
    // 4. The caster wins with a greater mana value; a tie is won by nobody.
    v.push(
        if m == Some(M::ClashWinsTies) {
            "LE r6, r3, r4"
        } else {
            "LT r6, r3, r4"
        }
        .into(),
    );
    v.push("JUMP_IF_NOT r6, @f".into());
    if m != Some(M::ClashWinIgnored) {
        v.push("GAIN_LIFE ctx.controller, #3".into());
    }
    v.push(":f".into());
    v
}

/// Resolves `:label` and `@label` and assembles the routine.
pub(super) fn build(m: Option<M>) -> Result<Vec<Op>, String> {
    let src = lines(m);
    let mut at = std::collections::BTreeMap::new();
    let mut n = 0usize;
    for l in &src {
        if let Some(rest) = l.strip_prefix(':') {
            let name = rest.split_whitespace().next().unwrap_or("");
            at.insert(name.to_string(), n);
            if rest.split_once(' ').is_some() {
                n += 1;
            }
        } else {
            n += 1;
        }
    }
    let mut text = String::new();
    for l in &src {
        let l = l
            .strip_prefix(':')
            .map_or(l.as_str(), |r| r.split_once(' ').map_or("", |(_, op)| op));
        if l.is_empty() {
            continue;
        }
        let mut line = String::new();
        for (i, w) in l.split(' ').enumerate() {
            if i > 0 {
                line.push(' ');
            }
            match w.trim_end_matches(',').strip_prefix('@') {
                Some(name) => {
                    let to = at
                        .get(name)
                        .ok_or_else(|| format!("clash: label {name:?}"))?;
                    line.push_str(&format!("#{to}"));
                }
                None => line.push_str(w),
            }
        }
        text.push_str(&line);
        text.push('\n');
    }
    let mut ops = vec![Op::ZERO; OPS];
    let n = assemble(&text, &mut ops).map_err(|e| format!("clash: {e:?}"))?;
    ops.truncate(n + 1);
    Ok(ops)
}
