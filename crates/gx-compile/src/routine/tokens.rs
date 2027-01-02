//! `gx-compile::routine::tokens`: "create N tokens" as `CREATE_TOKEN` ops
//! (CR 111.1, 111.2, 701.7a).
//!
//! The token's card is the immediate `#J`: a placeholder, the index of this
//! effect among the routine's token-making effects, which the program
//! replaces with the card id of the token face it serves when it links the
//! routine (`crate::tokens`). Every token of one effect
//! is created in one batch (D4, 608.2c), owned and controlled by the
//! player the effect names (CR 111.2). Inside an enclosing simultaneous batch
//! (a for-each-player body that creates objects, `players::line`), the effect
//! emits its lines without their own `BATCH_OPEN`/`BATCH_CLOSE`, exactly as
//! `each_obj` does with its `alone` flag:
//!
//! | count | ops |
//! |---|---|
//! | 1 | `CREATE_TOKEN rD, #J, who` |
//! | 2 to [`UNROLL`], none with an effect as it enters | `BATCH_OPEN`, that many `CREATE_TOKEN`, `BATCH_CLOSE` |
//! | more, X, count or expr | evaluate count, then `BATCH_OPEN`, countdown loop on `rN` (`LE` against 0, CR 107.1b), `BATCH_CLOSE` |
//!
//! The two batched rows omit the pair when a batch is already open. A tapped
//! creation (`TokenFace::tapped`) compiles the same ops.

use super::{Compiled, Text, amount, player};
use crate::filter::Refusal;
use gx_ir::effect::Effect;
use gx_ir::filter::ObjRef;
use gx_ir::tokens::{CreateTokens, EnterState, TokensEnter};
use gx_ir::value::Value;
use gx_prog::filter::{prop, seats};
use gx_prog::op::next_attack;

/// Fixed counts up to this are unrolled; past it, a loop.
pub const UNROLL: u16 = 4;

/// The token-making effects already compiled into this routine: one
/// `CREATE_TOKEN` placeholder per effect.
pub(super) fn made(t: &Text<'_>) -> usize {
    let mut ks: Vec<&str> = t
        .lines
        .iter()
        .filter_map(|l| {
            // An emblem (CR 114.1) shares the numbering: its face is the
            // routine's next one, `CREATE_EMBLEM #J, who`.
            l.strip_prefix("CREATE_TOKEN ")
                .or_else(|| l.strip_prefix("CREATE_TOKEN_SIZED "))
                .and_then(|l| l.split(", ").nth(1))
                .or_else(|| {
                    l.strip_prefix("CREATE_EMBLEM ")
                        .and_then(|l| l.split(", ").next())
                })
                // The Ring's emblem (CR 701.54c): the third operand of the
                // `DESIGNATE seat, RING_TEMPT_STEP, #J` of a tempt.
                .or_else(|| {
                    let l = l.strip_prefix("DESIGNATE ")?;
                    let l =
                        l.split_once(&format!(", #{}, ", super::keyword_act::RING_TEMPT_STEP))?;
                    Some(l.1)
                })
        })
        .collect();
    ks.sort_unstable();
    ks.dedup();
    ks.len()
}

/// Compiles one token-making effect. A face that is made tapped (CR 614.1d) is marked so in the program
/// (`crate::tokens::body`): `CREATE_TOKEN` puts it onto the battlefield tapped, with no `Tap` event.
pub(super) fn line(k: &CreateTokens, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let fixed = match &k.count {
        Value::Fixed(n) => Some(u16::try_from(*n).map_err(|_| "compile:negative amount")?),
        _ => None,
    };
    if fixed == Some(0) {
        return Ok(());
    }
    let from = match fixed {
        Some(n) if n <= UNROLL => None,
        _ => Some(amount(&k.count, c, t)?),
    };
    let j = made(t);
    let mut who = player(&k.who, t)?;
    // Wrong compile (scenario mutant, CR 111.2): the next seat creates the tokens.
    if crate::toggle::on("tokens-under-the-next-seat") {
        let next = t.reg()?;
        t.lines.push(format!("ADD r{next}, {who}, #1"));
        who = format!("r{next}");
    }
    // No compiled routine reads this destination: every creation shares one
    // register, so an unrolled investigate fits (CR 701.16a).
    let d = token_dest(t)?;
    let op = format!("CREATE_TOKEN r{d}, #{j}, {who}");
    copies(op, d, (fixed, from), t)
}

