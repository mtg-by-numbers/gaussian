//! `xengine`: the cross-engine comparison's two-seat driver for the third-party engine.
//!
//! Written against that engine's public API only; nothing of it is copied here. `run.sh` copies this
//! file, `canon_glue.rs`, `canon_map.rs` and gaussian's `canon.rs`, `canon/` and `trace.rs` into the
//! engine's checkout as an example of its bench crate and builds it there (quarantine box only), so the
//! driver is never compiled in this repository; `test_canon_map.rs` tests the engine-neutral part here.
//!
//!   xengine --seats 2 --decks DIR --games G --seed-list FILE --digest FILE
//!   xengine --policy canon-fixed|canon-random --start FILE --decks DIR [--trace FILE [--trace-verbose]]
//!   xengine --check --seats 2 --decks DIR      (one `<deck>\t<card>\t<reason>` line per refused card)
//!   xengine --list-cards                       (every card name the engine plays, one a line)
//!
//! `DIR` holds `*.txt` lists (`N Name` lines), the first two by name seated. Game `g` uses seed
//! `seeds[g % len]`; even games seat (deck 1, deck 2), odd games (deck 2, deck 1). `--games 0` loads the
//! card table and the decks, writes an empty digest and exits (the memory floor).
//!
//! The fixed policy is the harness's: keep every hand; at the first precombat-main priority of its turn
//! (active seat, empty stack) play the lowest-slot land; at postcombat main cast the lowest-slot spell it
//! can pay for, else activate the first listed non-mana ability it can pay for (at most four a turn); attack
//! with everything at the lowest live opponent, lowest slot first; never block; answer every other
//! question with its first listed option. The seat pays every cost itself (this engine asks for each
//! payment): pool mana that pays something, else the first mana ability that adds something owed. A
//! card's slot is `seat * 100 + position` after the deal (hand, then library top first), followed through
//! every zone change; anything made later sorts after every dealt card.
//!
//! `--policy fixed` (the default) is the policy above. `--policy canon-fixed|canon-random` plays gaussian's
//! canonical policy (`canon.rs`, one copy for both Rust engines) over canonical decisions (`canon_glue.rs`
//! to `canon_map.rs`), paying by the canonical payment rule, and needs `--start FILE`: one game per start
//! line, the engine dealing nothing (no-shuffle deal of each seat's hand then library, first player from
//! the line). `--start` also works with `--policy fixed`. `--trace FILE` writes the trace.
//!
//! Stdout's last line is one JSON object: `games`, `turns`, `decisions`, `secs` (wall seconds of the
//! play loop), `stalls`, `lands`, `casts`, `attackers`, and with a canonical policy `trace_hash`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Instant;

use third_party_engine::*;

#[allow(dead_code, unused_imports)]
#[path = "canon.rs"]
mod canon;
#[path = "canon_glue.rs"]
mod canon_glue;
#[allow(dead_code)]
#[path = "canon_map.rs"]
mod canon_map;
#[allow(dead_code)]
#[path = "trace.rs"]
mod trace;

use canon_map::{Deal, PolicyName};

const MAX_TURNS: u32 = 300;
const MAX_DECISIONS: u64 = 200_000;
const ACTIVATIONS: u32 = 4;

struct Args {
    seats: usize,
    decks: Option<PathBuf>,
    games: Option<u64>,
    seeds: Option<PathBuf>,
    digest: Option<PathBuf>,
    check: bool,
    list: bool,
    /// `None`: the fixed policy; else a canonical one.
    policy: Option<PolicyName>,
    start: Option<PathBuf>,
    trace: Option<PathBuf>,
    trace_verbose: bool,
}

fn parse() -> Result<Args, String> {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    let mut a = Args { seats: 2, decks: None, games: None, seeds: None, digest: None, check: false, list: false, policy: None, start: None, trace: None, trace_verbose: false };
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
            "policy" => {
                let v = val()?;
                a.policy = if v == "fixed" { None } else { Some(PolicyName::parse(&v).ok_or(format!("--policy {v}: fixed, canon-fixed or canon-random"))?) };
            }
            "start" => a.start = Some(val()?.into()),
            "trace" => a.trace = Some(val()?.into()),
            "trace-verbose" => a.trace_verbose = true,
            _ => return Err(format!("unknown flag {f}")),
        }
    }
    if a.seats != 2 {
        return Err(format!("--seats {}: this driver seats two", a.seats));
    }
    if a.policy.is_some() && a.start.is_none() && !a.check && !a.list {
        return Err("--policy canon-fixed|canon-random needs --start FILE".into());
    }
    if (a.trace.is_some() || a.trace_verbose) && a.policy.is_none() && !a.check && !a.list {
        return Err("--trace needs --policy canon-fixed|canon-random".into());
    }
    Ok(a)
}

