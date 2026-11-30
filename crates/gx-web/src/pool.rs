//! `gx-web::pool`: every card of the pinned release the engine could seat,
//! loaded once per process, and the program of one table linked from it.
//!
//! A card is playable when the front end lowers it and
//! `gx_compile::layout::compile` accepts it; any other card carries its
//! refusal (the front end's kinds, the compiler's `engine:` or `compile:`
//! kind, or `pool:absent` for an Oracle id outside the release's legal
//! pool). A table's program holds only its four decks' cards, numbered
//! densely ([`gx_server::real::RealBook::of`]), and is owned by the table:
//! nothing is leaked per table.
//!
//! Rules text comes from the same release (each pool face's source
//! record), read once, on first use; it is shown only for cards the person
//! asked about. Nothing here is written to a tracked file.
//!
//! Design: [docs/hld/21-web-client.md](../../../docs/hld/21-web-client.md), "Decks".

use std::collections::BTreeMap;
use std::sync::{Arc, OnceLock};

use gx_compile::layout::{compile, types};
use gx_front::{json, lower, ogram};
use gx_prog::card::{DeckFacts, Kinds};
use gx_prog::format::Legality;
use gx_prog::table::NameId;
use gx_server::real::RealBook;

/// One pool card's verdict.
#[derive(Clone, Debug)]
pub struct Verdict {
    /// The index in [`Pool::cards`] when the card lowered.
    pub at: Option<usize>,
    /// Why it cannot be seated; empty when it can.
    pub refused: Vec<String>,
}

/// The release's cards and their verdicts.
pub struct Pool {
    /// Every lowered card, in Oracle-id order.
    pub cards: Vec<lower::Lowered>,
    /// Per lowered card: legendary, basic, creature bits (`Kinds`).
    kinds: Vec<u16>,
    /// Oracle id to verdict, over every pool card.
    verdicts: BTreeMap<String, Verdict>,
    /// Lower-cased name to Oracle id (lowered cards).
    names: BTreeMap<String, String>,
    /// The release's legality status codes by Oracle id
    /// ([`gx_bench::real::legalities`], the codes the bench's own linking reads).
    legal: Arc<BTreeMap<String, [u8; 7]>>,
}

/// A linked table program: the program, its card names (index = id - 1),
/// the deck facts (index 0 unused), and the decks as card ids.
pub struct Linked {
    /// The program.
    pub book: RealBook,
    /// Card names by id - 1.
    pub names: Vec<String>,
    /// Deck facts by id.
    pub facts: Vec<DeckFacts>,
    /// Each list's cards as ids, in list order, counts expanded.
    pub decks: Vec<Vec<u16>>,
    /// Each list's commanders as ids.
    pub commanders: Vec<Vec<u16>>,
}

/// One deck list by Oracle id: commanders, then (card, count) lines.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct List {
    /// Commander Oracle ids.
    pub commanders: Vec<String>,
    /// Main deck lines: Oracle id and count.
    pub main: Vec<(String, u16)>,
}

impl List {
    /// Cards in the list, commanders included.
    pub fn len(&self) -> usize {
        self.commanders.len()
            + self
                .main
                .iter()
                .map(|(_, n)| usize::from(*n))
                .sum::<usize>()
    }

    /// Whether the list holds no card.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Distinct Oracle ids, commanders first.
    pub fn ids(&self) -> impl Iterator<Item = &str> {
        self.commanders
            .iter()
            .map(String::as_str)
            .chain(self.main.iter().map(|(id, _)| id.as_str()))
    }
}