/// `op`, which makes one token in register `d`, so many times as one event, each token with what the
/// effects behind the creation say it enters with ([`super::entering`]).
pub(super) fn copies(
    op: String,
    d: u8,
    (fixed, from): (Option<u16>, Option<String>),
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let mut ops = vec![op];
    super::entering::with(&super::entering::take(t), &format!("r{d}"), &mut ops);
    let batch = !t.batched && (fixed != Some(1) || ops.len() > 1);
    // An effect of its own is one line for however many tokens have it: the line is the row's (`effects::next_part`).
    let once = ops.iter().any(|l| l.starts_with("ADD_EFFECT "));
    let few = fixed.filter(|&n| n <= UNROLL && (n == 1 || !once));
    let count = match few {
        Some(_) => None,
        None => Some((t.reg()?, t.reg()?)),
    };
    if batch {
        t.lines.push("BATCH_OPEN".into());
    }
    for _ in 0..few.unwrap_or(0) {
        t.lines.extend_from_slice(&ops);
    }
    if let Some((left, done)) = count {
        let from = from.unwrap_or_else(|| format!("#{}", fixed.unwrap_or(0)));
        t.lines.push(format!("LOAD r{left}, {from}"));
        let head = t.pc();
        t.lines.push(format!("LE r{done}, r{left}, #0"));
        let exit = head + 4 + ops.len();
        t.lines.push(format!("JUMP_IF r{done}, #{exit}"));
        t.lines.append(&mut ops);
        t.lines.push(format!("SUB r{left}, r{left}, #1"));
        t.lines.push(format!("JUMP #{head}"));
    }
    if batch {
        t.lines.push("BATCH_CLOSE".into());
    }
    Ok(())
}

