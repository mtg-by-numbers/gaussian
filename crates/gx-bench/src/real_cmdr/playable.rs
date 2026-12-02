//! "Is this deck playable, and if not, why not": the report on a deck list
//! given at run time ([`super::names`]), its four-seat games, and the
//! blocking reasons across many lists ranked as a work list.
//!
//! Per deck ([`DeckReport`]): size and commanders; names that did not
//! resolve; cards outside the release's Commander-legal pool (the release's
//! statuses, [`Pool::legality`]); per card whether it compiles or its
//! blocking kinds from the one reason table ([`Pool::reasons`]); the
//! program link ([`link`]) and legality's deck check (`Linked::check`, CR
//! 903.5a size, 903.5b singleton, 903.5c colour identity), read, never
//! recomputed. "playable: yes" only when every card resolves, is in the
//! pool and compiles, the program links and the deck check passes.
//!
//! Across decks ([`Summary`]): each blocking reason with the distinct cards
//! it blocks, the decks it touches and the decks it alone keeps from
//! playing, plus a greedy order: the reason whose fix unblocks the most
//! further decks first.
//!
//! [`play`] seats four lists (fewer fill the seats in order, repeated),
//! links their program and plays seeded games to the end with the
//! Commander policy under the armed checking allocator.

use std::collections::{BTreeMap, BTreeSet};

use gx_prog::format::{DeckError, FORMATS, FormatId, LegalityField, Status};

use super::link::{self, List, Pool};
use super::names::{Resolved, Section, list_of};

/// The reason for a name no release card has.
pub const UNRESOLVED: &str = "name:unresolved";

/// One list line in the report.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CardLine {
    /// The name as the list wrote it (the player's screen only).
    pub name: String,
    /// Its Oracle id, if it resolved.
    pub oracle: Option<String>,
    /// Copies.
    pub count: u32,
    /// A commander line.
    pub commander: bool,
    /// Why it cannot be played; empty when it compiles.
    pub reasons: Vec<String>,
}

/// One deck's report.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DeckReport {
    /// The list's name (its file stem).
    pub name: String,
    /// Cards, commanders included (CR 903.5a wants 100).
    pub size: u32,
    /// Commander cards, and how many of them compile.
    pub commanders: (u32, u32),
    /// Cards resolved by Oracle id and by name (counts summed).
    pub by_id: u32,
    /// See [`Self::by_id`].
    pub by_name: u32,
    /// Lines whose name resolved, but to no id of the id file that had an
    /// id left over (the line is also in `unresolved`).
    pub disagree: u32,
    /// Lines that did not resolve: list line number, name, and up to three
    /// nearest names.
    pub unresolved: Vec<(u32, String, Vec<String>)>,
    /// Cards outside the release's Commander-legal pool (counts summed).
    pub not_legal: u32,
    /// Every line.
    pub cards: Vec<CardLine>,
    /// Cards that compile (counts summed).
    pub compiled: u32,
    /// Blocked cards per reason (counts summed), most first.
    pub by_reason: Vec<(String, u32)>,
    /// The program link: `None` not tried (cards blocked), `Some(Ok)`
    /// linked, `Some(Err)` its refusal reasons.
    pub link: Option<Result<(), Vec<String>>>,
    /// The deck check when linked: `Ok`, or the error's kind and the card
    /// it names.
    pub check: Option<Result<(), (String, Option<String>)>>,
}

impl DeckReport {
    /// Every card resolves, is legal and compiles, the program links and
    /// the deck check passes.
    pub fn playable(&self) -> bool {
        self.unresolved.is_empty()
            && self.not_legal == 0
            && self.compiled == self.size
            && matches!(self.link, Some(Ok(())))
            && matches!(self.check, Some(Ok(())))
    }

