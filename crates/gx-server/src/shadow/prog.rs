//! `gx-server::shadow::prog`: `ShadowProgram`, `ShadowCatalog`, `ShadowSession`,
//! config, stats and combat plan types.
//! Design: [28-rl-interface-spec.md](../../../../docs/hld/28-rl-interface-spec.md).

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, btree_map::Entry};
use std::sync::Arc;

use gx_bench::real::{Missing, RealBook};
use gx_bench::real_cmdr::link;
use gx_encode::facts::{CardFacts, CardLib, card_key, global_cardlib_checked};
use gx_prog::side::Permit;
use gx_prog::spell::{MAX_TRIGGERS, On};
use gx_view::ce::part::{Face, Filter, NoProgram, Op, Part, Program, Static, layer, layout};

use crate::json::Out;
use crate::sbagent::msg::{Choose, Deck, DeckEntry, GameStart, StackRec, push_canonical_str};
use crate::shadow::belief::BeliefState;

/// Clean single-face sorcery/instant cards from `oracle-grammar` whose
/// compiled routines create CR 111.10 predefined tokens (with activated or
/// mana abilities), ensuring those token faces are linked into every real
/// `ShadowProgram` even when neither deck list contains a maker for them.
const TOKEN_ANCHORS: &[&str] = &[
    "Toxin Analysis",       // Clue Token
    "Vampire's Kiss",       // Blood Token
    "Fanatical Offering",   // Map Token
    "Bake into a Pie",      // Food Token
    "Buy Your Silence",     // Treasure Token
    "Spawning Breath",      // Eldrazi Spawn Token
    "Call the Scions",      // Eldrazi Scion Token
    "Gild",                 // Gold Token
    "Excavation Explosion", // Powerstone Token
    "Break Down",           // Junk Token
    "Sami's Curiosity",     // Lander Token
];

/// Basic lands always linked into every real `ShadowProgram` so closed-decklist
/// opponent lands resolve with full mana abilities, `Basic` supertype, subtypes,
/// stable `card_key`, and 64D `CardLib` vectors even when absent from `own_deck`.
const BASIC_ANCHORS: &[&str] = &[
    "Plains",
    "Island",
    "Swamp",
    "Mountain",
    "Forest",
    "Wastes",
    "Snow-Covered Plains",
    "Snow-Covered Island",
    "Snow-Covered Swamp",
    "Snow-Covered Mountain",
    "Snow-Covered Forest",
    "Snow-Covered Wastes",
];

pub type DynProg = Arc<dyn Program + Send + Sync>;

#[derive(Clone, Debug)]
pub struct ShadowConfig {
    pub seed: u64,
    pub verbose_stats: bool,
    pub manual_mana_bridge: bool,
    pub belief_redeal: bool,
    pub deck_catalog: Vec<Deck>,
    pub cardlib: Option<Arc<CardLib>>,
}
impl Default for ShadowConfig {
    fn default() -> Self {
        Self {
            seed: 0,
            verbose_stats: false,
            manual_mana_bridge: true,
            belief_redeal: true,
            deck_catalog: Vec::new(),
            cardlib: None,
        }
    }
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
    pub belief_decisions: u64,
    pub belief_known_hand_cards: u64,
    pub belief_known_top_cards: u64,
    pub belief_known_bottom_cards: u64,
    pub belief_history_events: u64,
    pub belief_deck_inferred: u64,
}