/// "Create an X/X token, where X is ..." (CR 111.3, 208.2, 608.2h): one token
/// whose power and toughness are the numbers (one when they are equal), read
/// once, power first, as it is made: `LOAD rP, <power>`; `LOAD rT, <toughness>`;
/// `CREATE_TOKEN_SIZED #(dst | rP << 3 [| rT << 6 | 512]), #J, who`. A number
/// below 0 is 0 (CR 107.1b, the op's). Several tokens (a fixed count, or a
/// number as for [`line`]) are that op again in one batch, each of the one size
/// read before; registers past the op's three bits refuse.
pub(super) fn line_sized(
    k: &CreateTokens,
    (p, n): (&Value, &Value),
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    // Scoped wrong compile (CR 111.1, 608.2c): only one token is made, whatever the count.
    let count = if crate::toggle::on("token-sized-count-one") {
        &Value::Fixed(1)
    } else {
        &k.count
    };
    let fixed = match count {
        Value::Fixed(n) => Some(u16::try_from(*n).map_err(|_| "compile:negative amount")?),
        _ => None,
    };
    if fixed == Some(0) {
        return Ok(());
    }
    // Scoped wrong compile (CR 111.3, 208.2): the number is never read, the size is 1.
    let lost = crate::toggle::on("token-sized-number-lost");
    let load = |v: &Value, c: &mut Compiled, t: &mut Text<'_>| -> Result<u8, Refusal> {
        let from = if lost {
            "#1".to_owned()
        } else {
            amount(v, c, t)?
        };
        let r = t.reg()?;
        t.lines.push(format!("LOAD r{r}, {from}"));
        Ok(r)
    };
    let power = load(p, c, t)?;
    // Scoped wrong compile (CR 208.2): the toughness is the power.
    let same = p == n || crate::toggle::on("token-sized-toughness-is-power");
    let tough = if same { power } else { load(n, c, t)? };
    let d = t.reg()?;
    if power > 7 || tough > 7 || d > 7 {
        return Err("engine:token sized registers".into());
    }
    let j = made(t);
    let who = player(&k.who, t)?;
    let pack = if same {
        gx_prog::copy::pack_sized(d, power)
    } else {
        gx_prog::copy::pack_sized_pt(d, power, tough)
    };
    let op = format!("CREATE_TOKEN_SIZED #{pack}, #{j}, {who}");
    // Every token of the effect has the one size read above and enters in one
    // batch (CR 111.3, 608.2c); a count other than one is the plain
    // creation's unrolled run or countdown loop.
    let alone = t.batched;
    let batch = |t: &mut Text<'_>, line: &str| {
        if !alone {
            t.lines.push(line.into());
        }
    };
    match fixed {
        Some(1) => t.lines.push(op),
        Some(n) if n <= UNROLL => {
            batch(t, "BATCH_OPEN");
            for _ in 0..n {
                t.lines.push(op.clone());
            }
            batch(t, "BATCH_CLOSE");
        }
        _ => {
            let from = match fixed {
                Some(n) => format!("#{n}"),
                None => amount(count, c, t)?,
            };
            let (left, done) = (t.reg()?, t.reg()?);
            batch(t, "BATCH_OPEN");
            t.lines.push(format!("LOAD r{left}, {from}"));
            let head = t.pc();
            // Scoped wrong compile (CR 111.1): the countdown stops at 1, one token short.
            let stop = u8::from(crate::toggle::on("token-sized-count-short"));
            t.lines.push(format!("LE r{done}, r{left}, #{stop}"));
            t.lines.push(format!("JUMP_IF r{done}, #{}", head + 5));
            t.lines.push(op);
            t.lines.push(format!("SUB r{left}, r{left}, #1"));
            t.lines.push(format!("JUMP #{head}"));
            batch(t, "BATCH_CLOSE");
        }
    }
    Ok(())
}

/// Compiles creating one token and attaching the source to it (CR 702.92a).
///
/// A replacement can add to the tokens the instruction makes (CR 614.1a,
/// 614.6): the creation collects them into a set register, those the source
/// cannot be attached to as it resolves leave it (CR 301.5, 701.3a, 608.2d), and
/// with two or more left the source's controller, not the ability's, picks the
/// one it is attached to (CR 301.5c). One asks nothing; none, or a source that
/// has left, attaches nothing.
///
/// Limitation of this compile, not a rule: inside a batch, which a choice would
/// split, the source goes to the token of the instruction itself.
pub(super) fn line_and_attach(
    k: &CreateTokens,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    if k.count != Value::Fixed(1) {
        return Err("engine:living weapon count".into());
    }
    let j = made(t);
    let who = player(&k.who, t)?;
    let d = t.reg()?;
    let make = format!("CREATE_TOKEN r{d}, #{j}, {who}");
    // Scoped wrong compile (CR 614.6, 608.2d): the source goes to the token of
    // the instruction itself, and nothing is asked.
    if t.batched || crate::toggle::on("token-attach-ignores-added") {
        t.lines.push(make);
        t.lines.push(format!("ATTACH_TO ctx.self, r{d}"));
        return Ok(());
    }
    let s = super::sacrifice::free_set(t, "token attach")?;
    t.lines.push(format!("COLLECT_NEXT s{s}"));
    t.lines.push(make);
    // Scoped wrong compile (CR 301.5, 608.2d): a token that is no creature is a
    // choice too.
    if !crate::toggle::on("token-attach-keeps-noncreature") {
        t.lines.push(format!("SET_OP s{s}, s{s}, #5"));
    }
    t.lines.push(format!("COUNT_SET r{d}, s{s}, #0"));
    t.lines.push(format!("LE r{d}, r{d}, #1"));
    let one = t.pc();
    t.lines.push(String::new());
    // Scoped wrong compile (CR 301.5c): the ability's controller picks.
    let seat = if crate::toggle::on("token-attach-ability-controller-picks") {
        "ctx.controller".to_owned()
    } else {
        t.lines
            .push(format!("GET r{d}, ctx.self, #{}", prop::CONTROLLER));
        format!("r{d}")
    };
    super::operand::emit_choose_hand_word(d, &seat, 1, 1, gx_prog::op::choose_hand::AMONG, c, t);
    t.lines.push(format!("CHOOSE_HAND r{s}, #0, r{d}"));
    let head = t.pc();
    t.lines.push(String::new());
    t.lines.push(format!("ATTACH_TO ctx.self, r{d}"));
    t.lines.push(format!("NEXT #{head}"));
    let end = t.pc();
    if let Some(l) = t.lines.get_mut(one) {
        *l = format!("JUMP_IF r{d}, #{head}");
    }
    if let Some(l) = t.lines.get_mut(head) {
        *l = format!("FOR_EACH_IN r{d}, s{s}, #{end}");
    }
    Ok(())
}

