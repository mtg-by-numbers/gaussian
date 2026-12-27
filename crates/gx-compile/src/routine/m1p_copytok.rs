//! `gx-compile::routine::m1p_copytok`: the M1P-6 lane's compile path, token
//! copies of an object (CR 707.2, 701.7a, 111.2).
//!
//! | count | ops |
//! |---|---|
//! | 1 | `CREATE_TOKEN_COPY rD, of, who` |
//! | 2 to [`UNROLL`] | `BATCH_OPEN`, that many `CREATE_TOKEN_COPY`, `BATCH_CLOSE` |
//! | more, X, count or expr | evaluate count, then `BATCH_OPEN`, countdown loop on `rN` (`LE` against 0, CR 107.1b), `BATCH_CLOSE` |
//!
//! A copy of `ObjRef::EventSubject` ("a copy of that creature", CR 603.2, 608.2h)
//! is the same ops inside `routine::evmember`'s loop, the member as `of`.
//!
//! `CREATE_TOKEN_COPY` (`gx-core::exec::faces`) reads the object's copiable
//! values from `chars` while it is live and from its held last-known
//! information once it has left (CR 608.2h, 707.2); a stale object makes no
//! token. Inside an enclosing simultaneous batch the pair is omitted, as
//! `routine::tokens` does.

use crate::filter::{Refusal, Subtypes};
use crate::routine::{Compiled, Text, amount, guards::resolve_obj, player};
use gx_ir::filter::{ObjRef, Supertype};
use gx_ir::tokens::{CopyEach, CopyExcept, CopyTokens};
use gx_ir::value::Value;
use gx_prog::copy::{self, CopyExcept as ProgCopyExcept};

/// Fixed counts up to this are unrolled; past it, a loop.
const UNROLL: u16 = crate::routine::tokens::UNROLL;

/// The M1P-6 lane's compile path for an IR shape it has not built.
pub(crate) fn not_built<T>() -> Result<T, Refusal> {
    Err("engine:m1p copytok not built".into())
}

/// Compiles IR copy exceptions into a program [`ProgCopyExcept`] (CR 707.9b).
pub(crate) fn compile_except(e: &CopyExcept, st: &Subtypes) -> Result<ProgCopyExcept, Refusal> {
    let mut out = ProgCopyExcept::NONE;
    let colours = |cs: &[gx_ir::filter::Colour]| cs.iter().fold(0u8, |m, &c| m | (1 << (c as u8)));
    match (&e.set_colours, e.add_colours.as_slice()) {
        (Some(cs), []) => {
            out.flags |= copy::flag::SET_COLOURS;
            out.colours = colours(cs);
        }
        (None, []) => {}
        (None, cs) => {
            out.flags |= copy::flag::ADD_COLOURS;
            out.colours = colours(cs);
        }
        _ => return Err("engine:copy exception colours".into()),
    }
    for (on, bit) in [
        (e.types_only, copy::flag::SET_TYPES),
        (e.subtypes_only, copy::flag::SET_SUBTYPES),
    ] {
        out.flags |= if on { bit } else { 0 };
    }
    if let Some((p, t)) = e.set_pt {
        out.flags |= copy::flag::SET_PT;
        out.power = p;
        out.toughness = t;
    }
    if e.no_mana_cost {
        out.flags |= copy::flag::NO_COST;
    }
    out.add_types = e
        .add_types
        .iter()
        .fold(0u16, |m, &t| m | 1 << crate::filter::type_bit(t));
    let supertypes = |l: &[Supertype]| l.iter().fold(0u8, |m, &s| m | 1 << s as u8);
    out.remove_supertypes = supertypes(&e.remove_supertypes);
    out.add_supertypes = supertypes(&e.add_supertypes);
    for k in &e.add_keywords {
        // A keyword with no signature bit (ward, landwalk with a payload) is no plain keyword.
        match crate::layout::keyword_bit(k.clone()) {
            0 => return Err("engine:copy exception keyword".into()),
            b => out.add_keywords |= b,
        }
    }
    if e.add_subtypes.len() > out.add_subtypes.len() {
        return Err("engine:copy exception subtypes".into());
    }
    for (dst, name) in out.add_subtypes.iter_mut().zip(&e.add_subtypes) {
        *dst = st.id(name)?;
    }
    Ok(out)
}

