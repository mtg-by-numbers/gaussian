//! `offers --boards`: one payment model for listing and paying, as a property over seeded boards
//! (CR 117.1a, 601.2f to 601.2h, 602.2b, 605.3a, 118.3). A seed draws a small two-seat position
//! from the fixed card set of `corpus.rs`: mana sources on seat 1's battlefield (neither tapped
//! nor summoning sick), spells in its hand beside the seven basic lands it holds (both decks are
//! that basic), sometimes a permanent whose ability costs mana, cards in its graveyard, a life
//! total. At seat 1's first main-phase priority decision both directions are checked:
//!
//! - every listed cast and activation completes through the frames a player answers (`search`):
//!   `FAIL` when no answers do, `ERROR` when one is an engine error, `STALL` when one fills a
//!   capacity, whether or not another path completes it (#6666);
//! - every listed play, run again under automatic payment (`Options::autopay`, a second world of
//!   the same board), poses no mana question whose one legal option is a free mana ability, `{T}`
//!   and no other cost (`ONEOPT`, #6499): the payer takes such a source itself (rule 1 of
//!   `autopay`, `mechanical_admit`), so asking is the #6454 bug. A lone costly mana ability, a
//!   convoke action, and the one-option questions of other topics (a target, a permanent, an
//!   announced number, a "may") are the player's to answer: they are only counted, in one line
//!   before the summary;
//! - every listed play some answers complete is completed under automatic payment too (`UNDONE`,
//!   #6735): the payer never spends what the play's own cost still needs. An engine error there
//!   is `ERROR` or `STALL` as above;
//! - every path that completes an action is in an order the rules allow (`order.rs`, #6397): a
//!   listed or unlisted action that only paths in a forbidden order complete is `ILLEGAL`, never
//!   a pass nor an `UNDER` (the window accepted an order it must refuse);
//! - every cast and activation the seat can pay for is listed: an action the list lacks that the
//!   list over a flooded pool has (`under::flood`) is begun on a copy the way the answer begins
//!   it, without the listing (`Hand::force`), and answered on; `UNDER` when some answers put it
//!   on the stack. No mana is made before the action, so only the mana abilities 601.2g lets the
//!   seat activate inside the cast count (unlike `under::reach`, which floats mana first). So is
//!   every activated ability of the seat's permanents and of the cards in its hand and graveyard
//!   that neither list has (#6350), and every cast of a card there whose cost takes other cards of
//!   the graveyard, which a mana ability can still put there. A cast from the hand hidden for want
//!   of anything but mana is in neither list and is not looked for. And an activation begins with the listing's mana test left
//!   out (`Hand::unpriced`), so a listing that drops a payable one is seen.
//!
//! A board whose cards no longer link (a repin) is skipped, never a finding. `--min` prints each
//! finding's board cut down one card at a time while the finding stays; `--board "BATTLEFIELD;
//! HAND;GRAVEYARD;LIFE"` (Oracle ids) checks one board (`--hands`: without the opening seven), `--trace` prints every node searched.
//! `offers --boards-corpus` prints each linkable card's roles and payment shapes, the list
//! `corpus.rs` was cut from. `--listed` and `--listed-diff` compare what two heads list
//! (`listed.rs`).

use std::collections::BTreeMap;

use gx_bench::real_cmdr::link::{self, List, Pool};
use gx_compile::layout::{self, types};
use gx_core::control::{Decision, Outcome, Topic};
use gx_core::legal::{class, class_of, operand};
use gx_state::{mutant::limit, zone};

#[path = "listed.rs"]
pub mod listed;
#[path = "reducers.rs"]
mod reducers;

use super::hand::Hand;
use super::{Arena, Verdict, search_from, search_ones};

