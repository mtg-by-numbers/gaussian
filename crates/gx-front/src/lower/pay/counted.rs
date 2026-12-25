//! `gx-front::lower::pay::counted`: a mana payment made as something resolves
//! whose amount is counted when it is made (CR 118.12, 608.2h, 107.3c).
//!
//! Two written forms lower to one [`CostPart::ManaCounted`]: "{X}, where X is
//! ..." (`ManaWithX` with its value) and "{1} for each ..." (`Repeated` mana,
//! one `{X}` for each generic mana of the repeated part). Fixed mana written
//! beside the counted part ("{2} plus an additional {1} for each ...") joins
//! the same cost.
//!
//! Refused by kind: a repeated part that is no generic mana, a hybrid or
//! Phyrexian symbol, two counted parts, and any part that is not mana.

use crate::json::Value;
use crate::lower::{Refusal, ability, filter};
use gx_ir::cost::{Cost, CostPart, ManaCost};
use gx_ir::value::Value as Num;

/// The cost `c` when a part of it is counted; `None` for any other cost.
pub(super) fn cost(c: &Value) -> Option<Result<Cost, Refusal>> {
    let parts = c.get("parts")?.arr()?;
    parts
        .iter()
        .any(|p| counted(p).is_some())
        .then(|| lower(parts).map(|part| Cost { parts: vec![part] }))
}

/// A counted part: its kind's name, its symbols and its value.
fn counted(p: &Value) -> Option<(&'static str, &Value, &Value)> {
    if let Some(r) = p.get("Repeated") {
        let part = r.get("part")?;
        return Some((
            "CostPart::Repeated",
            part.get("Mana").unwrap_or(part),
            r.get("times")?,
        ));
    }
    let w = p.get("ManaWithX")?;
    let x = w.get("x").filter(|x| !x.is_null())?;
    Some(("CostPart::ManaWithX", w.get("mana")?, x))
}

fn lower(parts: &[Value]) -> Result<CostPart, Refusal> {
    let mut mana = ManaCost::default();
    let mut value = None;
    for p in parts {
        let Some((kind, symbols, x)) = counted(p) else {
            // Fixed mana beside the counted part; anything else is refused by the first counted kind.
            let fixed = p.get("Mana").ok_or("CostPart::Repeated")?;
            add(&mut mana, &ability::mana_cost(fixed)?).ok_or("CostPart::Repeated")?;
            continue;
        };
        if value.is_some() || symbols.arr().is_none() {
            return Err(kind.into());
        }
        let mut m = ability::mana_cost(symbols)?;
        if kind == "CostPart::Repeated" {
            let generic = ManaCost {
                generic: m.generic,
                ..ManaCost::default()
            };
            if m != generic || m.generic == 0 {
                return Err(kind.into());
            }
            m = ManaCost {
                x: m.generic,
                ..ManaCost::default()
            };
        }
        if m.x == 0 {
            return Err(kind.into());
        }
        add(&mut mana, &m).ok_or(kind)?;
        value = Some(filter::number(x)?);
    }
    Ok(match value {
        // CR 107.3a: the X announced with the spell or ability, no count.
        Some(Num::X) | None => CostPart::Mana(mana),
        Some(x) => CostPart::ManaCounted { mana, x },
    })
}

/// Adds the symbols of `m` to `to`; `None` when one is hybrid or Phyrexian, or a count passes a byte.
fn add(to: &mut ManaCost, m: &ManaCost) -> Option<()> {
    if !m.flex.is_empty() {
        return None;
    }
    for (d, s) in to.pips.iter_mut().zip(m.pips) {
        *d = d.checked_add(s)?;
    }
    to.generic = to.generic.checked_add(m.generic)?;
    to.snow = to.snow.checked_add(m.snow)?;
    to.x = to.x.checked_add(m.x)?;
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::json::parse;

    fn of(parts: &str) -> Option<Result<Cost, Refusal>> {
        cost(&parse(format!(r#"{{"parts":[{parts}]}}"#).as_bytes()).expect("sample JSON parses"))
    }

    const TWO: &str = r#"{"args":2,"kind":"Constant"}"#;

    fn mana(generic: u8, x: u8) -> ManaCost {
        ManaCost {
            generic,
            x,
            ..ManaCost::default()
        }
    }

    /// CR 107.3c, 118.12: both written forms are one part, `{X}` once for each
    /// generic mana repeated, with the fixed mana beside it.
    #[test]
    fn both_forms_are_one_part_with_the_fixed_mana_beside_it() {
        let repeated =
            format!(r#"{{"Repeated":{{"part":{{"Mana":[{{"Generic":2}}]}},"times":{TWO}}}}}"#);
        let with_x = format!(r#"{{"ManaWithX":{{"mana":["X",{{"Color":"Red"}}],"x":{TWO}}}}}"#);
        let part = |s: &str| match of(s).expect("counted").expect("lowers").parts.as_slice() {
            [
                CostPart::ManaCounted {
                    mana,
                    x: Num::Fixed(2),
                },
            ] => *mana,
            other => panic!("{other:?}"),
        };
        assert_eq!(part(&repeated), mana(0, 2));
        assert_eq!(
            part(&format!(r#"{{"Mana":[{{"Generic":3}}]}},{repeated}"#)),
            mana(3, 2)
        );
        assert_eq!(part(&with_x).pips[3], 1);
    }

    /// An uncounted cost is not this lowering's; two counted parts, a coloured
    /// repeated part and a part that is no mana refuse by kind.
    #[test]
    fn other_costs_are_left_or_refused_by_kind() {
        assert!(of(r#"{"Mana":[{"Generic":3}]}"#).is_none());
        assert!(of(r#"{"ManaWithX":{"mana":["X"],"x":null}}"#).is_none());
        let green =
            format!(r#"{{"Repeated":{{"part":{{"Mana":[{{"Color":"Green"}}]}},"times":{TWO}}}}}"#);
        let one =
            format!(r#"{{"Repeated":{{"part":{{"Mana":[{{"Generic":1}}]}},"times":{TWO}}}}}"#);
        for s in [
            green,
            format!("{one},{one}"),
            format!(r#"{one},{{"Life":{TWO}}}"#),
        ] {
            assert_eq!(
                of(&s).expect("counted").err().as_deref(),
                Some("CostPart::Repeated"),
                "{s}"
            );
        }
    }
}