impl ShadowStats {
    pub fn to_json(&self) -> String {
        self.to_json_with(None)
    }
    pub fn to_json_with(&self, extra: Option<(&str, &str)>) -> String {
        let mut o = Out::new();
        o.obj()
            .uint("belief_decisions", self.belief_decisions)
            .uint("belief_deck_inferred", self.belief_deck_inferred)
            .uint("belief_history_events", self.belief_history_events)
            .uint("belief_known_bottom_cards", self.belief_known_bottom_cards)
            .uint("belief_known_hand_cards", self.belief_known_hand_cards)
            .uint("belief_known_top_cards", self.belief_known_top_cards)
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

/// The first routine id of the shadow's keyword routines ([`super::observed`]): routine
/// `KW_GRANT_BASE + b` is one layer-6 "it gains keyword `b`" part on the record's own object,
/// for an observed keyword the staged state lacks, and `KW_REMOVE_BASE + b` one "it loses
/// keyword `b`" part, for a keyword the staged state has that the wire leaves out. The range
/// `0xFF00..0xFF40` is listed with the built-in routines (`gx_view::ce::builtin`).
pub const KW_GRANT_BASE: u16 = 0xFF00;
/// The keyword bits a grant routine exists for: flying through wither (`chars::kw` bits 0 to
/// 16); ward, protection and landwalk need a quality the wire does not give.
pub const KW_GRANTS: u16 = 17;
/// The first routine id of the keyword removals (`KW_REMOVE_BASE + b`).
pub const KW_REMOVE_BASE: u16 = 0xFF20;
/// The keyword bits a removal routine exists for: flying through protection (bits 0 to 18),
/// the ones the wire's keyword list states.
pub const KW_REMOVES: u16 = 19;

const _: () = {
    let r = gx_view::ce::SHADOW_KEYWORD_ROUTINES;
    assert!(r.start == KW_GRANT_BASE && KW_GRANT_BASE + KW_GRANTS <= KW_REMOVE_BASE);
    assert!(KW_REMOVE_BASE + KW_REMOVES <= r.end);
};

/// The part of shadow keyword routine `routine`, if it is one.
fn kw_part(routine: u16) -> Option<Part> {
    let (op, b) = match routine {
        r if (KW_GRANT_BASE..KW_GRANT_BASE + KW_GRANTS).contains(&r) => {
            (Op::AddKeywords, r - KW_GRANT_BASE)
        }
        r if (KW_REMOVE_BASE..KW_REMOVE_BASE + KW_REMOVES).contains(&r) => {
            (Op::RemoveKeywords, r - KW_REMOVE_BASE)
        }
        _ => return None,
    };
    Some(Part {
        ext: 0,
        layer: layer::L6,
        op,
        arg: 1u64 << b,
        p: 0,
        t: 0,
        from_regs: false,
        cda: false,
        filter: Filter::SELF,
    })
}

/// The row of the permission a staged card in exile has when the wire says a player may play it but
/// not by which effect: "you may play that card this turn" (`gx_core`'s `PLAY_PERMIT`). It is the
/// last row a program may have; one that has it too answers for itself.
pub const STAGED_PERMIT: u16 = gx_prog::side::PERMIT_ROWS as u16 - 1;

#[derive(Clone)]
struct StubRouter {
    base: DynProg,
    stub_base: u16,
    stubs: Vec<Face>,
    stub_subtypes: Vec<gx_prog::filter::Subtypes>,
    /// The base program has no part in the shadow keyword routine range.
    kw_grants: bool,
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
    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        match kw_part(routine).filter(|_| self.kw_grants) {
            Some(p) => (i == 0).then_some(p),
            None => self.base.part(routine, i),
        }
    }
    fn permit(&self, at: u16) -> Option<&Permit> {
        self.base
            .permit(at)
            .or_else(|| (at == STAGED_PERMIT).then_some(&Permit::PLAIN))
    }
    fn face(&self, c: u16, f: u8) -> Face {
        match c.checked_sub(self.stub_base) {
            Some(i) => self.stubs.get(usize::from(i)).copied().unwrap_or_default(),
            None => self.base.face(c, f),
        }
    }
    fn subtypes(&self, c: u16, f: u8) -> gx_prog::filter::Subtypes {
        match c.checked_sub(self.stub_base) {
            Some(i) => self
                .stub_subtypes
                .get(usize::from(i))
                .copied()
                .unwrap_or([0; gx_prog::filter::SUBTYPE_CELLS]),
            None => self.base.subtypes(c, f),
        }
    }
    stub_guards! {
        layout() -> u8 => layout::NORMAL;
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
        let stub_subtypes = vec![[0; gx_prog::filter::SUBTYPE_CELLS]; stubs.len()];
        let kw_grants = gx_view::ce::SHADOW_KEYWORD_ROUTINES
            .into_iter()
            .all(|r| (0..=u8::MAX).all(|i| base.part(r, i).is_none()));
        Self(StubRouter {
            base,
            stub_base,
            stubs,
            stub_subtypes,
            kw_grants,
        })
    }
    /// The routine of an until-end-of-turn grant of keyword bit `b`, if the program has it.
    pub fn kw_grant_routine(&self, b: u32) -> Option<u16> {
        let b = u16::try_from(b)
            .ok()
            .filter(|&b| b < KW_GRANTS && self.0.kw_grants)?;
        Some(KW_GRANT_BASE + b)
    }
    /// The routine of an until-end-of-turn removal of keyword bit `b`, if the program has it.
    pub fn kw_remove_routine(&self, b: u32) -> Option<u16> {
        let b = u16::try_from(b)
            .ok()
            .filter(|&b| b < KW_REMOVES && self.0.kw_grants)?;
        Some(KW_REMOVE_BASE + b)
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
                self.0
                    .stub_subtypes
                    .resize(i + 1, [0; gx_prog::filter::SUBTYPE_CELLS]);
            }
            self.0.stubs[i] = f;
        }
    }
    pub fn set_stub_subtypes(&mut self, c: u16, s: gx_prog::filter::Subtypes) {
        if let Some(i) = c.checked_sub(self.0.stub_base).map(usize::from) {
            if i >= self.0.stub_subtypes.len() {
                self.0.stubs.resize(i + 1, Face::default());
                self.0
                    .stub_subtypes
                    .resize(i + 1, [0; gx_prog::filter::SUBTYPE_CELLS]);
            }
            self.0.stub_subtypes[i] = s;
        }
    }
    pub fn push_stub(&mut self, f: Face) -> u16 {
        let id = self.0.stub_base.saturating_add(self.0.stubs.len() as u16);
        self.0.stubs.push(f);
        self.0
            .stub_subtypes
            .push([0; gx_prog::filter::SUBTYPE_CELLS]);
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
        let cfg = ShadowConfig {
            seed,
            ..ShadowConfig::default()
        };
        self.build_session_with_config(start, &cfg)
    }
    pub fn build_session_with_config(
        &self,
        start: &GameStart,
        cfg: &ShadowConfig,
    ) -> ShadowSession {
        let mut names: BTreeSet<String> = start
            .own_deck
            .decklist
            .iter()
            .map(|e| e.name.clone())
            .collect();
        if let Some(d) = &start.opponent_deck {
            names.extend(d.decklist.iter().map(|e| e.name.clone()));
        } else if cfg.belief_redeal {
            for d in &cfg.deck_catalog {
                names.extend(d.decklist.iter().map(|e| e.name.clone()));
            }
        }
        let mut back_to_card = BTreeMap::new();
        let (base, end, mut name_to_card, oracle_keys) =
            self.compile_names(&names, &mut back_to_card);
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
        let facts = Arc::new(build_facts_with_cardlib(
            &prog,
            &oracle_keys,
            cfg.cardlib.as_ref(),
        ));
        let own = deck_counts(&start.own_deck.decklist, &name_to_card, unknown_card);
        let opp = start.opponent_deck.as_ref().map_or_else(Vec::new, |d| {
            deck_counts(&d.decklist, &name_to_card, unknown_card)
        });
        let catalog_decks = if start.opponent_deck.is_none() && cfg.belief_redeal {
            cfg.deck_catalog
                .iter()
                .map(|d| deck_counts(&d.decklist, &name_to_card, unknown_card))
                .filter(|v| !v.is_empty())
                .collect()
        } else {
            Vec::new()
        };
        let own_seat = u8::from(start.seat == "p1");
        let real_pool = match self {
            Self::Real(p) => Some(Arc::clone(p)),
            Self::Custom { .. } => None,
        };
        ShadowSession {
            prog: Arc::new(prog),
            facts,
            oracle_keys,
            cardlib: cfg.cardlib.clone(),
            pool: real_pool,
            name_to_card,
            back_to_card,
            unknown_card,
            own_deck_counts: own,
            opp_deck_counts: opp,
            own_seat,
            base_seed: start.agent_seed ^ cfg.seed,
            decision_idx: 0,
            stubbed_cards,
            combat_plan: None,
            belief_redeal: cfg.belief_redeal,
            engine_known_cards: start.engine_profile.known_cards,
            belief: BeliefState::new(own_seat, catalog_decks),
            shields: Vec::new(),
        }
    }
    fn compile_names(
        &self,
        names: &BTreeSet<String>,
        backs: &mut BTreeMap<String, u16>,
    ) -> (DynProg, u16, BTreeMap<String, u16>, Vec<i32>) {
        let Self::Real(pool) = self else {
            let Self::Custom { prog, names: ns } = self else {
                unreachable!()
            };
            let mut m = BTreeMap::new();
            for (i, n) in ns.iter().enumerate() {
                insert_aliases(&mut m, backs, n, (i + 1) as u16);
            }
            return (Arc::clone(prog), ns.len() as u16, m, Vec::new());
        };
        let (resolved, oid_vec) = collect_pool_oids(pool, names);
        let lists: Vec<link::List> = oid_vec
            .chunks(link::MAX_DECK as usize)
            .map(|ch| link::List {
                main: ch.iter().map(|o| (o.clone(), 1)).collect(),
                commanders: Vec::new(),
            })
            .collect();
        // A deck that does not link leaves the search with no program: it says so once a game, on
        // standard error, for standard output holds the answers of `gx-sbagent`.
        let link = |lists: &Vec<link::List>| {
            link::link(pool, lists)
                .inspect_err(|e| {
                    let why = &e.by_reason;
                    eprintln!(
                        "gx-server: the shadow search is off, its decks do not link: {why:?}"
                    );
                })
                .ok()
        };
        let linked = Some(&lists).filter(|l| !l.is_empty()).and_then(link);
        let Some(linked) = linked else {
            return (Arc::new(NoProgram), 0, BTreeMap::new(), Vec::new());
        };
        let end = (1u16..=u16::MAX)
            .take_while(|&c| linked.book.row(c).is_some())
            .last()
            .unwrap_or(0);
        let (mut oid_to_card, mut keys) = (BTreeMap::new(), Vec::with_capacity(usize::from(end)));
        for c in 1..=end {
            let k = linked
                .oracle_ids
                .get(usize::from(c - 1))
                .filter(|oid| !oid.is_empty())
                .map_or(0, |oid| {
                    oid_to_card.insert(oid.clone(), c);
                    card_key(oid)
                });
            keys.push(k);
        }
        let mut map = BTreeMap::new();
        for (input_name, oid) in resolved {
            if let Some(&c) = oid_to_card.get(&oid) {
                insert_aliases(&mut map, backs, &input_name, c);
                if let Some(canon) = linked.names.get(usize::from(c - 1)) {
                    insert_aliases(&mut map, backs, canon, c);
                }
            }
        }
        index_book_tokens(&linked.book, end, &mut map, backs);
        (Arc::new(linked.book), end, map, keys)
    }
}

