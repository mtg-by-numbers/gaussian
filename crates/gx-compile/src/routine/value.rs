//! `gx-compile::routine::value`: a player reference and a value as routine operands.
//!
//! `player` names a player operand (a register or a `ctx` field); `amount` an
//! amount operand, emitting the ops that compute it (CR 107.3, 122.1).
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md).

use super::*;

/// Whether target slot `i` can name a player (CR 115.1, 115.4): a plain,
/// conditional, or up-to `Any` or `Player` target.
pub(super) fn target_may_be_player(i: u8, targets: &[Target]) -> bool {
    use gx_ir::effect::{TargetBase, TargetKind};
    targets.get(usize::from(i)).is_some_and(|x| {
        matches!(
            x.kind,
            TargetKind::Any
                | TargetKind::Player
                | TargetKind::GiftOnly(TargetBase::Any | TargetBase::Player)
                | TargetKind::KickedOnly(TargetBase::Any | TargetBase::Player)
                | TargetKind::UnkickedOnly(TargetBase::Any | TargetBase::Player)
                | TargetKind::UpTo(TargetBase::Any | TargetBase::Player, _)
                | TargetKind::UnpaidAltOnly(TargetBase::Any | TargetBase::Player)
                | TargetKind::PaidAltOnly(TargetBase::Any | TargetBase::Player)
        )
    })
}

/// The register that holds the seat property `code` of the source.
fn own_seat(code: u8, t: &mut Text<'_>) -> Result<String, Refusal> {
    let r = t.reg()?;
    t.lines.push(format!("GET r{r}, ctx.self, #{code}"));
    Ok(format!("r{r}"))
}