/// Emits one or more `CREATE_TOKEN` + `ATTACH_TO` pairs inside an open batch.
fn emit_attached(
    (d, j): (u8, usize),
    (who, host): (&str, &str),
    (fixed, from): (Option<u16>, Option<&str>),
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let make = format!("CREATE_TOKEN r{d}, #{j}, {who}");
    let bind = format!("ATTACH_TO r{d}, {host}");
    if let Some(n) = fixed.filter(|&n| n <= UNROLL) {
        for _ in 0..n {
            t.lines.push(make.clone());
            t.lines.push(bind.clone());
        }
        return Ok(());
    }
    let (left, done) = (t.reg()?, t.reg()?);
    t.lines
        .push(format!("LOAD r{left}, {}", from.unwrap_or("#0")));
    let head = t.pc();
    t.lines.push(format!("LE r{done}, r{left}, #0"));
    t.lines.push(format!("JUMP_IF r{done}, #{}", head + 6));
    t.lines.push(make);
    t.lines.push(bind);
    t.lines.push(format!("SUB r{left}, r{left}, #1"));
    t.lines.push(format!("JUMP #{head}"));
    Ok(())
}

/// The one register a routine's creations share for the token they make.
fn token_dest(t: &mut Text<'_>) -> Result<u8, Refusal> {
    if let Some(d) = t.token_dest {
        return Ok(d);
    }
    let d = t.reg()?;
    t.token_dest = Some(d);
    Ok(d)
}

/// Compiles creating one Aura token attached to the player `host` (CR 303.4f, 702.5d).
fn line_on_player(
    k: &CreateTokens,
    host: gx_ir::filter::PlayerRef,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let (j, who, seat) = (made(t), player(&k.who, t)?, player(&host, t)?);
    let d = token_dest(t)?;
    let alone = t.batched;
    if !alone {
        t.lines.push("BATCH_OPEN".into());
    }
    emit_attached((d, j), (&who, &seat), (Some(1), None), t)?;
    if !alone {
        t.lines.push("BATCH_CLOSE".into());
    }
    Ok(())
}