fn collect_pool_oids(
    pool: &link::Pool,
    names: &BTreeSet<String>,
) -> (Vec<(String, String)>, Vec<String>) {
    let mut resolved = Vec::new();
    let mut unique_oids = BTreeSet::new();
    for name in names {
        if let Some(oid) = resolve_pool_id(pool, name).filter(|o| pool.reasons(o).is_empty()) {
            unique_oids.insert(oid.clone());
            resolved.push((name.clone(), oid));
        }
    }
    for &basic in BASIC_ANCHORS {
        if !names.contains(basic)
            && let Some(oid) = resolve_pool_id(pool, basic).filter(|o| pool.reasons(o).is_empty())
        {
            unique_oids.insert(oid.clone());
            resolved.push((basic.to_owned(), oid));
        }
    }
    for &anchor in TOKEN_ANCHORS {
        if let Some(oid) = pool.resolve(anchor).filter(|o| pool.reasons(o).is_empty()) {
            unique_oids.insert(oid.to_owned());
        }
    }
    (resolved, unique_oids.into_iter().collect())
}

fn insert_aliases(
    map: &mut BTreeMap<String, u16>,
    backs: &mut BTreeMap<String, u16>,
    name: &str,
    c: u16,
) {
    map.entry(name.to_owned()).or_insert(c);
    if let Cow::Owned(folded) = fold_ascii(name) {
        map.entry(folded).or_insert(c);
    }
    if let Some((front, back)) = name.split_once(" // ") {
        map.entry(front.to_owned()).or_insert(c);
        if let Cow::Owned(folded) = fold_ascii(front) {
            map.entry(folded).or_insert(c);
        }
        if !back.is_empty() && back != front {
            backs.entry(back.to_owned()).or_insert(c);
            if let Cow::Owned(folded) = fold_ascii(back) {
                backs.entry(folded).or_insert(c);
            }
        }
    }
}