pub(crate) fn player(p: &PlayerRef, t: &mut Text<'_>) -> Result<String, Refusal> {
    Ok(match p {
        PlayerRef::You => "ctx.controller".into(),
        PlayerRef::Target(i) => format!("r{i}"),
        // The bound player of a for-each-player instruction: the register
        // its loop (`routine::players`) walks the seats in.
        PlayerRef::Bound(k) => match t.picks.iter().chain(&t.bound).rev().find(|b| b.0 == *k) {
            Some(&(_, r)) => format!("r{r}"),
            None => return Err("engine:players".into()),
        },
        // The player the triggering event names (D-M5, CR 603.2, 603.7c):
        // the resolving trigger's subject seat, which `control::resolve`
        // puts in `ctx.event_a`. No other ability has an event.
        PlayerRef::EventSubject if t.trigger => {
            t.reads_event_subject = true;
            "ctx.event_a".into()
        }
        PlayerRef::EventSubject => return Err("engine:event subject outside a trigger".into()),
        // The player a delayed trigger keeps (CR 603.7c): made as the trigger
        // was, it rides as the pending row's event player, so a trigger body
        // reads it as `ctx.event_a`. Only the front makes it, in a delayed body.
        PlayerRef::Held if t.trigger => "ctx.event_a".into(),
        PlayerRef::Held => return Err("engine:held player outside a trigger".into()),
        // The gifted seat (CR 702.174a), read from the facts word.
        PlayerRef::GiftedPlayer => own_seat(prop::GIFTED, t)?,
        PlayerRef::ActivePlayer => "ctx.active".into(),
        // CR 303.4, 701.3a: "enchanted player" of the source Aura, the seat it is
        // attached to; any other object keeps its refusal.
        PlayerRef::EnchantedBy(ObjRef::Source) => own_seat(prop::ENCHANTED_PLAYER, t)?,
        // CR 607.2d, 800.4a: no seat when none was chosen or that player left.
        PlayerRef::Chosen => {
            let r = t.reg()?;
            let code = u16::from(prop::CHOSEN) | u16::from(gx_prog::chosen::kind::PLAYER) << 8;
            t.lines.push(format!("GET r{r}, ctx.self, #{code}"));
            format!("r{r}")
        }
        PlayerRef::EnchantedBy(_) => return Err("engine:enchanted player read".into()),
        PlayerRef::DefendingPlayerOf(o) => return defending(*o, false, t),
        PlayerRef::OwnerOf(ObjRef::AttachedToSource | ObjRef::AttachedToSourceLki) => {
            return host_owner(t);
        }
        PlayerRef::ControllerOf(o) | PlayerRef::OwnerOf(o) => {
            let k = if matches!(p, PlayerRef::OwnerOf(_)) {
                prop::OWNER
            } else if matches!(*o, ObjRef::Target(i) if target_may_be_player(i, t.targets)) {
                prop::PLAYER_OR_CONTROLLER
            } else {
                prop::CONTROLLER
            };
            if !crate::toggle::on("controller-read-after-control-change")
                && let ObjRef::Target(i) = *o
                && matches!(p, PlayerRef::ControllerOf(_))
                && let Some(&r) = t.copies.get(usize::from(i) + 8)
                && r != NO_COPY
            {
                return Ok(format!("r{r}"));
            }
            let (src, r) = match *o {
                ObjRef::AttachedToSource => {
                    let r = t.reg()?;
                    t.lines
                        .push(format!("GET r{r}, ctx.self, #{}", prop::ATTACHED));
                    (format!("r{r}"), r)
                }
                // CR 608.2h: the controller or owner of a target read after
                // it moves is the original reference's, so it goes through
                // the copy register when the body reads it.
                ObjRef::Target(i) => (format!("r{}", t.copy(i)), t.reg()?),
                // CR 108.3: an object's owner never changes when it moves
                // zones, so `OwnerOf(SourceBecame)` reads `OWNER` of `ctx.self`
                // (from held LKI once the source has departed).
                ObjRef::SourceBecame if matches!(p, PlayerRef::OwnerOf(_)) => {
                    if crate::toggle::on("source-became-owner-is-controller") {
                        return Ok("ctx.controller".into());
                    }
                    ("ctx.self".into(), t.reg()?)
                }
                // CR 603.2, 608.2h: read current controller/owner when live, or
                // LKI from the 1-member event group if the subject departed.
                ObjRef::EventSubject if t.trigger => return event_subject_seat(k, t),
                ObjRef::Bound(b) => return super::each_object::whose(b, k, t),
                other => (resolve_obj(other, t)?, t.reg()?),
            };
            t.lines.push(format!("GET r{r}, {src}, #{k}"));
            format!("r{r}")
        }
    })
}

/// The owner of the object the source is or was attached to. It may have left while the ability
/// waited, and its owner is still known (CR 108.3, 608.2h): "shuffle enchanted creature into its
/// owner's library" shuffles that library (CR 701.24c).
fn host_owner(t: &mut Text<'_>) -> Result<String, Refusal> {
    let r = t.reg()?;
    t.lines
        .push(format!("GET r{r}, ctx.self, #{}", prop::HOST_OWNER));
    Ok(format!("r{r}"))
}

/// The filter of a counted set: a meld card's own partner name compiles to the
/// meld-partner atom (CR 701.42b), anything else as any filter.
fn count_filter_ref(c: &mut Compiled, f: &Filter, t: &mut Text<'_>) -> Result<String, Refusal> {
    if super::linked::partner::is_meld_partner_filter(f) {
        super::operand::filter_ref_partner(c, f, t)
    } else {
        filter_ref(c, f, t)
    }
}