impl Pool {
    /// The process's pool, loaded on first call; `Ok(None)` when the card
    /// release is absent.
    pub fn get() -> Result<Option<&'static Self>, String> {
        static ONCE: OnceLock<Result<Option<Pool>, String>> = OnceLock::new();
        match ONCE.get_or_init(Self::load) {
            Ok(p) => Ok(p.as_ref()),
            Err(e) => Err(e.clone()),
        }
    }

    fn load() -> Result<Option<Self>, String> {
        let Some(dir) = ogram::default_dir() else {
            return Ok(None);
        };
        let rel = ogram::Release::open(&dir).map_err(|e| format!("release: {e:?}"))?;
        let cards = lower::cached(&rel).map_err(|e| format!("release: {e:?}"))?;
        let mut verdicts: BTreeMap<String, Verdict> = lower::verdicts(&rel)
            .map_err(|e| format!("release: {e:?}"))?
            .into_iter()
            .map(|(id, ks)| {
                let refused = if ks.is_empty() {
                    vec!["lower:absent".to_owned()]
                } else {
                    ks
                };
                (id, Verdict { at: None, refused })
            })
            .collect();
        let legal = gx_bench::real::legalities(&rel).map_err(|e| format!("release: {e:?}"))?;
        let st = gx_compile::filter::Subtypes::default();
        let mut kinds = Vec::with_capacity(cards.len());
        let mut names = BTreeMap::new();
        for (i, l) in cards.iter().enumerate() {
            let (refused, k) = match compile(&l.card, &st) {
                Ok(r) => (Vec::new(), kind_bits(r.supertypes, r.types)),
                Err(e) => (vec![e], 0),
            };
            kinds.push(k);
            names
                .entry(l.name.to_lowercase())
                .or_insert_with(|| l.oracle_id.clone());
            verdicts.insert(
                l.oracle_id.clone(),
                Verdict {
                    at: Some(i),
                    refused,
                },
            );
        }
        Ok(Some(Self {
            cards,
            kinds,
            verdicts,
            names,
            legal,
        }))
    }

    /// The verdict of Oracle id `id`: `pool:absent` outside the pool.
    pub fn verdict(&self, id: &str) -> Verdict {
        self.verdicts.get(id).cloned().unwrap_or_else(|| Verdict {
            at: None,
            refused: vec!["pool:absent".to_owned()],
        })
    }

    /// The Oracle id of a lowered card's name (any case).
    pub fn oracle_of(&self, name: &str) -> Option<&str> {
        self.names.get(&name.to_lowercase()).map(String::as_str)
    }

    /// The lowered card of Oracle id `id`.
    pub fn card(&self, id: &str) -> Option<&lower::Lowered> {
        self.verdicts
            .get(id)
            .and_then(|v| v.at)
            .and_then(|i| self.cards.get(i))
    }

    /// Links one program for `lists` (a table's four decks): every card must
    /// be seatable; the refusal names how many are not, by reason.
    pub fn link(&self, lists: &[&List]) -> Result<Linked, String> {
        let mut used: Vec<usize> = Vec::new();
        let mut blocked: BTreeMap<String, u32> = BTreeMap::new();
        for l in lists {
            for id in l.ids() {
                let v = self.verdict(id);
                match v.at {
                    Some(i) if v.refused.is_empty() => used.push(i),
                    _ => {
                        for r in v.refused {
                            *blocked.entry(r).or_default() += 1;
                        }
                    }
                }
            }
        }
        if !blocked.is_empty() {
            let why: Vec<String> = blocked.iter().map(|(r, n)| format!("{r} {n}")).collect();
            return Err(format!("cards the engine cannot seat: {}", why.join(", ")));
        }
        used.sort_unstable();
        used.dedup();
        if used.len() > 1_000 {
            return Err(format!(
                "{} distinct cards; a table holds at most 1000",
                used.len()
            ));
        }
        let cards: Vec<&lower::Lowered> = used.iter().filter_map(|&i| self.cards.get(i)).collect();
        let book = RealBook::of(&cards)?;
        let facts = self.facts(&used);
        let id_of = |oid: &str| -> u16 {
            self.verdict(oid)
                .at
                .and_then(|i| used.binary_search(&i).ok())
                .and_then(|k| u16::try_from(k + 1).ok())
                .unwrap_or(0)
        };
        Ok(Linked {
            book,
            names: cards.iter().map(|l| l.name.clone()).collect(),
            facts,
            decks: lists
                .iter()
                .map(|l| {
                    l.main
                        .iter()
                        .flat_map(|(id, n)| core::iter::repeat_n(id_of(id), usize::from(*n)))
                        .collect()
                })
                .collect(),
            commanders: lists
                .iter()
                .map(|l| l.commanders.iter().map(|c| id_of(c)).collect())
                .collect(),
        })
    }

    /// The deck check's facts for the cards at `used` (ids dense from 1);
    /// a name's first id is its name id. The legality word is the release's,
    /// by [`gx_bench::real::legality_of`] (a card the release does not list
    /// is not legal), so the deck check refuses `not legal` and `banned`
    /// each with its own reason.
    pub fn facts(&self, used: &[usize]) -> Vec<DeckFacts> {
        let mut first: BTreeMap<&str, u32> = BTreeMap::new();
        let mut v = vec![DeckFacts::new(NameId(0))];
        for (k, &i) in used.iter().enumerate() {
            let (Some(l), Some(&bits)) = (self.cards.get(i), self.kinds.get(i)) else {
                continue;
            };
            let name = *first.entry(l.name.as_str()).or_insert(k as u32 + 1);
            let mut f = gx_compile::layout::deck_facts(NameId(name), &[&l.card]);
            f.legality = self.legality(&l.oracle_id);
            f.kinds = Kinds(bits);
            v.push(f);
        }
        v
    }

    /// The release's legality word of Oracle id `id`.
    pub fn legality(&self, id: &str) -> Legality {
        gx_bench::real::legality_of(self.legal.get(id))
    }

    /// The pool index of a seatable Oracle id.
    pub fn index(&self, id: &str) -> Option<usize> {
        let v = self.verdicts.get(id)?;
        v.at.filter(|_| v.refused.is_empty())
    }
}

fn kind_bits(supertypes: u8, t: u16) -> u16 {
    let mut k = 0;
    if supertypes & 2 != 0 {
        k |= Kinds::LEGENDARY.0;
    }
    if supertypes & 1 != 0 {
        k |= Kinds::BASIC.0;
    }
    if t & types::CREATURE != 0 {
        k |= Kinds::CREATURE.0;
    }
    k
}

/// Rules text by Oracle id, from the release's pool faces (faces joined by
/// a line `//`), read once on first call; empty without a release.
pub fn rules_text() -> &'static BTreeMap<String, String> {
    static ONCE: OnceLock<BTreeMap<String, String>> = OnceLock::new();
    ONCE.get_or_init(|| {
        let mut out: BTreeMap<String, String> = BTreeMap::new();
        let Some(dir) = ogram::default_dir() else {
            return out;
        };
        let Ok(rel) = ogram::Release::open(&dir) else {
            return out;
        };
        let _ = rel.faces(|f, line| {
            if !f.pool {
                return;
            }
            let Ok(v) = json::parse(line) else {
                return;
            };
            let src = v.get("source");
            let text = src
                .and_then(|s| s.get("oracle_text"))
                .and_then(json::Value::str)
                .or_else(|| {
                    let faces = src.and_then(|s| s.get("card_faces"))?.arr()?;
                    let i = usize::try_from(f.face_index).ok()?;
                    faces.get(i)?.get("oracle_text")?.str()
                })
                .unwrap_or("");
            let e = out.entry(f.oracle_id.clone()).or_default();
            if text.is_empty() || e.contains(text) {
                return;
            }
            if !e.is_empty() {
                e.push_str("\n//\n");
            }
            e.push_str(text);
        });
        out
    })
}