fn deck_files(dir: &Path) -> Result<Vec<PathBuf>, String> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir)
        .map_err(|e| format!("{}: {e}", dir.display()))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "txt"))
        .collect();
    v.sort();
    Ok(v)
}

/// `N Name` lines, `#` and `//` comments; a `COMMANDER:` line and everything after a sideboard marker left out.
fn read_list(path: &Path) -> Result<Vec<String>, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut cards = Vec::new();
    for raw in text.lines() {
        let line = raw.trim();
        let low = line.to_ascii_lowercase();
        if line.is_empty() || line.starts_with('#') || line.starts_with("//") || low.starts_with("commander:") {
            continue;
        }
        if low == "sideboard" || low == "[sideboard]" {
            break;
        }
        let (n, name) = match line.split_once(' ') {
            Some((n, rest)) if n.trim_end_matches('x').parse::<usize>().is_ok() => {
                (n.trim_end_matches('x').parse::<usize>().unwrap_or(1), rest.trim())
            }
            _ => (1, line),
        };
        for _ in 0..n {
            cards.push(name.to_string());
        }
    }
    Ok(cards)
}

/// Why the engine would not deal `name`, if it would not.
fn refusal(name: &str) -> Option<&'static str> {
    let table = cards();
    match table.find(name) {
        None => Some("no card of that name"),
        Some(id) if !table.card_named[id.0 as usize] => Some("not a card name"),
        Some(_) => None,
    }
}

fn read_seeds(path: Option<&Path>, games: u64) -> Result<Vec<u64>, String> {
    let Some(p) = path else { return Ok((1..=games.max(1)).collect()) };
    let text = std::fs::read_to_string(p).map_err(|e| format!("{}: {e}", p.display()))?;
    let v: Vec<u64> = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(|l| l.parse::<u64>().map_err(|_| format!("{}: bad seed {l}", p.display())))
        .collect::<Result<_, _>>()?;
    if v.is_empty() {
        return Err(format!("{}: empty seed list", p.display()));
    }
    Ok(v)
}

#[derive(Default)]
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

/// The fixed policy's state through one game.
struct Policy {
    /// Dealt slot of each object, followed through zone changes (`Obj::became`).
    rank: HashMap<ObjectId, u32>,
    /// The latest object of each dealt card: the ones whose next move is still to be followed.
    live: Vec<(ObjectId, u32)>,
    land_turn: [u32; 2],
    acts: [(u32, u32); 2],
    /// The spell or ability being paid for, the act that posed it (`CAST` or `ACTIVATE`) and the casts given
    /// up this turn (never tried again then).
    paying: Option<ObjectId>,
    /// The `act` byte of the priority option that set `paying`: a target choice's purpose carries it.
    paying_act: u8,
    given_up: Vec<(u32, ObjectId)>,
    /// The seat that goes first, when a start line says so.
    first: Option<u8>,
}

impl Policy {
    fn dealt(game: &Game) -> Policy {
        let mut p = Policy {
            rank: HashMap::new(),
            live: Vec::new(),
            land_turn: [u32::MAX; 2],
            acts: [(u32::MAX, 0); 2],
            paying: None,
            paying_act: canon::act::CAST,
            given_up: Vec::new(),
            first: None,
        };
        for seat in 0..2u8 {
            let s = PlayerId(seat);
            let hand: Vec<ObjectId> = game.state.zone(Zone::hand(s)).to_vec();
            let lib: Vec<ObjectId> = game.state.library_cards(s).collect();
            for (pos, id) in hand.into_iter().chain(lib).enumerate() {
                let r = u32::from(seat) * 100 + pos as u32;
                p.rank.insert(id, r);
                p.live.push((id, r));
            }
        }
        p
    }

    /// Follows every dealt card to the object it is now.
    fn follow(&mut self, game: &Game) {
        for (id, r) in self.live.iter_mut() {
            while let Some(next) = game.state.obj(*id).became {
                if next == *id {
                    break;
                }
                *id = next;
                self.rank.insert(next, *r);
            }
        }
    }