fn moved_count(
    r: super::results::Read<'_>,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<String, Refusal> {
    if r.before {
        return super::mill_this_way::read_before(
            super::mill_this_way::Fold::Count,
            r.k,
            r.filter_or_any(),
            c,
            t,
        );
    }
    let Some(f) = r.filter else {
        // The one card an earlier instruction put, or nothing (CR 608.2c).
        if let Some(reg) = r
            .card(t)
            .filter(|_| !super::results::has_set(usize::from(r.k), t))
        {
            // Wrong compile (scenario mutant, CR 608.2c): the card counts as not put.
            if crate::toggle::on("one-put-card-counts-as-none") {
                return Ok("#0".into());
            }
            let there = t.reg()?;
            t.lines.push(format!("NE r{there}, r{reg}, #0"));
            return Ok(format!("r{there}"));
        }
        return super::results::count_this_way(r.k, t);
    };
    // A nested body's effects all carry its top-level effect's index
    // (`this_way.at`): a move recorded at `k` is the later one, and a draw at
    // the same index ("draw, then discard") is not read (CR 608.2c).
    // Mutant: the draw is read even when a move is recorded at `k`.
    let moved = super::results::has_set(usize::from(r.k), t)
        && !crate::toggle::on("recruit-reads-the-draw");
    if let Some(reg) = r.card(t).filter(|_| !moved) {
        let f = filter_ref(c, f, t)?;
        let yes = t.reg()?;
        t.lines.push(format!("TEST r{yes}, {f}, r{reg}"));
        return Ok(format!("r{yes}"));
    }
    super::mill_this_way::count(r.k, f, c, t)
}

/// How many objects of `s` an instruction before it moved, affected or created (CR 608.2c), when `s` is such a set.
fn of_this_way(s: &ObjSet, c: &mut Compiled, t: &mut Text<'_>) -> Option<Result<String, Refusal>> {
    if let Some(r) = super::results::any(s) {
        return Some(moved_count(r, c, t));
    }
    match *s {
        ObjSet::Created(_) => Some(super::created::count(t)),
        _ => super::affected::count(s, c, t).transpose(),
    }
}

pub(crate) fn amount(v: &Value, c: &mut Compiled, t: &mut Text<'_>) -> Result<String, Refusal> {
    if let Some(r) = super::look_back::kept(v, t) {
        return Ok(r);
    }
    match v {
        Value::Fixed(n) => u16::try_from(*n)
            .map(|n| format!("#{n}"))
            .map_err(|_| "compile:negative amount".into()),
        Value::X => {
            c.x = true;
            Ok("ctx.x".into())
        }
        // CR 603.12: the number `REFLEX` took along.
        Value::Count(_) if super::reflexive::of_the_moved(v) => Ok("ctx.event_n".into()),
        Value::Count(s) => {
            if let Some(n) = of_this_way(s, c, t) {
                return n;
            }
            // CR 603.7c: a delayed trigger that holds cards counts the ones it still holds, as the
            // group of its own event.
            let s = if **s == ObjSet::Held && t.held {
                &ObjSet::EventGroup
            } else {
                &**s
            };
            if let Some(f) = super::attackers::group(s, c, t)? {
                let r = t.reg()?;
                t.lines.push(format!("COUNT r{r}, {f}"));
                return Ok(format!("r{r}"));
            }
            let zs = set_filter_owner(s)?;
            if zs.owner.is_none() && zs.excluded.is_empty() && zs.guards.is_empty() {
                let f = if zs.event_group {
                    event_group_filter_ref(c)
                } else {
                    count_filter_ref(c, &zs.filter, t)?
                };
                let r = t.reg()?;
                t.lines.push(format!("COUNT r{r}, {f}"));
                return Ok(format!("r{r}"));
            }
            let owner_guard = zs
                .owner
                .as_ref()
                .is_some_and(|(p, _)| owner_needs_live_guard(p));
            // The total comes first: the loop's own registers (the seat read,
            // the guards' scratch, the member) are dead once it ends, so a
            // second count in the same body reuses them.
            let acc = t.reg()?;
            let mark = t.next;
            let owner = match zs.owner {
                Some((p, want_eq)) => Some((player(&p, t)?, want_eq)),
                None => None,
            };
            let eval = eval_guards(&zs.guards, c, t)?;
            let f = count_filter_ref(c, &zs.filter, t)?;
            let o = t.reg()?;
            t.lines.push(format!("LOAD r{acc}, #0"));
            let dead_skip = if let Some((who, _)) = owner.as_ref().filter(|_| owner_guard) {
                t.lines.push(format!("LOAD r{o}, #0"));
                t.lines.push(format!("EQ r{o}, {who}, {who}"));
                let at = t.pc();
                t.lines.push(String::new());
                Some(at)
            } else {
                None
            };
            let head = t.pc();
            t.lines.push(String::new());
            let skips = emit_guards(o, &zs.excluded, owner, &eval, t)?;
            t.lines.push(format!("ADD r{acc}, r{acc}, #1"));
            let next = t.pc();
            t.lines.push(format!("NEXT #{head}"));
            let end = t.pc();
            if let Some(l) = t.lines.get_mut(head) {
                *l = format!("FOR_EACH_OBJ r{o}, {f}, #{end}");
            }
            if let Some(at) = dead_skip
                && let Some(l) = t.lines.get_mut(at)
            {
                *l = format!("JUMP_IF_NOT r{o}, #{end}");
            }
            patch_guards(&skips, next, t);
            t.next = mark;
            Ok(format!("r{acc}"))
        }
        Value::Expr(x) => arith::amount(x, c, t),
        Value::Bound(id) => match t.bound_values.iter().rev().find(|b| b.0 == *id) {
            Some(&(_, r)) => Ok(format!("r{r}")),
            None => Err("compile:unbound value".into()),
        },
        // CR 702.33d: the source's kick total (its last-known kicks once gone).
        Value::Kicks => {
            let d = t.reg()?;
            t.lines.push(format!(
                "GET r{d}, ctx.self, #{}",
                gx_prog::filter::prop::KICKS
            ));
            Ok(format!("r{d}"))
        }
        Value::Share(i) => damage::share(*i, t),
        Value::When(k, v) => when(k, v, c, t),
    }
}