/// The fixed card set the boards are drawn from, by role (Oracle ids; see `corpus.rs`).
pub struct Corpus {
    /// Permanents with a mana ability.
    pub sources: &'static [&'static str],
    /// Cards to cast from the hand.
    pub spells: &'static [&'static str],
    /// Permanents with an ability that costs mana or more than `{T}`.
    pub actors: &'static [&'static str],
    /// Cards with escape, dealt to the graveyard of one board in sixteen (`board`).
    pub escapes: &'static [&'static str],
    /// Sources whose mana ability exiles a graveyard card, beside an escape card.
    pub yard_mana: &'static [&'static str],
    /// Permanents with a cost modifier row (a reducer or increaser), one or two of them on the
    /// battlefield of one board in sixteen (`reducers.rs`, #6525).
    pub reducers: &'static [&'static str],
    /// Whether seat 1 holds only the board's hand cards, without its opening seven (`hands.rs`).
    pub bare: bool,
}

/// The deck of both seats: one basic land (seat 1 holds seven, to discard or exile for a cost).
pub(super) const BASIC: &str = "56719f6a-1a6c-4c0a-8d21-18f7d7350b68";

/// A board: (battlefield, hand, graveyard) Oracle ids and seat 1's life.
pub type Board = ([Vec<&'static str>; 3], u32);

/// splitmix64: the boards depend on the seed alone, never on a library's generator.
pub(super) fn next(s: &mut u64) -> u64 {
    *s = s.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = *s;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

pub(super) fn pick(
    s: &mut u64,
    from: &'static [&'static str],
    n: u64,
    out: &mut Vec<&'static str>,
) {
    if from.is_empty() {
        return;
    }
    for _ in 0..n {
        out.push(from[(next(s) % from.len() as u64) as usize]);
    }
}

/// The board of `seed`: two to six sources, zero or one actor, one to three spells, zero to two
/// graveyard cards; life 20, or 1 to 4 one time in four (a life leg's edge, CR 119.4). One board
/// in sixteen is also an escape board: a card with escape and one to five more cards in the
/// graveyard, and one time in two a source whose mana ability exiles a graveyard card, so the
/// escape cost and that ability's cost need the same cards (CR 702.138a, 601.2h, 118.3; #6426).
/// It is drawn last: every other board is the one it was before. One board in sixteen more
/// has one or two reducers on the battlefield (`reducers::deal`, #6525), drawn after that.
pub fn board(seed: u64, c: &Corpus) -> Board {
    let mut s = seed;
    let (mut bf, mut hand, mut gy) = (vec![], vec![], vec![]);
    let n = 2 + next(&mut s) % 5;
    pick(&mut s, c.sources, n, &mut bf);
    let n = next(&mut s) % 2;
    pick(&mut s, c.actors, n, &mut bf);
    let n = 1 + next(&mut s) % 3;
    pick(&mut s, c.spells, n, &mut hand);
    let all = [c.sources, c.spells, c.actors];
    for _ in 0..next(&mut s) % 3 {
        let k = (next(&mut s) % 3) as usize;
        pick(&mut s, all[k], 1, &mut gy);
    }
    let life = if next(&mut s).is_multiple_of(4) {
        1 + (next(&mut s) % 4) as u32
    } else {
        20
    };
    if !c.escapes.is_empty() && next(&mut s).is_multiple_of(16) {
        pick(&mut s, c.escapes, 1, &mut gy);
        for _ in 0..1 + next(&mut s) % 5 {
            let k = (next(&mut s) % 3) as usize;
            pick(&mut s, all[k], 1, &mut gy);
        }
        if next(&mut s).is_multiple_of(2) {
            pick(&mut s, c.yard_mana, 1, &mut bf);
        }
    }
    reducers::deal(&mut s, c, &mut bf);
    ([bf, hand, gy], life)
}

/// One disagreement between the listing and the payment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finding {
    /// `FAIL` (listed, no answers complete it), `ERROR` (listed, an answer is an engine error),
    /// `STALL` (listed, an answer on some path fills a capacity, #6666),
    /// `UNDER` (not listed, some answers complete it once begun), `ILLEGAL` (listed or not,
    /// only answers in an order the rules forbid complete it, `order.rs`) or `ONEOPT` (listed; under
    /// automatic payment its first completing path poses a mana question whose one option is a
    /// free mana ability, #6499) or `UNDONE` (listed and completed by some answers, but by none
    /// under automatic payment, #6735).
    pub kind: &'static str,
    /// The action's card, by Oracle id.
    pub card: &'static str,
    /// The action's class and its face or ability and mode (the slot left out).
    pub what: (u8, u8, u8),
    /// The engine's error text, for `ERROR`; the forbidden step, for `ILLEGAL`; the decision's
    /// kind and topic, for `ONEOPT` (`Choose/Mana`, then `first` when no mana question came before it on the path, else `later`).
    pub error: String,
}

/// What a run of boards found.
#[derive(Default)]
pub struct Boards {
    /// Boards checked.
    pub played: u64,
    /// Boards whose cards did not link or whose game did not reach a main phase.
    pub skipped: u64,
    /// Listed casts and activations tried, and those whose search spent its budget.
    pub listed: u64,
    pub listed_over: u64,
    /// Actions the flooded list has and the plain list lacks, and those whose search spent its
    /// budget.
    pub unlisted: u64,
    pub unlisted_over: u64,
    /// Activated abilities neither list has, tried the same way (#6350).
    pub activations: u64,
    /// Decisions posed with one option under automatic payment that are not `ONEOPT` findings
    /// (topics other than `Mana`), by kind and topic: context only.
    pub context: BTreeMap<String, u64>,
    /// What each board lists, to compare two heads (`listed.rs`, #6350).
    pub plays: listed::Listed,
    /// Every finding, with its seed.
    pub found: Vec<(u64, Finding)>,
    /// The seed of the board being checked.
    pub seed: u64,
    /// The boards' [`Corpus::bare`].
    pub bare: bool,
    /// What the rules monitors saw broken on the boards and their copies (`monitors.rs`).
    pub monitors: super::monitors::Monitors,
    /// The engine limits each board reached, with its seed (debug builds; `gx_state::mutant::limit`).
    pub limits: Vec<(u64, limit::Limit)>,
}

/// Checks the board of each seed of `seeds` with the search budget `budget`.
pub fn run(
    pool: &Pool,
    c: &Corpus,
    seeds: impl IntoIterator<Item = u64>,
    budget: u32,
    b: &mut Boards,
) {
    b.bare = c.bare;
    for seed in seeds {
        let (zones, life) = board(seed, c);
        super::monitors::start();
        limit::take();
        b.seed = seed;
        let checked = check(pool, &zones, life, budget, b);
        b.monitors.drain(seed, 0, "forced");
        let hits = limit::take();
        let hit = limit::Limit::ALL
            .into_iter()
            .filter(|&l| hits[l as usize] > 0);
        b.limits.extend(hit.map(|l| (seed, l)));
        match checked {
            Some(f) => {
                b.played += 1;
                b.found.extend(f.into_iter().map(|f| (seed, f)));
            }
            None => b.skipped += 1,
        }
    }
}

/// Both directions on one board; `None` when it does not link or reach a main phase.
pub fn check(
    pool: &Pool,
    zones: &[Vec<&'static str>; 3],
    life: u32,
    budget: u32,
    b: &mut Boards,
) -> Option<Vec<Finding>> {
    let mut three = start(pool, zones, life, (false, b.bare), 3)?.into_iter();
    let ((mut live, d), (mut work, _), (mut aux, _)) =
        (three.next()?, three.next()?, three.next()?);
    let mut two = start(pool, zones, life, (true, b.bare), 2)?.into_iter();
    let (mut auto, mut auto_work) = (two.next()?, two.next()?.0);
    let ids = distinct(zones);
    // The action's card and (class, face or ability, mode), the slot left out.
    let what = |h: &Hand, c: u32| -> Option<(&'static str, (u8, u8, u8))> {
        let (slot, ab, mode) = match operand::decode(c) {
            operand::Action::Cast { slot, face, mode } => (slot, face, mode),
            operand::Action::Activate { slot, ability } => (slot, ability, 0),
            _ => return None,
        };
        let card = ids
            .get(usize::from(h.card(slot)).wrapping_sub(1))
            .copied()?;
        Some((card, (class_of(c), ab, mode)))
    };
    let (mut out, mut paid) = (vec![], vec![]);
    let plain = live.list(&d);
    let trace = super::TRACE.load(std::sync::atomic::Ordering::Relaxed);
    if trace {
        eprintln!("board: {}; listed {plain:x?}", live.board());
    }
    let named = |&c| what(&live, c).map(|(id, (k, a, m))| format!("{id}:{k}.{a}.{m}"));
    let mut plays: Vec<String> = plain.iter().filter_map(named).collect();
    plays.sort_unstable();
    b.plays.insert(b.seed, plays);
    for (i, &c) in plain.iter().enumerate() {
        let Some((card, what)) = what(&live, c) else {
            continue;
        };
        b.listed += 1;
        if trace {
            eprintln!("listed {c:#010x}:");
        }
        let mut left = budget;
        let (v, _, stall) = search_ones(&live, &mut work, &d, &mut vec![i as u16], &mut left);
        if let Some(error) = stall {
            out.push(Finding {
                kind: "STALL",
                card,
                what,
                error,
            });
        }
        let (kind, error) = match v {
            Verdict::Completed => {
                paid.push((card, what));
                continue;
            }
            Verdict::OverLimit => {
                b.listed_over += 1;
                continue;
            }
            Verdict::Failed => ("FAIL", String::new()),
            // Counted above.
            Verdict::Error(e) if e.starts_with("Stall") => continue,
            Verdict::Error(e) => ("ERROR", e),
            Verdict::Illegal(e) => ("ILLEGAL", e),
        };
        out.push(Finding {
            kind,
            card,
            what,
            error,
        });
    }
    if auto.0.list(&auto.1) == plain {
        let ctx = (&mut auto.0, &mut auto_work, &auto.1);
        let acts = plain
            .iter()
            .enumerate()
            .filter_map(|(i, &c)| Some((i, what(&live, c)?)))
            // One no answers were found for without the option says nothing here.
            .filter(|(_, w)| paid.contains(w));
        auto_ones(ctx, acts, budget, (b, &mut out));
    }
    // Up to here every answer came from a posed list; from here the tool begins unlisted actions.
    b.monitors.drain(b.seed, 0, "copy");
    for (c, illegal) in unlisted((&mut live, &mut work, &mut aux), &d, &plain, budget, b) {
        if let Some((card, what)) = what(&live, c) {
            out.push(Finding {
                kind: if illegal.is_some() {
                    "ILLEGAL"
                } else {
                    "UNDER"
                },
                card,
                what,
                error: illegal.unwrap_or_default(),
            });
        }
    }
    Some(out)
}

/// Each listed play `acts` (its index in the list, its card and what) again in `auto`, a game
/// with automatic payment, `work` a copy (#6499): a mana question it poses whose one option is a
/// free mana ability (`Arena::free_mana`) is a `ONEOPT` finding (the payer takes such a source
/// itself, #6454); a lone costly one and the other topics are the player's to answer and are
/// counted in `b.context` only. A play no answers complete there is an `UNDONE` finding: the
/// caller leaves out those no answers complete without the option (CR 601.2g, 601.2h, #6735).
pub fn auto_ones<A: Arena>(
    (auto, work, d): (&mut A, &mut A, &Decision),
    acts: impl Iterator<Item = (usize, (&'static str, (u8, u8, u8)))>,
    budget: u32,
    (b, out): (&mut Boards, &mut Vec<Finding>),
) {
    for (i, (card, what)) in acts {
        let mut left = budget;
        let (v, ones, stall) = search_ones(auto, work, d, &mut vec![i as u16], &mut left);
        let error = match &v {
            Verdict::Error(e) if !e.starts_with("Stall") => Some(("ERROR", e.clone())),
            _ => None,
        };
        for (kind, e) in stall.map(|e| ("STALL", e)).into_iter().chain(error) {
            out.push(Finding {
                kind,
                card,
                what,
                error: format!("autopay {e}"),
            });
        }
        if matches!(v, Verdict::Failed) {
            out.push(Finding {
                kind: "UNDONE",
                card,
                what,
                error: String::new(),
            });
        }
        for (k, t, first, free) in ones {
            if t == Topic::Mana && free {
                let error = format!("{k:?}/{t:?} {}", if first { "first" } else { "later" });
                out.push(Finding {
                    kind: "ONEOPT",
                    card,
                    what,
                    error,
                });
            } else {
                let costly = if t == Topic::Mana { " costly" } else { "" };
                *b.context.entry(format!("{k:?}/{t:?}{costly}")).or_default() += 1;
            }
        }
    }
}

/// An unlisted activation is searched with the budget over this. One the seat cannot pay spends
/// its whole budget trying every order of the mana abilities, and most are like that; on seeds 1
/// to 10,000 a third of the default budget still finds 112 of the 114 the whole one finds, and
/// on the gated seeds the activations take a seventh of the time.
const ACT_SHARE: u32 = 3;

/// The casts and activations `live` does not list at priority decision `d` (`plain`) that some
/// answers complete once begun on a copy without the listing (`Arena::force`; an activation with
/// the listing's mana test left out, so a listing that drops a payable one is seen, #6350): each
/// action the list over a flooded pool adds (`under::flood`), then each activated ability of the
/// seat's objects, and each cast from its graveyard for a cost with a part of its own, that neither
/// list has (`Arena::activations`, counted in `b.activations`).
/// Each with `None`, or with the forbidden step when only paths in an order the rules forbid
/// complete it (`Verdict::Illegal`), so such a path never counts as a way to pay.
pub fn unlisted<A: Arena>(
    (live, work, aux): (&mut A, &mut A, &mut A),
    d: &Decision,
    plain: &[u32],
    budget: u32,
    b: &mut Boards,
) -> Vec<(u32, Option<String>)> {
    let flooded = live.flooded(d);
    let more = live.activations(d);
    let trace = super::TRACE.load(std::sync::atomic::Ordering::Relaxed);
    let mut out = vec![];
    let fresh = flooded.iter().filter(|c| !plain.contains(c));
    let hidden = more
        .iter()
        .filter(|c| !plain.contains(c) && !flooded.contains(c));
    for (extra, &c) in fresh.map(|c| (false, c)).chain(hidden.map(|c| (true, c))) {
        if !matches!(class_of(c), class::CAST | class::ACTIVATE) {
            continue;
        }
        if extra {
            b.activations += 1;
        } else {
            b.unlisted += 1;
        }
        aux.restore(live);
        let Ok(Outcome::Decision(next)) = aux.force(d, c) else {
            continue;
        };
        if trace {
            eprintln!("not listed {c:#010x}:");
        }
        let mut left = if class_of(c) == class::ACTIVATE {
            budget / ACT_SHARE
        } else {
            budget
        };
        match search_from(&*live, aux, work, &next, &mut vec![], &mut left) {
            Verdict::Completed => out.push((c, None)),
            Verdict::Illegal(e) => out.push((c, Some(e))),
            Verdict::OverLimit => b.unlisted_over += 1,
            _ => {}
        }
    }
    out
}

/// The board's distinct Oracle ids and the deck's basic, sorted: card id `k` is entry `k - 1`.
pub(super) fn distinct(zones: &[Vec<&'static str>; 3]) -> Vec<&'static str> {
    let mut v: Vec<&'static str> = zones.iter().flatten().copied().chain([BASIC]).collect();
    v.sort_unstable();
    v.dedup();
    v
}

/// The smallest board found by taking cards away one at a time that still has `f`, and its
/// life total (20 when that keeps it).
pub fn minimize(pool: &Pool, seed: u64, c: &Corpus, f: &Finding, budget: u32) -> Board {
    let (mut zones, mut life) = board(seed, c);
    let has = |z: &[Vec<&'static str>; 3], life: u32| {
        let mut b = Boards {
            bare: c.bare,
            ..Boards::default()
        };
        check(pool, z, life, budget, &mut b).is_some_and(|v| {
            v.iter()
                .any(|g| g.kind == f.kind && g.card == f.card && g.what == f.what)
        })
    };
    if life != 20 && has(&zones, 20) {
        life = 20;
    }
    for k in 0..3 {
        let mut i = 0;
        while i < zones[k].len() {
            let mut z = zones.clone();
            z[k].remove(i);
            if has(&z, life) {
                zones = z;
            } else {
                i += 1;
            }
        }
    }
    (zones, life)
}

/// Three copies of the board's game at its main-phase decision; `None` when it does not link.
pub(super) fn start(
    pool: &Pool,
    zones: &[Vec<&'static str>; 3],
    life: u32,
    flags: (bool, bool),
    n: usize,
) -> Option<Vec<(Hand, Decision)>> {
    let ids = distinct(zones);
    let list = List {
        main: ids.iter().map(|&c| (c.to_owned(), 1)).collect(),
        commanders: vec![],
    };
    let at = [zone::battlefield(4), zone::hand(1), zone::graveyard(1)];
    let one = || -> Option<(Hand, Decision)> {
        let l = link::link(pool, core::slice::from_ref(&list)).ok()?;
        let id = |c: &str| l.decks[0][ids.iter().position(|&x| x == c).unwrap_or(0)];
        let put: Vec<(u16, u8)> = (0..3)
            .flat_map(|k| zones[k].iter().map(move |&c| (id(c), at[k])))
            .collect();
        Hand::main_with(Box::new(l.book), id(BASIC), &put, life, flags)
    };
    (0..n).map(|_| one()).collect()
}

/// A board as text: its life total and each zone's Oracle ids.
pub fn show((zones, life): &Board) -> String {
    let [bf, hand, gy] = zones;
    format!(
        "life {life}; battlefield {}; hand {}; graveyard {}",
        bf.join(" "),
        hand.join(" "),
        gy.join(" ")
    )
}

/// The payment shape of a compiled card, by role; `None` for a card no role takes.
fn shapes(l: &gx_front::lower::Lowered) -> Vec<(&'static str, String)> {
    let Ok(row) = layout::compile(&l.card, &Default::default()) else {
        return vec![];
    };
    let mut out = vec![];
    let permanent = row.types & (types::INSTANT | types::SORCERY) == 0;
    let mana: Vec<_> = row.abilities.iter().filter(|a| a.mana).collect();
    if permanent && !mana.is_empty() {
        let mut tags: Vec<String> = mana
            .iter()
            .map(|a| {
                let units: u32 = a.adds.iter().map(|&(_, n)| u32::from(n)).sum();
                let legs: Vec<String> = a.legs.iter().map(|g| g.kind.to_string()).collect();
                format!(
                    "{}{}u{}l{}",
                    if a.tap { "t" } else { "" },
                    if a.cost.iter().any(|&p| p > 0) {
                        "c"
                    } else {
                        ""
                    },
                    units.min(3),
                    legs.join(".")
                )
            })
            .collect();
        tags.sort();
        tags.dedup();
        let kind = if row.types & types::LAND != 0 {
            "land"
        } else if row.types & types::CREATURE != 0 {
            "creature"
        } else {
            "other"
        };
        out.push((
            "source",
            format!("{kind}:n{}:{}", mana.len().min(6), tags.join(",")),
        ));
    }
    let paid =
        |a: &&layout::AbilityRow| !a.mana && (a.cost.iter().any(|&p| p > 0) || !a.legs.is_empty());
    if permanent && let Some(shape) = reducers::shape(&row) {
        out.push(("reducer", shape));
    }
    if permanent && row.abilities.iter().any(|a| paid(&a)) {
        let mut tags: Vec<String> = row
            .abilities
            .iter()
            .filter(paid)
            .map(|a| {
                let legs: Vec<String> = a.legs.iter().map(|g| g.kind.to_string()).collect();
                format!("{}l{}", if a.tap { "t" } else { "" }, legs.join("."))
            })
            .collect();
        tags.sort();
        tags.dedup();
        out.push(("actor", tags.join(",")));
    }
    if row.types & types::LAND == 0 && !row.no_cost {
        let colours = row.cost[..6].iter().filter(|&&p| p > 0).count();
        let mut tags = vec![format!("c{colours}")];
        if !row.flex.is_empty() {
            tags.push("flex".into());
        }
        if row.x > 0 {
            tags.push("x".into());
        }
        #[rustfmt::skip]
        const COSTS: [&str; 12] = ["Convoke", "Delve", "Improvise", "Affinity", "Kicker",
            "Alternative", "Reduc", "Additional", "Emerge", "Spree", "Offspring", "Bargain"];
        for k in &l.kinds {
            if let Some(w) = COSTS.iter().find(|w| k.contains(*w)) {
                tags.push((*w).to_owned());
            }
        }
        tags.sort();
        tags.dedup();
        out.push(("spell", tags.join(",")));
    }
    out
}

/// `--boards-corpus`: every linkable card's roles, at most `per` cards per (role, shape), in
/// Oracle-id order.
pub fn corpus(pool: &Pool, per: usize) {
    let mut by: BTreeMap<(&str, String), Vec<String>> = BTreeMap::new();
    for l in pool.all() {
        if !pool.reasons(&l.oracle_id).is_empty() {
            continue;
        }
        for (role, shape) in shapes(l) {
            let v = by.entry((role, shape)).or_default();
            if v.len() < per {
                v.push(l.oracle_id.clone());
            }
        }
    }
    for ((role, shape), v) in &by {
        for id in v {
            println!("{role}\t{shape}\t{id}");
        }
    }
}

/// One line per finding with its board (with `min`, the smallest board that keeps it), then the
/// counts.
pub fn print(pool: &Pool, c: &Corpus, b: &Boards, min: Option<u32>) {
    for (seed, f) in &b.found {
        let board = match min {
            Some(budget) => minimize(pool, *seed, c, f, budget),
            None => board(*seed, c),
        };
        println!(
            "{} seed={seed} card={} what={:?} board=[{}]{}",
            f.kind,
            f.card,
            f.what,
            show(&board),
            match (f.kind, f.error.is_empty()) {
                (_, true) => String::new(),
                ("ILLEGAL", _) => format!(" order={}", f.error),
                ("ONEOPT", _) => format!(" decision={}", f.error),
                _ => format!(" error={}", f.error),
            }
        );
    }
    if listed::SHOW.load(std::sync::atomic::Ordering::Relaxed) {
        print!("{}", listed::lines(&b.plays));
    }
    let n = |k| b.found.iter().filter(|(_, f)| f.kind == k).count();
    let ctx: Vec<String> = b.context.iter().map(|(k, v)| format!("{k}={v}")).collect();
    for (seed, l) in &b.limits {
        println!("offers --boards: seed {seed}: limit {l:?}");
    }
    println!(
        "offers --boards: one option under automatic payment, not findings: {}",
        ctx.join(" ")
    );
    println!(
        "offers --boards: boards={} skipped={} listed={} over_limit={} unlisted={} activations={} over_limit={} findings={} fail={} error={} stall={} under={} illegal={} oneopt={} oneopt_first={} undone={}",
        b.played,
        b.skipped,
        b.listed,
        b.listed_over,
        b.unlisted,
        b.activations,
        b.unlisted_over,
        b.found.len(),
        n("FAIL"),
        n("ERROR"),
        n("STALL"),
        n("UNDER"),
        n("ILLEGAL"),
        n("ONEOPT"),
        b.found
            .iter()
            .filter(|(_, f)| f.kind == "ONEOPT" && f.error.ends_with("first"))
            .count(),
        n("UNDONE")
    );
}
