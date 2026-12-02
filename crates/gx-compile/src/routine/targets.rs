//! `gx-compile::routine::targets`: structural count of target registers read by
//! a routine body (CR 115.1).
//!
//! Walks the body's own effects, values, filters, and conditions — never
//! descending into a created token's `TokenFace::abilities`, whose targets
//! belong to the token's own abilities rather than the enclosing routine
//! (CR 111.1, 115.1).

use gx_ir::arith::Expr;
use gx_ir::cost::{Cost, CostPart};
use gx_ir::discard::Discard;
use gx_ir::effect::{Body, Effect, Recipient};
use gx_ir::filter::{Filter, ObjRef, ObjSet, PlayerRef, PlayerSet};
use gx_ir::flow::Cond;
use gx_ir::library::{Chosen, Library};
use gx_ir::value::Value;

/// One past the highest target index read by `b`'s own effects (CR 115.1).
pub(super) fn used(b: &Body) -> u8 {
    let mut hi = 0u8;
    effects(&b.effects, &mut hi);
    hi
}

fn note(i: u8, hi: &mut u8) {
    *hi = (*hi).max(i.saturating_add(1));
}

fn obj_ref(o: ObjRef, hi: &mut u8) {
    if let ObjRef::Target(i) = o {
        note(i, hi);
    }
}

fn player_ref(p: PlayerRef, hi: &mut u8) {
    match p {
        PlayerRef::Target(i) => note(i, hi),
        PlayerRef::ControllerOf(o) | PlayerRef::OwnerOf(o) => obj_ref(o, hi),
        PlayerRef::You | PlayerRef::Bound(_) => {}
    }
}

fn player_set(p: &PlayerSet, hi: &mut u8) {
    match p {
        PlayerSet::One(x) | PlayerSet::Opponents(x) => player_ref(*x, hi),
        PlayerSet::All => {}
    }
}

fn obj_set(s: &ObjSet, hi: &mut u8) {
    match s {
        ObjSet::One(o) => obj_ref(*o, hi),
        ObjSet::Zone {
            players, filter: f, ..
        } => {
            if let Some(p) = players {
                player_set(p, hi);
            }
            filter(f, hi);
        }
        ObjSet::EventGroup => {}
    }
}

fn recipient(r: &Recipient, hi: &mut u8) {
    match r {
        Recipient::Target(i) => note(*i, hi),
        Recipient::Objects(s) => obj_set(s, hi),
        Recipient::Players(p) => player_set(p, hi),
    }
}

fn filter(f: &Filter, hi: &mut u8) {
    match f {
        Filter::AllOf(v) | Filter::AnyOf(v) => {
            for x in v {
                filter(x, hi);
            }
        }
        Filter::Not(x) => filter(x, hi),
        Filter::SameObject(o) => obj_ref(*o, hi),
        Filter::Compare(_, _, v) => value(v, hi),
        Filter::Any
        | Filter::Type(_)
        | Filter::Subtype(_)
        | Filter::Supertype(_)
        | Filter::Colour(_)
        | Filter::Colourless
        | Filter::Multicoloured
        | Filter::Controller(_)
        | Filter::Owner(_)
        | Filter::Zone(_)
        | Filter::Tapped
        | Filter::Attacking
        | Filter::Blocking
        | Filter::Token
        | Filter::Card
        | Filter::Permanent
        | Filter::Keyword(_)
        | Filter::Spell => {}
    }
}

fn value(v: &Value, hi: &mut u8) {
    match v {
        Value::Fixed(_) | Value::X | Value::Bound(_) => {}
        Value::Count(s) => obj_set(s, hi),
        Value::Expr(e) => match &**e {
            Expr::Mul(a, b) | Expr::Add(a, b) | Expr::Sub(a, b) | Expr::Div(a, b, _) => {
                value(a, hi);
                value(b, hi);
            }
            Expr::Most(_, s) | Expr::Sum(_, s) => obj_set(s, hi),
            Expr::Players(p) => player_set(p, hi),
            Expr::Life(p) => player_ref(*p, hi),
        },
    }
}