/// The template of the copies that one instruction makes, among the routine's (CR 707.9b); the abilities it
/// gives are `past` places after the next one of the effect table.
pub(crate) fn template(
    e: &CopyExcept,
    past: usize,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<u16, Refusal> {
    use copy::Given;
    let mut ex = compile_except(e, t.st)?;
    let mut given = ex.given.iter_mut();
    if !e.add_abilities.is_empty() {
        let part = crate::effects::next_part(t)? + past * crate::effects::SLOT;
        let at = u8::try_from(part / crate::effects::SLOT).map_err(|_| "engine:effect count")?;
        if let Some(g) = given.next() {
            *g = Given::Table(at);
        }
        t.copies_given += 1;
    }
    if e.this_ability
        && let Some(g) = given.next()
    {
        *g = Given::This;
    }
    push_except(c, ex, e.name.as_deref().unwrap_or(""))
}

fn push_except(c: &mut Compiled, ex: ProgCopyExcept, name: &str) -> Result<u16, Refusal> {
    c.copy_names.resize(c.copy_excepts.len(), String::new());
    let same = |i: usize| {
        c.copy_excepts.get(i) == Some(&ex) && c.copy_names.get(i).map(String::as_str) == Some(name)
    };
    if let Some(i) = (0..c.copy_excepts.len()).find(|&i| same(i)) {
        return Ok(i as u16 + 1);
    }
    let id = u16::try_from(c.copy_excepts.len() + 1)
        .ok()
        .filter(|&id| id <= copy::MAX_TEMPLATES)
        .ok_or("engine:copy exception templates")?;
    c.copy_excepts.push(ex);
    c.copy_names.push(name.to_owned());
    Ok(id)
}

/// The operand of the object `of` that is copied: a target that the body moved before is copied as it
/// last existed, not as the card its register follows (CR 608.2h, 707.2).
pub(crate) fn copied_operand(of: ObjRef, t: &mut Text<'_>) -> Result<String, Refusal> {
    match of {
        ObjRef::Target(i) => Ok(format!("r{}", t.copy(i))),
        of => resolve_obj(of, t),
    }
}

/// Compiles `Effect::CreateTokenCopies`.
pub(crate) fn line(k: &CopyTokens, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    // CR 603.2, 608.2h: "a copy of that creature" copies the event's object,
    // read from the trigger's event group.
    if k.of == ObjRef::EventSubject {
        return crate::routine::evmember::each(c, t, |c, t, of| make(k, of, c, t));
    }
    // CR 400.7j, 608.2h, 707.2: a copy of the object an activation cost moved,
    // written to choice word 0 (`RECORD_PAID` + `BECAME`, read as `ctx.event_a`).
    if matches!(k.of, ObjRef::Paid(_)) && !t.trigger {
        let of = if crate::toggle::on("paid-copy-of-source") {
            "ctx.self"
        } else {
            "ctx.event_a"
        };
        return make(k, of, c, t);
    }
    // CR 603.10a, 608.2h, 707.2: a token copy of the enchanted or equipped
    // permanent reads the host as the source left, even when that host left too.
    let of = if k.of == ObjRef::AttachedToSourceLki {
        if t.batched {
            return Err("engine:attached to source lki in a batch".into());
        }
        let r = t.reg()?;
        t.lines.push(format!(
            "GET r{r}, ctx.self, #{}",
            gx_prog::filter::prop::HOST_LKI
        ));
        format!("r{r}")
    } else {
        copied_operand(k.of, t)?
    };
    make(k, &of, c, t)
}

/// The copies of the object `of` names.
fn make(k: &CopyTokens, of: &str, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let fixed = match &k.count {
        Value::Fixed(n) => Some(u16::try_from(*n).map_err(|_| "compile:negative amount")?),
        _ => None,
    };
    // Scoped wrong compile (CR 701.7a): one token whatever the count.
    let fixed = if crate::toggle::on("token-copy-made-once") {
        Some(1)
    } else {
        fixed
    };
    if fixed == Some(0) {
        return Ok(());
    }
    let from = match fixed {
        Some(n) if n <= UNROLL => None,
        _ => Some(amount(&k.count, c, t)?),
    };
    let who = player(&k.who, t)?;
    let d = match t.token_dest {
        Some(d) => d,
        None => {
            let d = t.reg()?;
            t.token_dest = Some(d);
            d
        }
    };
    let op = if k.except.is_empty() {
        let tapped = if k.tapped { "_TAPPED" } else { "" };
        format!("CREATE_TOKEN_COPY{tapped} r{d}, {of}, {who}")
    } else {
        let tmpl = template(&k.except, 0, c, t)?;
        let packed = copy::pack_op(d, k.tapped, tmpl);
        format!("CREATE_TOKEN_COPY_EXCEPT #{packed}, {of}, {who}")
    };
    let alone = t.batched;
    let open = |t: &mut Text<'_>, s: &str| {
        if !alone {
            t.lines.push(s.into());
        }
    };
    match fixed {
        Some(1) => t.lines.push(op),
        Some(n) if n <= UNROLL => {
            open(t, "BATCH_OPEN");
            for _ in 0..n {
                t.lines.push(op.clone());
            }
            open(t, "BATCH_CLOSE");
        }
        _ => {
            let from = from.unwrap_or_else(|| "#0".to_owned());
            let left = t.reg()?;
            let done = t.reg()?;
            open(t, "BATCH_OPEN");
            t.lines.push(format!("LOAD r{left}, {from}"));
            let head = t.pc();
            t.lines.push(format!("LE r{done}, r{left}, #0"));
            t.lines.push(format!("JUMP_IF r{done}, #{}", head + 5));
            t.lines.push(op);
            t.lines.push(format!("SUB r{left}, r{left}, #1"));
            t.lines.push(format!("JUMP #{head}"));
            open(t, "BATCH_CLOSE");
        }
    }
    Ok(())
}

/// Compiles `Effect::CreateTokenCopiesEach`: one `CREATE_TOKEN_COPY` per member of the
/// set, in one batch, so the new tokens are not members of the loop (CR 707.2, 608.2f).
pub(crate) fn each(k: &CopyEach, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    // Scoped wrong compile (CR 707.2, 608.2f): no token is made.
    if crate::toggle::on("token-copy-each-lost") {
        return Ok(());
    }
    let who = player(&k.who, t)?;
    let d = match t.token_dest {
        Some(d) => d,
        None => {
            let d = t.reg()?;
            t.token_dest = Some(d);
            d
        }
    };
    let tapped = if k.tapped { "_TAPPED" } else { "" };
    let ex = (!k.except.is_empty())
        .then(|| {
            let tmpl = template(&k.except, 0, c, t)?;
            Ok::<_, Refusal>(copy::pack_op(d, k.tapped, tmpl))
        })
        .transpose()?;
    let alone = t.batched;
    crate::routine::each_obj_ops(&k.of, (alone, false, false), t, c, |of, lines| {
        lines.push(match ex {
            None => format!("CREATE_TOKEN_COPY{tapped} r{d}, {of}, {who}"),
            Some(packed) => format!("CREATE_TOKEN_COPY_EXCEPT #{packed}, {of}, {who}"),
        });
    })
}
