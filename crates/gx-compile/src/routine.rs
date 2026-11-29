//! `gx-compile::routine`: effects, costs, conditions to routines.
//!
//! Each IR effect lowers to a fixed op pattern (02 "Routine compile") over
//! the routine's registers: target `i` is register `ri` (the `Resolve`
//! frame loads and rechecks the targets, CR 608.2b), the source is
//! `ctx.self`, the controller `ctx.controller` and X `ctx.x` (CR 107.3).
//!
//! | IR | Ops | CR |
//! |---|---|---|
//! | damage to one object or player | `DEAL_DAMAGE ctx.self, o, n` | 120.2 |
//! | destroy, tap, untap one object | `DESTROY o`, `TAP o`, `UNTAP o` | 701.8, 701.26 |
//! | move one object | `MOVE o, zone, #0`; `EXILE o` | 400.3, 701.13 |
//! | counters on one object | `ADD_COUNTERS o, #k, n` | 122.1 |
//! | draw, gain, lose, mill for one player | `DRAW p, n`, `GAIN_LIFE`, `LOSE_LIFE`, `MILL` | 121.1, 119.3, 701.17 |
//! | add mana | `ADD_MANA ctx.controller, kI` | 106.3 |
//!
//! An effect over every object of a zone, every player or opponent, or a
//! counted number needs an op the engine does not run yet (`FOR_EACH_OBJ`,
//! `FOR_EACH_SEAT`, `COUNT`, `GET`): it refuses with `engine:<op>`, the
//! count the next engine brief reads.
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use gx_ir::effect::{Body, Counter, Destination, Effect, Mana, Recipient};
use gx_ir::filter::{ObjRef, ObjSet, PlayerRef, PlayerSet};
use gx_ir::value::Value;
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;

use crate::filter::Refusal;

/// Object counter ids (`gx-view::sba_cand::counter`, the ids state-based
/// checks read; gx-bench's family test holds them equal).
pub mod counter {
    /// +1/+1.
    pub const PLUS_ONE: u8 = 1;
    /// -1/-1.
    pub const MINUS_ONE: u8 = 2;
}

/// A compiled routine: its ops (`RET` last), the mana it adds (one constant
/// `kI` per entry: type WUBRG C as 0 to 5, amount), and what the 605.1a
/// bit reads.
#[derive(Clone, Debug, Default)]
pub struct Compiled {
    /// The ops.
    pub ops: Vec<Op>,
    /// One `ADD_MANA` constant per entry: (mana type, amount).
    pub adds: Vec<(u8, u8)>,
    /// A card moves to or from a library (CR 605.1a).
    pub library: bool,
    /// It reads `ctx.x`.
    pub x: bool,
    /// Target registers it reads: one past the highest `ri`.
    pub targets: u8,
}

fn obj(o: ObjRef) -> String {
    match o {
        ObjRef::Source => "ctx.self".into(),
        ObjRef::Target(i) => format!("r{i}"),
    }
}

fn one(s: &ObjSet) -> Result<String, Refusal> {
    match s {
        ObjSet::One(o) => Ok(obj(*o)),
        ObjSet::Zone { .. } => Err("engine:FOR_EACH_OBJ".into()),
    }
}

fn player(p: &PlayerSet) -> Result<String, Refusal> {
    match p {
        PlayerSet::One(PlayerRef::You) => Ok("ctx.controller".into()),
        PlayerSet::One(PlayerRef::Target(i)) => Ok(format!("r{i}")),
        PlayerSet::One(PlayerRef::ControllerOf(_) | PlayerRef::OwnerOf(_)) => {
            Err("engine:GET".into())
        }
        PlayerSet::All | PlayerSet::Opponents(_) => Err("engine:FOR_EACH_SEAT".into()),
    }
}

