//! The keyword-mechanic census, printed and not pinned (02 "Keyword
//! expansion"): for every mechanic a pool card names (an
//! `Ability::Mechanic` name, a keyword the lowering has no bit for, the
//! enchant keyword, equip), the pool cards it refuses and the pool cards
//! where it is the only gap. A refusal kind belongs to a mechanic when it
//! is that mechanic's node kind or its `engine:` refusal; a card's only gap
//! is a mechanic when every refusal kind of the card belongs to it alone.
//! Prints `census: mechanic <name> <refused> <only gap>`, top 40, by
//! refused. Counts and kind names only. Skips, saying so, when the release
//! is absent.

gx_alloc::install!();

use gx_front::json::Value;
use gx_front::{lower, ogram};
use std::collections::{BTreeMap, BTreeSet};

/// Rows printed.
const TOP: usize = 40;

/// Keywords whose node names the mechanic itself.
const KEYWORDS: [&str; 8] = [
    "Protection",
    "HexproofFrom",
    "Landwalk",
    "Ward",
    "Prowess",
    "Flanking",
    "Changeling",
    "Devoid",
];

/// The mechanic names one face's abilities use.
fn names(v: &Value, out: &mut BTreeSet<String>) {
    if let Some(xs) = v.arr() {
        xs.iter().for_each(|x| names(x, out));
        return;
    }
    let Some(o) = v.obj() else { return };
    let kind = v.get("kind").and_then(Value::str).unwrap_or("");
    let args = v.get("args").unwrap_or(&Value::Null);
    match kind {
        "Mechanic" => {
            if let Some(m) = args.get("mechanic").and_then(Value::str) {
                out.insert(m.to_owned());
            }
        }
        "Enchant" => {
            out.insert("Enchant".into());
        }
        "Activated" if args.get("origin").and_then(Value::str) == Some("Equip") => {
            out.insert("Equip".into());
        }
        k if KEYWORDS.contains(&k) => {
            out.insert(k.to_owned());
        }
        _ => {}
    }
    o.iter().for_each(|(_, x)| names(x, out));
}

/// The mechanic a refusal kind belongs to, if one; `Ability::Mechanic`
/// (before its lowering exists) belongs to every mechanic name.
fn owner(kind: &str) -> Option<&str> {
    if let Some(m) = kind.strip_prefix("engine:mechanic ") {
        return Some(m);
    }
    Some(match kind {
        "Ability::Mechanic" => "*",
        "Ability::Enchant" | "engine:enchant filter" => "Enchant",
        // `Operation::Attach` is not told from an equip origin here: `names` sees
        // only the card's origins, so any attach refusal counts for a card naming Equip.
        "ActivationOrigin::Equip" | "Operation::Attach" | "engine:equip variant" => "Equip",
        "engine:fortify variant" => "Fortify",
        "engine:protection quality" => "Protection",
        "engine:landwalk variant" => "Landwalk",
        k if k.starts_with("EnchantHosts::") => "Enchant",
        k if k.starts_with("Protection::") => "Protection",
        k => {
            let k = k.strip_prefix("Keyword::")?;
            KEYWORDS.iter().find(|n| **n == k)?
        }
    })
}

#[test]
fn mechanic_census() {
    let Some(dir) = ogram::default_dir() else {
        println!("census: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let verdicts = lower::verdicts_shared(&rel).expect("the faces decode");
    let mut by_card: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    rel.faces(|f, _| {
        if f.pool {
            names(
                f.card.get("abilities").unwrap_or(&Value::Null),
                by_card.entry(f.oracle_id.clone()).or_default(),
            );
        }
    })
    .expect("the faces decode");
    // Name to (refused, only gap).
    let mut rows: BTreeMap<String, (usize, usize)> = BTreeMap::new();
    for (id, ms) in &by_card {
        let ks = verdicts.get(id).map_or(&[][..], Vec::as_slice);
        for m in ms {
            let mine = |k: &String| owner(k).is_some_and(|o| o == m || o == "*");
            if !ks.iter().any(mine) {
                continue;
            }
            let row = rows.entry(m.clone()).or_default();
            row.0 += 1;
            let alone = ms.len() == 1 || !ks.iter().any(|k| k == "Ability::Mechanic");
            if alone && ks.iter().all(mine) {
                row.1 += 1;
            }
        }
    }
    let mut v: Vec<_> = rows.into_iter().collect();
    v.sort_by(|a, b| b.1.0.cmp(&a.1.0).then(a.0.cmp(&b.0)));
    for (m, (n, sole)) in v.into_iter().take(TOP) {
        println!("census: mechanic {m} {n} {sole}");
    }
}
