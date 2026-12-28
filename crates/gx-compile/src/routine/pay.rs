//! `gx-compile::routine::pay`: payments made as an instruction resolves (CR 118.12, 608.2c) as routine ops.
//!
//! A payment is two ops over one result register `rK` (1 paid, 0 not):
//!
//! ```text
//! PAY_COST rK, #j,      #F    ask: the payer chooses, when the cost can be paid now (118.12)
//! PAY_COST rK, #(16+j), #F    pay: when rK says yes, the cost is paid, else rK is 0
//! ```
//!
//! A payment that is not optional is the same pair with [`PAY_MUST`] (bit
//! 5) added to the ask's index: `#(32+j)`. The ask then pays at once
//! (neither op poses a question) and skips its paired pay op; `Cond::Paid`
//! still reads the register, so "if you do" says whether the cost was paid
//! (CR 118.12).
//!
//! A payment by another player (`Effect::PayBy`) adds [`PAY_PAYER`] (bit 7)
//! and the payer's register number in the high byte to both ops' index:
//! the payer's seat is put in that register first (CR 118.12). When the cost
//! is one object picked (a sacrifice, discard, tap or move of one), the pair
//! sits behind a test of the payer against the ability's controller: a payer
//! who is the controller as it resolves gets the pick list instead
//! (`pay_chosen::by_fork`, CR 608.2d).
//!
//! `j` (0 or 1) numbers the payment among the routine's, in order, and `#F`
//! is the offset of the payment's **cost entry** in the routine's constant
//! pool: its words are written by [`entry`] and read back by the program
//! build (`gx-bench` `real::pay`), which gives each entry to the engine as
//! a synthetic cost ability keyed by the routine and `j` (`gx-core`
//! `exec::pay`). The payment numbers a condition names (`Cond::Paid`) are
//! the numbers of the payments in routine order, which is the order of the
//! parser's results. [`cond`] copies a payment's register so a test
//! (`Not` rewrites its register) never changes it.
//!
//! The entry words: the number of legs, the mana pips as two words (eight
//! bytes, as `Pips`), then per leg its kind with its count in the high half
//! and its filter's words (`gx_prog::filter::Filter::encode`).
//!
//! An `{X}` in the cost (CR 107.3a, 118.12: "unless its controller pays {X}")
//! is one `X_MANA` leg whose count is the number of `{X}` symbols; the engine
//! adds the resolving object's announced X, that many times, to the generic
//! part as the payment is made (`gx-core` `exec::pay`). An `{X}` the text
//! defines ([`CostPart::ManaCounted`], CR 107.3c, 608.2h) is the same leg with
//! [`PAY_SCALE`]: the register holds one more than the value, as for an X the
//! payer picks (`pay_any`).
//!
//! Refused: a routine with more than two payments (`compile:pay count`), `{X}`
//! of an any-number or per-counter payment (`engine:pay X`), `{X}` or a per-counter scale beside a hybrid or Phyrexian symbol (`engine:flex pip in
//! resolving payment`), an any-amount payment of one (the same), a move of a target (`engine:cost names a target`), `{T}` or `{Q}` (`engine:pay tap`), counters other than
//! a fixed number of one kind from the source (`engine:pay counters`); a sacrifice of a target or of the
//! event group is no leg (the frame reads neither): one object the ability names, optional, is the
//! payer's pick (`pay_object`), as is a payment of one card milled this way (`pay_chosen`);
//! the card the source became exiled from its graveyard is one
//! `EXILE_FROM_GRAVEYARD` leg over the source's card (any other zone it became
//! in refuses `engine:cost move set`); a leg the
//! activation cost refuses refuses as it.

use super::{Compiled, Text};
use crate::filter::{self, Refusal, Site, Subtypes};
use gx_ir::cost::{CostPart, ManaCost};
use gx_ir::filter::{Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Zone};
use gx_ir::pay::{Pay, PayBy};
use gx_prog::spell::{self, Pips};

/// Payments a routine may make: the entry key's one spare bit (`j`).
pub const MAX_PER_ROUTINE: usize = 2;
/// The ask op's or bit in its `index` operand: set on the first option of a
/// mandatory `OneOf` payment (CR 118.8, 118.12), which asks only when the
/// second option is also payable and otherwise pays without asking.
pub const PAY_OR: u16 = 4;
/// The pay op's phase bit in its `index` operand: set for the paying op.
pub const PAY_PHASE: u16 = 16;
/// The ask op's must bit in its `index` operand: set for a payment that is
/// not optional, which pays at once (CR 118.12).
pub const PAY_MUST: u16 = 32;
/// The ask op's unless bit: the routine takes its consequence when the
/// payment was not made, `Cond::Not(Paid(n))` ("unless you pay", CR 118.12).
pub const PAY_UNLESS: u16 = 64;
/// Both ops' payer bit: the payer is the seat in the register numbered by
/// the `index` operand's high byte ([`PAYER_SHIFT`]), not the ability's
/// controller (`Effect::PayBy`, CR 118.12). Beside [`PAY_SCALE`] that byte
/// numbers the scale's register and the payer's seat is in the next one.
pub const PAY_PAYER: u16 = 128;
/// Where the payer's register number sits in the `index` operand.
pub const PAYER_SHIFT: u16 = 8;
/// Both ops' scale bit: the cost is paid once for each unit of the count in
/// the register numbered by the `index` operand's high byte, as for
/// [`PAY_PAYER`] (`Effect::PayPerCounter`, CR 702.24a); never beside it.
pub const PAY_SCALE: u16 = 1 << 13;

