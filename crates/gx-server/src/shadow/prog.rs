//! `gx-server::shadow::prog`: `ShadowProgram`, `ShadowCatalog`, `ShadowSession`,
//! config, stats and combat plan types.
//! Design: [28-rl-interface-spec.md](../../../../docs/hld/28-rl-interface-spec.md).

use std::collections::{BTreeMap, BTreeSet, btree_map::Entry};
use std::sync::Arc;

use gx_bench::real::Missing;
use gx_bench::real_cmdr::link;
use gx_encode::facts::{CardFacts, card_key};
use gx_view::ce::part::{Face, NoProgram, Program, Static, layout};

use crate::json::Out;
use crate::sbagent::msg::{DeckEntry, GameStart, push_canonical_str};

pub type DynProg = Arc<dyn Program + Send + Sync>;

#[derive(Clone, Debug, Default)]
pub struct ShadowConfig {
    pub seed: u64,
    pub verbose_stats: bool,
}

#[derive(Clone, Debug, Default)]
pub struct ShadowStats {
    pub decisions: u64,
    pub staged_ok: u64,
    pub staged_lossy: u64,
    pub mapped_ok: u64,
    pub choice_eval_ok: u64,
    pub fallbacks: u64,
    pub fallback_reasons: BTreeMap<String, u64>,
    pub lossy_reasons: BTreeMap<String, u64>,
    pub stubbed_cards: u32,
}

impl ShadowStats {
    pub fn to_json(&self) -> String {
        self.to_json_with(None)
    }
    pub fn to_json_with(&self, extra: Option<(&str, &str)>) -> String {
        let mut o = Out::new();
        o.obj()
            .uint("choice_eval_ok", self.choice_eval_ok)
            .uint("decisions", self.decisions);
        o.uint("fallbacks", self.fallbacks);
        write_map(&mut o, "fallback_reasons", &self.fallback_reasons);
        write_map(&mut o, "lossy_reasons", &self.lossy_reasons);
        o.uint("mapped_ok", self.mapped_ok);
        if let Some((k, raw)) = extra {
            o.raw(k, raw);
        }
        o.uint("staged_lossy", self.staged_lossy);
        o.uint("staged_ok", self.staged_ok);
        o.uint("stubbed_cards", u64::from(self.stubbed_cards));
        o.end_obj().as_str().to_owned()
    }
}

fn write_map(o: &mut Out, key: &str, m: &BTreeMap<String, u64>) {
    o.obj_at(key);
    for (k, &v) in m {
        let mut s = String::new();
        push_canonical_str(&mut s, k);
        o.raw(&s[1..s.len() - 1], &v.to_string());
    }
    o.end_obj();
}

#[derive(Clone)]
struct StubRouter {
    base: DynProg,
    stub_base: u16,
    stubs: Vec<Face>,
}
impl core::ops::Deref for StubRouter {
    type Target = dyn Program + Send + Sync;
    fn deref(&self) -> &Self::Target {
        &*self.base
    }
}
macro_rules! stub_guards {
    ($($fn:ident($($a:ident: $t:ty),*) -> $r:ty => $d:expr;)*) => {
        $(fn $fn(&self, c: u16 $(, $a: $t)*) -> $r {
            if c >= self.stub_base { $d } else { self.base.$fn(c $(, $a)*) }
        })*
    };
}
impl StubRouter {
    fn face(&self, c: u16, f: u8) -> Face {
        match c.checked_sub(self.stub_base) {
            Some(i) => self.stubs.get(usize::from(i)).copied().unwrap_or_default(),
            None => self.base.face(c, f),
        }
    }
    stub_guards! {
        layout() -> u8 => layout::NORMAL;
        subtypes(f: u8) -> gx_prog::filter::Subtypes => [0; gx_prog::filter::SUBTYPE_CELLS];
        statics(f: u8) -> &[Static] => &[];
        spell(f: u8) -> Option<gx_prog::spell::Spell<'_>> => None;
        ability(f: u8, i: u8) -> Option<gx_prog::spell::Ability<'_>> => None;
        trigger(f: u8, i: u8) -> Option<gx_prog::spell::Trigger<'_>> => None;
        entry(f: u8) -> gx_prog::enter::Entry => gx_prog::enter::Entry::NONE;
    }
}

#[derive(Clone)]
pub struct ShadowProgram(StubRouter);
impl ShadowProgram {
    pub fn new(base: DynProg, stub_base: u16, stubs: Vec<Face>) -> Self {
        Self(StubRouter {
            base,
            stub_base,
            stubs,
        })
    }
    pub fn stub_base(&self) -> u16 {
        self.0.stub_base
    }
    pub fn total_cards(&self) -> u16 {
        self.0
            .stub_base
            .saturating_sub(1)
            .saturating_add(self.0.stubs.len() as u16)
    }
    pub fn set_stub(&mut self, c: u16, f: Face) {
        if let Some(i) = c.checked_sub(self.0.stub_base).map(usize::from) {
            if i >= self.0.stubs.len() {
                self.0.stubs.resize(i + 1, Face::default());
            }
            self.0.stubs[i] = f;
        }
    }
    pub fn push_stub(&mut self, f: Face) -> u16 {
        let id = self.0.stub_base.saturating_add(self.0.stubs.len() as u16);
        self.0.stubs.push(f);
        id
    }
}
impl Program for ShadowProgram {
    gx_view::forward_program!(self => self.0);
}

