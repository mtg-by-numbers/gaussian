//! `gx-compile::routine::counters_on::numbers`: how many counters of each kind the controller removes or
//! moves (`Effect::PickedCounters`, CR 122.1, 122.5, 608.2d).
//!
//! For each object the counters are on and each kind there (or the one kind named):
//!
//! | Ops | CR |
//! |---|---|
//! | `COUNT_COUNTERS n, f, #k`, `MIN n, n, left`, `MIN n, n, #ANY_MOST` | 122.1 |
//! | `MUL n, n, #256`, `CHOOSE_VALUE n, #CHOICE_NUMBER, ctx.controller`: a number from 0 to that many | 107.1, 608.2d |
//! | `REMOVE_COUNTERS f, #k, n` or `MOVE_COUNTERS f, to, #((COUNT_IN + n) << 8 \| k)`, then `SUB left, left, n` | 122.1, 122.5 |
//!
//! A move of one kind from several objects, or onto several, is [`super::shared`]'s: they are put on at once (CR
//! 608.2f), so every number has to be known before the first counter moves. One of several kinds at once is refused.
//!
//! What a later instruction reads as "removed this way" (CR 608.2c) is the sum of the numbers. `left` is there only for "up to" a number. The kinds are gone over in the order of their ids with
//! `CHOOSE_VALUE k, #(CHOICE_NEXT_COUNTER + f)`, and `#k` is then `COUNTER_IN + k`. Nothing is asked where no
//! counter is, or none can move. Of more than `ANY_MOST` counters of a kind that many are offered, the bound of every
//! such question.

use super::super::{Compiled, Refusal, Text, amount, each_obj, guards};
use gx_ir::effect::PickedCounters;
use gx_ir::filter::{ObjRef, ObjSet};
use gx_prog::op::{ANY_MOST, CHOICE_NEXT_COUNTER, CHOICE_NUMBER, COUNT_IN, COUNTER_IN};

/// The refusal of a move that is several events here and one by CR 608.2f: "one or more counters are put on it"
/// would happen for each.
const MOVE: &str = "engine:counters moved in one event";

/// The registers of one body: the kind when each is gone over, the number, and what is left.
struct Regs {
    kind: Option<u8>,
    named: u16,
    n: u8,
    left: Option<u8>,
    sum: Option<u8>,
}

/// Compiles `x` (module docs).
pub(super) fn line(x: &PickedCounters, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    // CR 608.2c: a later instruction reads how many were removed.
    let at = t.this_way.at;
    let sum = if x.to.is_none() && t.performed.wants(at) {
        let r = t.reg()?;
        t.lines.push(format!("LOAD r{r}, #0"));
        t.performed.record(at, r);
        Some(r)
    } else {
        None
    };
    let mark = t.next;
    let left = match &x.most {
        Some(most) => {
            let most = amount(most, c, t)?;
            let left = t.reg()?;
            t.lines.push(format!("LOAD r{left}, {most}"));
            Some(left)
        }
        None => None,
    };
    let kind = if x.kind.is_none() {
        Some(t.reg()?)
    } else {
        None
    };
    let regs = Regs {
        kind,
        named: match (x.kind, kind) {
            (Some(k), _) => u16::from(super::counter::of(k, t.st)?),
            (None, k) => COUNTER_IN + u16::from(k.unwrap_or(0)),
        },
        n: t.reg()?,
        left,
        sum,
    };
    // The end that is one object is a register: a loop over the kinds names it by number.
    let one = |s: &ObjSet, t: &mut Text<'_>| match s {
        // One that was to be found and was not is a 0, which an op would read as the first player (CR 609.3).
        ObjSet::One(o) if !matches!(o, ObjRef::Source | ObjRef::Target(_)) => {
            Err("engine:picked counters of a found object".into())
        }
        ObjSet::One(o) => {
            let on = guards::resolve_obj(*o, t)?;
            let r = t.reg()?;
            t.lines.push(format!("LOAD r{r}, {on}"));
            Ok::<_, Refusal>(Some(format!("r{r}")))
        }
        _ => Ok(None),
    };
    // One question at a time, each before the move it is about: no batch.
    let each =
        |s: &ObjSet, t: &mut Text<'_>, c: &mut Compiled, emit: &dyn Fn(&str, &mut Vec<String>)| {
            each_obj::each_obj_ops(s, (true, false, false), t, c, emit)
        };
    match (&x.to, one(&x.from, t)?) {
        (None, Some(f)) => body(&f, None, &regs, &mut t.lines),
        (None, None) => each(&x.from, t, c, &|f, lines| body(f, None, &regs, lines))?,
        (Some(to), Some(f)) => match one(to, t)? {
            Some(to) if x.kind.is_some() => body(&f, Some(&to), &regs, &mut t.lines),
            None if let Some(k) = x.kind => super::shared::from_one(&f, to, k, c, t)?,
            _ => return Err(MOVE.into()),
        },
        (Some(to), None) => match (one(to, t)?, x.kind) {
            (Some(to), Some(k)) => super::shared::onto_one(&x.from, &to, k, c, t)?,
            _ => return Err(MOVE.into()),
        },
    }
    c.regs = c.regs.max(t.next);
    t.next = mark;
    Ok(())
}

/// The ops for the counters on `f` (module docs), removed or moved onto `to`.
fn body(f: &str, to: Option<&str>, r: &Regs, lines: &mut Vec<String>) {
    let (n, id) = (r.n, r.named);
    let head = r.kind.map(|k| {
        lines.push(format!("LOAD r{k}, #0"));
        let on: u16 = f
            .strip_prefix('r')
            .and_then(|o| o.parse().ok())
            .unwrap_or(0);
        let next = CHOICE_NEXT_COUNTER + on;
        lines.push(format!("CHOOSE_VALUE r{k}, #{next}, ctx.controller"));
        lines.push(String::new());
        (k, lines.len() - 2)
    });
    lines.push(format!("COUNT_COUNTERS r{n}, {f}, #{id}"));
    // Scoped wrong compile (CR 608.2d): each kind has the whole number to itself.
    if let Some(left) = r
        .left
        .filter(|_| !crate::toggle::on("up-to-counters-of-each-kind"))
    {
        lines.push(format!("MIN r{n}, r{n}, r{left}"));
    }
    lines.push(format!("MIN r{n}, r{n}, #{ANY_MOST}"));
    lines.push(format!("MUL r{n}, r{n}, #256"));
    lines.push(format!(
        "CHOOSE_VALUE r{n}, #{CHOICE_NUMBER}, ctx.controller"
    ));
    if let Some(sum) = r.sum {
        lines.push(format!("ADD r{sum}, r{sum}, r{n}"));
    }
    lines.push(match to {
        Some(to) => format!(
            "MOVE_COUNTERS {f}, {to}, #{}",
            (COUNT_IN + u16::from(n)) << 8 | id
        ),
        None => format!("REMOVE_COUNTERS {f}, #{id}, r{n}"),
    });
    if let Some(left) = r.left {
        lines.push(format!("SUB r{left}, r{left}, r{n}"));
    }
    if let Some((k, head)) = head {
        // Scoped wrong compile (CR 122.1): only the first kind is asked about.
        if !crate::toggle::on("first-counter-kind-alone") {
            lines.push(format!("JUMP #{head}"));
        }
        let end = lines.len();
        if let Some(l) = lines.get_mut(head + 1) {
            *l = format!("JUMP_IF_NOT r{k}, #{end}");
        }
    }
}