    /// Why the deck is not playable, in order: names, statuses, blocked
    /// cards by reason, the link, the deck check.
    pub fn why(&self) -> Vec<String> {
        let mut out = Vec::new();
        if !self.unresolved.is_empty() {
            out.push(format!("{} names unresolved", self.unresolved.len()));
        }
        if self.not_legal > 0 {
            out.push(format!(
                "{} cards not Commander-legal by the release",
                self.not_legal
            ));
        }
        for (r, n) in &self.by_reason {
            out.push(format!("{r}: {n} cards"));
        }
        if let Some(Err(r)) = &self.link {
            out.push(format!("link refused: {}", r.join(", ")));
        }
        if let Some(Err((k, _))) = &self.check {
            out.push(format!("deck check: {k}"));
        }
        out
    }

    /// The reasons of each distinct blocked card (by Oracle id, else name).
    fn blocked(&self) -> BTreeMap<String, Vec<String>> {
        self.cards
            .iter()
            .filter(|c| !c.reasons.is_empty())
            .map(|c| {
                let key = c.oracle.clone().unwrap_or_else(|| c.name.clone());
                (key, c.reasons.clone())
            })
            .collect()
    }
}

/// Builds deck reports against one pool, compiling each card once.
pub struct Reporter<'a> {
    pool: &'a Pool,
    cache: BTreeMap<String, Vec<String>>,
}

impl<'a> Reporter<'a> {
    /// A reporter over `pool`.
    pub fn new(pool: &'a Pool) -> Self {
        Reporter {
            pool,
            cache: BTreeMap::new(),
        }
    }

    fn reasons(&mut self, r: &Resolved) -> Vec<String> {
        let Some(id) = &r.oracle else {
            return vec![UNRESOLVED.to_owned()];
        };
        if let Some(v) = self.cache.get(id) {
            return v.clone();
        }
        let v = self.pool.reasons(id);
        self.cache.insert(id.clone(), v.clone());
        v
    }

    fn legal(&self, id: &str) -> bool {
        matches!(
            self.pool.legality(id).get(LegalityField::Commander),
            Status::Legal | Status::Restricted
        )
    }

    /// The report on the deck `name` resolved as `lines`.
    pub fn report(&mut self, name: &str, lines: &[Resolved]) -> DeckReport {
        let mut d = DeckReport {
            name: name.to_owned(),
            ..DeckReport::default()
        };
        let mut reasons: BTreeMap<String, u32> = BTreeMap::new();
        for r in lines {
            let c = self.line(&mut d, r);
            for k in &c.reasons {
                let e = reasons.entry(k.clone()).or_default();
                *e = u32::saturating_add(*e, c.count);
            }
            d.cards.push(c);
        }
        d.by_reason = reasons.into_iter().collect();
        d.by_reason
            .sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        if d.compiled == d.size && d.unresolved.is_empty() {
            self.link_and_check(&mut d, &list_of(lines));
        }
        d
    }

    /// Counts one line into `d` and returns its card line.
    fn line(&mut self, d: &mut DeckReport, r: &Resolved) -> CardLine {
        let n = r.line.count;
        let commander = r.line.section == Section::Commander;
        let reasons = self.reasons(r);
        d.size = d.size.saturating_add(n);
        if r.by_name {
            d.by_name = d.by_name.saturating_add(n);
        } else {
            d.by_id = d.by_id.saturating_add(n);
        }
        d.disagree += u32::from(r.disagree);
        match &r.oracle {
            None => d
                .unresolved
                .push((r.line.at, r.line.name.clone(), r.nearest.clone())),
            Some(id) if !self.legal(id) => d.not_legal = d.not_legal.saturating_add(n),
            Some(_) => {}
        }
        if reasons.is_empty() {
            d.compiled = d.compiled.saturating_add(n);
        }
        if commander {
            d.commanders.0 = d.commanders.0.saturating_add(n);
            d.commanders.1 = d
                .commanders
                .1
                .saturating_add(if reasons.is_empty() { n } else { 0 });
        }
        CardLine {
            name: r.line.name.clone(),
            oracle: r.oracle.clone(),
            count: n,
            commander,
            reasons,
        }
    }

