//! `gx-front::census`: the IR node kinds a face uses, walked by the schema.
//!
//! A kind is `Type::Variant` for every enum value met while walking a face's
//! abilities with the release's frozen schema (oracle-grammar
//! `schema-240.json`, rebuilt from `schema/history/`). The walk is type-directed, so field names never count
//! as kinds, and free strings and numbers are skipped (they are operands,
//! and card text is never recorded). A string value of a type the schema
//! does not hold is vocabulary (`CardType::Creature`, `Color::Green`): a
//! table entry, not a construct ([`Schema::is_vocabulary`]). One kind is
//! narrower than its variant: a `SubtypeEdit::Add` that names a subtype the
//! schema's `CreatureType` lacks also counts as `SubtypeEdit::Add[NonCreature]`
//! (a land, artifact or enchantment type added, CR 205.3g to 205.3i), since
//! the edit's list is of every subtype and only creature types lower.
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use crate::json::Value;
use std::collections::{BTreeMap, BTreeSet};

/// The schema's type table.
pub struct Schema<'a> {
    types: BTreeMap<&'a str, &'a Value>,
}

/// Type names that are numbers or free text: operands, never kinds.
const PRIMS: [&str; 9] = [
    "String", "bool", "u8", "u16", "u32", "u64", "i32", "i64", "usize",
];

/// Generic escape forms: their family or name tag is part of the kind.
const GENERIC: [(&str, &str); 4] = [
    ("Ability", "Primitive"),
    ("Change", "Primitive"),
    ("Operand", "Vocabulary"),
    ("Operand", "Term"),
];

impl<'a> Schema<'a> {
    /// The type table of a parsed schema file.
    pub fn new(schema: &'a Value) -> Option<Self> {
        let t = schema.get("schema")?.get("types")?.obj()?;
        Some(Self {
            types: t.iter().map(|(k, v)| (k.as_str(), v)).collect(),
        })
    }

    /// Whether `kind`'s type is vocabulary (not in the schema's table).
    pub fn is_vocabulary(&self, kind: &str) -> bool {
        let ty = kind.split("::").next().unwrap_or(kind);
        !self.types.contains_key(ty)
    }

    /// The kinds of one ability value, added to `out`.
    pub fn ability(&self, v: &Value, out: &mut BTreeSet<String>) {
        self.named("Ability", v, out);
    }

    /// The kinds of one `Change` value, added to `out`.
    pub fn change(&self, v: &Value, out: &mut BTreeSet<String>) {
        self.named("Change", v, out);
    }

    /// The kinds of one `ObjectFilter` value, added to `out`.
    pub(crate) fn filter(&self, v: &Value, out: &mut BTreeSet<String>) {
        self.named("ObjectFilter", v, out);
    }

    /// Whether `v` names a unit variant of the schema's `CreatureType`.
    fn creature_type(&self, v: &Value) -> bool {
        let variants = self
            .types
            .get("CreatureType")
            .and_then(|t| t.get("Enum")?.get("variants")?.arr());
        v.str().is_some_and(|s| {
            variants.is_some_and(|vs| {
                vs.iter()
                    .any(|p| matches!(p.arr(), Some([n, f]) if n.str() == Some(s) && f.str() == Some("Unit")))
            })
        })
    }

    fn ty(&self, t: &Value, v: &Value, out: &mut BTreeSet<String>) {
        if v.is_null() {
            return;
        }
        let Some([(k, a)]) = t.obj() else { return };
        match k.as_str() {
            "Vec" => {
                for x in v.arr().unwrap_or(&[]) {
                    self.ty(a, x, out);
                }
            }
            "Option" | "Box" => self.ty(a, v, out),
            "Tuple" => self.tuple(a.arr().unwrap_or(&[]), v, out),
            "Named" => {
                if let Some(n) = a.str() {
                    self.named(n, v, out);
                }
            }
            _ => {}
        }
    }

    fn tuple(&self, ts: &[Value], v: &Value, out: &mut BTreeSet<String>) {
        if let [one] = ts {
            self.ty(one, v, out);
        } else if let Some(xs) = v.arr() {
            for (t, x) in ts.iter().zip(xs) {
                self.ty(t, x, out);
            }
        }
    }

    fn fields(&self, f: &Value, v: &Value, out: &mut BTreeSet<String>) {
        if v.is_null() {
            return;
        }
        if let Some(named) = f.get("Named").and_then(Value::arr) {
            if v.obj().is_none() {
                return;
            }
            for pair in named {
                if let Some([n, t]) = pair.arr()
                    && let (Some(n), Some(x)) = (n.str(), n.str().and_then(|n| v.get(n)))
                {
                    let _ = n;
                    self.ty(t, x, out);
                }
            }
        } else if let Some(tup) = f.get("Tuple").and_then(Value::arr) {
            self.tuple(tup, v, out);
        }
    }

