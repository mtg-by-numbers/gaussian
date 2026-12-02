//! `xengine`: the cross-engine comparison's two-seat driver for this engine.
//!
//! It meets the shared flag contract of the comparison harness (the four-engine
//! runner lives beside the other engines' drivers): every seat plays the same
//! fixed policy, the engine pays every cost itself (`Options { autopay }`), and
//! each game writes one digest line. Nothing here reads the wall clock (the
//! harness times the process from outside); the stats line's `cpu_s` is the
//! play loop's on-CPU time from `/proc/self/schedstat`, a cross-check only.
//!
//! ```text
//! xengine --seats 2 --decks DIR --games G --seed-list FILE --digest FILE
//! xengine --check --seats 2 --decks DIR
//! xengine --list-cards
//! ```
//!
//! `DIR` holds the decks as `*.txt` lists (`N Name` lines; `#` comments), the
//! first two in name order seated. Game `g` uses seed `seeds[g % len]`; even
//! games seat (deck 1, deck 2), odd games (deck 2, deck 1). `--games 0` loads
//! the card data and the decks, writes an empty digest and exits (the memory
//! floor). `--check` prints one `<deck>\t<card>\t<reason>` line per card the
//! engine refuses, for the deck check; it plays nothing. `--list-cards` prints
//! every card that compiles as `name\tmana value\tidentity\ttypes\tsupertypes`
//! (the common deck builder's input; names go to its untracked output only).
//!
//! The fixed policy (the harness's contract): keep every hand; at the first
//! precombat-main priority of its turn (active seat, empty stack) play the
//! lowest-slot land; at postcombat main cast the lowest-slot castable spell,
//! else activate the first listed non-mana ability (at most four a turn); attack
//! with everything at the lowest live opponent, lowest slot first; never block;
//! answer every other question with its first listed option. A card's slot is
//! `seat * 100 + position` after the deal (hand, then library top first);
//! anything made later sorts after every dealt card.
//!
//! Stdout's last line is one JSON object: `games`, `turns`, `decisions`,
//! `cpu_s` (on-CPU seconds of the play loop; Linux only), `stalls`, `lands`,
//! `casts`, `attackers`.

use std::path::{Path, PathBuf};

use gx_bench::real::RealBook;
use gx_bench::real_cmdr::link::{self, List, Pool};
use gx_bench::real_cmdr::names::{self, Names};
use gx_bench::transition::n4::{Dv, N, St};
use gx_compile::layout::types;
use gx_core::control::game::{self, Options, Setup};
use gx_core::control::step::id as stepid;
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, Topic, apply, step};
use gx_core::legal::operand::{Action, Ref, decode};
use gx_core::legal::{self, class, class_of};
use gx_state::event::EmitStore;
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::zone;

/// The turn cap and decision cap every engine's driver uses.
const MAX_TURNS: u32 = 300;
const MAX_DECISIONS: u64 = 200_000;
/// Non-mana activations a seat makes at most per turn.
const ACTIVATIONS: u32 = 4;
/// The format row the two-seat games are dealt under (a 20-life constructed
/// row; it is read only for a free first mulligan, which no seat takes).
const FORMAT: u8 = gx_prog::format::FormatId::Legacy as u8;

#[derive(Default)]
struct Args {
    seats: usize,
    decks: Option<PathBuf>,
    games: Option<u64>,
    seeds: Option<PathBuf>,
    digest: Option<PathBuf>,
    check: bool,
    list: bool,
    kinds: bool,
}

fn parse(argv: &[String]) -> Result<Args, String> {
    let mut a = Args {
        seats: 2,
        ..Args::default()
    };
    let mut it = argv.iter();
    while let Some(f) = it.next() {
        let mut val = || it.next().cloned().ok_or(format!("{f} wants a value"));
        match f.trim_start_matches('-') {
            "seats" => a.seats = val()?.parse().map_err(|_| "--seats wants a number")?,
            "decks" => a.decks = Some(val()?.into()),
            "games" => a.games = Some(val()?.parse().map_err(|_| "--games wants a number")?),
            "seed-list" => a.seeds = Some(val()?.into()),
            "digest" => a.digest = Some(val()?.into()),
            "check" => a.check = true,
            "list-cards" => a.list = true,
            "kinds" => a.kinds = true,
            "start" => {
                return Err("--start (scripted starts) is not supported by this driver".into());
            }
            _ => return Err(format!("unknown flag {f}")),
        }
    }
    if a.seats != 2 {
        return Err(format!("--seats {}: this driver seats two", a.seats));
    }
    Ok(a)
}