fn amount(v: &Value, x: &mut bool) -> Result<String, Refusal> {
    match v {
        Value::Fixed(n) => u16::try_from(*n)
            .map(|n| format!("#{n}"))
            .map_err(|_| "compile:negative amount".into()),
        Value::X => {
            *x = true;
            Ok("ctx.x".into())
        }
        Value::Count(_) => Err("engine:COUNT".into()),
    }
}

fn mana_index(m: Mana) -> u8 {
    m as u8
}

fn line(e: &Effect, c: &mut Compiled) -> Result<String, Refusal> {
    let x = &mut c.x;
    Ok(match e {
        Effect::Damage { to, amount: n } => {
            let to = match to {
                Recipient::Target(i) => format!("r{i}"),
                Recipient::Objects(s) => one(s)?,
                Recipient::Players(p) => player(p)?,
            };
            format!("DEAL_DAMAGE ctx.self, {to}, {}", amount(n, x)?)
        }
        Effect::Destroy(s) => format!("DESTROY {}", one(s)?),
        Effect::Tap(s) => format!("TAP {}", one(s)?),
        Effect::Untap(s) => format!("UNTAP {}", one(s)?),
        Effect::Move(s, d) => {
            let o = one(s)?;
            match d {
                Destination::Exile => format!("EXILE {o}"),
                Destination::Hand => format!("MOVE {o}, #1, #0"),
                Destination::Graveyard => format!("MOVE {o}, #3, #0"),
                Destination::LibraryTop | Destination::LibraryBottom => {
                    c.library = true;
                    let pos = if *d == Destination::LibraryTop {
                        0
                    } else {
                        256
                    };
                    format!("MOVE {o}, #{pos}, #0")
                }
            }
        }
        Effect::AddCounters {
            on,
            counter: k,
            count,
        } => {
            let id = match k {
                Counter::PlusOne => counter::PLUS_ONE,
                Counter::MinusOne => counter::MINUS_ONE,
            };
            format!("ADD_COUNTERS {}, #{id}, {}", one(on)?, amount(count, x)?)
        }
        Effect::Draw(p, n) => {
            c.library = true;
            format!("DRAW {}, {}", player(p)?, amount(n, &mut c.x)?)
        }
        Effect::Mill(p, n) => {
            c.library = true;
            format!("MILL {}, {}", player(p)?, amount(n, &mut c.x)?)
        }
        Effect::GainLife(p, n) => format!("GAIN_LIFE {}, {}", player(p)?, amount(n, x)?),
        Effect::LoseLife(p, n) => format!("LOSE_LIFE {}, {}", player(p)?, amount(n, x)?),
        Effect::AddMana(list) => {
            let mut s = String::new();
            for &(m, n) in list {
                let k = c.adds.len();
                c.adds.push((mana_index(m), n));
                if !s.is_empty() {
                    s.push('\n');
                }
                s.push_str(&format!("ADD_MANA ctx.controller, k{k}"));
            }
            s
        }
    })
}

/// Assembles op text into a routine ending in `RET`.
pub fn assemble_text(text: &str) -> Result<Vec<Op>, Refusal> {
    let lines = text.lines().count() + 1;
    let mut ops = vec![Op::ZERO; lines + 1];
    let n = assemble(text, &mut ops).map_err(|e| format!("compile:assemble {e:?}"))?;
    ops.truncate(n + 1);
    Ok(ops)
}

/// Compiles a body's effects (its targets are the caller's).
pub fn compile(b: &Body) -> Result<Compiled, Refusal> {
    let mut c = Compiled::default();
    let mut text = String::new();
    for e in &b.effects {
        text.push_str(&line(e, &mut c)?);
        text.push('\n');
    }
    text.push_str("RET");
    for w in text.split(|ch: char| !ch.is_ascii_alphanumeric()) {
        if let Some(i) = w.strip_prefix('r').and_then(|d| d.parse::<u8>().ok()) {
            c.targets = c.targets.max(i.saturating_add(1));
        }
    }
    c.ops = assemble_text(&text)?;
    Ok(c)
}