    fn of(&self, id: Option<ObjectId>) -> u32 {
        id.and_then(|i| self.rank.get(&i).copied()).unwrap_or_else(|| 100_000 + id.map_or(0, |i| i.0))
    }
}

fn mana_ability(game: &Game, o: &ActionOption) -> Option<&'static ActivatedDef> {
    if o.kind != ActionKind::ActivateAbility {
        return None;
    }
    let ability = game.chars(o.source?).abilities().nth(o.index as usize)?;
    match game.cards.ability(ability) {
        AbilityDef::Activated(a) if a.is_mana_ability() => Some(a),
        _ => None,
    }
}

/// The mana cost an option's action would ask for, where the engine can tell it ahead of the payment.
fn cost_of(game: &Game, o: &ActionOption) -> Option<ManaCost> {
    let source = o.source?;
    match o.kind {
        ActionKind::CastSpell => {
            let def = game.cards.get(game.state.obj(source).card);
            match (o.index, def.split) {
                (0, _) => Some(def.cost),
                (WAY_BACK_FACE, _) => def.back.map(|b| b.cost),
                (WAY_SPLIT_LEFT, Some((left, _))) => Some(left.cost),
                (WAY_SPLIT_RIGHT, Some((_, right))) => Some(right.cost),
                (way, _) => def.ways.get(way as usize - 1).map(|w| w.cost.mana).or_else(|| def.inset_face(way).map(|f| f.cost)),
            }
        }
        ActionKind::ActivateAbility => match game.cards.ability(game.chars(source).abilities().nth(o.index as usize)?) {
            AbilityDef::Activated(a) => Some(a.cost.mana),
            _ => None,
        },
        _ => Some(ManaCost::ZERO),
    }
}

/// Whether the seat's pool and the mana abilities on offer could pay `cost` (colored symbols first, then hybrid, then
/// generic; mana of any color counts once).
fn payable(game: &Game, player: PlayerId, options: &[ActionOption], cost: &ManaCost) -> bool {
    let mut have = game.state.player(player).pool.0;
    let mut any = 0u32;
    for o in options {
        if let Some(a) = mana_ability(game, o) {
            for (i, n) in a.adds.0.iter().enumerate() {
                have[i] += n;
            }
            any += a.adds_any as u32;
        }
    }
    for mana in Mana::ALL {
        let need = cost.symbols[mana as usize];
        let take = need.min(have[mana as usize]);
        have[mana as usize] -= take;
        let short = need - take;
        if short > any {
            return false;
        }
        any -= short;
    }
    for (a, b) in cost.hybrid.iter().flatten() {
        if have[*a as usize] > 0 {
            have[*a as usize] -= 1;
        } else if have[*b as usize] > 0 {
            have[*b as usize] -= 1;
        } else if any > 0 {
            any -= 1;
        } else {
            return false;
        }
    }
    have.iter().map(|&n| n as u32).sum::<u32>() + any >= cost.generic
}

/// An option taken with its first listed targets and first listed color.
fn first_filled(o: &ActionOption) -> Action {
    let mut a = Action::of(o);
    if o.targets_required > 0 && !o.target_candidates.is_empty() {
        a.targets = o.target_candidates.iter().take(o.targets_required as usize).copied().collect();
    }
    if let Some(c) = o.color_choices.iter().next() {
        a.color = Some(c);
    }
    a
}

/// Pays one step of a cost: pool mana that pays something owed, else the first mana ability that adds something owed.
fn pay_step(game: &Game, remaining: &ManaCost, options: &[ActionOption]) -> Option<Action> {
    if let Some(o) = options.iter().find(|o| o.kind == ActionKind::AssignMana && o.mana.is_some_and(|m| pay::pays(remaining, m))) {
        return Some(Action::of(o));
    }
    options.iter().filter(|o| o.kind == ActionKind::ActivateAbility).find_map(|o| {
        let a = mana_ability(game, o)?;
        (a.adds_any > 0 || Mana::ALL.iter().any(|&m| a.adds.0[m as usize] > 0 && pay::pays(remaining, m))).then(|| first_filled(o))
    })
}

fn find(options: &[ActionOption], kind: ActionKind) -> Option<&ActionOption> {
    options.iter().find(|o| o.kind == kind)
}