    fn link_and_check(&self, d: &mut DeckReport, list: &List) {
        match link::link(self.pool, core::slice::from_ref(list)) {
            Ok(l) => {
                d.link = Some(Ok(()));
                let row = &FORMATS[FormatId::Commander as usize];
                d.check = Some(l.check(0, row).map_err(|e| {
                    let card = error_card(&e)
                        .and_then(|c| usize::from(c).checked_sub(1))
                        .and_then(|i| l.names.get(i).cloned());
                    (error_kind(&e), card)
                }));
            }
            Err(r) => d.link = Some(Err(r.by_reason.into_keys().collect())),
        }
    }
}

/// A deck error's kind name (`Identity`, `Copies`, ...).
pub fn error_kind(e: &DeckError) -> String {
    let s = format!("{e:?}");
    s.split('(').next().unwrap_or_default().to_owned()
}

fn error_card(e: &DeckError) -> Option<u16> {
    match e {
        DeckError::UnknownCard(c)
        | DeckError::NotCommander(c)
        | DeckError::Pairing(c)
        | DeckError::Copies(c)
        | DeckError::NotLegal(c)
        | DeckError::Banned(c)
        | DeckError::Identity(c)
        | DeckError::LandIdentity(c) => Some(c.0),
        _ => None,
    }
}

/// One reason across many decks.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ReasonRow {
    /// The reason.
    pub reason: String,
    /// Distinct cards it blocks.
    pub cards: usize,
    /// Distinct cards it alone blocks (their only reason).
    pub cards_alone: usize,
    /// Decks with a card it blocks.
    pub decks: usize,
    /// Decks it alone keeps from playing (every blocked card of the deck
    /// has this reason and no other).
    pub alone: usize,
}

/// One step of the greedy order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Step {
    /// The reason fixed at this step.
    pub reason: String,
    /// Distinct blocked cards that compile once it and the earlier ones are fixed.
    pub cards: usize,
    /// Decks with nothing blocked then.
    pub decks: usize,
}

/// The blocking reasons across many decks.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Summary {
    /// Every reason, by decks unblocked alone, then decks touched, then
    /// cards unblocked alone, then cards.
    pub rows: Vec<ReasonRow>,
    /// Fixing reasons in this order unblocks the most further decks, then
    /// cards, each step.
    pub greedy: Vec<Step>,
    /// Decks with nothing blocked.
    pub clear: usize,
    /// Distinct blocked cards.
    pub blocked: usize,
}

impl Summary {
    /// The summary of `decks`.
    pub fn of(decks: &[DeckReport]) -> Summary {
        let per: Vec<BTreeMap<String, Vec<String>>> =
            decks.iter().map(DeckReport::blocked).collect();
        let cards: BTreeMap<&String, BTreeSet<&String>> = per
            .iter()
            .flat_map(|m| m.iter().map(|(c, r)| (c, r.iter().collect())))
            .collect();
        let sets: Vec<BTreeSet<&String>> =
            per.iter().map(|m| m.values().flatten().collect()).collect();
        let mut rows: BTreeMap<&String, ReasonRow> = BTreeMap::new();
        for rs in cards.values() {
            for r in rs {
                let row = rows.entry(r).or_default();
                row.cards += 1;
                row.cards_alone += usize::from(rs.len() == 1);
            }
        }
        for set in &sets {
            for r in set {
                let row = rows.entry(r).or_default();
                row.decks += 1;
                row.alone += usize::from(set.len() == 1);
            }
        }
        let mut rows: Vec<ReasonRow> = rows
            .into_iter()
            .map(|(r, row)| ReasonRow {
                reason: r.clone(),
                ..row
            })
            .collect();
        rows.sort_by(|a, b| {
            (b.alone, b.decks, b.cards_alone, b.cards)
                .cmp(&(a.alone, a.decks, a.cards_alone, a.cards))
                .then_with(|| a.reason.cmp(&b.reason))
        });
        Summary {
            greedy: greedy(&cards, &sets, &rows),
            clear: sets.iter().filter(|s| s.is_empty()).count(),
            blocked: cards.len(),
            rows,
        }
    }
}

