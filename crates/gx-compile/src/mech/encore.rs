//! `gx-compile::mech::encore`: encore (CR 702.141a) as an ability row its
//! owner's graveyard works.
//!
//! `Keyword::Encore(cost)` becomes one [`AbilityRow`] with `zone` graveyard, the
//! mana cost, the self-exile leg (a cost, so a countered ability still exiled
//! the card, CR 602.2b) and sorcery timing (CR 602.5d). The routine:
//!
//! 1. `FOR_EACH_SEAT` over the live opponents as it resolves (CR 800.4a): one
//!    `CREATE_TOKEN_COPY` of the source's last known values (CR 608.2h, 707.2)
//!    for each, in one batch so each sees the others enter (CR 608.2f), into
//!    `s0`, the tokens a replacement adds into `s1` (CR 614.1a, 614.6); the seats
//!    ride a base-16 list in `r1` (digit `seat + 1`).
//! 2. Each token, in the order made: effect 0 (haste, CR 702.10b) and effect 1,
//!    the marked rule part "attacks that player this turn if able", its seat
//!    in `r7` (CR 508.1d, `gx-core::control::combat::require`).
//!    An added token gets haste; an added creature also the requirement, for an
//!    opponent its controller chooses when there are several.
//! 3. One `DELAY` of `ENCORE_SAC` at the next end step holds `s0` and
//!    sacrifices the tokens still under the controller's control (CR 603.7,
//!    701.21a). With no opponent left nothing is made and nothing delayed.
//!
//! Each wrong-compile branch sits behind `toggle::on` (scenario mutants).

use crate::cycling::unearth::Tables;
use crate::effects::{self, EffectPart};
use crate::filter::{Refusal, Subtypes};
use crate::layout::{AbilityRow, MAX_ABILITIES, Row, pips};
use crate::rule::ATTACK_PLAYER;
use crate::statics::Op;
use crate::toggle;
use gx_ir::cost::ManaCost;
use gx_prog::filter::seats;
use gx_prog::spell;

/// The engine's end-step sacrifice routine (`gx-core::marks::routine::ENCORE_SAC`).
pub const ROUTINE: u16 = 0x7F4A;
const HELD: u16 = super::myriad::HELD;
/// The delayed record's key: a `StepBegin` (39) of the end step (10 + 1), once.
pub const KEY: u16 = 39 | 1 << 7 | (10 + 1) << 8;
/// `ADD_EFFECT`'s duration for "this turn" (`gx-state::event::emit::ce::dur`).
const THIS_TURN: u16 = effects::END_OF_TURN;

/// `r7` = the low base-16 digit of `r6`, `r6` = the rest (`r2` is scratch).
fn pop(l: &mut Vec<String>) {
    l.push("DIV r2, r6, #16".into());
    l.push("MUL r7, r2, #16".into());
    l.push("SUB r7, r6, r7".into());
    l.push("LOAD r6, r2".into());
}

fn text(creature: usize) -> String {
    let mut l: Vec<String> = vec![
        "LOAD r1, #0".into(),
        "LOAD r0, #1".into(),
        "LOAD r4, #0".into(),
    ];
    let extras = toggle::on("encore-extras-are-copies");
    let by_name = !extras && toggle::on("encore-copies-by-name");
    let set = if by_name { "s1" } else { "s0" };
    let held_set = if by_name { super::myriad::S1 } else { 0 };
    let left_out = toggle::on("encore-added-token-left-out");
    let split = super::myriad::collect(&mut l, extras, by_name, left_out);
    l.push("BATCH_OPEN".into());
    // Scoped wrong compile (CR 702.141a): one token, for the next player only.
    let one = toggle::on("encore-one-token");
    let head = l.len();
    l.push(if one {
        "LOAD r3, #1".into()
    } else {
        String::new()
    });
    l.push("CREATE_TOKEN_COPY r5, ctx.self, ctx.controller".into());
    super::myriad::first_copy(&mut l, 7, by_name);
    l.push("ADD r2, r3, #1".into());
    l.push("MUL r2, r2, r0".into());
    l.push("ADD r1, r1, r2".into());
    l.push("MUL r0, r0, #16".into());
    l.push("ADD r4, r4, #1".into());
    if !one {
        l.push(format!("NEXT #{head}"));
        l[head] = format!("FOR_EACH_SEAT r3, #{}, #{}", seats::OPPONENTS, l.len());
    }
    l.push("BATCH_CLOSE".into());
    super::myriad::only_copies(&mut l, 7, by_name);
    // 2: each token, in the order made, with the seat its original was made
    // for: a replacement that makes more tokens (CR 614.1a) makes the same
    // number for every seat, the copies of one original following it, so the
    // seat changes after every `r0` tokens (CR 608.2f).
    l.push(format!("COUNT_SET r2, {set}, #0"));
    l.push("MAX r4, r4, #1".into());
    l.push("DIV r0, r2, r4".into());
    // Scoped wrong compile (CR 702.141a): one seat for each token, in order.
    if toggle::on("encore-pairs-by-position") {
        l.push("LOAD r0, #1".into());
    }
    l.push("LOAD r4, #0".into());
    l.push("LOAD r6, r1".into());
    let each = l.len();
    l.push(String::new());
    l.push(format!("JUMP_IF r4, #{}", l.len() + 7));
    pop(&mut l);
    l.push("SUB r7, r7, #1".into());
    l.push("LOAD r4, r0".into());
    l.push("SUB r4, r4, #1".into());
    haste(&mut l);
    must_attack(&mut l);
    l.push(format!("NEXT #{each}"));
    l[each] = format!("FOR_EACH_IN r5, {set}, #{}", l.len());
    // The tokens a replacement added are the effect's too (CR 614.6): haste,
    // a requirement to attack one of the opponents, and the sacrifice.
    if split {
        super::myriad::added(&mut l, creature, haste, must_attack);
    }
    // 3: the tokens are sacrificed at the next end step, together.
    // Scoped wrong compile (CR 702.141a): they stay.
    if !toggle::on("encore-tokens-stay") {
        l.push(format!("JUMP_IF_NOT r1, #{}", l.len() + 2));
        l.push(format!("DELAY #{ROUTINE}, #0, #{}", KEY | HELD | held_set));
    }
    l.push("RET".into());
    l.join("\n")
}