/// The fixed policy's answer to `request`, counting the digest's actions into `st`.
fn decide(game: &Game, p: &mut Policy, request: &Request, st: &mut GameStats) -> Answer {
    let me = request.player;
    let turn = game.state.turn.number;
    match &request.kind {
        RequestKind::ChooseCostPayment { choices, .. } => {
            if choices.is_empty() { Answer::Cancel } else { Answer::CostPayment(0) }
        }
        RequestKind::Priority { options } => {
            p.paying = None;
            let seat = me.0 as usize;
            if game.state.turn.active != me || !game.state.zone(Zone::STACK).is_empty() || seat > 1 {
                return Answer::Pass;
            }
            match game.state.turn.step() {
                Step::PrecombatMain if p.land_turn[seat] != turn => {
                    p.land_turn[seat] = turn;
                    p.follow(game);
                    let land = options.iter().filter(|o| o.kind == ActionKind::PlayLand).min_by_key(|o| p.of(o.source));
                    match land {
                        Some(o) => {
                            st.lands += 1;
                            Answer::Act(first_filled(o))
                        }
                        None => Answer::Pass,
                    }
                }
                Step::PostcombatMain => {
                    p.follow(game);
                    let tried = |o: &&ActionOption| !o.source.is_some_and(|s| p.given_up.contains(&(turn, s)));
                    let can = |o: &&ActionOption| cost_of(game, o).is_some_and(|c| payable(game, me, options, &c));
                    let cast = options
                        .iter()
                        .filter(|o| o.kind == ActionKind::CastSpell && mana_ability(game, o).is_none())
                        .filter(tried)
                        .filter(can)
                        .min_by_key(|o| p.of(o.source));
                    if let Some(o) = cast {
                        st.casts += 1;
                        p.paying = o.source;
                        return Answer::Act(first_filled(o));
                    }
                    if p.acts[seat].0 != turn {
                        p.acts[seat] = (turn, 0);
                    }
                    if p.acts[seat].1 < ACTIVATIONS
                        && let Some(o) = options
                            .iter()
                            .filter(|o| o.kind == ActionKind::ActivateAbility && mana_ability(game, o).is_none())
                            .filter(tried)
                            .find(can)
                    {
                        p.acts[seat].1 += 1;
                        p.paying = o.source;
                        return Answer::Act(first_filled(o));
                    }
                    Answer::Pass
                }
                _ => Answer::Pass,
            }
        }
        RequestKind::PayCosts { announcing: true, options, least, .. } => match find(options, ActionKind::ConfirmCasting) {
            Some(o) => Answer::Act(Action::of(o)),
            None => Answer::Announce(*least),
        },
        RequestKind::PayCosts { remaining, options, .. } => {
            if remaining.is_zero() {
                if let Some(o) = find(options, ActionKind::ConfirmCasting) {
                    return Answer::Act(Action::of(o));
                }
            }
            if let Some(a) = pay_step(game, remaining, options) {
                return Answer::Act(a);
            }
            if let Some(s) = p.paying.take() {
                p.given_up.push((turn, s));
            }
            match find(options, ActionKind::CancelCasting).or_else(|| find(options, ActionKind::ConfirmCasting)) {
                Some(o) => Answer::Act(Action::of(o)),
                None => Answer::Cancel,
            }
        }
        RequestKind::ActivateManaAbility { options, .. } => Answer::Act(first_filled(&options[0])),
        RequestKind::UnlessPays { options, .. } => match find(options, ActionKind::DeclineCost) {
            Some(o) => Answer::Act(Action::of(o)),
            None => Answer::Act(Action::of(&options[0])),
        },
        RequestKind::ChooseCards { rule, .. } => {
            let eligible = first_choices(game, request);
            let n = match rule.count {
                Count::Exactly(n) | Count::AsManyAsCan(n) => (n as usize).min(eligible.len()),
                Count::UpTo(n) => (n as usize).min(1).min(eligible.len()),
                Count::AnyNumber => 1.min(eligible.len()),
            };
            Answer::Cards(fitting(game, request, eligible.into_iter().take(n).collect()))
        }
        RequestKind::ChooseTarget { source, candidates, least, count, together, .. } => {
            let n = (*least as usize).max(1.min(*count as usize)).min(candidates.len());
            if together.is_none() {
                Answer::Targets(candidates.iter().take(n).copied().collect())
            } else {
                Answer::Targets(select::first_targets(game, together.as_ref(), me, *source, candidates, n).unwrap_or_default())
            }
        }
        RequestKind::ChooseModes { eligible, count, .. } => Answer::Modes(eligible.iter().take(*count as usize).copied().collect()),
        RequestKind::ChooseColors { choices, count, .. } => {
            let c = choices.iter().next().unwrap_or(Color::White);
            Answer::Colors((0..*count).map(|_| c).collect())
        }
        RequestKind::May { .. } => Answer::Yes,
        RequestKind::DeclareAttackers { requirements, players, .. } if requirements.most > 0 && !players.is_empty() => {
            st.attackers += requirements.suggested.len() as u32;
            Answer::Attack(requirements.suggested.clone())
        }
        RequestKind::DeclareAttackers { eligible, players, requirements, .. } => {
            p.follow(game);
            let mut order: Vec<ObjectId> = eligible.clone();
            order.sort_by_key(|&a| (p.of(Some(a)), a.0));
            let mut opps: Vec<PlayerId> = players.clone();
            opps.sort_by_key(|q| q.0);
            let mut kept: Vec<(ObjectId, Target)> = Vec::new();
            for a in order {
                if let Some(&q) = opps.iter().find(|&&q| !requirements.bars(a, Target::Player(q))) {
                    kept.push((a, Target::Player(q)));
                    if requirements.unpaid(&kept).is_some() {
                        kept.pop();
                    }
                }
            }
            st.attackers += kept.len() as u32;
            Answer::Attack(kept)
        }
        RequestKind::AssignCombatDamage { divisions } => Answer::Shares(DamageDivision::suggested_shares(divisions)),
        RequestKind::DeclareBlockers { requirements, .. } if requirements.most > 0 => Answer::Block(requirements.suggested.clone()),
        RequestKind::DeclareBlockers { .. } => Answer::Block(Vec::new()),
        RequestKind::ChooseDividedTargets { candidates, total, .. } => {
            Answer::Divided(if *total > 0 && !candidates.is_empty() { vec![(candidates[0], *total)] } else { Vec::new() })
        }
        RequestKind::ChoosePlayer { candidates, .. } => Answer::Player(candidates[0]),
        RequestKind::CollectEvidence { cards, .. } => Answer::Cards(cards.clone()),
        RequestKind::Craft { cards, minimum, .. } => Answer::Cards(cards[..*minimum as usize].to_vec()),
        RequestKind::RemoveCounters { pools, total, .. } => {
            let mut left = *total;
            let mut taken = Vec::new();
            for pool in pools {
                let n = pool.count.min(left);
                if n > 0 {
                    taken.push((pool.object, pool.kind, n));
                    left -= n;
                }
            }
            Answer::Counters(taken)
        }
        RequestKind::TapForPower { purpose: Purpose::TapToReduce, .. } => Answer::Cards(Vec::new()),
        RequestKind::TapForPower { cards, powers, .. } => {
            Answer::Cards(cards.iter().zip(powers).filter(|&(_, &pw)| pw > 0).map(|(&c, _)| c).collect())
        }
        RequestKind::DiscardToHandSize { count, hand } => Answer::Cards(hand.iter().take(*count as usize).copied().collect()),
        RequestKind::Mulligan { .. } => Answer::No,
        RequestKind::ChooseStartingPlayer { candidates } => {
            Answer::Player(p.first.and_then(|f| candidates.iter().copied().find(|q| q.0 == f)).unwrap_or(candidates[0]))
        }
        RequestKind::DistributeCards { cards, destinations, .. } => {
            Answer::Placements { placements: greedy_distribution(cards, destinations), shuffle: false }
        }
        RequestKind::SearchLibrary { rule, .. } => {
            let eligible = first_choices(game, request);
            let n = match rule.count {
                Count::UpTo(n) => (n as usize).min(1),
                Count::AnyNumber => 1,
                Count::Exactly(n) | Count::AsManyAsCan(n) => n as usize,
            }
            .min(eligible.len());
            Answer::Cards(fitting(game, request, eligible.into_iter().take(n).collect()))
        }
        RequestKind::OrderTriggers { sources, .. } => Answer::Order((0..sources.len() as u32).collect()),
        RequestKind::ChooseReplacement { .. } => Answer::Index(0),
        RequestKind::OrderReplacementOccurrences { .. } => Answer::CostPayment(0),
        RequestKind::ChooseName { suggestion, kind, .. } => Answer::Name(default_name(game.cards, *kind, *suggestion)),
        RequestKind::ChooseSubtype { choices, .. } => Answer::Subtype(choices[0]),
        RequestKind::ChooseNumber { least, .. } => Answer::Announce(*least),
    }
}