/// A mana part with hybrid or Phyrexian symbols: its pips into `p`, its symbols
/// into `legs`. `{X}` beside one is refused: the announce stage and the
/// announced X are never met together.
fn flex_part(m: &ManaCost, p: &mut Pips, legs: &mut Vec<spell::Leg>) -> Result<(), Refusal> {
    if m.x > 0 {
        return Err("engine:flex pip in resolving payment".into());
    }
    for (d, s) in p.iter_mut().zip(pips(m)) {
        *d = d.saturating_add(s);
    }
    legs.extend(crate::mech::flex_legs(m)?);
    Ok(())
}

/// The pips of a mana cost as the engine's eight bytes.
fn pips(m: &ManaCost) -> Pips {
    crate::layout::pips(m)
}

/// [`leg`] of a cost no routine makes: ward's, which its payer pays (CR 702.21a).
pub(crate) fn part_leg(part: &CostPart, st: &Subtypes) -> Result<spell::Leg, Refusal> {
    leg(part, st, None, false)
}

/// One cost part past mana as an engine leg (CR 118.3).
fn leg(
    part: &CostPart,
    st: &Subtypes,
    payer: Option<&PlayerRef>,
    scaled: bool,
) -> Result<spell::Leg, Refusal> {
    use spell::leg;
    let other = Filter::Not(Box::new(Filter::SameObject(ObjRef::Source)));
    Ok(match part {
        CostPart::Sacrifice {
            set: ObjSet::One(ObjRef::Source),
            ..
        } => spell::Leg {
            kind: leg::SACRIFICE_SELF,
            n: 1,
            filter: gx_prog::filter::Filter::ANY,
        },
        CostPart::Sacrifice {
            set:
                ObjSet::Zone {
                    zone: Zone::Battlefield,
                    players: None | Some(PlayerSet::One(PlayerRef::You)),
                    filter: f,
                },
            count,
        } => {
            let (kind, rest) = match f {
                x if *x == other => (leg::SACRIFICE_OTHER, Filter::Any),
                Filter::AllOf(v) if v.contains(&other) => (
                    leg::SACRIFICE_OTHER,
                    Filter::AllOf(v.iter().filter(|x| **x != other).cloned().collect()),
                ),
                x => (leg::SACRIFICE, x.clone()),
            };
            spell::Leg {
                kind,
                n: u16::from(*count),
                filter: filter::compile(&rest, Site::Other, st)?,
            }
        }
        // CR 301.5, 303.4, 701.21a: the object the source is attached to, and
        // the target and event group the payment's frame cannot read, refused
        // by name, as the activation's sacrifice leg does.
        CostPart::Sacrifice { .. } => crate::layout::parts::leg(part, st)?,
        CostPart::Discard {
            count,
            filter: f,
            random: false,
        } => spell::Leg {
            kind: leg::DISCARD,
            n: u16::from(*count),
            filter: filter::compile(f, Site::Other, st)?,
        },
        // CR 701.9b, 118.3: cards of the filter, picked at random by the
        // engine as an activation's cost does (`gx-core`
        // `activate::costs::random`).
        CostPart::Discard {
            count,
            filter: f,
            random: true,
        } => crate::layout::parts::random_discard(*count, f, st)?,
        // CR 107.14, 118.3, 118.12: energy counters off the payer, as an
        // activation's cost takes them (`gx-core` `activate::costs::energy`).
        CostPart::PayEnergy(_) => crate::layout::parts::leg(part, st)?,
        // CR 107.14, 107.1b: one energy a unit; the count scales it (`pay_any`).
        CostPart::PayEnergyAnyAmount | CostPart::PayEnergyOneOrMore => spell::Leg {
            kind: gx_prog::spell_legs::PAY_ENERGY,
            n: 1,
            filter: gx_prog::filter::Filter::ANY,
        },
        CostPart::PayLife(v) => life(part, v, st, scaled)?,
        // CR 118.3, 602.2b, 122.6: counters put on the payment's source, as an
        // activation cost does (`gx-core` `activate::costs::counters`).
        CostPart::PutCountersOnSource { .. } => crate::layout::parts::leg(part, st)?,
        // CR 118.3, 602.2b, 406.2: exile cards from the payer's graveyard.
        // A cost never targets (CR 601.2c): a move of a target is a lowering
        // defect, refused by name.
        CostPart::Move {
            set: ObjSet::One(ObjRef::Target(_)),
            ..
        } => return Err("engine:cost names a target".into()),
        CostPart::Move { set, count, to } => {
            let own = own_yard(set, payer);
            let set = own.as_ref().unwrap_or(set);
            match crate::layout::parts::yard_leg(set, *count, *to, st) {
                Some(r) => r?,
                // CR 118.3, 602.2b, 400.3, 406.2: a permanent the payer
                // controls, the source itself, or a card in the payer's hand
                // returns to hand or is exiled, as an activation's cost does.
                None if matches!(
                    set,
                    ObjSet::One(ObjRef::Source)
                        | ObjSet::Zone {
                            zone: Zone::Battlefield | Zone::Hand,
                            ..
                        }
                ) =>
                {
                    crate::layout::parts::move_leg(set, *count, *to, st)?
                }
                None => return Err(crate::layout::parts::move_set_reason(set, *to).into()),
            }
        }
        // CR 602.2b: tap untapped permanents the payer controls, as an
        // activation's cost does (`activate::costs::tap`).
        CostPart::TapUntapped { .. } => crate::layout::parts::leg(part, st)?,
        // CR 701.4a: behold one object with the quality, a permanent the
        // payer controls or a card in their hand (`gx-core`
        // `activate::costs::behold`).
        CostPart::Behold(f) => spell::Leg {
            kind: gx_prog::spell_legs::BEHOLD,
            n: 1,
            filter: filter::compile(f, Site::Other, st)?,
        },
        // CR 701.59a: graveyard cards of total mana value `n` or more.
        // CR 701.68a, 701.61a: blight and forage, as an activation's cost makes them.
        CostPart::CollectEvidence(_) | CostPart::Blight(_) | CostPart::OneOf(_) => {
            crate::layout::parts::leg(part, st)?
        }
        other => return Err(crate::layout::parts::part_reason(other).into()),
    })
}