/// Compiles creating tokens entering attached to `host` (CR 111.1, 303.4i,
/// 701.7a): `CREATE_TOKEN` + `ATTACH_TO` inside one batch so the token enters
/// attached non-interactively, and an Aura token whose host is gone or illegal
/// is not created.
fn line_attached(
    k: &CreateTokens,
    host: ObjRef,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let fixed = match &k.count {
        Value::Fixed(n) => Some(u16::try_from(*n).map_err(|_| "compile:negative amount")?),
        _ => None,
    };
    if fixed == Some(0) {
        return Ok(());
    }
    if host == ObjRef::EventSubject && !t.trigger {
        return Err("engine:event subject outside a trigger".into());
    }
    let from = match fixed {
        Some(n) if n <= UNROLL => None,
        _ => Some(amount(&k.count, c, t)?),
    };
    let (j, who) = (made(t), player(&k.who, t)?);
    let d = token_dest(t)?;
    let alone = t.batched;
    let returned_set = match host {
        ObjRef::Returned(idx) => t.returned_set(idx),
        _ => None,
    };
    let host_op = if host == ObjRef::EventSubject || returned_set.is_some() {
        None
    } else {
        Some(super::resolve_obj(host, t)?)
    };
    if !alone {
        t.lines.push("BATCH_OPEN".into());
    }
    if let Some(op) = host_op {
        let emit =
            |t: &mut Text<'_>| emit_attached((d, j), (&who, &op), (fixed, from.as_deref()), t);
        // An Aura token with nothing to enchant is not created (CR 303.4i, 111.1).
        if k.face.subtypes.iter().any(|s| s == "Aura") {
            super::if_there(&op, t, emit)?;
        } else {
            emit(t)?;
        }
    } else if let Some(s) = returned_set {
        // CR 713.8c (ruling 2023-09-01): create one token attached to each legal returning host.
        let member = t.reg()?;
        let head = t.pc();
        t.lines.push(String::new());
        let op = format!("r{member}");
        emit_attached((d, j), (&who, &op), (fixed, from.as_deref()), t)?;
        t.lines.push(format!("NEXT #{head}"));
        let end = t.pc();
        if let Some(l) = t.lines.get_mut(head) {
            *l = format!("FOR_EACH_IN r{member}, s{s}, #{end}");
        }
    } else {
        let (group, member) = (super::event_group_filter_ref(c), t.reg()?);
        let head = t.pc();
        t.lines.push(String::new());
        let op = format!("r{member}");
        emit_attached((d, j), (&who, &op), (fixed, from.as_deref()), t)?;
        t.lines.push(format!("NEXT #{head}"));
        let end = t.pc();
        if let Some(l) = t.lines.get_mut(head) {
            *l = format!("FOR_EACH_OBJ r{member}, {group}, #{end}");
        }
    }
    if !alone {
        t.lines.push("BATCH_CLOSE".into());
    }
    Ok(())
}

/// Compiles an effect that makes tokens and nothing else.
pub(super) fn make(e: &Effect, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    match e {
        Effect::CreateTokens(k) => line(k, c, t),
        Effect::CreateTokensSized(k, (p, n)) => line_sized(k, (p, n), c, t),
        Effect::CreateTokenCopies(k) => super::m1p::copytok::line(k, c, t),
        Effect::CreateTokenCopiesEach(k) => super::m1p::copytok::each(k, c, t),
        _ => Err("compile:tokens that enter so".into()),
    }
}

/// The number of tokens [`make`] is told to make, when it is one number.
fn count(e: &Effect) -> Option<&Value> {
    match e {
        Effect::CreateTokens(k) | Effect::CreateTokensSized(k, _) => Some(&k.count),
        Effect::CreateTokenCopies(k) => Some(&k.count),
        _ => None,
    }
}

/// Whether `e` makes exactly one token.
pub(super) fn makes_one(e: &Effect) -> bool {
    count(e) == Some(&Value::Fixed(1))
}