/// The deck files of `dir`: its `*.txt`, sorted by name.
fn deck_files(dir: &Path) -> Result<Vec<PathBuf>, String> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir)
        .map_err(|e| format!("{}: {e}", dir.display()))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "txt"))
        .collect();
    v.sort();
    Ok(v)
}

/// One deck list (`N Name` lines; `#` comments), each name resolved to its
/// Oracle id where the release has the name; the name pairs per Oracle id
/// for the check's report.
fn read_list(names: &Names, path: &Path) -> Result<(List, Vec<(String, String)>), String> {
    let (_, lines) = names::read_list(names, path)?;
    let pairs = lines
        .iter()
        .filter_map(|r| r.oracle.clone().map(|o| (o, r.line.name.clone())))
        .collect();
    Ok((names::list_of(&lines), pairs))
}

fn read_seeds(path: Option<&Path>, games: u64) -> Result<Vec<u64>, String> {
    let Some(p) = path else {
        return Ok((1..=games.max(1)).collect());
    };
    let text = std::fs::read_to_string(p).map_err(|e| format!("{}: {e}", p.display()))?;
    let v: Vec<u64> = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(|l| {
            l.parse::<u64>()
                .map_err(|_| format!("{}: bad seed {l}", p.display()))
        })
        .collect::<Result<_, _>>()?;
    if v.is_empty() {
        return Err(format!("{}: empty seed list", p.display()));
    }
    Ok(v)
}

/// One game's counts and its digest fields.
#[derive(Default, Clone)]
struct GameStats {
    turns: u32,
    decisions: u64,
    lands: u32,
    casts: u32,
    attackers: u32,
    life: [i32; 2],
    winner: i32,
    stalled: bool,
}

const KIND_NAMES: [&str; 15] = [
    "Priority",
    "TriggerOrder",
    "DeclareAttackers",
    "DeclareBlockers",
    "Mulligan",
    "Choose:Plain",
    "Choose:Mana",
    "Choose:Target",
    "Choose:Announce",
    "Choose:Hand",
    "Choose:Permanent",
    "Choose:YesNo",
    "Choose:Replacement",
    "Choose:StateBased",
    "Choose:Library",
];

/// Posed-decision histogram for `--kinds`: `[kind][bucket][0: idx0, 1: other]`.
#[derive(Default)]
struct Kinds {
    counts: [[[u64; 2]; 3]; 15],
}

impl Kinds {
    fn key(d: &Decision) -> usize {
        match d.kind {
            DecisionKind::Priority => 0,
            DecisionKind::TriggerOrder => 1,
            DecisionKind::DeclareAttackers => 2,
            DecisionKind::DeclareBlockers => 3,
            DecisionKind::Mulligan => 4,
            DecisionKind::Choose => match d.topic {
                Topic::Plain => 5,
                Topic::Mana => 6,
                Topic::Target => 7,
                Topic::Announce => 8,
                Topic::Hand => 9,
                Topic::Permanent => 10,
                Topic::YesNo => 11,
                Topic::Replacement => 12,
                Topic::StateBased => 13,
                Topic::Library => 14,
            },
        }
    }

    fn record(&mut self, d: &Decision, ans: u16) {
        let b = match d.count {
            0..=1 => 0,
            2..=4 => 1,
            _ => 2,
        };
        self.counts[Self::key(d)][b][usize::from(ans != 0)] += 1;
    }

    fn json_field(&self) -> String {
        let mut out = String::from(",\"kinds\":{");
        let mut first = true;
        for (name, buckets) in KIND_NAMES.iter().zip(self.counts.iter()) {
            let total: u64 = buckets.iter().map(|c| c[0] + c[1]).sum();
            if total == 0 {
                continue;
            }
            if !first {
                out.push(',');
            }
            first = false;
            out += &format!(
                "\"{name}\":{{\"1\":{{\"idx0\":{},\"other\":{}}},\"2-4\":{{\"idx0\":{},\"other\":{}}},\"5+\":{{\"idx0\":{},\"other\":{}}}}}",
                buckets[0][0],
                buckets[0][1],
                buckets[1][0],
                buckets[1][1],
                buckets[2][0],
                buckets[2][1],
            );
        }
        out.push('}');
        out
    }
}