/// A life payment's leg (CR 119.4): a fixed number, half the payer's life, or
/// (`scaled`, `line_value`) the amount the payment's register holds, read as it
/// is made (CR 118.12, 608.2c, `LIFE_VALUE`); never beside an any-of option,
/// which carries no such register.
fn life(
    part: &CostPart,
    v: &gx_ir::value::Value,
    st: &Subtypes,
    scaled: bool,
) -> Result<spell::Leg, Refusal> {
    let any = |kind, n| spell::Leg {
        kind,
        n,
        filter: gx_prog::filter::Filter::ANY,
    };
    Ok(match v {
        gx_ir::value::Value::Fixed(n) => any(
            spell::leg::LIFE,
            u16::try_from(*n).map_err(|_| "compile:life".to_owned())?,
        ),
        v if crate::layout::parts::is_half_life(v) => crate::layout::parts::leg(part, st)?,
        v if scaled && reads_value(v) => any(gx_prog::spell_legs::LIFE_VALUE, 1),
        _ => return Err("engine:cost life payment".into()),
    })
}

/// The payer's own graveyard (CR 406.2, 118.12): a graveyard set of the
/// player who pays (`payer`, a payment by another player) is the payer's own
/// graveyard, which the cost-only frame reads as "you"; `None` for any other
/// set, which keeps its own reading.
fn own_yard(set: &ObjSet, payer: Option<&PlayerRef>) -> Option<ObjSet> {
    let ObjSet::Zone {
        zone: Zone::Graveyard,
        players: Some(PlayerSet::One(who)),
        filter,
    } = set
    else {
        return None;
    };
    (payer? == who).then(|| ObjSet::Zone {
        zone: Zone::Graveyard,
        players: Some(PlayerSet::One(PlayerRef::You)),
        filter: filter.clone(),
    })
}

/// The leg of `n` `{X}` symbols (CR 107.3a).
fn x_leg(n: u8) -> spell::Leg {
    spell::Leg {
        kind: spell::leg::X_MANA,
        n: u16::from(n),
        filter: gx_prog::filter::Filter::ANY,
    }
}

/// Wrong compile (`CountedPaymentDropsFixed`): the fixed mana beside a counted
/// part is not asked for.
fn counted_part_dropped(m: &gx_ir::cost::ManaCost) -> bool {
    m.x > 0 && crate::toggle::on("counted-payment-drops-fixed")
}