/// The reason to fix next: the most decks, then cards, it would finish
/// (each has it as its last reason left), ties in row order.
fn next<'a>(
    cards: &[BTreeSet<&String>],
    sets: &[BTreeSet<&String>],
    rows: &'a [ReasonRow],
    fixed: &BTreeSet<&String>,
) -> Option<&'a ReasonRow> {
    let mut gain: BTreeMap<&String, (usize, usize)> = BTreeMap::new();
    for (k, s) in sets.iter().chain(cards).enumerate() {
        let mut left = s.iter().filter(|r| !fixed.contains(**r));
        if let (Some(&r), None) = (left.next(), left.next()) {
            let g = gain.entry(r).or_default();
            if k < sets.len() {
                g.0 += 1;
            } else {
                g.1 += 1;
            }
        }
    }
    let open = rows.iter().filter(|r| !fixed.contains(&r.reason));
    let mut best: Option<(&ReasonRow, (usize, usize))> = None;
    for r in open {
        let g = gain.get(&r.reason).copied().unwrap_or_default();
        if best.is_none_or(|(_, b)| g > b) {
            best = Some((r, g));
        }
    }
    best.map(|(r, _)| r)
}

/// Reasons in the order that unblocks the most further decks, then cards,
/// each step, with the cards and decks clear after each.
fn greedy(
    cards: &BTreeMap<&String, BTreeSet<&String>>,
    sets: &[BTreeSet<&String>],
    rows: &[ReasonRow],
) -> Vec<Step> {
    let cards: Vec<BTreeSet<&String>> = cards.values().cloned().collect();
    let mut fixed: BTreeSet<&String> = BTreeSet::new();
    let mut out = Vec::new();
    while let Some(r) = next(&cards, sets, rows, &fixed) {
        fixed.insert(&r.reason);
        let clear = |v: &[BTreeSet<&String>]| v.iter().filter(|s| s.is_subset(&fixed)).count();
        out.push(Step {
            reason: r.reason.clone(),
            cards: clear(&cards),
            decks: clear(sets),
        });
    }
    out
}

/// One seeded game.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SeedRun {
    /// The seed.
    pub seed: u64,
    /// Turns begun.
    pub turns: u32,
    /// Decisions answered.
    pub decisions: u64,
    /// Spells cast, commanders among them.
    pub casts: u32,
    /// Commander casts.
    pub commander_casts: u32,
    /// The game ended (else the turn cap stopped it).
    pub over: bool,
    /// The winners' seat mask.
    pub winners: u8,
    /// How each seat that lost did: `life` (0 or less), else `other`
    /// (commander damage, poison or an empty library).
    pub losses: Vec<(u8, &'static str)>,
    /// Capacity stalls (each one is a failure).
    pub stalls: u32,
    /// Approximated mana-source listings (report-only, never a stall).
    pub mana_approx: u32,
    /// Largest single-environment approximated mana-source count (report-only).
    pub mana_approx_max: u32,
    /// Allocations while armed.
    pub allocs: u32,
    /// Census families with a card cast, activated or triggered.
    pub families: Vec<&'static str>,
}

/// Why a list with two commanders is not played (CR 903.6 puts both in the
/// command zone; the table seats one per seat).
pub const TWO_COMMANDERS: &str = "two commanders are not supported yet";

/// Why `--play` leaves a list out of the table, or `None` when it is fit:
/// two commanders always; a failed check (anything but `playable: yes`)
/// unless the lines were stripped to the compiling ones (`strip`).
pub fn unfit(d: &DeckReport, strip: bool) -> Option<String> {
    if d.commanders.0 > 1 {
        return Some(TWO_COMMANDERS.to_owned());
    }
    if strip || d.playable() {
        return None;
    }
    let why = d.why();
    let first = why.first().map_or("no reason", String::as_str);
    Some(format!("the deck check failed ({first})"))
}

