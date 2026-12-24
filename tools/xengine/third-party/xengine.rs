//! `xengine`: the cross-engine comparison's two-seat driver for the third-party engine.
//!
//! Written against that engine's public API only; nothing of it is copied here. `run.sh` copies this
//! file, `canon_glue.rs`, `canon_choose.rs`, `canon_map.rs` and gaussian's `canon.rs`, `canon/` and `trace.rs` into the
//! engine's checkout as an example of its bench crate and builds it there (quarantine box only), so the
//! driver is never compiled in this repository; `test_canon_map.rs` tests the engine-neutral part here.
//!
//!   xengine --seats 2 --decks DIR --games G --seed-list FILE --digest FILE
//!   xengine --policy canon-fixed|canon-random --start FILE --decks DIR [--trace FILE [--trace-verbose]]
//!   xengine --policy canon-fixed --start FILE --decks DIR --only FILE [--ops 25,50,75 [--ops-reps N]]
//!   xengine --check --seats 2 --decks DIR      (one `<deck>\t<card>\t<reason>` line per refused card; on stderr one
//!                                               `cost` line per other card, for `parity/card_costs.py`)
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
//! line, the engine dealing nothing: an unshuffled deal of each seat's start order, the line's first seat
//! asked who goes first and answering itself, then the opening draw, every hand kept and checked against
//! the line's hand size (F3). `--start` also works with `--policy fixed`. `--trace FILE` writes the trace.
//! `--only FILE` plays only the start lines of those game numbers, in that order, repeats included;
//! `--ops` and `xe_engine_step` are in `xe_ops.rs` (B3).
//!
//! Stdout's last line is one JSON object: `games`, `turns`, `decisions`, `secs` (wall seconds of the
//! play loop), `cpu_s` (its CPU seconds, as gaussian's driver reports), `stalls`, `lands`, `casts`, `attackers`,
//! with a canonical policy `trace_hash`, and with
//! `--ops` the `ops` totals.

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Instant;

use third_party_engine::*;

#[allow(dead_code, unused_imports)]
#[path = "canon.rs"]
mod canon;
#[path = "canon_choose.rs"]
mod canon_choose;
#[path = "canon_glue.rs"]
mod canon_glue;
#[allow(dead_code)]
#[path = "canon_map.rs"]
mod canon_map;
#[allow(dead_code)]
#[path = "trace.rs"]
mod trace;
#[path = "xe_files.rs"]
mod xe_files;
#[path = "xe_ops.rs"]
mod xe_ops;

use canon_map::{Deal, PolicyName};
use xe_files::{cpu_ns, deck_files, read_list, read_seeds};
use xe_ops::{Ops, xe_engine_step};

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
    only: Option<PathBuf>,
    ops: Option<String>,
    ops_reps: u32,
}

fn parse() -> Result<Args, String> {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    let mut a = Args { seats: 2, decks: None, games: None, seeds: None, digest: None, check: false, list: false, policy: None, start: None, trace: None, trace_verbose: false, only: None, ops: None, ops_reps: 1000 };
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
            "only" => a.only = Some(val()?.into()),
            "ops" => a.ops = Some(val()?),
            "ops-reps" => a.ops_reps = val()?.parse().map_err(|_| "--ops-reps wants a number")?,
            _ => return Err(format!("unknown flag {f}")),
        }
    }
    if a.seats != 2 {
        return Err(format!("--seats {}: this driver seats two", a.seats));
    }
    if a.policy.is_some() && a.start.is_none() && !a.check && !a.list {
        return Err("--policy canon-fixed|canon-random needs --start FILE".into());
    }
    if (a.only.is_some() || a.ops.is_some()) && a.policy.is_none() {
        return Err("--only and --ops need --policy canon-fixed|canon-random and --start".into());
    }
    if (a.trace.is_some() || a.trace_verbose) && a.policy.is_none() && !a.check && !a.list {
        return Err("--trace needs --policy canon-fixed|canon-random".into());
    }
    Ok(a)
}