fn resolve_pool_id(pool: &link::Pool, name: &str) -> Option<String> {
    let try_one = |s: &str| pool.resolve(s).map(str::to_owned);
    if let Some(id) = try_one(name) {
        return Some(id);
    }
    if let Some((front, _)) = name.split_once(" // ")
        && let Some(id) = try_one(front)
    {
        return Some(id);
    }
    if let Cow::Owned(folded) = fold_ascii(name) {
        if let Some(id) = try_one(&folded) {
            return Some(id);
        }
        if let Some((front, _)) = folded.split_once(" // ") {
            return try_one(front);
        }
    }
    None
}

fn index_book_tokens(
    book: &RealBook,
    end: u16,
    map: &mut BTreeMap<String, u16>,
    backs: &mut BTreeMap<String, u16>,
) {
    let first = book.len();
    let mut seen = BTreeMap::new();
    let mut by_name: BTreeMap<String, (u16, bool)> = BTreeMap::new();
    let mut back_names: BTreeMap<String, (u16, bool)> = BTreeMap::new();
    let mut next = first;
    let cards_end = first.min(usize::from(end)) as u16;
    let rows = (1..=cards_end).filter_map(|c| book.row(c)).chain(
        (cards_end.saturating_add(1)..=end).filter_map(|c| {
            let r = book.row(c)?;
            (!r.tokens.is_empty()).then_some(r)
        }),
    );
    for row in rows {
        let faces = row
            .tokens
            .spell
            .iter()
            .chain(row.tokens.abilities.iter().flat_map(|v| v.iter()))
            .chain(row.tokens.triggers.iter().flat_map(|v| v.iter()))
            .chain(row.tokens.repl.iter());
        for f in faces {
            let id = *seen.entry((&f.key, f.tapped, f.emblem)).or_insert_with(|| {
                next += 1;
                next as u16
            });
            if !f.emblem && !f.name.is_empty() {
                record_token_name(&mut by_name, &f.name, id, f.tapped);
            }
            if !f.emblem
                && let Some(b) = &f.back
                && !b.name.is_empty()
                && b.name != f.name
            {
                record_token_name(&mut back_names, &b.name, id, f.tapped);
            }
        }
    }
    for (name, (id, _)) in by_name {
        map.entry(name).or_insert(id);
    }
    for (name, (id, _)) in back_names {
        backs.entry(name).or_insert(id);
    }
}