/// Tokens that are attacking, blocking or attached as they enter. The first two are collected
/// into `s0` (`COLLECT_NEXT`) as [`make`] makes them, so they exist before any is put into the
/// combat; they are never declared (CR 508.4, 509.4). For each token:
///
/// | State | Ops |
/// |---|---|
/// | `Attacking(Some(p))` | `ENTER_ATTACKING t, p` (the loop's seat) |
/// | `Attacking(None)` | `GET #ATTACKED` of the source, `ENTER_ATTACKING t, that`, `ENTER_ATTACKING t, first opponent`, `ENTER_ATTACKING t, ctx.controller`, `RESELECT t, #256` |
/// | `Blocking(o)` | `ENTER_BLOCKING t, o`; in a batch `ENTER_BLOCKING -, o, #1` in front ([`blocking_in_batch`]) |
/// | `AttachedTo(o)` | the batch of the creation, `ATTACH_TO t, o` after each ([`line_attached`]) |
/// | `AttachedToPlayer(p)` | the same with the seat of `p` for the host ([`line_on_player`]) |
///
/// When the source attacks nothing (an enchantment, a spell), `GET` leaves its register dead and
/// the op skips, so the second `ENTER_ATTACKING` starts the token at the first live opponent of
/// the ability's controller, the third at that player when the first opponent is the one who
/// controls the token (each skips a creature that attacks already), and `RESELECT` asks the
/// token's controller (one defender: no question, CR 101.3). A token that may not attack only
/// enters (CR 506.3, 508.4a). Not in a batch: the objects do not exist until it closes.
///
/// It attacks as it enters, though (CR 508.4, 611.3c): [`next_attacking`] in front of the creation says so,
/// and the ops above settle whom, or put onto the attack what a question in between kept from it.
pub(super) fn entering(x: &TokensEnter, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let (at, walker) = match (x.state, &x.make) {
        (EnterState::AttachedTo(h), Effect::CreateTokens(k)) => {
            return line_attached(k, h, c, t);
        }
        // CR 702.5d: one Aura for the player; the op makes none that may not enchant them (CR 303.4i).
        (EnterState::AttachedToPlayer(p), Effect::CreateTokens(k))
            if k.count == Value::Fixed(1) && k.face.subtypes.iter().any(|s| s == "Aura") =>
        {
            return line_on_player(k, p, t);
        }
        (EnterState::AttachedTo(_) | EnterState::AttachedToPlayer(_), _) => {
            return Err("engine:token attached".into());
        }
        (EnterState::Blocking(h), _) => return line_blocking(&x.make, h, c, t),
        (EnterState::Attacking(at), _) => (at, false),
        (EnterState::AttackingOrWalker(p), _) => (Some(p), true),
    };
    if count(&x.make) == Some(&Value::Fixed(0)) {
        return Ok(());
    }
    let copies = matches!(
        x.make,
        Effect::CreateTokenCopies(_) | Effect::CreateTokenCopiesEach(_)
    );
    let skip = if copies {
        "copy-token-attacking-not-attacking"
    } else {
        "attacking-token-not-attacking"
    };
    line_attacking_with(at.as_ref(), walker, skip, c, t, |c, t| make(&x.make, c, t))
}

/// "Create N tokens that enter blocking `host`" (CR 509.4, 111.1).
fn line_blocking(
    made: &Effect,
    host: ObjRef,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    if count(made) == Some(&Value::Fixed(0)) {
        return Ok(());
    }
    if c.in_mana_ability() {
        return Err("engine:token blocking in a mana ability".into());
    }
    if t.batched {
        return blocking_in_batch(made, host, c, t);
    }
    const COLLECT: &str = "COLLECT_NEXT s0";
    if t.lines.last().map(String::as_str) != Some(COLLECT) {
        t.lines.push(COLLECT.into());
    }
    let mark = t.next;
    make(made, c, t)?;
    t.release(mark, c);
    // Scoped wrong compile (CR 509.4): the token enters and never blocks.
    if crate::toggle::on("blocking-token-not-blocking") {
        return Ok(());
    }
    if host == ObjRef::EventSubject {
        return super::evmember::each(c, t, |_, t, attacker| block_with(attacker, t));
    }
    let attacker = super::guards::resolve_obj(host, t)?;
    block_with(&attacker, t)
}