/// A choice of cards cut back to those its question's rule lets be added one after another, in order.
fn fitting(game: &Game, request: &Request, drawn: Vec<ObjectId>) -> Vec<ObjectId> {
    let mut kept: Vec<ObjectId> = Vec::new();
    for card in drawn {
        let Some((cards, verdict)) = selection_verdict(game, request, &kept) else { break };
        if cards.iter().position(|&c| c == card).is_some_and(|i| verdict.addable.get(i)) {
            kept.push(card);
        }
    }
    kept
}

/// One played game: its stats and, under a canonical policy, its trace text and rolling digest.
struct Played {
    st: GameStats,
    trace: Option<(String, u64)>,
}

/// What a start line asks of `play`: the deal, the canonical policy (if any) and the verbose trace flag.
struct Scripted<'a> {
    deal: &'a Deal,
    policy: Option<PolicyName>,
    verbose: bool,
}

/// Plays one game to its end, the turn cap or the decision cap. With a start line the engine deals its
/// no-shuffle hands from the seats' lists in start order (ASSUMPTION A1, README).
fn play(seated: Vec<Vec<String>>, seed: u64, script: Option<Scripted>) -> Result<Played, String> {
    let mut game = deal(&seated, seed, true, None)?;
    let mut st = GameStats { winner: -1, ..GameStats::default() };
    let mut script = script;
    let mut p: Option<Policy> = None;
    let mut canon: Option<canon_glue::Canon> = None;
    while let Some(request) = game.pending().cloned() {
        if game.state.turn.number > MAX_TURNS || st.decisions >= MAX_DECISIONS {
            st.stalled = true;
            if let Some(c) = canon.as_mut() {
                c.sess.exception(trace::ExceptionClass::Stall, "turn or decision cap");
            }
            break;
        }
        if p.is_none() {
            // The dealt slots and refs are read at the first request, as the fixed policy always has.
            let mut pol = Policy::dealt(&game);
            if let Some(sc) = script.take() {
                for (seat, s) in sc.deal.seats.iter().enumerate() {
                    let held = game.state.zone(Zone::hand(PlayerId(seat as u8))).len();
                    if held != s.hand_len {
                        return Err(format!("start game {}: seat {seat} holds {held} cards, the start line deals {}", sc.deal.game, s.hand_len));
                    }
                }
                pol.first = Some(sc.deal.first);
                if let Some(name) = sc.policy {
                    canon = Some(canon_glue::Canon::new(&game, sc.deal.clone(), name, sc.verbose));
                }
            }
            p = Some(pol);
        }
        let policy = p.as_mut().expect("policy set above");
        let answer = match canon.as_mut() {
            Some(c) => c.answer(&game, policy, &request, &mut st),
            None => decide(&game, policy, &request, &mut st),
        };
        if let Err(Rejected(why)) = game.answer(request.id, request.player, answer) {
            // A refused answer is a trace that would lie about the game: the `D` record is already written,
            // so an answer substituted for it (a `Pass`, a dropped attacker) misreports the game. Report the
            // engine's reason as `X` and stop instead.
            eprintln!("xengine: seed {seed}: answer refused: {why}");
            st.stalled = true;
            if let Some(c) = canon.as_mut() {
                let detail = format!("answer refused: {why}").replace(['\t', '\n', '\r'], " ");
                c.sess.exception(trace::ExceptionClass::Error, &detail);
            }
            break;
        }
        st.decisions += 1;
    }
    st.turns = game.state.turn.number;
    for (l, pl) in st.life.iter_mut().zip(game.state.players.iter()) {
        *l = pl.life;
    }
    if !st.stalled
        && let Outcome::Won(w) = game.state.outcome
    {
        st.winner = i32::from(w.0);
    }
    let trace = canon.map(|c| c.sess.finish(st.winner as i8, st.turns));
    Ok(Played { st, trace })
}