/// The four seats' lists: `lists` in order, repeated.
pub fn seats(lists: &[List]) -> Vec<List> {
    (0..4)
        .filter_map(|i| lists.get(i % lists.len().max(1)).cloned())
        .collect()
}

/// Plays `seeds` games of the four seats' lists ([`seats`]) for up to
/// `turns` turns each; `Err` with the link's refusal when they do not link.
pub fn play(
    pool: &Pool,
    lists: &[List],
    seeds: &[u64],
    turns: u32,
) -> Result<Vec<SeedRun>, String> {
    let four = seats(lists);
    if four.len() != 4 {
        return Err("no lists".into());
    }
    if let Some(k) = four.iter().position(|l| l.commanders.len() > 1) {
        return Err(format!("seat {k}: {TWO_COMMANDERS}"));
    }
    seeds.iter().map(|&s| game(pool, &four, s, turns)).collect()
}

/// The refusal: blocked cards, reasons, and the eight reasons blocking
/// the most cards.
fn refused(r: &link::Refused) -> String {
    let mut v: Vec<(&String, &usize)> = r.by_reason.iter().collect();
    v.sort_by(|a, b| b.1.cmp(a.1).then_with(|| a.0.cmp(b.0)));
    let top: Vec<String> = v.iter().take(8).map(|(k, n)| format!("{k}={n}")).collect();
    format!(
        "link refused: {} cards blocked, {} reasons; most: {}",
        r.cards.len(),
        r.by_reason.len(),
        top.join(" ")
    )
}

/// The census family per card id of a linked program (index = id - 1):
/// its cards are the lists' distinct pool cards in Oracle-id order.
fn families_of(pool: &Pool, lists: &[List], l: &link::Linked) -> Vec<&'static str> {
    let mut chosen: Vec<usize> = lists
        .iter()
        .flat_map(|x| x.main.iter().map(|(c, _)| c).chain(x.commanders.iter()))
        .filter_map(|line| pool.resolve(line).and_then(|id| pool.position(id)))
        .collect();
    chosen.sort_unstable();
    chosen.dedup();
    chosen
        .iter()
        .zip(&l.book.rows)
        .map(|(&i, row)| {
            pool.lowered(i)
                .map_or("?", |c| gx_compile::family::family(&c.card, &c.kinds, row))
        })
        .collect()
}

/// The world's program and seating for a linked four-seat table: each
/// seat's commander in the command zone (CR 903.6); [`play`] refuses a
/// seat with two (they are not seated yet).
fn seating_of(l: link::Linked, seed: u64) -> (crate::real::Real, crate::transition::n4::Seating) {
    use crate::transition::n4;
    let libraries: [Vec<u16>; 4] =
        core::array::from_fn(|k| l.decks.get(k).cloned().unwrap_or_default());
    let cmdr = |k: usize| l.commanders.get(k).and_then(|c| c.first()).copied();
    let colours: [u8; 4] = core::array::from_fn(|k| {
        cmdr(k)
            .and_then(|c| l.facts.get(usize::from(c)))
            .map_or(0, |f| f.identity.bits().trailing_zeros() as u8)
    });
    let seating = n4::Seating {
        libraries: libraries.clone(),
        commanders: core::array::from_fn(cmdr),
        seed,
        commander: true,
        options: gx_core::control::game::Options::DEFAULT,
        policy: n4::Policy::Commander,
        record: true,
    };
    let real = crate::real::Real {
        lowerable: l.book.len(),
        decks: libraries,
        names: l.names,
        colours,
        spells: [super::SPELLS; 4],
        facts: l.facts,
        book: l.book,
    };
    (real, seating)
}

