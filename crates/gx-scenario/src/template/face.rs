//! The printed record of a face: what a template's matcher and expected values read.
//!
//! Design: [16-scenarios.md](../../../../docs/hld/16-scenarios.md), "Templates and relations".
//! Everything here comes from `gx_front::ogram::Release::faces` (`FaceRec.card`), the release's
//! own record of the printed card. Never the lowered card, the compiled program or what the
//! engine showed: the compiler answers one question only, [`Corpus::supported`].

use gx_bench::real::RealBook;
use gx_front::json::Value;
use gx_front::lower::Lowered;
use gx_front::lower::index::Index;
use gx_front::ogram::{self, FaceRec, Release};

/// One mana symbol of a printed cost (CR 107.4).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Sym {
    /// `{N}` (CR 107.4b).
    Generic(u32),
    /// One coloured symbol, as its letter `WUBRG` (CR 107.4a).
    Color(char),
    /// A hybrid symbol of two colours (CR 107.4e).
    Hybrid(char, char),
    /// `{X}` (CR 107.3).
    X,
    /// Any other symbol (Phyrexian, snow): a template that meets one refuses the card.
    Other,
}

/// One printed ability: its kind and, for the kinds a template reads, its value.
#[derive(Clone, Debug, PartialEq)]
pub struct Ab {
    /// `Keyword`, `Casting`, `Spell`, `Triggered`, ... (the release's ability kinds).
    pub kind: String,
    /// The ability's `args`, kept for the kinds a template reads (else `Null`).
    pub value: Value,
}

impl Ab {
    /// The keyword's name, for a `Keyword` ability.
    pub fn keyword(&self) -> Option<&str> {
        (self.kind == "Keyword")
            .then(|| self.value.get("kind").and_then(Value::str))
            .flatten()
    }
}

/// A face of the release, reduced to what the templates read.
#[derive(Clone, Debug, Default)]
pub struct Face {
    pub oracle_id: String,
    pub types: Vec<String>,
    pub supertypes: Vec<String>,
    pub subtypes: Vec<String>,
    /// The printed mana cost; empty when the face has none.
    pub cost: Vec<Sym>,
    /// Printed power and toughness, when both are numbers.
    pub size: Option<(i64, i64)>,
    /// Colours from the cost and the colour indicator (CR 105.2, 202.2), sorted letters.
    pub colours: Vec<char>,
    /// The names of its keyword abilities, in printed order.
    pub keywords: Vec<String>,
    pub abilities: Vec<Ab>,
}

impl Face {
    pub fn is(&self, ty: &str) -> bool {
        self.types.iter().any(|t| t == ty)
    }

    pub fn has_keyword(&self, kw: &str) -> bool {
        self.keywords.iter().any(|k| k == kw)
    }

    pub fn only_keywords(&self) -> bool {
        self.abilities.iter().all(|a| a.kind == "Keyword")
    }

    pub fn vanilla(&self) -> bool {
        self.abilities.is_empty()
    }
}

fn letter(name: &str) -> Option<char> {
    Some(match name {
        "White" => 'W',
        "Blue" => 'U',
        "Black" => 'B',
        "Red" => 'R',
        "Green" => 'G',
        _ => return None,
    })
}

fn strings(v: Option<&Value>) -> Vec<String> {
    let all = v.and_then(Value::arr).unwrap_or(&[]);
    all.iter()
        .filter_map(Value::str)
        .map(String::from)
        .collect()
}

pub fn at<'a>(v: &'a Value, ks: &[&str]) -> Option<&'a Value> {
    ks.iter().try_fold(v, |cur, k| cur.get(k))
}

pub fn str_at<'a>(v: &'a Value, ks: &[&str]) -> Option<&'a str> {
    at(v, ks).and_then(Value::str)
}

pub fn arr_at<'a>(v: &'a Value, ks: &[&str]) -> Option<&'a [Value]> {
    at(v, ks).and_then(Value::arr)
}

pub fn int_at(v: &Value, ks: &[&str]) -> Option<i64> {
    at(v, ks).and_then(Value::int)
}

pub fn plain_syms(cost: &[Sym], allow_x: bool) -> bool {
    !cost
        .iter()
        .any(|s| matches!(s, Sym::Other | Sym::Hybrid(..)) || (!allow_x && matches!(s, Sym::X)))
}

pub fn sym(v: &Value) -> Sym {
    if let Some(n) = v.get("Generic").and_then(Value::int) {
        return Sym::Generic(n as u32);
    }
    if let Some(c) = v.get("Color").and_then(Value::str).and_then(letter) {
        return Sym::Color(c);
    }
    if let Some([a, b]) = v.get("Hybrid").and_then(Value::arr)
        && let (Some(a), Some(b)) = (a.str().and_then(letter), b.str().and_then(letter))
    {
        return Sym::Hybrid(a, b);
    }
    if v.str() == Some("X") {
        return Sym::X;
    }
    Sym::Other
}