/// [`line_blocking`] in an open batch, whose tokens are not there before it closes: the op in front of the
/// creation says whom they block as they enter (CR 509.4).
fn blocking_in_batch(
    made: &Effect,
    host: ObjRef,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    if host == ObjRef::EventSubject {
        return Err("engine:token blocking in a batch".into());
    }
    let blocks = !crate::toggle::on("blocking-token-not-blocking");
    if blocks {
        let attacker = super::guards::resolve_obj(host, t)?;
        let how = next_attack::NEXT;
        t.lines
            .push(format!("ENTER_BLOCKING ctx.self, {attacker}, #{how}"));
    }
    make(made, c, t)?;
    if blocks {
        t.lines.push(NEXT_ATTACK_OFF.into());
    }
    Ok(())
}

/// Each token of `s0` blocks `attacker`.
fn block_with(attacker: &str, t: &mut Text<'_>) -> Result<(), Refusal> {
    let r = t.reg()?;
    let head = t.pc();
    t.lines.push(String::new());
    t.lines.push(format!("ENTER_BLOCKING r{r}, {attacker}"));
    t.lines.push(format!("NEXT #{head}"));
    let end = t.pc();
    if let Some(l) = t.lines.get_mut(head) {
        *l = format!("FOR_EACH_IN r{r}, s0, #{end}");
    }
    Ok(())
}