fn record_token_name(
    by_name: &mut BTreeMap<String, (u16, bool)>,
    name: &str,
    id: u16,
    tapped: bool,
) {
    match by_name.entry(name.to_owned()) {
        Entry::Vacant(e) => {
            e.insert((id, tapped));
        }
        Entry::Occupied(mut e) if e.get().1 && !tapped => {
            e.insert((id, false));
        }
        Entry::Occupied(_) => {}
    }
}

pub(crate) fn fold_ascii(s: &str) -> Cow<'_, str> {
    if s.is_ascii() {
        return Cow::Borrowed(s);
    }
    let mut out = String::with_capacity(s.len());
    let mut changed = false;
    for c in s.chars() {
        if let Some(rep) = fold_char(c) {
            out.push_str(rep);
            changed = true;
        } else {
            out.push(c);
        }
    }
    if changed {
        Cow::Owned(out)
    } else {
        Cow::Borrowed(s)
    }
}

fn fold_char(c: char) -> Option<&'static str> {
    Some(match c {
        'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'ā' => "a",
        'À' | 'Á' | 'Â' | 'Ã' | 'Ä' | 'Å' | 'Ā' => "A",
        'ç' => "c",
        'Ç' => "C",
        'è' | 'é' | 'ê' | 'ë' | 'ē' => "e",
        'È' | 'É' | 'Ê' | 'Ë' | 'Ē' => "E",
        'ì' | 'í' | 'î' | 'ï' | 'ī' => "i",
        'Ì' | 'Í' | 'Î' | 'Ï' | 'Ī' => "I",
        'ñ' => "n",
        'Ñ' => "N",
        'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' | 'ō' => "o",
        'Ò' | 'Ó' | 'Ô' | 'Õ' | 'Ö' | 'Ø' | 'Ō' => "O",
        'ù' | 'ú' | 'û' | 'ü' | 'ū' => "u",
        'Ù' | 'Ú' | 'Û' | 'Ü' | 'Ū' => "U",
        'ý' | 'ÿ' => "y",
        'Ý' | 'Ÿ' => "Y",
        'æ' => "ae",
        'Æ' => "Ae",
        'œ' => "oe",
        'Œ' => "Oe",
        'ß' => "ss",
        'ẞ' => "Ss",
        _ => return None,
    })
}