/// The store, `derived`, scratch and program of the games, reused game to game.
struct Table {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: RealBook,
    decks: [Vec<u16>; 2],
}

/// The fixed policy's state through one game.
struct Policy {
    /// Post-deal slot of each store slot (u32::MAX: not dealt).
    slot_of: Vec<u32>,
    land_turn: [u32; N],
    acts: [(u32, u32); N],
}

impl Policy {
    fn rank(&self, slot: u16) -> u32 {
        self.slot_of
            .get(usize::from(slot))
            .copied()
            .filter(|&s| s != u32::MAX)
            .unwrap_or(100_000 + u32::from(slot))
    }
}

impl Table {
    fn turn_no(&mut self) -> u32 {
        EmitStore::regions(&mut *self.g).turn_plan.turn_no
    }

    fn cursor(&mut self) -> u8 {
        EmitStore::regions(&mut *self.g).turn_plan.cursor
    }

    fn stack_len(&mut self) -> usize {
        let r = EmitStore::regions(&mut *self.g);
        zone::segment(r.order, r.zones, r.index, zone::stack(N)).len()
    }

    /// Post-deal slots: each seat's hand, then its library top first.
    fn deal_slots(&mut self) -> Vec<u32> {
        let r = EmitStore::regions(&mut *self.g);
        let mut out = vec![u32::MAX; r.slots.len()];
        for s in 0..2 {
            let mut pos = 0u32;
            for z in [zone::hand(s), zone::library(s)] {
                for &slot in zone::segment(r.order, r.zones, r.index, z) {
                    if let Some(o) = out.get_mut(usize::from(slot)) {
                        *o = s as u32 * 100 + pos;
                    }
                    pos += 1;
                }
            }
        }
        out
    }

    fn card_of(&mut self, slot: u16) -> u16 {
        let r = EmitStore::regions(&mut *self.g);
        r.slots.get(usize::from(slot)).map_or(0, |s| s.card)
    }

    fn is_land(&mut self, slot: u16) -> bool {
        let card = self.card_of(slot);
        self.book
            .row(card)
            .is_some_and(|r| r.types & types::LAND != 0)
    }

    fn free_mana(&mut self, codes: &[u32]) -> Option<u16> {
        let i = codes.iter().position(|&c| match decode(c) {
            Action::Mana { slot, ability } => {
                let card = self.card_of(slot);
                self.book
                    .row(card)
                    .and_then(|r| r.abilities.get(usize::from(ability)))
                    .is_some_and(|a| a.cost == [0; 8])
            }
            _ => false,
        })?;
        Some(i as u16)
    }

    /// The posing frame's legal list into `out`; its length.
    fn list(&mut self, d: &Decision, out: &mut [u32; 1024]) -> usize {
        if let Some(codes) = legal::posed(&*self.x, &*self.g, d)
            && let Some(dst) = out.get_mut(..codes.len())
        {
            dst.copy_from_slice(codes);
            return codes.len();
        }
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut log = ();
        let mut cx =
            Ctx::<NoJournal, (), St, StoreRng>::new(&mut self.g, &mut self.d, &mut log, &mut env);
        let Some(f) = cx.frame(d.frame) else { return 0 };
        let n = (u32::from(d.count) as usize).min(out.len());
        let mut sink = legal::Sink::all(&mut out[..n]);
        legal::enumerate(&mut cx, f, d.kind, &mut sink);
        n
    }