fn run(a: &Args) -> Result<(), String> {
    if a.list {
        let table = cards();
        let mut names: Vec<&str> =
            table.cards.iter().enumerate().filter(|(i, _)| table.card_named[*i]).map(|(_, c)| c.name).collect();
        names.sort_unstable();
        names.dedup();
        for n in names {
            println!("{n}");
        }
        return Ok(());
    }
    let dir = a.decks.as_deref().ok_or("--decks DIR is required")?;
    let files = deck_files(dir)?;
    if a.check {
        for f in &files {
            let stem = f.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            let mut seen: Vec<String> = Vec::new();
            for name in read_list(f)? {
                if !seen.contains(&name) {
                    if let Some(why) = refusal(&name) {
                        println!("{stem}\t{name}\t{why}");
                    }
                    seen.push(name);
                }
            }
        }
        return Ok(());
    }
    if files.len() < 2 {
        return Err(format!("{}: need two *.txt deck lists", dir.display()));
    }
    let lists = canon_glue::lists_by_name(&files)?;
    let decks = [read_list(&files[0])?, read_list(&files[1])?];
    if let Some(bad) = decks.iter().flatten().find(|n| refusal(n).is_some()) {
        return Err(format!("a deck holds a card the engine refuses: {bad}"));
    }
    let deals = a.start.as_deref().map(|p| canon_glue::read_start(p, a.games)).transpose()?;
    let games = deals.as_ref().map(|d| d.len() as u64).or(a.games).ok_or("--games G is required")?;
    let seeds = read_seeds(a.seeds.as_deref(), games)?;
    let _ = cards();
    let (mut digest, mut trace) = (String::new(), String::new());
    let mut trace_hash = canon_map::HASH_INIT;
    if let (Some(name), Some(first)) = (a.policy, deals.as_ref().and_then(|d| d.first())) {
        let commit = std::env::var("XENGINE_ENGINE_COMMIT").unwrap_or_else(|_| "unknown".into());
        let start_sha = std::env::var("XENGINE_START_SHA256").unwrap_or_else(|_| "unknown".into());
        trace += &canon_map::header_line("third-party", &commit, name, &start_sha, first.seats.len() as u8);
    }
    let (mut turns, mut decisions, mut stalls) = (0u64, 0u64, 0u64);
    let (mut lands, mut casts, mut attackers) = (0u64, 0u64, 0u64);
    let t0 = Instant::now();
    for g in 0..games {
        let (played, seed) = match &deals {
            Some(d) => {
                let deal = &d[g as usize];
                let script = Scripted { deal, policy: a.policy, verbose: a.trace_verbose };
                (play(canon_glue::seat_start(deal, &lists)?, deal.seed, Some(script))?, deal.seed)
            }
            None => {
                let seed = seeds[(g % seeds.len() as u64) as usize];
                let seated = if g % 2 == 1 { vec![decks[1].clone(), decks[0].clone()] } else { vec![decks[0].clone(), decks[1].clone()] };
                (play(seated, seed, None)?, seed)
            }
        };
        let s = played.st;
        if let Some((text, roll)) = played.trace {
            trace += &text;
            trace_hash = canon_map::fold_hash(trace_hash, roll);
        }
        turns += u64::from(s.turns);
        decisions += s.decisions;
        stalls += u64::from(s.stalled);
        lands += u64::from(s.lands);
        casts += u64::from(s.casts);
        attackers += u64::from(s.attackers);
        digest += &format!("{seed}\t{}\t{}\t{}\t{}\t{},{}\t{}\n", s.turns, s.lands, s.casts, s.attackers, s.life[0], s.life[1], s.winner);
    }
    let secs = t0.elapsed().as_secs_f64();
    if let Some(p) = &a.digest {
        std::fs::write(p, digest).map_err(|e| format!("{}: {e}", p.display()))?;
    }
    if let Some(p) = &a.trace {
        std::fs::write(p, trace).map_err(|e| format!("{}: {e}", p.display()))?;
    }
    let hash = if a.policy.is_some() { format!(",\"trace_hash\":\"{trace_hash:016x}\"") } else { String::new() };
    println!(
        "{{\"engine\":\"third-party\",\"games\":{games},\"turns\":{turns},\"decisions\":{decisions},\"secs\":{secs:.9},\"stalls\":{stalls},\"lands\":{lands},\"casts\":{casts},\"attackers\":{attackers}{hash}}}"
    );
    Ok(())
}

fn main() -> std::process::ExitCode {
    match parse().and_then(|a| run(&a)) {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("xengine: {e}");
            std::process::ExitCode::FAILURE
        }
    }
}