pub fn build_facts(prog: &ShadowProgram, oracle_keys: &[i32]) -> CardFacts {
    build_facts_with_cardlib(prog, oracle_keys, None)
}

pub fn build_facts_with_cardlib(
    prog: &ShadowProgram,
    oracle_keys: &[i32],
    cardlib: Option<&Arc<CardLib>>,
) -> CardFacts {
    let total = prog.total_cards();
    let facts = CardFacts::build(prog, total);
    let keyed = if oracle_keys.is_empty() {
        facts
    } else {
        let mut keys = oracle_keys.to_vec();
        keys.resize(usize::from(total), 0);
        facts
            .with_keys_sparse(&keys)
            .unwrap_or_else(|_| CardFacts::build(prog, total))
    };
    if let Some(lib) = cardlib {
        keyed.with_cardlib_shared(Arc::clone(lib))
    } else if keyed.cardlib_hash() == 0
        && let Ok(Some(lib)) = global_cardlib_checked()
    {
        keyed.with_cardlib_static(lib)
    } else {
        keyed
    }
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
    pub cardlib: Option<Arc<CardLib>>,
    pub(crate) pool: Option<Arc<link::Pool>>,
    pub name_to_card: BTreeMap<String, u16>,
    pub back_to_card: BTreeMap<String, u16>,
    pub unknown_card: u16,
    pub own_deck_counts: Vec<(u16, u32)>,
    pub opp_deck_counts: Vec<(u16, u32)>,
    pub own_seat: u8,
    pub base_seed: u64,
    pub decision_idx: u64,
    pub stubbed_cards: u32,
    pub combat_plan: Option<CombatPlan>,
    pub belief_redeal: bool,
    pub engine_known_cards: bool,
    pub belief: BeliefState,
    /// The shields our own colour choices made this turn, which the wire does not list.
    pub(super) shields: Vec<super::shields::ChosenShield>,
}

impl ShadowSession {
    /// Updates per-game public-information belief state from a `choose` request.
    pub fn observe(&mut self, req: &Choose) {
        if !self.belief_redeal {
            return;
        }
        let map = &self.name_to_card;
        self.belief
            .observe(req, |nm| lookup_in_map(map, nm, true), &self.prog);
    }
    /// Resolves a SpellBench card or token name to its compiled `CardId`,
    /// falling back to ASCII diacritic folding, DFC front-face lookup
    /// (`"A // B"` -> `"A"`), and `"<Name> Token"` for token records.
    pub fn lookup_card(&self, name: &str, is_token: bool) -> Option<u16> {
        lookup_in_map(&self.name_to_card, name, is_token)
    }
    /// Resolves a transformed DFC or transforming-token back-face name to its `CardId`.
    pub fn lookup_back_face(&self, name: &str, is_token: bool) -> Option<u16> {
        lookup_in_map(&self.back_to_card, name, is_token)
    }
    /// Resolves an unlinked card name's stable 31-bit [`card_key`] from the real Oracle pool, if loaded.
    pub fn lookup_oracle_key(&self, name: &str) -> i32 {
        self.pool
            .as_ref()
            .and_then(|p| resolve_pool_id(p, name))
            .map_or(0, |oid| card_key(&oid))
    }
}

fn lookup_in_map(map: &BTreeMap<String, u16>, name: &str, is_token: bool) -> Option<u16> {
    let get = |s: &str| map.get(s).copied();
    if let Some(id) = get(name) {
        return Some(id);
    }
    if let Cow::Owned(folded) = fold_ascii(name)
        && let Some(id) = get(&folded)
    {
        return Some(id);
    }
    if let Some((front, _)) = name.split_once(" // ") {
        if let Some(id) = get(front) {
            return Some(id);
        }
        if let Cow::Owned(folded) = fold_ascii(front)
            && let Some(id) = get(&folded)
        {
            return Some(id);
        }
    }
    if is_token && !name.ends_with(" Token") {
        let with_tok = format!("{name} Token");
        if let Some(id) = get(&with_tok) {
            return Some(id);
        }
    }
    None
}