    /// The policy's answer to `d` (an index into its list), counting the
    /// digest's actions into `st`.
    fn choose(&mut self, p: &mut Policy, d: &Decision, st: &mut GameStats) -> u16 {
        let mut buf = [0u32; 1024];
        let n = self.list(d, &mut buf);
        let codes = &buf[..n];
        let find = |c: u8| {
            codes
                .iter()
                .position(|&x| class_of(x) == c)
                .map(|i| i as u16)
        };
        let seat = usize::from(d.seat);
        match d.kind {
            DecisionKind::Mulligan => find(class::KEEP).unwrap_or(0),
            DecisionKind::Priority => {
                let active = usize::from(self.g.header.seat_fields[2]);
                if seat != active || self.stack_len() != 0 {
                    return 0;
                }
                let turn = self.turn_no();
                match self.cursor() {
                    stepid::MAIN1 if p.land_turn[seat] != turn => {
                        p.land_turn[seat] = turn;
                        let mut best: Option<(u32, u16)> = None;
                        for (i, &c) in codes.iter().enumerate() {
                            if let Action::PlayLand { slot, .. } = decode(c)
                                && self.is_land(slot)
                            {
                                let r = p.rank(slot);
                                if best.is_none_or(|(b, _)| r < b) {
                                    best = Some((r, i as u16));
                                }
                            }
                        }
                        match best {
                            Some((_, i)) => {
                                st.lands += 1;
                                i
                            }
                            None => 0,
                        }
                    }
                    stepid::MAIN2 => {
                        let mut best: Option<(u32, u16)> = None;
                        for (i, &c) in codes.iter().enumerate() {
                            if let Action::Cast { slot, .. } = decode(c) {
                                let r = p.rank(slot);
                                if best.is_none_or(|(b, _)| r < b) {
                                    best = Some((r, i as u16));
                                }
                            }
                        }
                        if let Some((_, i)) = best {
                            st.casts += 1;
                            return i;
                        }
                        if p.acts[seat].0 != turn {
                            p.acts[seat] = (turn, 0);
                        }
                        match find(class::ACTIVATE) {
                            Some(i) if p.acts[seat].1 < ACTIVATIONS => {
                                p.acts[seat].1 += 1;
                                i
                            }
                            _ => 0,
                        }
                    }
                    _ => 0,
                }
            }
            DecisionKind::DeclareAttackers => {
                let left = self.g.header.seat_fields[4];
                let opp = (0..2u8).find(|&s| usize::from(s) != seat && left & (1 << s) == 0);
                // (attacker slot rank, target rank, index): the lowest-slot
                // attacker first, each at the lowest live opponent, then any
                // seat, then a permanent. One attacker per answer; the
                // declaration is posed again until no attacker is left.
                let mut best: Option<(u32, u32, u16)> = None;
                for (i, &c) in codes.iter().enumerate() {
                    if let Action::Attack { slot, target } = decode(c) {
                        let tr = match target {
                            Ref::Seat(s) if Some(s) == opp => 0,
                            Ref::Seat(s) => 1 + u32::from(s),
                            Ref::Object(_) => 1000,
                        };
                        let key = (p.rank(slot), tr, i as u16);
                        if best.is_none_or(|b| key < b) {
                            best = Some(key);
                        }
                    }
                }
                match best {
                    Some((_, _, i)) => {
                        st.attackers += 1;
                        i
                    }
                    None => find(class::DONE).unwrap_or(0),
                }
            }
            DecisionKind::DeclareBlockers => find(class::DONE).unwrap_or(0),
            DecisionKind::Choose if d.topic == Topic::Mana => self
                .free_mana(codes)
                .or_else(|| find(class::DONE))
                .or_else(|| find(class::MANA))
                .unwrap_or(0),
            DecisionKind::Choose | DecisionKind::TriggerOrder => 0,
        }
    }

    #[inline(never)]
    fn phase_reset(&mut self) {
        *self.g = St::EMPTY;
        *self.d = Dv::ZERO;
        *self.x = Scratch::ZERO;
    }

    #[inline(never)]
    fn phase_start(&mut self, a: usize, b: usize) -> Result<Outcome, String> {
        {
            let decks: [&[u16]; 2] = [&self.decks[a], &self.decks[b]];
            let mut src = StoreRng;
            let mut env = Env::new(&mut src, &self.book, &mut *self.x);
            let mut log = ();
            let mut cx = Ctx::<NoJournal, (), St, StoreRng>::new(
                &mut self.g,
                &mut self.d,
                &mut log,
                &mut env,
            );
            let setup = Setup {
                decks: &decks,
                life: 20,
                format: FORMAT,
            };
            game::start_with(&mut cx, &setup, Options { autopay: true })
                .map_err(|e| format!("start: {e:?}"))?;
        }
        self.step().map_err(|e| format!("first step: {e:?}"))
    }