/// The token in `r5` gains haste (CR 702.141a).
fn haste(l: &mut Vec<String>) {
    l.push("ADD_EFFECT #0, r5, #0".into());
}

/// The token in `r5` attacks the seat in `r7` this turn if able (CR 702.141a,
/// 508.1d).
fn must_attack(l: &mut Vec<String>) {
    l.push(format!("ADD_EFFECT #{}, r5, #{THIS_TURN}", effects::SLOT));
}

/// The effect table: effect 0 haste, effect 1 the attack requirement (CR 508.1d).
pub fn table(st: &Subtypes) -> Result<effects::Table, Refusal> {
    let mut t = crate::cycling::unearth::table(st)?;
    t.push(vec![EffectPart::new(Op::Rule(ATTACK_PLAYER), true)]);
    Ok(t)
}

/// Compiles `Keyword::Encore(m)` into `row` and its tables.
pub(crate) fn keyword(
    m: &ManaCost,
    row: &mut Row,
    st: &Subtypes,
    (ta, ea): Tables<'_>,
) -> Result<(), Refusal> {
    if m.x > 0 {
        return Err("engine:encore cost".into());
    }
    if row.abilities.len() == MAX_ABILITIES {
        return Err("engine:ability count".into());
    }
    let legs = crate::mech::flex_pips(m)
        .iter()
        .map(|f| spell::Leg {
            kind: spell::leg::FLEX_PIP,
            n: f.pack(),
            filter: gx_prog::filter::Filter::ANY,
        })
        .collect::<Vec<_>>();
    row.abilities
        .push(ability(pips(m), legs, crate::cycling::GRAVEYARD)?);
    ta.resize(row.abilities.len(), Vec::new());
    ea.resize(row.abilities.len(), Vec::new());
    if let Some(e) = ea.last_mut() {
        *e = table(st)?;
    }
    Ok(())
}

/// Granted encore whose cost is the grantee's own mana cost (CR 702.141a,
/// 118.6, 113.6b, 613.1f): the row a static names, its zone a graveyard's
/// marked [`GRANTED`](crate::cycling::GRANTED), so the granting card works no
/// such ability itself. The source's mana cost is the
/// [`MANA_COST_OF_SOURCE`](gx_prog::spell_legs::MANA_COST_OF_SOURCE) leg, which
/// comes before the exile leg: the cost is read from the card while it is still
/// in the graveyard (CR 601.2f, 602.2b). Any other cost refuses by name.
pub(crate) fn granted(c: &gx_ir::cost::Cost) -> Result<AbilityRow, Refusal> {
    let [gx_ir::cost::CostPart::ManaCostOf(gx_ir::filter::ObjRef::Source)] = c.parts.as_slice()
    else {
        return Err("engine:encore cost".into());
    };
    let mut legs = Vec::new();
    // Scoped wrong compile (CR 702.141a, 602.2b): the encore cost is free.
    if !toggle::on("granted-encore-cost-free") {
        legs.push(spell::Leg {
            kind: gx_prog::spell_legs::MANA_COST_OF_SOURCE,
            n: 0,
            filter: gx_prog::filter::Filter::ANY,
        });
    }
    ability(
        [0; 8],
        legs,
        crate::cycling::GRAVEYARD | crate::cycling::GRANTED,
    )
}

/// The encore row: mana `cost`, the cost legs `legs` and then the self-exile
/// leg (a cost, so a countered ability still exiled the card, CR 602.2b),
/// sorcery timing (CR 602.5d) and the routine, worked from `zone`.
fn ability(cost: spell::Pips, mut legs: Vec<spell::Leg>, zone: u8) -> Result<AbilityRow, Refusal> {
    // The card is exiled as a cost (CR 702.141a, 602.2b).
    // Scoped wrong compile (CR 702.141): the card stays in the graveyard.
    if !toggle::on("encore-keeps-card") {
        legs.push(spell::Leg {
            kind: gx_prog::spell_legs::MOVE_SELF_EXILE,
            n: 1,
            filter: gx_prog::filter::Filter::ANY,
        });
    }
    if legs.len() > crate::layout::MAX_FLEX + 1 {
        return Err("engine:flex pip in ability cost".into());
    }
    let mut words = Vec::new();
    let creature = super::myriad::push_creature(&mut words)?;
    Ok(AbilityRow {
        cost,
        ops: crate::routine::assemble_text(&text(creature))?,
        words,
        // 2 set registers (high nibble): `s0` the copies, `s1` the added
        // tokens; 8 scalar registers.
        regs: 2 << 4 | 8,
        sorcery: true,
        legs,
        zone,
        ..AbilityRow::default()
    })
}