pub(super) fn subtypes_for(prog: &ShadowProgram, names: &[String]) -> gx_prog::filter::Subtypes {
    let mut out = [0u16; gx_prog::filter::SUBTYPE_CELLS];
    let mut n = 0usize;
    for sub in names {
        if n >= out.len() {
            break;
        }
        if let Some(id) = (1..prog.subtype_id_end()).find(|&id| {
            prog.subtype_name(id)
                .is_some_and(|nm| nm.eq_ignore_ascii_case(sub))
        }) {
            out[n] = id;
            n += 1;
        }
    }
    out
}

pub(super) fn stack_ability_routine(
    prog: &ShadowProgram,
    card: u16,
    face: u8,
    st: &StackRec,
    is_act: bool,
) -> u16 {
    let idx = st.ability_index.and_then(|u| u8::try_from(u).ok());
    let sp_meta = |e: &gx_prog::spell::Spell<'_>| (e.routine, e.targets.len(), e.modes);
    if is_act {
        let abs: Vec<_> = (0..16u8)
            .filter_map(|i| prog.ability(card, face, i))
            .collect();
        let non: Vec<_> = abs
            .iter()
            .filter(|a| !a.mana && a.effect.routine != 0)
            .collect();
        if let Some(k) = idx {
            let pick = non
                .get(usize::from(k))
                .copied()
                .or_else(|| abs.get(usize::from(k)));
            if let Some(a) = pick.filter(|a| a.effect.routine != 0) {
                return a.effect.routine;
            }
        }
        let cands: Vec<_> = non.iter().map(|a| sp_meta(&a.effect)).collect();
        return narrow_by_stack(&cands, st)
            .unwrap_or_else(|| abs.first().map_or(0, |a| a.effect.routine));
    }
    if let Some(k) = idx
        && let Some(tr) = prog
            .trigger(card, face, k)
            .filter(|t| t.effect.routine != 0)
    {
        return tr.effect.routine;
    }
    let trigs: Vec<_> = (0..MAX_TRIGGERS)
        .filter_map(|i| prog.trigger(card, face, i))
        .filter(|tr| tr.effect.routine != 0)
        .collect();
    if trigs.len() <= 1 {
        return trigs.first().map_or(0, |tr| tr.effect.routine);
    }
    let meta: Vec<_> = trigs.iter().map(|t| sp_meta(&t.effect)).collect();
    let (nt, modal) = (
        st.targets.len(),
        st.modes.len() > 1 || st.modes.iter().any(|&m| m > 0),
    );
    let mut exact = meta
        .iter()
        .filter(|&&(_, tc, m)| tc == nt && (!modal || m > 0));
    if let (Some(&(rt, _, _)), None) = (exact.next(), exact.next()) {
        return rt;
    }
    let leaves = |on: On| {
        matches!(
            on,
            On::Die
                | On::Leave
                | On::LeaveAlive
                | On::ToExile(_)
                | On::LeaveToHand
                | On::LeaveToCommand
                | On::ToHand(_)
                | On::ToLibrary(_)
                | On::ToGraveyard
        )
    };
    let by_zone: Vec<_> = trigs
        .iter()
        .filter(|tr| leaves(tr.on) == st.source_id.is_none())
        .map(|t| sp_meta(&t.effect))
        .collect();
    narrow_by_stack(&by_zone, st)
        .or_else(|| narrow_by_stack(&meta, st))
        .unwrap_or(trigs[0].effect.routine)
}

fn narrow_by_stack(cands: &[(u16, usize, u8)], st: &StackRec) -> Option<u16> {
    let nt = st.targets.len();
    let modal = st.modes.len() > 1 || st.modes.iter().any(|&m| m > 0);
    let pick = |exact: bool, req_modal: bool| {
        cands
            .iter()
            .find(|&&(_, tc, m)| (if exact { tc == nt } else { tc >= nt }) && (!req_modal || m > 0))
    };
    pick(true, modal)
        .or_else(|| pick(false, modal))
        .or_else(|| pick(true, false))
        .or_else(|| pick(false, false))
        .or_else(|| cands.first())
        .map(|&(rt, _, _)| rt)
}

pub fn splitmix64(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9e37_79b9_7f4a_7c15);
    let z = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    let z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}