/// The mana part `part` in the entry's `pips` and `legs`.
fn mana_part(
    part: &CostPart,
    scaled: bool,
    pips_of: &mut Pips,
    legs: &mut Vec<spell::Leg>,
) -> Result<(), Refusal> {
    let m = match part {
        // CR 107.4e, 118.13b: each hybrid or Phyrexian symbol is a
        // `FLEX_PIP` leg the payment's frame announces just before it pays.
        CostPart::Mana(m) if !m.flex.is_empty() => return flex_part(m, pips_of, legs),
        CostPart::ManaCounted { .. } if !scaled => {
            return Err(crate::layout::parts::part_reason(part).into());
        }
        CostPart::ManaCounted { mana, .. } if counted_part_dropped(mana) => {
            legs.push(x_leg(mana.x));
            return Ok(());
        }
        // CR 107.1b: one unit of the cost; the count scales it (`pay_any`).
        CostPart::ManaAnyNumberOfTimes(m) if m.x > 0 => return Err("engine:pay X".into()),
        CostPart::Mana(m)
        | CostPart::ManaChosenX(m)
        | CostPart::ManaCounted { mana: m, .. }
        | CostPart::ManaAnyNumberOfTimes(m) => m,
        _ => return Err("compile:not a mana part".into()),
    };
    for (d, s) in pips_of.iter_mut().zip(pips(m)) {
        *d = d.saturating_add(s);
    }
    // CR 107.3a, 118.12: "pays {X}", the X the resolving object
    // announced; the engine adds it to the generic part at payment.
    if m.x > 0 {
        let once = crate::toggle::on("counted-payment-one-for-each");
        legs.push(x_leg(if once { 1 } else { m.x }));
    }
    Ok(())
}

/// The words of `x`'s cost entry (see the module docs).
fn entry(
    x: &Pay,
    st: &Subtypes,
    became: Zone,
    payer: Option<&PlayerRef>,
    scaled: bool,
) -> Result<Vec<u32>, Refusal> {
    super::linked::refuse_paid_exile(&x.cost.parts)?;
    let mut p: Pips = [0; 8];
    let mut legs = Vec::new();
    for part in &x.cost.parts {
        match part {
            CostPart::Mana(_)
            | CostPart::ManaChosenX(_)
            | CostPart::ManaCounted { .. }
            | CostPart::ManaAnyNumberOfTimes(_) => mana_part(part, scaled, &mut p, &mut legs)?,
            CostPart::Tap | CostPart::Untap => return Err("engine:pay tap".into()),
            // CR 118.3, 122.6: the payment's synthetic ability has the routine's
            // source as its source (`gx-core` `exec::pay`), so the activation
            // cost's exact shape is the same leg; any other is refused.
            CostPart::RemoveCounters {
                from: ObjRef::Source,
                counter: Some(_),
                count: gx_ir::value::Value::Fixed(1..=255),
            } => legs.push(crate::layout::parts::leg(part, st)?),
            CostPart::RemoveCounters { .. } => return Err("engine:pay counters".into()),
            // CR 400.7, 118.3, 406.2: "exile it" of the card the source became,
            // found in its owner's graveyard, is the graveyard leg over the
            // source's card (the engine reads it at payment).
            CostPart::Move {
                set: ObjSet::One(ObjRef::SourceBecame),
                count: 1,
                to: gx_ir::effect::Destination::Exile,
            } if became == Zone::Graveyard => legs.push(spell::Leg {
                kind: gx_prog::spell_legs::EXILE_FROM_GRAVEYARD,
                n: 1,
                filter: filter::compile_with(
                    &Filter::SameObject(ObjRef::SourceCard),
                    Site::Cost,
                    st,
                    filter::fills::COST,
                )?,
            }),
            other => legs.push(leg(other, st, payer, scaled)?),
        }
    }
    // CR 107.3a: a payment during a resolution reads no announced X in a leg's filter.
    if legs.iter().any(|l| l.filter.reads_x()) {
        return Err(crate::filter::NUMBER.into());
    }
    crate::layout::parts::self_leaving_last(&mut legs);
    let word = |i: usize| {
        let b = |k: usize| u32::from(p.get(i + k).copied().unwrap_or(0));
        b(0) | b(1) << 8 | b(2) << 16 | b(3) << 24
    };
    let mut w = vec![legs.len() as u32, word(0), word(4)];
    for l in &legs {
        w.push(u32::from(l.kind) | u32::from(l.n) << 16);
        let at = w.len();
        w.resize(at + l.filter.words(), 0);
        if let Some(out) = w.get_mut(at..) {
            l.filter.encode(out);
        }
    }
    Ok(w)
}

/// The (register, phase, `j`) of each pay-family op already in `t`, in order.
fn ops(t: &Text<'_>) -> Vec<(u8, bool, u16)> {
    t.lines
        .iter()
        .filter_map(|l| {
            let rest = l.strip_prefix("PAY_COST r")?;
            let mut it = rest.split(", ");
            let r: u8 = it.next()?.parse().ok()?;
            let ix: u16 = it.next()?.strip_prefix('#')?.parse().ok()?;
            Some((r, ix & PAY_PHASE != 0, ix % PAY_PHASE))
        })
        .collect()
}

