//! `gx-web::carddb`: card facts read at run time, read only, from the
//! card data set named by `GX_CARDDB` (its `public/` directory of
//! tab-separated files: `cards/`, `legality/` and `printings/`).
//!
//! No path is built in: without `GX_CARDDB`, or with a directory that
//! lacks `public/cards/`, [`CardDb::open`] gives `None` and the lobby says
//! card details are unavailable. Every file is read once, on first use,
//! and kept for the process's life. Facts are joined to the engine's cards
//! by Oracle id; nothing read here is written to a tracked file.
//!
//! Files (each starts with a `#carddb <kind> v1` line, then a header):
//! - `cards/<xx>.tsv`: `oracle_id name layout mana_cost mana_value
//!   type_line colors color_identity keywords oracle_sha first_released
//!   first_set paper`, sharded by the id's first two hex digits;
//! - `legality/<xx>.tsv`: `oracle_id format status`;
//! - `printings/<set>.tsv`: `printing_id oracle_id set_code
//!   collector_number rarity released`.
//!
//! Design: [docs/hld/21-web-client.md](../../../docs/hld/21-web-client.md), "Card data".

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// One card's facts.
#[derive(Clone, Debug, Default)]
pub struct Card {
    /// The Oracle id.
    pub oracle_id: String,
    /// The card's name.
    pub name: String,
    /// Its layout (`normal`, `transform`, ...).
    pub layout: String,
    /// Its mana cost (`{2}{G}`), empty when it has none.
    pub mana_cost: String,
    /// Its mana value.
    pub mana_value: String,
    /// Its type line.
    pub type_line: String,
    /// Its colours (`WU`), empty when colourless.
    pub colors: String,
    /// Its colour identity.
    pub identity: String,
    /// Keywords, comma-separated.
    pub keywords: String,
    /// Printed on paper.
    pub paper: bool,
}

/// One printing: set code, collector number, rarity, release date.
#[derive(Clone, Debug, Default)]
pub struct Printing {
    /// The set code.
    pub set: String,
    /// The collector number.
    pub number: String,
    /// The rarity.
    pub rarity: String,
    /// The release date.
    pub released: String,
}

/// The card data set.
pub struct CardDb {
    root: PathBuf,
    cards: OnceLock<BTreeMap<String, Card>>,
    names: OnceLock<BTreeMap<String, String>>,
    legal: OnceLock<BTreeMap<String, String>>,
    prints: OnceLock<BTreeMap<String, Vec<Printing>>>,
}

/// The data rows of one file (after the `#` line and the header).
fn rows(p: &Path, mut f: impl FnMut(&[&str])) {
    let Ok(text) = std::fs::read_to_string(p) else {
        return;
    };
    for line in text.lines().filter(|l| !l.starts_with('#')).skip(1) {
        let cols: Vec<&str> = line.split('\t').collect();
        f(&cols);
    }
}

/// Every `.tsv` file of a directory, sorted.
fn tsvs(dir: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir)
        .map(|rd| {
            rd.filter_map(|e| e.ok().map(|e| e.path()))
                .filter(|p| p.extension().is_some_and(|x| x == "tsv"))
                .collect()
        })
        .unwrap_or_default();
    v.sort();
    v
}

fn dash(s: &str) -> String {
    if s == "-" {
        String::new()
    } else {
        s.to_owned()
    }
}

impl CardDb {
    /// The data set at `$GX_CARDDB`, if that names a directory with
    /// `public/cards/`.
    pub fn from_env() -> Option<Self> {
        let d = std::env::var_os("GX_CARDDB")?;
        Self::open(Path::new(&d))
    }

    /// The data set at `dir`, if it has `public/cards/`.
    pub fn open(dir: &Path) -> Option<Self> {
        let root = dir.join("public");
        root.join("cards").is_dir().then(|| Self {
            root,
            cards: OnceLock::new(),
            names: OnceLock::new(),
            legal: OnceLock::new(),
            prints: OnceLock::new(),
        })
    }

    fn cards(&self) -> &BTreeMap<String, Card> {
        self.cards.get_or_init(|| {
            let mut m = BTreeMap::new();
            for p in tsvs(&self.root.join("cards")) {
                rows(&p, |c| {
                    let g = |i: usize| c.get(i).copied().unwrap_or("");
                    let card = Card {
                        oracle_id: g(0).to_owned(),
                        name: g(1).to_owned(),
                        layout: g(2).to_owned(),
                        mana_cost: dash(g(3)),
                        mana_value: g(4).to_owned(),
                        type_line: g(5).to_owned(),
                        colors: dash(g(6)),
                        identity: dash(g(7)),
                        keywords: dash(g(8)),
                        paper: g(12) == "true",
                    };
                    m.insert(card.oracle_id.clone(), card);
                });
            }
            m
        })
    }

    /// The facts of Oracle id `id`.
    pub fn card(&self, id: &str) -> Option<&Card> {
        self.cards().get(id)
    }

    /// Cards known.
    pub fn len(&self) -> usize {
        self.cards().len()
    }

    /// Whether no card is known.
    pub fn is_empty(&self) -> bool {
        self.cards().is_empty()
    }

    /// The Oracle id of a card name, any case; a two-faced card is found by
    /// its full name or its front face's. Paper printings win a tie.
    pub fn oracle_of(&self, name: &str) -> Option<&str> {
        let names = self.names.get_or_init(|| {
            let mut m: BTreeMap<String, String> = BTreeMap::new();
            let mut put = |k: String, c: &Card| {
                let keep = m
                    .get(&k)
                    .and_then(|id| self.cards().get(id))
                    .is_some_and(|o| o.paper || !c.paper);
                if !keep {
                    m.insert(k, c.oracle_id.clone());
                }
            };
            for c in self.cards().values() {
                put(c.name.to_lowercase(), c);
                if let Some((front, _)) = c.name.split_once(" // ") {
                    put(front.to_lowercase(), c);
                }
            }
            m
        });
        names.get(&name.trim().to_lowercase()).map(String::as_str)
    }

    /// Commander legality of `id`: `legal`, `banned`, `not legal`, or
    /// `unknown` when the card data has no commander row for it.
    pub fn commander(&self, id: &str) -> &str {
        let legal = self.legal.get_or_init(|| {
            let mut m = BTreeMap::new();
            for p in tsvs(&self.root.join("legality")) {
                rows(&p, |c| {
                    if c.get(1) == Some(&"commander")
                        && let (Some(id), Some(st)) = (c.first(), c.get(2))
                    {
                        m.insert((*id).to_owned(), (*st).to_owned());
                    }
                });
            }
            m
        });
        legal.get(id).map_or("unknown", String::as_str)
    }

    /// Printings of `id`, newest first.
    pub fn printings(&self, id: &str) -> &[Printing] {
        let all = self.prints.get_or_init(|| {
            let mut m: BTreeMap<String, Vec<Printing>> = BTreeMap::new();
            for p in tsvs(&self.root.join("printings")) {
                rows(&p, |c| {
                    let g = |i: usize| c.get(i).copied().unwrap_or("").to_owned();
                    m.entry(g(1)).or_default().push(Printing {
                        set: g(2),
                        number: g(3),
                        rarity: g(4),
                        released: g(5),
                    });
                });
            }
            for v in m.values_mut() {
                v.sort_by(|a, b| b.released.cmp(&a.released).then(a.set.cmp(&b.set)));
            }
            m
        });
        all.get(id).map_or(&[], Vec::as_slice)
    }
}
