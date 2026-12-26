//! The reader of what an activated ability costs, and of the mana one adds.
//!
//! Design: [16-scenarios.md](../../../../docs/hld/16-scenarios.md), "Proof templates".

mod parts;

pub use parts::Part;

use super::text::{Num, Sel, Who, colour, num, only, tag, variant, who};
use crate::template::face::{Sym, arr_at, str_at, sym};
use gx_front::json::Value;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Cost {
    pub mana: Vec<Sym>,
    pub tap: bool,
    pub sacrifice: bool,
    pub life: i64,
    /// Loyalty counters added or removed (CR 606.4).
    pub loyalty: i64,
    pub parts: Vec<Part>,
}

impl Cost {
    pub(super) fn plus(mut self, more: &Cost) -> Cost {
        self.mana.extend(more.mana.iter().cloned());
        self.tap |= more.tap;
        self.sacrifice |= more.sacrifice;
        self.life += more.life;
        self.loyalty += more.loyalty;
        self.parts.extend(more.parts.iter().cloned());
        self
    }
}

pub fn cost(v: &Value) -> Option<Cost> {
    only(v, &["parts"])?;
    let mut c = Cost::default();
    for p in arr_at(v, &["parts"])? {
        match variant(p)? {
            ("TapSymbol", _) => c.tap = true,
            ("Mana", m) => c.mana.extend(m.arr()?.iter().map(sym)),
            (k @ ("Life" | "Loyalty"), n) => {
                let Num::Is(n) = num(n)? else { return None };
                if k == "Life" {
                    c.life += n;
                } else {
                    c.loyalty += n;
                }
            }
            ("Sacrifice", s) if parts::whole(s, "objects") == Some(Sel::This) => {
                c.sacrifice = true;
            }
            (k, x) => c.parts.push(parts::part(k, x)?),
        }
    }
    Some(c)
}

pub fn mana(v: &Value) -> Option<Vec<Vec<(char, i64)>>> {
    let (k, a) = variant(v)?;
    Some(match k {
        "Amount" => {
            only(a, &["amount", "color"])?;
            let Num::Is(n) = num(a.get("amount")?)? else {
                return None;
            };
            let c = if str_at(a, &["color"])? == "Colorless" {
                'C'
            } else {
                colour(a.get("color")?)?
            };
            vec![vec![(c, n)]]
        }
        "All" => {
            let mut all = Vec::new();
            for m in a.arr()? {
                let [one] = &mana(m)?[..] else { return None };
                all.extend(one.clone());
            }
            vec![all]
        }
        "ChooseOne" => {
            let mut ways = a
                .arr()?
                .iter()
                .map(mana)
                .collect::<Option<Vec<_>>>()?
                .concat();
            if ways.iter().all(|w| w.len() == 1) {
                ways.sort_by_key(|w| "WUBRGC".find(w[0].0));
            }
            ways
        }
        _ => return None,
    })
}

pub fn adds(v: &Value) -> bool {
    match v {
        Value::Obj(kv) => {
            str_at(v, &["kind"]) == Some("AddMana") || kv.iter().any(|(_, x)| adds(x))
        }
        Value::Arr(xs) => xs.iter().any(adds),
        _ => false,
    }
}

pub fn makes(v: &Value) -> Option<Vec<Vec<(char, i64)>>> {
    only(v.get("announcement")?, &[])?;
    let [i] = arr_at(v.get("body")?, &["instructions"])? else {
        return None;
    };
    let ("Effect", e) = tag(i)? else { return None };
    let ("AddMana", m) = tag(e.get("operation")?)? else {
        return None;
    };
    only(m, &["mana", "players"])?;
    (who(m.get("players")?)? == Who::You).then_some(())?;
    mana(m.get("mana")?)
}