/// How many payment result registers `t` has so far, for [`results_since`].
pub(super) fn results_mark(t: &Text<'_>) -> (usize, usize) {
    (ops(t).iter().filter(|o| !o.1).count(), t.chosen_pays.len())
}

/// The result registers of the payments compiled since `mark`: what a
/// branch that skips them must leave 0, because a later `Cond::Paid` reads
/// them whether or not the branch ran (CR 118.12, 608.2c). A register is
/// scratch released before its payment, so it can hold any earlier value.
pub(super) fn results_since(t: &Text<'_>, mark: (usize, usize)) -> Vec<u8> {
    let asks = ops(t).into_iter().filter(|o| !o.1).map(|o| o.0);
    let chosen = t.chosen_pays.iter().map(|p| p.1);
    let mut v: Vec<u8> = asks.skip(mark.0).chain(chosen.skip(mark.1)).collect();
    v.sort_unstable();
    v.dedup();
    v
}

/// Zeroes registers `regs`.
pub(super) fn zero(regs: &[u8], t: &mut Text<'_>) {
    for r in regs {
        t.lines.push(format!("LOAD r{r}, #0"));
    }
}

/// Marks the payments of an `If`'s two arms, `at` their payment numbers at
/// the start, between and at the end, as closed: a payment made in one arm
/// writes its register only when that arm ran, so a `Cond::Paid` past the `If`
/// would read scratch (CR 118.12, 608.2c) and [`cond`] refuses it.
pub(super) fn close(c: &mut Compiled, at: [usize; 3]) {
    c.closed.extend([at[0]..at[1], at[1]..at[2]]);
}

/// The number `Cond::Paid` gives the next payment compiled (the payments before it in order).
pub(super) fn ordinal(t: &Text<'_>) -> usize {
    t.chosen_pays.len() + ops(t).iter().filter(|o| !o.1).count()
}

/// One past the highest scalar register holding a `PAY_COST` result read by a
/// later `Cond::Paid`, `unless`, or `Effect::Reflexive`.
pub(super) fn live_floor(t: &Text<'_>) -> u8 {
    ops(t)
        .into_iter()
        .filter(|o| !o.1)
        .map(|o| o.0 + 1)
        .max()
        .unwrap_or(0)
}

/// Compiles a payment `x` into `t`: the ask op, then the pay op (CR 118.12).
pub(super) fn line(x: &Pay, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    if super::pay_any::is(x) {
        return super::pay_any::line(x, c, t);
    }
    if let Some(r) = super::pay_chosen::line(x, c, t) {
        return r;
    }
    if let Some(r) = super::pay_object::line(x, None, c, t) {
        return r;
    }
    let scale = line_value(x, c, t)?;
    pair(x, c, t, scale, None)
}

/// Compiles a payment `x` that is not optional into `t` (CR 118.12): the
/// same ask op with [`PAY_MUST`], then the pay op the engine skips.
pub(super) fn line_must(x: &Pay, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    if super::pay_any::is(x) {
        return super::pay_any::line(x, c, t);
    }
    let scale = line_value(x, c, t)?;
    pair(x, c, t, PAY_MUST | scale, None)
}

/// Whether `v` is an amount a payment of life reads as it is made (CR 118.12,
/// 608.2c): a number bound earlier, a count or a computed number. A fixed
/// amount and half the payer's life are legs of their own; the announced X
/// (a pick, not a read) and the rest stay refused.
fn reads_value(v: &gx_ir::value::Value) -> bool {
    use gx_ir::{arith::Expr, value::Value};
    match v {
        Value::Bound(_) | Value::Count(_) => true,
        Value::Expr(e) => {
            !crate::layout::parts::is_half_life(v) && **e != Expr::IdentityColours(PlayerRef::You)
        }
        _ => false,
    }
}

/// "Pay life equal to ..." (CR 118.12, 608.2c, 119.4) and "pays {X}, where X
/// is ..." (CR 107.3c, 608.2h): the amount goes into a register as the payment
/// is reached and both ops carry [`PAY_SCALE`] with that register's number
/// above [`PAYER_SHIFT`]. The engine pays a life amount as the one
/// `LIFE_VALUE` leg's units, and an `{X}` as the register less one (the ops of
/// a picked X, `pay_any`). Returns the bits to add (0 when the cost reads no
/// amount). One such part, in a cost of that part alone.
fn line_value(x: &Pay, c: &mut Compiled, t: &mut Text<'_>) -> Result<u16, Refusal> {
    let mut it = x.cost.parts.iter().filter_map(|p| match p {
        CostPart::PayLife(v) if reads_value(v) => Some((v, false, "engine:cost life payment")),
        CostPart::ManaCounted { x, .. } => Some((x, true, crate::layout::parts::part_reason(p))),
        _ => None,
    });
    let Some((v, mana, reason)) = it.next() else {
        return Ok(0);
    };
    if it.next().is_some() || x.cost.parts.len() != 1 {
        return Err(reason.into());
    }
    let mark = t.next;
    let amount = super::value::amount(v, c, t)?;
    if mana {
        // What the count was made in is free again: the amount alone is kept.
        t.release(mark, c);
    }
    let r = t.reg()?;
    let scale = scale_by(r).map_err(|_| reason)?;
    if mana {
        // CR 107.1b: a value below 0 (a creature's power) is an X of 0.
        t.lines
            .push(if crate::toggle::on("counted-payment-is-one") {
                format!("LOAD r{r}, #1")
            } else if crate::toggle::on("counted-payment-below-zero") {
                format!("ADD r{r}, {amount}, #0")
            } else {
                format!("MAX r{r}, {amount}, #0")
            });
        t.lines.push(format!("ADD r{r}, r{r}, #1"));
    } else {
        t.lines.push(format!("MAX r{r}, {amount}, {amount}"));
    }
    Ok(scale)
}