    fn named(&self, name: &str, v: &Value, out: &mut BTreeSet<String>) {
        if PRIMS.contains(&name) {
            return;
        }
        let Some(td) = self.types.get(name) else {
            if let Some(s) = v.str() {
                out.insert(format!("{name}::{s}"));
            }
            return;
        };
        if let Some(st) = td.get("Struct") {
            if name == "Named" && v.obj().is_some() {
                let st_ = v.get("source_type").and_then(Value::str).unwrap_or("");
                let fm = v.get("form").and_then(Value::str).unwrap_or("");
                out.insert(format!("Named::{st_}/{fm}"));
                for op in v.get("operands").and_then(Value::arr).unwrap_or(&[]) {
                    self.named("Operand", op, out);
                }
                return;
            }
            self.fields(st, v, out);
            return;
        }
        let Some(en) = td.get("Enum") else { return };
        let adjacent = matches!(en.get("adjacent"), Some(Value::Bool(true)));
        let (var, payload) = if adjacent {
            match v.get("kind").and_then(Value::str) {
                Some(k) => (k, v.get("args").unwrap_or(&Value::Null)),
                None => return,
            }
        } else if let Some(s) = v.str() {
            (s, &Value::Null)
        } else if let Some([(k, p)]) = v.obj() {
            (k.as_str(), p)
        } else {
            return;
        };
        let mut kind = format!("{name}::{var}");
        if GENERIC.contains(&(name, var)) && payload.obj().is_some() {
            let tag = match payload.get("name").and_then(Value::str) {
                Some(n) => n.to_owned(),
                None => format!(
                    "{}/{}",
                    payload.get("family").and_then(Value::str).unwrap_or("None"),
                    payload.get("form").and_then(Value::str).unwrap_or("None")
                ),
            };
            kind = format!("{kind}[{tag}]");
        }
        out.insert(kind);
        if (name, var) == ("SubtypeEdit", "Add")
            && payload
                .arr()
                .is_none_or(|xs| !xs.iter().all(|x| self.creature_type(x)))
        {
            out.insert("SubtypeEdit::Add[NonCreature]".to_owned());
        }
        let f = en.get("variants").and_then(Value::arr).and_then(|vs| {
            vs.iter().find_map(|p| match p.arr() {
                Some([n, f]) if n.str() == Some(var) => Some(f),
                _ => None,
            })
        });
        if let Some(f) = f {
            self.fields(f, payload, out);
        }
    }
}

/// Counts of one census: cards and the kinds that refuse them.
#[derive(Default)]
pub struct Census {
    /// Pool cards seen.
    pub cards: usize,
    /// Pool cards every kind of which has a lowering, and that lowered.
    pub lowerable: usize,
    /// Pool cards refused because a kind has no lowering.
    pub refused_by_kind: usize,
    /// Pool cards whose kinds all lower but whose shape the lowering refused.
    pub refused_by_shape: usize,
    /// Refusing kind to the cards it refuses (a card counts under each of
    /// its missing kinds).
    pub refusing: BTreeMap<String, usize>,
    /// Kinds that refuse a card alone (its only missing kind), to cards.
    pub sole: BTreeMap<String, usize>,
    /// IR families (the type before `::`) that refuse a card alone (every
    /// missing kind is of that family), to cards: the next lowering families
    /// sized.
    pub sole_family: BTreeMap<String, usize>,
    /// Shape refusals by reason.
    pub shapes: BTreeMap<String, usize>,
}

impl Census {
    /// Counts one card: lowered, or refused by these kinds (a lone
    /// `shape:` reason is a shape refusal).
    pub fn count(&mut self, r: Result<(), Vec<String>>) {
        self.cards += 1;
        let ks = match r {
            Ok(()) => {
                self.lowerable += 1;
                return;
            }
            Err(ks) => ks,
        };
        if let [one] = ks.as_slice()
            && one.starts_with("shape:")
        {
            self.refused_by_shape += 1;
            *self.shapes.entry(one.clone()).or_default() += 1;
            return;
        }
        self.refused_by_kind += 1;
        if let [one] = ks.as_slice() {
            *self.sole.entry(one.clone()).or_default() += 1;
        }
        let fam = |k: &String| k.split("::").next().unwrap_or("").to_owned();
        if let Some(f) = ks.first().map(fam)
            && ks.iter().all(|k| fam(k) == f)
        {
            *self.sole_family.entry(f).or_default() += 1;
        }
        for k in ks {
            *self.refusing.entry(k).or_default() += 1;
        }
    }

    /// The `k` kinds refusing the most cards, most first, then by name.
    pub fn top(&self, k: usize) -> Vec<(&str, usize)> {
        let mut v: Vec<_> = self
            .refusing
            .iter()
            .map(|(n, c)| (n.as_str(), *c))
            .collect();
        v.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
        v.truncate(k);
        v
    }

    /// The report: counts and kind names only.
    pub fn report(&self, k: usize) -> String {
        let mut s = format!(
            "census: cards={} lowerable={} refused={} (by kind {}, by shape {})\n",
            self.cards,
            self.lowerable,
            self.refused_by_kind + self.refused_by_shape,
            self.refused_by_kind,
            self.refused_by_shape
        );
        for (i, (n, c)) in self.top(k).iter().enumerate() {
            let sole = self.sole.get(*n).copied().unwrap_or(0);
            s.push_str(&format!(
                "refusing {:>2} {n}\tcards={c}\tsole={sole}\n",
                i + 1
            ));
        }
        let mut sole: Vec<_> = self.sole.iter().collect();
        sole.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
        for (n, c) in sole.into_iter().take(2 * k) {
            s.push_str(&format!("sole {n}\tcards={c}\n"));
        }
        let mut fam: Vec<_> = self.sole_family.iter().collect();
        fam.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
        for (n, c) in fam.into_iter().take(k) {
            s.push_str(&format!("family {n}\tcards={c}\n"));
        }
        for (n, c) in &self.shapes {
            s.push_str(&format!("shape {n}\tcards={c}\n"));
        }
        s
    }
}