fn cond(c: &Cond, hi: &mut u8) {
    match c {
        Cond::Compare(a, _, b) => {
            value(a, hi);
            value(b, hi);
        }
        Cond::Is(o, f) => {
            obj_ref(*o, hi);
            filter(f, hi);
        }
        Cond::Not(x) | Cond::OnEvent(x) => cond(x, hi),
        Cond::All(v) | Cond::Any(v) => {
            for x in v {
                cond(x, hi);
            }
        }
        Cond::Paid(_) | Cond::Kicked => {}
    }
}

fn cost(c: &Cost, hi: &mut u8) {
    for p in &c.parts {
        match p {
            CostPart::Mana(_) | CostPart::Tap | CostPart::Untap => {}
            CostPart::Sacrifice { set, .. } => obj_set(set, hi),
            CostPart::Discard { filter: f, .. } => filter(f, hi),
            CostPart::PayLife(v) => value(v, hi),
            CostPart::RemoveCounters { from, .. } => obj_ref(*from, hi),
        }
    }
}

fn library(l: &Library, hi: &mut u8) {
    match l {
        Library::Search {
            searcher,
            owner,
            filter: f,
            ..
        } => {
            player_ref(*searcher, hi);
            player_ref(*owner, hi);
            filter(f, hi);
        }
        Library::Shuffle(p) => player_set(p, hi),
        Library::Put {
            from, controller, ..
        } => {
            if let Chosen::Set(s) = from {
                obj_set(s, hi);
            }
            player_ref(*controller, hi);
        }
        Library::Scry(p, n) | Library::Surveil(p, n) => {
            player_ref(*p, hi);
            value(n, hi);
        }
    }
}

fn effects(list: &[Effect], hi: &mut u8) {
    for e in list {
        match e {
            Effect::Damage { to, amount } => {
                recipient(to, hi);
                value(amount, hi);
            }
            Effect::Destroy(s)
            | Effect::Counter(s)
            | Effect::Tap(s)
            | Effect::Untap(s)
            | Effect::Move(s, _) => {
                obj_set(s, hi);
            }
            Effect::AddCounters { on, count, .. } => {
                obj_set(on, hi);
                value(count, hi);
            }
            Effect::Draw(p, n)
            | Effect::GainLife(p, n)
            | Effect::LoseLife(p, n)
            | Effect::Mill(p, n) => {
                player_set(p, hi);
                value(n, hi);
            }
            Effect::AddMana(_) | Effect::AddManaChoice { .. } | Effect::AddManaMore(_) => {}
            // CR 111.1, 115.1: token abilities are compiled on the token face,
            // never in the enclosing routine's register frame.
            Effect::CreateTokens(k) | Effect::CreateTokenAndAttach(k) => {
                player_ref(k.who, hi);
                value(&k.count, hi);
            }
            Effect::Continuous(ce) => {
                recipient(&ce.on, hi);
                for ch in &ce.changes {
                    if let gx_ir::change::Change::PumpExpr { power, toughness } = ch {
                        value(power, hi);
                        value(toughness, hi);
                    }
                }
            }
            Effect::If {
                cond: c,
                then,
                otherwise,
            } => {
                cond(c, hi);
                effects(then, hi);
                effects(otherwise, hi);
            }
            Effect::May(v) => effects(v, hi),
            Effect::Intervening(c) => cond(c, hi),
            Effect::Library(l) => library(l, hi),
            Effect::Modal(_) => {}
            Effect::Pay(p) => cost(&p.cost, hi),
            Effect::ForEachPlayer(x) => effects(&x.body, hi),
            Effect::Discard(d) => match &**d {
                Discard::Cards { players, count, .. } => {
                    player_set(players, hi);
                    value(count, hi);
                }
            },
            Effect::BindValue(_, v) => value(v, hi),
            Effect::BecomeMonarch(p) => player_ref(*p, hi),
            Effect::Sacrifice { players, set, .. } => {
                player_set(players, hi);
                obj_set(set, hi);
            }
        }
    }
}