/// Why the engine would not deal `name`, if it would not: the deal's own reader of a list line (F7).
fn refusal(name: &str) -> Option<String> {
    decklist_card(cards(), name).err().map(|e| e.replace(['\t', '\n'], " "))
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
#[derive(Clone)]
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
            while let Some(next) = game.state.objects.get(id.index()).and_then(|o| o.became) {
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

/// Which special action with a canonical form (`canon::special`) an ability is: turning a face-down permanent face up
/// (CR 116.2b), plotting (CR 116.2k, 702.170a) or foretelling (CR 702.143a, an own-turn special action from a hand).
fn special_ordinal(game: &Game, ability: AbilityRef) -> Option<u16> {
    if game.cards.turn_up(ability).is_some() {
        return Some(canon::special::TURN_UP);
    }
    match game.cards.ability(ability) {
        AbilityDef::Activated(d) if d.special_action && d.plot => Some(canon::special::PLOT),
        AbilityDef::Activated(d) if d.special_action && d.timing == Timing::OwnTurn => Some(canon::special::FORETELL),
        _ => None,
    }
}

/// The mana cost of a special action option (`special_ordinal`) where it is only mana: the card's mana cost for a
/// manifested or cloaked permanent, the morph, megamorph or disguise cost it would have face up, the plot cost, the
/// foretell cost. `None` when the cost asks for more than mana (life, a discard, permanents), which the payment rule
/// does not cover. A cost change from another permanent is not applied (the engine's own payment steps ask the total).
fn special_cost_of(game: &Game, o: &ActionOption) -> Option<ManaCost> {
    let source = o.source?;
    let ability = game.chars(source).abilities().nth(o.index as usize)?;
    let AbilityDef::Activated(d) = game.cards.ability(ability) else { return None };
    let whole = match game.cards.turn_up(ability) {
        Some(TurnUp::ManaCost) => return Some(ManaCost { x: 0, ..game.cards.get(game.state.obj(source).card).cost }),
        Some(by) => game.turn_up_way(source, by)?.turn_up,
        None => d.cost,
    };
    let mana_only = whole.life() == 0
        && whole.energy() == 0
        && !whole.taps()
        && !whole.sacrifices_self()
        && !whole.discards_self()
        && whole.parts.chosen_permanents().is_none()
        && whole.parts.exiled_from_graveyard() == 0;
    mana_only.then_some(whole.mana)
}

/// The generic mana the cost of the card `name` lacks in this engine's data (`canon_map::generic_short`, #6130).
fn short_cost(name: &str, cost: &ManaCost) -> u32 {
    canon_map::generic_short(canon_map::card_name_key(name), cost.generic, &cost.symbols)
}

/// The mana cost an option's action would ask for, where the engine can tell it ahead of the payment.
fn cost_of(game: &Game, o: &ActionOption) -> Option<ManaCost> {
    let source = o.source?;
    if o.kind == ActionKind::ActivateAbility
        && let Some(ability) = game.chars(source).abilities().nth(o.index as usize)
        && special_ordinal(game, ability).is_some()
    {
        return special_cost_of(game, o);
    }
    match o.kind {
        ActionKind::CastSpell => {
            let def = game.cards.get(game.state.obj(source).card);
            match (o.index, def.split) {
                (0, _) => Some(ManaCost { generic: def.cost.generic + short_cost(def.name, &def.cost), ..def.cost }),
                (WAY_BACK_FACE, _) => def.back.map(|b| b.cost),
                (WAY_PROTOTYPE, _) => def.prototype.as_ref().map(|p| p.cost),
                (WAY_OVERLOAD, _) => def.overload,
                // Bestow is an alternative cost (CR 702.103a, 118.9): the definition's bestow cost, with its bestowed face.
                (WAY_BESTOW, _) => def.bestow.map(|_| def.bestow_cost),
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
    for (a, b) in cost.hybrid.iter() {
        if have[a as usize] > 0 {
            have[a as usize] -= 1;
        } else if have[b as usize] > 0 {
            have[b as usize] -= 1;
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
                    let can = |o: &&ActionOption| !canon_glue::unpayable(game, me, o) && cost_of(game, o).is_some_and(|c| payable(game, me, options, &c));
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
        // A choice of cards with a total to reach (partner B's goal; its own requests before the payments redesign): crew and saddle
        // tap every creature that adds power, collect evidence exiles every card, craft takes the fewest materials.
        RequestKind::ChooseCards { cards, rule, .. } if let Some(goal) = rule.goal.as_ref().filter(|g| g.of != "counters") => match goal.of {
            "power" => Answer::Cards(cards.iter().zip(&goal.worth).filter(|&(_, &pw)| pw > 0).map(|(&c, _)| c).collect()),
            "materials" => Answer::Cards(cards.iter().take(goal.least as usize).copied().collect()),
            _ => Answer::Cards(cards.clone()),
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
        RequestKind::TapToReduce { .. } => Answer::Cards(Vec::new()),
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

/// One played game: its stats and, under a canonical policy, its trace text, rolling digest and canonical count.
struct Played {
    st: GameStats,
    trace: Option<(String, u64)>,
    canon: u32,
}

/// What a start line asks of `play`: the deal, the canonical policy (if any) and the verbose trace flag.
struct Scripted<'a> {
    deal: &'a Deal,
    policy: Option<PolicyName>,
    verbose: bool,
}

/// The `cost` line of card `name`, as this engine's data has it, with no workaround: generic, `W,U,B,R,G,colorless`, then the
/// numbers of hybrid, `{2/c}`, Phyrexian and hybrid Phyrexian symbols, of `{X}` and of snow symbols. The card is the one a
/// deck listing `name` is dealt (`decklist_card`), never a token that shares the name; `?` when a deck is dealt none
/// (`parity/card_costs.py` counts it as not compared).
fn cost_line(name: &str) -> String {
    let table = cards();
    let Ok(id) = decklist_card(table, name) else {
        return format!("cost\t{name}\t?");
    };
    let c = &table.get(id).cost;
    let symbols: Vec<String> = c.symbols.iter().map(|n| n.to_string()).collect();
    let [two, phyrexian, both] = [
        c.twobrid.iter().filter(|&&n| n > 0).map(|&n| n as u32).sum::<u32>(),
        c.phyrexian.iter().filter(|&&n| n > 0).map(|&n| n as u32).sum::<u32>(),
        c.hybrid_phyrexian.iter().filter(|&&n| n > 0).map(|&n| n as u32).sum::<u32>(),
    ];
    format!("cost\t{name}\t{}\t{}\t{}\t{two}\t{phyrexian}\t{both}\t{}\t{}", c.generic, symbols.join(","), c.hybrid.iter().count(), c.x, c.snow)
}

/// Plays one game to its end, the turn cap or the decision cap. With a start line (F3; ASSUMPTIONS A1, A2): an
/// unshuffled deal of each seat's start order, top first, with the line's first seat as the opening chooser, so
/// the opening asks it who goes first, then draws and asks each mulligan. Refs are read at that first request,
/// before any card is drawn, and each hand is checked once the opening draw is done. `ops` holds the canonical
/// counts at which the copy, fork and undo ops run (`xe_ops.rs`).
fn play(seated: Vec<Vec<String>>, seed: u64, script: Option<Scripted>, mut ops: Option<(&mut Ops, Vec<u32>)>) -> Result<Played, String> {
    let chooser = script.as_ref().map(|sc| PlayerId(sc.deal.first));
    let mut game = xe_engine_step(|| deal(&seated, seed, script.is_none(), chooser))?;
    let mut st = GameStats { winner: -1, ..GameStats::default() };
    let mut script = script;
    let mut p: Option<Policy> = None;
    let mut canon: Option<canon_glue::Canon> = None;
    let mut hands: Option<&Deal> = None;
    let mut take_backs = canon_map::TakeBacks::default();
    let mut turn_decisions = canon_map::TurnDecisions::default();
    while let Some(mut request) = game.pending().cloned() {
        if game.state.turn.number > MAX_TURNS || st.decisions >= MAX_DECISIONS {
            st.stalled = true;
            if let Some(c) = canon.as_mut() {
                c.sess.exception(trace::ExceptionClass::Stall, "turn or decision cap");
            }
            break;
        }
        // A declaration of attackers taken back again and again (its cost to attack unpaid, CR 508.1, 733) ends the game
        // as excluded: the engine re-runs the step with every earlier declaration, so the retries cost ever more memory.
        if let RequestKind::DeclareAttackers { requirements, .. } = &request.kind
            && take_backs.over(game.state.turn.number, requirements.taken_back)
        {
            st.stalled = true;
            if let Some(c) = canon.as_mut() {
                c.sess.exception(trace::ExceptionClass::Stall, "attack take-back loop");
            }
            break;
        }
        if turn_decisions.over(game.state.turn.number) {
            st.stalled = true;
            if let Some(c) = canon.as_mut() {
                c.sess.exception(trace::ExceptionClass::Stall, "turn decision cap");
            }
            break;
        }
        if p.is_none() {
            // The dealt slots and refs are read at the first request, as the fixed policy always has.
            let mut pol = Policy::dealt(&game);
            if let Some(sc) = script.take() {
                if !matches!(request.kind, RequestKind::ChooseStartingPlayer { .. }) {
                    return Err(format!("start game {}: the first request is not who goes first (ASSUMPTION A2)", sc.deal.game));
                }
                for (seat, names) in seated.iter().enumerate() {
                    let s = PlayerId(seat as u8);
                    let lib = game.state.library_cards(s).count();
                    if lib != names.len() || !game.state.zone(Zone::hand(s)).is_empty() {
                        return Err(format!("start game {}: seat {seat} holds {lib} library cards before the draw, the line deals {}", sc.deal.game, names.len()));
                    }
                }
                hands = Some(sc.deal);
                pol.first = Some(sc.deal.first);
                if let Some(name) = sc.policy {
                    canon = Some(canon_glue::Canon::new(&game, sc.deal, name, sc.verbose));
                }
            }
            p = Some(pol);
        }
        if let Some(d) = hands
            && !matches!(request.kind, RequestKind::ChooseStartingPlayer { .. })
        {
            hands = None;
            for (seat, s) in d.seats.iter().enumerate() {
                let held = game.state.zone(Zone::hand(PlayerId(seat as u8))).len();
                if held != s.hand_len {
                    return Err(format!("start game {}: seat {seat} holds {held} cards, the start line deals {}", d.game, s.hand_len));
                }
            }
            // The game's start is a sync point, as gaussian's first `S` (`XENGINE_TRACE_CHARS`, #5174; the verbose `P`, #6039).
            if let Some(c) = canon.as_mut() {
                c.sync_state(&game, game.state.turn.active.0);
            }
        }
        if let (Some((o, targets)), Some(c)) = (ops.as_mut(), canon.as_ref())
            && matches!(request.kind, RequestKind::Priority { .. })
        {
            while targets.first().is_some_and(|&t| c.sess.k >= t) {
                targets.remove(0);
                o.run(&mut game)?;
            }
            request = game.pending().cloned().ok_or("ops: the request is gone")?;
        }
        let policy = p.as_mut().expect("policy set above");
        let answer = match canon.as_mut() {
            Some(c) => c.answer(&game, policy, &request, &mut st),
            None => decide(&game, policy, &request, &mut st),
        };
        let shuffled = canon.as_mut().map(|c| (game.log.len(), c.libraries(&game), c.hands(&game)));
        let answered = xe_engine_step(|| game.answer(request.id, request.player, answer));
        if let (Ok(_), Some(c), Some((from, before, hands))) = (&answered, canon.as_mut(), shuffled) {
            c.observe_discards(&game, &hands);
            c.observe_shuffles(&game, from, &before);
            c.observe_flips(&game, from);
        }
        if let Err(Rejected(why)) = answered {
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
    let n = canon.as_ref().map_or(0, |c| c.sess.k);
    let trace = canon.map(|c| c.sess.finish(st.winner as i8, st.turns));
    Ok(Played { st, trace, canon: n })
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
                    match refusal(&name) {
                        Some(why) => println!("{stem}\t{name}\t{why}"),
                        None => eprintln!("{}", cost_line(&name)),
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
    let mut deals = a.start.as_deref().map(|p| canon_glue::read_start(p, a.games)).transpose()?;
    if let (Some(d), Some(p)) = (deals.as_mut(), a.only.as_deref()) {
        let all = std::mem::take(d);
        for g in xe_files::read_only(p)? {
            d.push(all.iter().find(|x| x.game == g).cloned().ok_or(format!("--only: no start line for game {g}"))?);
        }
    }
    let mut ops = a.ops.as_deref().map(|s| Ops::parse(s, a.ops_reps)).transpose()?;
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
    let (t0, c0) = (Instant::now(), cpu_ns());
    for g in 0..games {
        let (played, seed) = match &deals {
            Some(d) => {
                let deal = &d[g as usize];
                let seated = canon_glue::seat_start(deal, &lists)?;
                let script = || Some(Scripted { deal, policy: a.policy, verbose: a.trace_verbose });
                let at = match ops.as_mut() {
                    // A first, unmeasured play counts the game's canonical decisions for the ops' stops.
                    Some(o) => Some((o.targets(play(seated.clone(), deal.seed, script(), None)?.canon), o)),
                    None => None,
                };
                (play(seated, deal.seed, script(), at.map(|(t, o)| (o, t)))?, deal.seed)
            }
            None => {
                let seed = seeds[(g % seeds.len() as u64) as usize];
                let seated = if g % 2 == 1 { vec![decks[1].clone(), decks[0].clone()] } else { vec![decks[0].clone(), decks[1].clone()] };
                (play(seated, seed, None, None)?, seed)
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
    let cpu = c0.zip(cpu_ns()).map_or(String::new(), |(a, b)| format!(",\"cpu_s\":{:.9}", b.saturating_sub(a) as f64 / 1e9));
    if let Some(p) = &a.digest {
        std::fs::write(p, digest).map_err(|e| format!("{}: {e}", p.display()))?;
    }
    if let Some(p) = &a.trace {
        std::fs::write(p, trace).map_err(|e| format!("{}: {e}", p.display()))?;
    }
    let mut hash = if a.policy.is_some() { format!(",\"trace_hash\":\"{trace_hash:016x}\"") } else { String::new() };
    if let Some(o) = &ops {
        hash += &o.json();
    }
    println!(
        "{{\"engine\":\"third-party\",\"games\":{games},\"turns\":{turns},\"decisions\":{decisions},\"secs\":{secs:.9}{cpu},\"stalls\":{stalls},\"lands\":{lands},\"casts\":{casts},\"attackers\":{attackers}{hash}}}"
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