/// Unwraps the release's presentation and reminder wrappers to the ability itself.
fn ability(a: &Value) -> Option<Ab> {
    let kind = a.get("kind")?.str()?;
    let args = a.get("args")?;
    match kind {
        "WithPresentation" => ability(args.get("ability")?),
        "Keyword" if args.get("kind").and_then(Value::str) == Some("WithReminder") => {
            let kw = args.get("args")?.get("keyword")?;
            Some(Ab {
                kind: "Keyword".into(),
                value: kw.clone(),
            })
        }
        "Keyword" | "Casting" | "Spell" | "Activated" | "Triggered" | "Mechanic"
        | "Replacement" | "Static" | "Scoped" | "Conditional" | "Enchant" => Some(Ab {
            kind: kind.into(),
            value: args.clone(),
        }),
        _ => Some(Ab {
            kind: kind.into(),
            value: Value::Null,
        }),
    }
}

impl Face {
    /// The face of a record: `layout` normal, status `unique` and in the pool, else `None`.
    pub fn of(r: &FaceRec) -> Option<Face> {
        if r.layout != "normal" || r.status != "unique" || !r.pool {
            return None;
        }
        let ch = r.card.get("characteristics")?;
        let cost: Vec<Sym> = ch
            .get("mana_cost")
            .and_then(Value::arr)
            .unwrap_or(&[])
            .iter()
            .map(sym)
            .collect();
        let mut colours: Vec<char> = cost
            .iter()
            .flat_map(|s| match s {
                Sym::Color(c) => vec![*c],
                Sym::Hybrid(a, b) => vec![*a, *b],
                _ => vec![],
            })
            .chain(
                strings(ch.get("color_indicator"))
                    .iter()
                    .filter_map(|n| letter(n)),
            )
            .collect();
        colours.sort_unstable();
        colours.dedup();
        let size = match ch.get("power_toughness").and_then(Value::arr) {
            Some([p, t]) => p.int().zip(t.int()),
            _ => None,
        };
        let abilities: Vec<Ab> = r
            .card
            .get("abilities")
            .and_then(Value::arr)
            .unwrap_or(&[])
            .iter()
            .filter_map(ability)
            .collect();
        let keywords = abilities
            .iter()
            .filter_map(|a| a.keyword().map(String::from))
            .collect();
        Some(Face {
            oracle_id: r.oracle_id.clone(),
            types: strings(ch.get("card_types")),
            supertypes: strings(ch.get("supertypes")),
            subtypes: strings(ch.get("subtypes")),
            cost,
            size,
            colours,
            keywords,
            abilities,
        })
    }
}

/// The release, read once: every usable face in Oracle-id order, and the lowering index that
/// says whether a card is supported.
pub struct Corpus {
    pub faces: Vec<Face>,
    index: Index,
}

impl Corpus {
    /// Opens the pinned release; `Ok(None)` when it is not linked (`.cards/oracle-grammar`).
    pub fn open() -> Result<Option<Corpus>, String> {
        let Some(dir) = ogram::default_dir() else {
            return Ok(None);
        };
        let err = |e: ogram::Error| format!("oracle release at {}: {e:?}", dir.display());
        let release = Release::open(&dir).map_err(err)?;
        let mut faces = Vec::new();
        release
            .faces(|r, _| faces.extend(Face::of(r)))
            .map_err(err)?;
        faces.sort_by(|a, b| a.oracle_id.cmp(&b.oracle_id));
        let index = Index::open(&release).map_err(err)?;
        Ok(Some(Corpus { faces, index }))
    }

    /// Whether the card lowers and compiles alone: the only question the compiler answers.
    pub fn supported(&self, oracle_id: &str) -> bool {
        self.compiled(oracle_id).is_some()
    }

    /// The card lowered alone, for a matcher that picks by IR (`real`); `None` when it does not lower.
    pub fn lowered(&self, oracle_id: &str) -> Option<Lowered> {
        self.index.lower_one(oracle_id).ok().flatten()
    }

    /// The card lowered alone when it also compiles alone (`supported`), else `None`.
    pub fn compiled(&self, oracle_id: &str) -> Option<Lowered> {
        let l = self.lowered(oracle_id)?;
        RealBook::of(&[&l]).is_ok().then_some(l)
    }

    /// Every Oracle id the lowering index holds, any layout, in the index's order.
    pub fn ids(&self) -> impl Iterator<Item = &str> + '_ {
        self.index.ids()
    }

    /// The first face in Oracle-id order that `want` accepts and that is supported.
    pub fn first(&self, want: impl Fn(&Face) -> bool) -> Option<&Face> {
        self.faces
            .iter()
            .filter(|f| want(f))
            .find(|f| self.supported(&f.oracle_id))
    }

    /// The face with `id` when present and supported.
    pub fn by_id(&self, id: &str) -> Option<&Face> {
        self.first(|f| f.oracle_id == id)
    }
}