/// The bits of a payment made once for each unit of register `r`. The index has room for a register
/// of the engine only: of a body lowered with more (`fit`), a higher one is refused.
pub(super) fn scale_by(r: u8) -> Result<u16, Refusal> {
    if u16::from(r) >= gx_prog::op::REGS {
        return Err(super::regs::FULL.into());
    }
    Ok(PAY_SCALE | u16::from(r) << PAYER_SHIFT)
}

/// Compiles a payment by another player `x` into `t` (CR 118.12): the
/// payer's seat goes into a register first, and both ops carry
/// [`PAY_PAYER`] with that register's number above [`PAYER_SHIFT`].
pub(super) fn line_by(x: &PayBy, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    if !x.must
        && let Some(r) = super::pay_object::line(&x.pay, Some(&x.payer), c, t)
    {
        return r;
    }
    let who = super::player(&x.payer, t)?;
    // CR 608.2b: a payer register can be dead (an illegal or unchosen target,
    // or a gone object). Skip the whole payment when it is, leaving the result
    // register dead so neither branch acts on it. The event's object is no
    // target: with no such player nobody pays, and the result is 0 (CR 118.12a).
    let unpaid = matches!(
        x.payer,
        PlayerRef::ControllerOf(ObjRef::EventSubject)
            | PlayerRef::OwnerOf(ObjRef::EventSubject)
            | PlayerRef::DefendingPlayerOf(ObjRef::EventSubject)
    );
    let guard = who.starts_with('r').then(|| {
        let at = t.pc();
        let body = at + 3 + usize::from(unpaid);
        t.lines.resize(body, String::new());
        (at, body)
    });
    // CR 608.2d, 118.12: a payer who is the ability's controller as it
    // resolves picks the one object from a list (`pay_chosen::by_fork`).
    let fork = if x.must {
        None
    } else {
        super::pay_chosen::by_fork(&x.pay, &who, c, t)?
    };
    let must = if x.must { PAY_MUST } else { 0 };
    // "Pay life equal to ...", by another player (CR 118.12, 608.2c): the
    // amount's register, then the payer's seat in the register after it.
    let scale = line_value(&x.pay, c, t)?;
    let mut r = who.strip_prefix('r').and_then(|n| n.parse::<u16>().ok());
    if scale != 0 || r.is_none() {
        let p = t.reg()?;
        if scale != 0 && u16::from(p) != (scale >> PAYER_SHIFT & 7) + 1 {
            return Err("engine:cost life payment".into());
        }
        t.lines.push(format!("MAX r{p}, {who}, {who}"));
        r = Some(u16::from(p));
    }
    let at = if scale != 0 {
        scale
    } else {
        r.unwrap_or(0) << PAYER_SHIFT
    };
    let k = entry_pair(
        &x.pay,
        c,
        t,
        must | PAY_PAYER | at,
        Some(&x.payer),
        |_, _| (),
    )?;
    if let Some(f) = fork {
        super::pay_chosen::by_join(&x.pay, f, k, c, t)?;
    }
    if let Some((at, body)) = guard {
        let end = t.pc();
        if let Some(slot) = t.lines.get_mut(at..body) {
            slot[0] = format!("EQ r{k}, {who}, {who}");
            slot[1] = format!("JUMP_IF r{k}, #{body}");
            if unpaid {
                slot[2] = format!("LOAD r{k}, #0");
            }
            slot[body - at - 1] = format!("JUMP #{end}");
        }
    }
    Ok(())
}