    #[inline(never)]
    fn phase_policy(&mut self, p: &mut Policy, d: &Decision, st: &mut GameStats) -> u16 {
        self.choose(p, d, st)
    }

    #[inline(never)]
    fn phase_engine(
        &mut self,
        d: &Decision,
        i: u16,
    ) -> Result<Outcome, gx_core::control::StepError> {
        self.apply(d, i)
    }

    /// Plays one game of `self.decks` seated `(a, b)` at `seed`.
    #[inline(never)]
    fn play(
        &mut self,
        seed: u64,
        swap: bool,
        mut kinds: Option<&mut Kinds>,
    ) -> Result<GameStats, String> {
        self.phase_reset();
        self.g.set_rng(&Xoshiro256::from_seed(seed));
        let (a, b) = if swap { (1, 0) } else { (0, 1) };
        let mut st = GameStats {
            winner: -1,
            ..GameStats::default()
        };
        let mut o = self.phase_start(a, b)?;
        let mut p = Policy {
            slot_of: self.deal_slots(),
            land_turn: [u32::MAX; N],
            acts: [(u32::MAX, 0); N],
        };
        loop {
            let d = match o {
                Outcome::Decision(d) => d,
                Outcome::Over => break,
                Outcome::Halt(k) => {
                    st.stalled = true;
                    eprintln!("xengine: seed {seed}: halt at a {k:?} frame");
                    break;
                }
            };
            st.turns = self.turn_no();
            if st.turns > MAX_TURNS || st.decisions >= MAX_DECISIONS {
                st.stalled = true;
                break;
            }
            let i = self.phase_policy(&mut p, &d, &mut st);
            o = match self.phase_engine(&d, i) {
                Ok(o) => o,
                Err(e) => {
                    st.stalled = true;
                    eprintln!("xengine: seed {seed}: apply: {e:?}");
                    break;
                }
            };
            if let Some(k) = kinds.as_deref_mut() {
                k.record(&d, i);
            }
            st.decisions += 1;
        }
        st.turns = self.turn_no();
        for (l, s) in st.life.iter_mut().zip(self.g.seats.iter()) {
            *l = s.life;
        }
        let winners = self.g.header.seat_fields[5];
        if !st.stalled && matches!(o, Outcome::Over) && winners.count_ones() == 1 {
            st.winner = winners.trailing_zeros() as i32;
        }
        Ok(st)
    }

    fn step(&mut self) -> Result<Outcome, gx_core::control::StepError> {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        step::<NoJournal, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env)
    }

    fn apply(&mut self, d: &Decision, i: u16) -> Result<Outcome, gx_core::control::StepError> {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        apply::<NoJournal, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env, d.tag, i)
    }
}

fn missing(e: gx_bench::real::Missing) -> String {
    match e {
        gx_bench::real::Missing::Absent => gx_front::ogram::ABSENT.to_owned(),
        gx_bench::real::Missing::Broken(b) => b,
    }
}

fn pool() -> Result<(Pool, Names), String> {
    Ok((
        Pool::load().map_err(missing)?,
        Names::load().map_err(missing)?,
    ))
}

/// `--check`: one line per refused card of each deck.
fn check(dir: &Path) -> Result<(), String> {
    let (pool, names) = pool()?;
    for f in deck_files(dir)? {
        let stem = f
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        let (list, pairs) = read_list(&names, &f)?;
        let name_of = |line: &str| {
            pairs
                .iter()
                .find(|(o, _)| o == line)
                .map_or(line.to_owned(), |(_, n)| n.clone())
        };
        match link::link(&pool, core::slice::from_ref(&list)) {
            Ok(_) => {}
            Err(r) if r.cards.is_empty() => {
                for reason in r.by_reason.keys() {
                    println!("{stem}\t*\t{reason}");
                }
            }
            Err(r) => {
                for (card, reasons) in &r.cards {
                    println!("{stem}\t{}\t{}", name_of(card), reasons.join(","));
                }
            }
        }
    }
    Ok(())
}