/// One seeded game of the four lists, played to its end or `turns`.
fn game(pool: &Pool, four: &[List], seed: u64, turns: u32) -> Result<SeedRun, String> {
    use crate::transition::n4;
    use gx_core::control::Outcome;
    let l = link::link(pool, four).map_err(|r| refused(&r))?;
    let families = families_of(pool, four, &l);
    let (real, seating) = seating_of(l, seed);
    let (mut w, mut d) = n4::RealWorld::seat(real, seating).map_err(|e| format!("{e:?}"))?;
    let a = gx_alloc::check::arm();
    let mut r = Ok(());
    while w.stats.turns <= turns {
        match w.play_j::<gx_state::journal::Full>(&d) {
            Ok(Outcome::Decision(next)) => d = next,
            Ok(_) => break,
            Err(e) => {
                r = Err(e);
                break;
            }
        }
    }
    let allocs = a.disarm();
    r.map_err(|e| format!("seed {seed}: {e:?}"))?;
    Ok(seed_run(&w, seed, allocs, &families))
}

fn seed_run(
    w: &crate::transition::n4::RealWorld,
    seed: u64,
    allocs: u32,
    families: &[&'static str],
) -> SeedRun {
    let s = &w.stats;
    let losses = (0..4u8)
        .filter(|&k| s.over && s.winners & (1 << k) == 0)
        .map(|k| {
            let life = s.life.get(usize::from(k)).copied().unwrap_or(0);
            (k, if life <= 0 { "life" } else { "other" })
        })
        .collect();
    let mut reached: BTreeSet<&'static str> = BTreeSet::new();
    if let Some(rc) = w.reach.as_deref() {
        let c = &rc.counts;
        for (i, f) in families.iter().enumerate() {
            let n = |v: &Vec<u32>| v.get(i + 1).copied().unwrap_or(0);
            if n(&c.cast) + n(&c.activated) + n(&c.triggered) > 0 {
                reached.insert(f);
            }
        }
    }
    SeedRun {
        seed,
        turns: s.turns,
        decisions: s.decisions,
        casts: s.casts,
        commander_casts: w.cmdr.commander_casts,
        over: s.over,
        winners: s.winners,
        losses,
        stalls: w.cmdr.stalls,
        mana_approx: w.cmdr.mana_approx,
        mana_approx_max: w.cmdr.mana_approx_max,
        allocs,
        families: reached.into_iter().collect(),
    }
}

/// The deck report as text; with `names`, a line per blocked card and per
/// unresolved name (the player's own screen: never written into the
/// repository).
pub fn render(d: &DeckReport, names: bool) -> String {
    let mut o = format!(
        "deck {}: size={} commanders={} commanders_compile={} by_id={} by_name={} name_disagrees={} unresolved={} not_commander_legal={}\n",
        d.name,
        d.size,
        d.commanders.0,
        d.commanders.1,
        d.by_id,
        d.by_name,
        d.disagree,
        d.unresolved.len(),
        d.not_legal
    );
    o += &format!("  compiled={}/{}\n", d.compiled, d.size);
    for (r, n) in &d.by_reason {
        o += &format!("  blocked {r} cards={n}\n");
    }
    o += &format!(
        "  link: {}\n",
        match &d.link {
            None => "not tried (cards blocked)".to_owned(),
            Some(Ok(())) => "linked".to_owned(),
            Some(Err(r)) => format!("refused {}", r.join(" ")),
        }
    );
    o += &format!(
        "  deck check (CR 903.5): {}\n",
        match &d.check {
            None => "not run (no program)".to_owned(),
            Some(Ok(())) => "legal".to_owned(),
            Some(Err((k, c))) => format!(
                "{k}{}",
                c.as_ref()
                    .filter(|_| names)
                    .map(|c| format!(" {c}"))
                    .unwrap_or_default()
            ),
        }
    );
    if names {
        o += &card_lines(d);
    }
    let why = d.why();
    if d.playable() {
        o += "  playable: yes\n";
    } else {
        o += &format!(
            "  playable: no ({})\n",
            why.iter().take(3).cloned().collect::<Vec<_>>().join("; ")
        );
    }
    o
}

fn card_lines(d: &DeckReport) -> String {
    let mut o = String::new();
    for (at, n, near) in &d.unresolved {
        o += &format!(
            "  unresolved {n:?} (line {at}) nearest: {}\n",
            near.join(" | ")
        );
    }
    for c in d
        .cards
        .iter()
        .filter(|c| !c.reasons.is_empty() && c.oracle.is_some())
    {
        let role = if c.commander { " (commander)" } else { "" };
        o += &format!(
            "  card {} x{}{role}: {}\n",
            c.name,
            c.count,
            c.reasons.join(" ")
        );
    }
    o
}

/// A JSON string literal.
fn js(s: &str) -> String {
    let mut o = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => o += "\\\"",
            '\\' => o += "\\\\",
            c if (c as u32) < 0x20 => o += &format!("\\u{:04x}", c as u32),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

fn js_list<T>(v: &[T], f: impl Fn(&T) -> String) -> String {
    format!("[{}]", v.iter().map(f).collect::<Vec<_>>().join(","))
}

fn deck_json(d: &DeckReport) -> String {
    let cards = js_list(&d.cards, |c| {
        let o = c.oracle.as_deref().map_or("null".into(), js);
        let rs = js_list(&c.reasons, |r| js(r));
        format!(
            "{{\"name\":{},\"oracle_id\":{o},\"count\":{},\"commander\":{},\"reasons\":{rs}}}",
            js(&c.name),
            c.count,
            c.commander
        )
    });
    let link = match &d.link {
        None => "null".to_owned(),
        Some(Ok(())) => "\"linked\"".to_owned(),
        Some(Err(r)) => js_list(r, |x| js(x)),
    };
    let check = match &d.check {
        None => "null".to_owned(),
        Some(Ok(())) => "\"legal\"".to_owned(),
        Some(Err((k, _))) => js(k),
    };
    format!(
        "{{\"deck\":{},\"size\":{},\"commanders\":{},\"commanders_compile\":{},\"by_id\":{},\"by_name\":{},\"name_disagrees\":{},\"unresolved\":{},\"not_commander_legal\":{},\"compiled\":{},\"by_reason\":{},\"link\":{link},\"check\":{check},\"playable\":{},\"cards\":{cards}}}",
        js(&d.name),
        d.size,
        d.commanders.0,
        d.commanders.1,
        d.by_id,
        d.by_name,
        d.disagree,
        js_list(&d.unresolved, |(at, n, _)| format!(
            "{{\"line\":{at},\"name\":{}}}",
            js(n)
        )),
        d.not_legal,
        d.compiled,
        js_list(&d.by_reason, |(r, n)| format!("[{},{n}]", js(r))),
        d.playable()
    )
}

/// The whole report as JSON: decks, the summary and the games.
pub fn json(decks: &[DeckReport], s: &Summary, runs: &[SeedRun]) -> String {
    let rows = js_list(&s.rows, |r| {
        let (k, c, ca, d, a) = (js(&r.reason), r.cards, r.cards_alone, r.decks, r.alone);
        format!(
            "{{\"reason\":{k},\"cards\":{c},\"cards_alone\":{ca},\"decks\":{d},\"decks_alone\":{a}}}"
        )
    });
    let greedy = js_list(&s.greedy, |st| {
        format!("[{},{},{}]", js(&st.reason), st.cards, st.decks)
    });
    let games = js_list(runs, |r| {
        let f = js_list(&r.families, |x| js(x));
        let (s, t, d, c, cc) = (r.seed, r.turns, r.decisions, r.casts, r.commander_casts);
        let (o, w, st, al) = (r.over, r.winners, r.stalls, r.allocs);
        let (ma, mm) = (r.mana_approx, r.mana_approx_max);
        format!(
            "{{\"seed\":{s},\"turns\":{t},\"decisions\":{d},\"casts\":{c},\"commander_casts\":{cc},\"over\":{o},\"winners\":{w},\"stalls\":{st},\"mana_approx\":{ma},\"mana_approx_max\":{mm},\"allocs\":{al},\"families\":{f}}}"
        )
    });
    format!(
        "{{\"decks\":{},\"summary\":{{\"clear\":{},\"reasons\":{rows},\"greedy\":{greedy}}},\"games\":{games}}}\n",
        js_list(decks, deck_json),
        s.clear
    )
}