/// Compiles "you may pay `x` for each `k` counter on this" into `t` (CR
/// 702.24a): the count goes into a register first, read as the source is
/// now, and both ops carry [`PAY_SCALE`] with that register's number above
/// [`PAYER_SHIFT`]. Only a mana cost scales: a leg past mana refuses
/// `engine:pay per counter part`.
pub(super) fn line_per(
    x: &Pay,
    k: gx_ir::effect::Counter,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    if !x.cost.parts.iter().all(|p| matches!(p, CostPart::Mana(_))) {
        return Err("engine:pay per counter part".into());
    }
    if x.cost
        .parts
        .iter()
        .any(|p| matches!(p, CostPart::Mana(m) if m.x > 0))
    {
        return Err("engine:pay X".into());
    }
    // CR 118.13b: a symbol is chosen once, as the cost is paid; a cost paid
    // once for each counter would announce it once for all of them.
    if x.cost
        .parts
        .iter()
        .any(|p| matches!(p, CostPart::Mana(m) if !m.flex.is_empty()))
    {
        return Err("engine:flex pip in resolving payment".into());
    }
    let id = super::counter::of(k)?;
    let r = t.reg()?;
    t.lines
        .push(format!("COUNT_COUNTERS r{r}, ctx.self, #{id}"));
    pair(x, c, t, scale_by(r)?, None)
}

/// The pair of ops one payment is: the ask op whose `index` carries `bit`
/// (0, or [`PAY_MUST`], with [`PAY_PAYER`] and its register for another
/// payer), then the pay op (which repeats the payer bits). A `[CostPart::OneOf]`
/// of two options uses both payment slots (`j = 0` and `j = 1`) over one result
/// register, jumping past the second option when the first is paid (CR 118.8).
fn pair(
    x: &Pay,
    c: &mut Compiled,
    t: &mut Text<'_>,
    bit: u16,
    who: Option<&PlayerRef>,
) -> Result<(), Refusal> {
    entry_pair(x, c, t, bit, who, |_, _| ()).map(|_| ())
}