/// `--list-cards`: every lowered card that compiles, with the facts a deck
/// builder sorts by.
fn list_cards() -> Result<(), String> {
    let dir = gx_front::ogram::default_dir().ok_or(gx_front::ogram::ABSENT)?;
    let rel = gx_front::ogram::Release::open(&dir).map_err(|e| format!("{e:?}"))?;
    let all = gx_front::lower::cached(&rel).map_err(|e| format!("{e:?}"))?;
    let st = gx_compile::filter::Subtypes::default();
    let mut out = String::new();
    for l in &all {
        if let Ok(row) = gx_compile::layout::compile(&l.card, &st) {
            let id = gx_compile::layout::identity_of(&[&l.card]);
            out += &format!(
                "{}\t{}\t{id}\t{}\t{}\n",
                l.name, row.mana_value, row.types, row.supertypes
            );
        }
    }
    print!("{out}");
    Ok(())
}

fn run(a: &Args) -> Result<(), String> {
    if a.list {
        return list_cards();
    }
    let dir = a.decks.as_deref().ok_or("--decks DIR is required")?;
    if a.check {
        return check(dir);
    }
    let games = a.games.ok_or("--games G is required")?;
    let files = deck_files(dir)?;
    if files.len() < 2 {
        return Err(format!("{}: need two *.txt deck lists", dir.display()));
    }
    let seeds = read_seeds(a.seeds.as_deref(), games)?;
    let (pool, names) = pool()?;
    let lists = [
        read_list(&names, &files[0])?.0,
        read_list(&names, &files[1])?.0,
    ];
    let linked = link::link(&pool, &lists).map_err(|r| {
        format!(
            "the decks do not link: {} cards refused ({})",
            r.cards.len(),
            r.by_reason.keys().cloned().collect::<Vec<_>>().join(", ")
        )
    })?;
    let mut t = Table {
        g: Box::new(St::EMPTY),
        d: Box::new(Dv::ZERO),
        x: Box::new(Scratch::ZERO),
        decks: [linked.decks[0].clone(), linked.decks[1].clone()],
        book: linked.book,
    };
    let mut digest = String::new();
    let (mut turns, mut decisions, mut stalls) = (0u64, 0u64, 0u64);
    let (mut lands, mut casts, mut attackers) = (0u64, 0u64, 0u64);
    let mut kinds = a.kinds.then(Kinds::default);
    let c0 = cpu_ns();
    for g in 0..games {
        let seed = seeds[(g % seeds.len() as u64) as usize];
        let s = t.play(seed, g % 2 == 1, kinds.as_mut())?;
        turns += u64::from(s.turns);
        decisions += s.decisions;
        stalls += u64::from(s.stalled);
        lands += u64::from(s.lands);
        casts += u64::from(s.casts);
        attackers += u64::from(s.attackers);
        digest += &format!(
            "{seed}\t{}\t{}\t{}\t{}\t{},{}\t{}\n",
            s.turns, s.lands, s.casts, s.attackers, s.life[0], s.life[1], s.winner
        );
    }
    let cpu = match (c0, cpu_ns()) {
        (Some(a), Some(b)) => format!(",\"cpu_s\":{:.9}", b.saturating_sub(a) as f64 / 1e9),
        _ => String::new(),
    };
    let kinds_json = kinds.as_ref().map_or_else(String::new, Kinds::json_field);
    if let Some(p) = &a.digest {
        std::fs::write(p, digest).map_err(|e| format!("{}: {e}", p.display()))?;
    }
    println!(
        "{{\"engine\":\"gaussian\",\"games\":{games},\"turns\":{turns},\"decisions\":{decisions}{cpu},\"stalls\":{stalls},\"lands\":{lands},\"casts\":{casts},\"attackers\":{attackers}{kinds_json}}}"
    );
    Ok(())
}

/// This thread's on-CPU nanoseconds (`/proc/self/schedstat`, first field).
fn cpu_ns() -> Option<u64> {
    std::fs::read_to_string("/proc/self/schedstat")
        .ok()?
        .split_whitespace()
        .next()?
        .parse()
        .ok()
}

fn main() -> std::process::ExitCode {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    match parse(&argv).and_then(|a| run(&a)) {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("xengine: {e}");
            std::process::ExitCode::FAILURE
        }
    }
}