/// CR 608.2c: the number `v` while `k` holds, else 0; none for a condition that cannot be asked (608.2b).
fn when(
    k: &gx_ir::flow::Cond,
    v: &Value,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<String, Refusal> {
    let yes = super::flow::test(k, c, t)?;
    if *v != Value::Fixed(1) {
        let n = amount(v, c, t)?;
        t.lines.push(format!("MUL {yes}, {yes}, {n}"));
    }
    Ok(yes)
}

/// Like [`player`], but keeps a defending player who has left the game (CR 800.4i) for
/// reading last-known seat counters.
pub(crate) fn player_lki(p: &PlayerRef, t: &mut Text<'_>) -> Result<String, Refusal> {
    match p {
        PlayerRef::DefendingPlayerOf(o) => defending(*o, true, t),
        _ => player(p, t),
    }
}

/// The operand of "defending player" of `o` (CR 506.2, 508.5). The source's
/// own seat comes from the live combat row or, once it has left combat, the
/// attack trigger's saved seat; the event's attacker is read from the event
/// group the same way. A dead register (nobody) makes the effect do nothing,
/// never fall back to the controller (CR 608.2b).
fn defending(o: ObjRef, lki: bool, t: &mut Text<'_>) -> Result<String, Refusal> {
    let prop_code = u16::from(prop::DEFENDING) | (u16::from(lki) << 8);
    let event = match o {
        // CR 508.5a: each attacker of a loop has its own.
        ObjRef::Bound(b) => {
            // Wrong compile (scenario mutant, CR 508.5a): the lands of the attacker's own controller count.
            let whose = match crate::toggle::on("each-defender-is-the-controller") {
                true => prop::CONTROLLER,
                false => prop::DEFENDING,
            };
            return super::each_object::whose(b, whose, t);
        }
        ObjRef::EventOther => {
            let (o, r) = (super::guards::resolve_obj(o, t)?, t.reg()?);
            t.lines.push(format!("GET r{r}, {o}, #{prop_code}"));
            return Ok(format!("r{r}"));
        }
        ObjRef::Source => false,
        ObjRef::EventSubject if t.trigger => true,
        _ => return Err("engine:defending player of object".into()),
    };
    // Wrong compile (scenario mutant): the seat after the controller.
    if crate::toggle::on("defending-player-is-next-opponent") {
        let r = t.reg()?;
        t.lines.push(format!("ADD r{r}, ctx.controller, #1"));
        return Ok(format!("r{r}"));
    }
    if !event {
        let r = t.reg()?;
        t.lines.push(format!("GET r{r}, ctx.self, #{prop_code}"));
        return Ok(format!("r{r}"));
    }
    event_subject_seat(prop::DEFENDING, t)
}

/// Reads seat property `k` of the trigger's event-group subject (CR 603.2,
/// 608.2h). Marks the destination register dead first (`LOAD r, #0`;
/// `GET r, r, #CONTROLLER`) so an empty event group
/// leaves it dead rather than at seat 0.
fn event_subject_seat(k: u8, t: &mut Text<'_>) -> Result<String, Refusal> {
    let dst = t.reg()?;
    let mark = t.next;
    let m = t.reg()?;
    t.lines.push(format!("LOAD r{dst}, #0"));
    t.lines
        .push(format!("GET r{dst}, r{dst}, #{}", prop::CONTROLLER));
    let head = t.pc();
    t.lines.push(String::new());
    t.lines.push(format!("GET r{dst}, r{m}, #{k}"));
    t.lines.push(format!("NEXT #{head}"));
    let end = t.pc();
    if let Some(l) = t.lines.get_mut(head) {
        *l = format!("FOR_EACH_OBJ r{m}, #@EG, #{end}");
    }
    t.next = mark;
    Ok(format!("r{dst}"))
}

/// The ops that put an ability's read target count (`Body::read`, CR 603.3d,
/// 601.2c, 602.2b) into a register, in the routine's prologue: the engine runs
/// them alone as the targets are chosen (`Compiled::count_read`). They use the
/// registers a gathered word leaves and give them back (the routine never reads
/// the result).
pub(super) fn prologue(
    b: &gx_ir::effect::Body,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    super::created::prologue(b, c, t)?;
    count_prefix(b, c, t)
}

fn count_prefix(
    b: &gx_ir::effect::Body,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let Some(r) = &b.read else {
        return Ok(());
    };
    let (base, from) = (t.next, t.lines.len());
    let v = match &r.max {
        Value::Expr(e) if let gx_ir::arith::Expr::ModesChosen(o) = **e => {
            super::arith::prop_of(o, prop::MODES_CHOSEN.into(), c, t)?
        }
        n => amount(n, c, t)?,
    };
    let k = t.reg()?;
    t.lines.push(format!("LOAD r{k}, {v}"));
    let to = u16::try_from(t.lines.len()).map_err(|_| "compile:target read size")?;
    let from = u16::try_from(from).map_err(|_| "compile:target read size")?;
    let modes = r.places == 0 && t.trigger;
    c.count_read = Some(gx_prog::spell::CountRead {
        start: if modes {
            gx_prog::spell::CountRead::MODES
        } else {
            r.start
        },
        from,
        to,
        reg: k,
        exact: b.counts.iter().any(|c| c.start == r.start && c.min_x),
    });
    t.next = base;
    Ok(())
}

/// The ops that count each of `vs`, the numbers the cost of a spell or an activated ability asks for (CR
/// 601.2f), behind the routine's end: the engine runs each alone (`Compiled::numbers`), with every register
/// free, and reads register 0. One that asks about the ability's target has it in register 0 as it starts.
pub(super) fn numbers(vs: &[Value], c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let size = |n: usize| u16::try_from(n).map_err(|_| "compile:cost number size".to_owned());
    for v in vs {
        t.next = u8::from(super::asks_the_target(v));
        let from = size(t.lines.len())?;
        let n = amount(v, c, t)?;
        t.lines.push(format!("LOAD r0, {n}"));
        c.numbers.push(gx_prog::spell::CountRead {
            from,
            to: size(t.lines.len())?,
            ..Default::default()
        });
    }
    Ok(())
}