/// [`pair`] with `between` run after the ask op, given the result register
/// (which it returns): the ops that read the ask's answer (`pay_any`).
pub(super) fn entry_pair(
    x: &Pay,
    c: &mut Compiled,
    t: &mut Text<'_>,
    bit: u16,
    who: Option<&PlayerRef>,
    between: impl FnOnce(&mut Text<'_>, u8),
) -> Result<u8, Refusal> {
    let j = ops(t).iter().filter(|o| !o.1).count();
    if let [CostPart::OneOf(opts)] = x.cost.parts.as_slice() {
        return pair_one_of(opts, c, t, bit, j, who);
    }
    if j >= MAX_PER_ROUTINE {
        return Err("compile:pay count".into());
    }
    let words = entry(x, t.st, t.became, who, bit & PAY_SCALE != 0)?;
    let off = c.words.len();
    c.words.extend(words);
    let k = t.reg()?;
    t.lines.push(format!(
        "PAY_COST r{k}, #{}, #@F{off}",
        usize::from(bit) + j
    ));
    between(t, k);
    let payer = bit & (PAY_PAYER | 0xff00);
    t.lines.push(format!(
        "PAY_COST r{k}, #{}, #@F{off}",
        usize::from(PAY_PHASE | payer) + j
    ));
    Ok(k)
}

/// Compiles `[CostPart::OneOf([a, b])]` into two `PAY_COST` pairs (`j = 0`,
/// `j = 1`) over one result register (CR 118.8, 118.12).
fn pair_one_of(
    opts: &[gx_ir::cost::Cost],
    c: &mut Compiled,
    t: &mut Text<'_>,
    bit: u16,
    j: usize,
    who: Option<&PlayerRef>,
) -> Result<u8, Refusal> {
    let [a, b] = opts else {
        return Err("engine:cost part one of arity".into());
    };
    if j != 0 {
        return Err("compile:pay count".into());
    }
    let wa = entry(&Pay { cost: a.clone() }, t.st, t.became, who, false)?;
    let wb = entry(&Pay { cost: b.clone() }, t.st, t.became, who, false)?;
    let off_a = c.words.len();
    c.words.extend(wa);
    let off_b = c.words.len();
    c.words.extend(wb);
    let k = t.reg()?;
    let payer = bit & (PAY_PAYER | 0xff00);
    let must = bit & PAY_MUST != 0;
    let ask_a = payer | if must { PAY_OR } else { 0 };
    let ask_b = payer | if must { PAY_MUST } else { 0 } | 1;
    t.lines.push(format!("PAY_COST r{k}, #{ask_a}, #@F{off_a}"));
    t.lines
        .push(format!("PAY_COST r{k}, #{}, #@F{off_a}", PAY_PHASE | payer));
    let after = t.lines.len() + 3;
    t.lines.push(format!("JUMP_IF r{k}, #{after}"));
    t.lines.push(format!("PAY_COST r{k}, #{ask_b}, #@F{off_b}"));
    t.lines.push(format!(
        "PAY_COST r{k}, #{}, #@F{off_b}",
        PAY_PHASE | payer | 1
    ));
    Ok(k)
}

/// Whether the cost entry pay-family `line` names is mana alone (no leg but
/// one that counts an `{X}`): a payer can always leave it unpaid by activating
/// no mana ability (CR 118.3c).
fn mana_alone(line: &str, c: &Compiled) -> bool {
    let off = line
        .rsplit_once("#@F")
        .and_then(|(_, o)| o.parse::<usize>().ok());
    let word = |i: usize| off.and_then(|o| c.words.get(o + i)).copied();
    match word(0) {
        Some(0) => true,
        Some(1) => word(3).is_some_and(|w| w as u16 == u16::from(spell::leg::X_MANA)),
        _ => false,
    }
}

/// Marks payment `n`'s ask(s) with [`PAY_UNLESS`] when `x` is its `Cond::Paid`
/// (the caller compiles a `Not` around it). A must payment of mana alone whose
/// "if you don't" is read here is asked too: the payer may decline by
/// activating no mana ability, and the declined payment takes the consequence
/// (CR 118.12, 118.3c), so [`PAY_MUST`] comes off its ask. Any other must
/// payment (energy, a card moved, read by an "if you can't") is made whenever
/// it can be: it poses no ask (CR 118.12, 608.2d).
pub(super) fn unless(x: &gx_ir::flow::Cond, c: &mut Compiled, t: &mut Text<'_>) {
    let gx_ir::flow::Cond::Paid(n) = x else {
        return;
    };
    if let Some(&(_, paid)) = t.chosen_pays.iter().find(|p| p.0 == usize::from(*n)) {
        super::pay_object::mark_unless(paid, c, t);
        return;
    }
    let prior = t
        .chosen_pays
        .iter()
        .filter(|p| p.0 < usize::from(*n))
        .count();
    let Some(reg) = ops(t)
        .into_iter()
        .filter(|o| !o.1)
        .nth(usize::from(*n).saturating_sub(prior))
        .map(|o| o.0)
    else {
        return;
    };
    let prefix = format!("PAY_COST r{reg}, ");
    for line in &mut t.lines {
        if !line.starts_with(&prefix) {
            continue;
        }
        let Some(ix) = ops_ix(line).filter(|ix| ix & (PAY_PHASE | PAY_OR) == 0) else {
            continue;
        };
        // Wrong engine (scenario mutant): any must payment may be declined.
        if ix & PAY_MUST != 0 && !mana_alone(line, c) && !crate::toggle::on("must-payment-declined")
        {
            continue;
        }
        let from = format!(", #{ix}, ");
        // Wrong engine (scenario mutant): the payment stays mandatory.
        let to = if crate::toggle::on("pay-if-you-dont-forced") {
            ix
        } else {
            (ix & !PAY_MUST) | PAY_UNLESS
        };
        *line = line.replacen(&from, &format!(", #{to}, "), 1);
    }
}

/// The `index` immediate of a pay-family line.
fn ops_ix(l: &str) -> Option<u16> {
    let rest = l.strip_prefix("PAY_COST r")?;
    rest.split(", ").nth(1)?.strip_prefix('#')?.parse().ok()
}

/// The register that holds 1 when payment `n` was made, 0 otherwise (CR
/// 118.12, 608.2c), for `Cond::Paid`: a copy of the payment's own.
pub(super) fn cond(n: u8, c: &mut Compiled, t: &mut Text<'_>) -> Result<String, Refusal> {
    if c.closed.iter().any(|r| r.contains(&usize::from(n))) {
        return Err("compile:payment in a skipped branch".into());
    }
    // A payment made by a pick (`pay_chosen`) has its number and register kept.
    if let Some(&(_, k)) = t.chosen_pays.iter().find(|p| p.0 == usize::from(n)) {
        let d = t.reg()?;
        t.lines.push(format!("MAX r{d}, r{k}, r{k}"));
        return Ok(format!("r{d}"));
    }
    let prior = t
        .chosen_pays
        .iter()
        .filter(|p| p.0 < usize::from(n))
        .count();
    let asks: Vec<u8> = ops(t).iter().filter(|o| !o.1).map(|o| o.0).collect();
    let Some(&k) = asks.get(usize::from(n).saturating_sub(prior)) else {
        return Err("compile:payment number".into());
    };
    let d = t.reg()?;
    t.lines.push(format!("MAX r{d}, r{k}, r{k}"));
    Ok(format!("r{d}"))
}

/// Payment effects (CR 118.3, 118.12).
pub(super) fn dispatch(
    e: &gx_ir::effect::Effect,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    match e {
        gx_ir::effect::Effect::Pay(x) => line(x, c, t),
        gx_ir::effect::Effect::PayMust(x) => line_must(x, c, t),
        gx_ir::effect::Effect::PayBy(x) => line_by(x, c, t),
        gx_ir::effect::Effect::PayPerCounter(x, k) => line_per(x, *k, c, t),
        _ => Err("compile:not a pay line".into()),
    }
}