fn line_attacking_with(
    at: Option<&gx_ir::filter::PlayerRef>,
    walker: bool,
    skip_toggle: &'static str,
    c: &mut Compiled,
    t: &mut Text<'_>,
    emit: impl FnOnce(&mut Compiled, &mut Text<'_>) -> Result<(), Refusal>,
) -> Result<(), Refusal> {
    if c.in_mana_ability() {
        return Err("engine:token attacking in a mana ability".into());
    }
    if t.batched {
        return Err("engine:token attacking in a batch".into());
    }
    const COLLECT: &str = "COLLECT_NEXT s0";
    if t.lines.last().map(String::as_str) != Some(COLLECT) {
        t.lines.push(COLLECT.into());
    }
    // Scoped wrong compile (CR 508.4): the token enters and never attacks.
    let attacks = !crate::toggle::on(skip_toggle);
    if attacks {
        next_attacking(at, c, t)?;
    }
    let mark = t.next;
    emit(c, t)?;
    t.release(mark, c);
    if attacks {
        t.lines.push(NEXT_ATTACK_OFF.into());
        enter_attacking_in(0, at, walker, c, t)?;
    }
    Ok(())
}

/// `RESELECT`'s second operand for "every defender, and the creature's controller chooses"
/// (`gx-core::exec::reselect`, CR 508.4).
const ITS_CONTROLLER: u16 = 1 << 8;
/// `RESELECT`'s second operand for "the player it attacks, or a planeswalker they control" (CR 508.4).
pub(crate) const ITS_PLAYER: u16 = 1 << 9;

/// The op that ends what [`next_attack`] began, or `ENTER_BLOCKING` with a third operand.
pub(crate) const NEXT_ATTACK_OFF: &str = "ENTER_ATTACKING ctx.self, ctx.self, #4";
const _: () = assert!(next_attack::OFF == 4);

/// The op that has what the ops after it put onto the battlefield attack `target` as it enters (CR 508.4,
/// 611.3c); `how` adds to it ([`next_attack`]).
pub(crate) fn next_attack(target: &str, how: u16) -> String {
    format!(
        "ENTER_ATTACKING ctx.self, {target}, #{}",
        next_attack::NEXT | how
    )
}

/// [`next_attack`] at `at`, or at what the source attacks, or any opponent: which one is asked once the
/// object is there ([`enter_attacking_in`]).
pub(super) fn next_attacking(
    at: Option<&gx_ir::filter::PlayerRef>,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    // Scoped wrong compile (CR 508.4): the plain ops alone say what it attacks, and get it wrong.
    if crate::toggle::on("attacking-token-spares-ability-controller") {
        return Ok(());
    }
    let mark = t.next;
    let line = match at {
        Some(p) => next_attack(&player(p, t)?, 0),
        None => {
            let d = t.reg()?;
            t.lines
                .push(format!("GET r{d}, ctx.self, #{}", prop::ATTACKED));
            next_attack(&format!("r{d}"), next_attack::ANY)
        }
    };
    t.lines.push(line);
    t.release(mark, c);
    Ok(())
}

/// Puts every object collected in set register `s{set_reg}` onto the attack
/// (CR 508.4, 508.7): at `at` when given, else at the source's `#ATTACKED`
/// target, falling back to the first live opponent, then to the ability's
/// controller (an attacker that opponent controls), then `RESELECT`. With
/// `walker`, `at` is then reselected among that player and their planeswalkers
/// ("that player or a planeswalker they control", CR 508.4).
pub(super) fn enter_attacking_in(
    set_reg: u8,
    at: Option<&gx_ir::filter::PlayerRef>,
    walker: bool,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    // The first live opponent in turn order, ahead of the loop.
    let first = match at {
        Some(_) => None,
        None => {
            let (f, s, x) = (t.reg()?, t.reg()?, t.reg()?);
            t.lines.push(format!("LOAD r{f}, #255"));
            let head = t.pc();
            t.lines.push(String::new());
            t.lines.push(format!("EQ r{x}, r{f}, #255"));
            t.lines.push(format!("JUMP_IF_NOT r{x}, #{}", head + 4));
            t.lines.push(format!("LOAD r{f}, r{s}"));
            t.lines.push(format!("NEXT #{head}"));
            let end = t.pc();
            if let Some(l) = t.lines.get_mut(head) {
                *l = format!("FOR_EACH_SEAT r{s}, #{}, #{end}", seats::OPPONENTS);
            }
            t.release(f + 1, c);
            Some(f)
        }
    };
    let (r, seat) = (t.reg()?, at.map(|p| player(p, t)).transpose()?);
    let head = t.pc();
    t.lines.push(String::new());
    match (seat, first) {
        (Some(seat), _) => {
            t.lines.push(format!("ENTER_ATTACKING r{r}, {seat}"));
            // Scoped wrong compile (CR 508.4): the planeswalkers are not offered.
            if walker && !crate::toggle::on("attacking-walker-not-offered") {
                let x = t.reg()?;
                t.lines.push(format!("ADD r{x}, {seat}, #1"));
                t.lines.push(format!("RESELECT r{r}, r{x}"));
            }
        }
        (None, f) => {
            let d = t.reg()?;
            t.lines
                .push(format!("GET r{d}, ctx.self, #{}", prop::ATTACKED));
            t.lines.push(format!("ENTER_ATTACKING r{r}, r{d}"));
            if let Some(f) = f {
                t.lines.push(format!("ENTER_ATTACKING r{r}, r{f}"));
                // CR 508.4: a defender is an opponent of the object's controller. When
                // that is the opponent just tried, the ability's controller is one.
                // Scoped wrong compile: only the ability's controller's opponents are.
                if !crate::toggle::on("attacking-token-spares-ability-controller") {
                    t.lines
                        .push(format!("ENTER_ATTACKING r{r}, ctx.controller"));
                }
            }
            // Scoped wrong compile (CR 508.4): the object attacks what the
            // source does; the controller is never asked.
            if !crate::toggle::on("attacking-token-follows-source") {
                // CR 508.4: the object's controller chooses, whoever controls the ability.
                // Scoped wrong compile: the ability's controller does.
                let by = if crate::toggle::on("attacking-token-ability-controller-chooses") {
                    0
                } else {
                    ITS_CONTROLLER
                };
                t.lines.push(format!("RESELECT r{r}, #{by}"));
            }
        }
    }
    t.lines.push(format!("NEXT #{head}"));
    let end = t.pc();
    if let Some(l) = t.lines.get_mut(head) {
        *l = format!("FOR_EACH_IN r{r}, s{set_reg}, #{end}");
    }
    Ok(())
}