#[derive(Clone)]
pub enum ShadowCatalog {
    Real(Arc<link::Pool>),
    Custom { prog: DynProg, names: Vec<String> },
}
impl ShadowCatalog {
    pub fn load_real() -> Result<Self, String> {
        link::Pool::load()
            .map(|p| Self::Real(Arc::new(p)))
            .map_err(|e| match e {
                Missing::Absent => {
                    "card release absent: set GX_ORACLE_DIR or .cards/oracle-grammar/".into()
                }
                Missing::Broken(m) => format!("card release broken: {m}"),
            })
    }
    pub fn custom(prog: DynProg, names: Vec<String>) -> Self {
        Self::Custom { prog, names }
    }
    pub fn build_session(&self, start: &GameStart, seed: u64) -> ShadowSession {
        let mut names: BTreeSet<String> = start
            .own_deck
            .decklist
            .iter()
            .map(|e| e.name.clone())
            .collect();
        if let Some(d) = &start.opponent_deck {
            names.extend(d.decklist.iter().map(|e| e.name.clone()));
        }
        let (base, end, mut name_to_card, oracle_keys) = self.compile_names(&names);
        let (stub_base, mut stubs, mut stubbed_cards) =
            (end.saturating_add(1).max(1), Vec::new(), 0u32);
        for name in names {
            if let Entry::Vacant(e) = name_to_card.entry(name) {
                e.insert(stub_base.saturating_add(stubs.len() as u16));
                stubs.push(Face::default());
                stubbed_cards += 1;
            }
        }
        let unknown_card = stub_base.saturating_add(stubs.len() as u16);
        stubs.push(Face::default());
        let prog = ShadowProgram::new(base, stub_base, stubs);
        let facts = Arc::new(build_facts(&prog, &oracle_keys));
        let own = deck_counts(&start.own_deck.decklist, &name_to_card, unknown_card);
        let opp = start.opponent_deck.as_ref().map_or_else(Vec::new, |d| {
            deck_counts(&d.decklist, &name_to_card, unknown_card)
        });
        ShadowSession {
            prog: Arc::new(prog),
            facts,
            oracle_keys,
            name_to_card,
            unknown_card,
            own_deck_counts: own,
            opp_deck_counts: opp,
            own_seat: u8::from(start.seat == "p1"),
            base_seed: start.agent_seed ^ seed,
            decision_idx: 0,
            stubbed_cards,
            combat_plan: None,
        }
    }
    fn compile_names(
        &self,
        names: &BTreeSet<String>,
    ) -> (DynProg, u16, BTreeMap<String, u16>, Vec<i32>) {
        let Self::Real(pool) = self else {
            let Self::Custom { prog, names: ns } = self else {
                unreachable!()
            };
            let m = ns
                .iter()
                .enumerate()
                .map(|(i, n)| (n.clone(), (i + 1) as u16))
                .collect();
            return (Arc::clone(prog), ns.len() as u16, m, Vec::new());
        };
        let ok = |n: &&String| pool.resolve(n).is_some_and(|o| pool.reasons(o).is_empty());
        let main: Vec<_> = names.iter().filter(ok).map(|n| (n.clone(), 1)).collect();
        let list = [link::List {
            main,
            commanders: Vec::new(),
        }];
        let linked = (!list[0].main.is_empty())
            .then(|| link::link(pool, &list).ok())
            .flatten();
        let Some(linked) = linked else {
            return (Arc::new(NoProgram), 0, BTreeMap::new(), Vec::new());
        };
        let end = (1u16..=u16::MAX)
            .take_while(|&c| linked.book.row(c).is_some())
            .last()
            .unwrap_or(0);
        let (mut map, mut keys) = (BTreeMap::new(), Vec::with_capacity(usize::from(end)));
        for c in 1..=end {
            let nm = linked.names.get(usize::from(c - 1));
            let k = nm
                .and_then(|n| {
                    map.insert(n.clone(), c);
                    pool.resolve(n)
                })
                .map_or(1, card_key);
            keys.push(k);
        }
        (Arc::new(linked.book), end, map, keys)
    }
}

pub fn build_facts(prog: &ShadowProgram, oracle_keys: &[i32]) -> CardFacts {
    let total = prog.total_cards();
    let facts = CardFacts::build(prog, total);
    if oracle_keys.is_empty() {
        return facts;
    }
    let mut keys = oracle_keys.to_vec();
    keys.resize(usize::from(total), 1);
    facts
        .with_keys(&keys)
        .unwrap_or_else(|_| CardFacts::build(prog, total))
}

fn deck_counts(entries: &[DeckEntry], map: &BTreeMap<String, u16>, fb: u16) -> Vec<(u16, u32)> {
    let mut acc: BTreeMap<u16, u32> = BTreeMap::new();
    for e in entries.iter().filter(|e| e.count > 0) {
        *acc.entry(map.get(&e.name).copied().unwrap_or(fb))
            .or_default() += e.count;
    }
    acc.into_iter().collect()
}

#[derive(Clone, Debug)]
pub struct CombatPlan {
    pub group_id: u64,
    pub is_block: bool,
    pub assignments: BTreeMap<String, Option<String>>,
}

pub struct ShadowSession {
    pub prog: Arc<ShadowProgram>,
    pub facts: Arc<CardFacts>,
    pub oracle_keys: Vec<i32>,
    pub name_to_card: BTreeMap<String, u16>,
    pub unknown_card: u16,
    pub own_deck_counts: Vec<(u16, u32)>,
    pub opp_deck_counts: Vec<(u16, u32)>,
    pub own_seat: u8,
    pub base_seed: u64,
    pub decision_idx: u64,
    pub stubbed_cards: u32,
    pub combat_plan: Option<CombatPlan>,
}

pub fn splitmix64(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9e37_79b9_7f4a_7c15);
    let z = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    let z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}
