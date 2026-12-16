//! CLI argument parsing for `pair`.

use std::path::PathBuf;

use gx_prog::format::FormatId;

use super::game::N;
use super::pool::{DeckSchedule, DeckSplit};
use super::{Args, arm, seq, train};

const USAGE: &str = "\
usage: pair --candidate NAME --field NAME --seeds A..B --commit SHA
            [--cap N] [--out PATH] [--lists DIR [--decks A,B,C,D]] [--standins true] [SETTINGS]
       pair --seats W,X,Y,Z --seeds A..B --commit SHA
            [--cap N] [--out PATH] [--lists DIR [--decks A,B,C,D]] [--standins true] [SETTINGS]
       pair --self-check NAME --seeds A..B --commit SHA
            [--cap N] [--out PATH] [--lists DIR [--decks A,B,C,D]]
       each form also takes [--defaults K=V;...] [--report qgap|reuse]

  --candidate NAME  the arm the scores are about
  --field NAME      the arm in the other three seats
  --seats W,X,Y,Z   four arms, every one at every seat of each seed's deal (four
                    rotations), each scored as a candidate; four identical arms
                    rotate decks across seats per seed and rotation (self-play)
  --seats-self-check with --seats X,X,X,X: skip deck rotation and check the
                    pairing as --self-check does
  --batch FILE      many jobs in one process: one job per line of FILE (`-`: standard
                    input), each line what a command line above says for one job
                    (`#` starts a comment line); the card data is loaded once for
                    them all. Alone on the command line, with an optional --jobs N:
                    the games at once for the whole process, so the last games of one
                    job and the first of the next share the cores, and the cap of a
                    line with no --jobs of its own (a line's own --jobs stays a cap
                    for its job). A job that fails ends its own document with the
                    error; the others still run, and the exit status is 1 if any
                    failed. The search cost row, --cpu-limit and --report qgap count
                    the process, and are left out of a batch
  --seeds A..B      the seed range, both ends included
  --commit SHA      the commit measured; the harness runs no git
  --cap N           decisions after which a game counts as capped (20000)
  --turns N         turn after which a game counts as capped (default: none)
  --count-allocs    count the engine's allocations in every apply (the summary's
                    `allocs`; the apply of a search seat's own worlds is not armed)
  --summary         last, one JSON line: games, ended, deccap, turncap, stalled
                    (capacity stall, error or halt), engine_errors (error or
                    halt: listed with list, seed and rotation, and the exit
                    status is 1), capacity_stalled (games with a capacity
                    stall, D6 and D9), allocs and max_turn_choices (the most real
                    choices one turn of any game had, CR 733.3). Counts the process: not in a batch
  --rotations N     rotations per seed, 1..=S (default S, the game's seats)
  --game-seats S    seats in the game, 2..=4 (default 4): the first S fixed decks,
                    or S stems of --decks; S rotations; nulls 1/S and (S+1)/2
  --format FORMAT   commander (default) or pauper (2-seat BO1; requires --game-seats 2)
  --live SECS       write <out>.live.json every SECS seconds while running (5; 0 = off)
  --cpu-limit SECS  warn, with the command that replays it, for a legal listing or an
                    apply that took more than SECS of the playing thread's CPU time
                    (Linux; off by default; no game is ended). The summary always
                    reports each game's dearest listing and apply: the greatest and
                    the 99.9th percentile, CPU time of this machine
  --out PATH        the result file (target/pair/<candidate>-vs-<field>-<A>-<B>.json,
                    with --seats target/pair/seats-<W>-<X>-<Y>-<Z>-<A>-<B>.json)
  --lists DIR       four `.ids.tsv` deck lists, instead of the fixed decks
  --decks A,B,C,D   with --lists: the four stems to play, in seat order (a DIR
                    of more than four lists needs it)
  --deck-pool DIR   pool of deck lists (*.ids.tsv, *.tsv, or *.txt) sampled into
                    2- or 4-deck pods per seed (mutually exclusive with --lists,
                    --decks, --record)
  --deck-schedule S with --deck-pool: `random` or `round-robin` (default `round-robin`)
  --deck-split S    with --deck-pool: `all`, `train`, or `eval` (default `all`)
  --deck-holdout F  with --deck-pool: eval split fraction in 0..1 (default 0.15)
  --seeds-per-pod N with --deck-pool: consecutive seeds sharing one pod (default 1)
  --standins true   with --lists or --deck-pool: stand in for cards that do not compile
  --self-check NAME run NAME against itself and check the pairing
  --defaults K=V;.. keys every search arm reads before its own [K=V;...] block
                    (runs/README.md, \"Search seat roles and layers\")
  --report qgap     after the cost row, each tree arm's root Q-gap (best minus
                    chosen), chosen visit share and Q span (report only)
  --report reuse    after the cost row, per tree arm, the share of a search's budget
                    its last tree kept under the line played (report only)
  --record DIR      every game as a gxgame/1 frame in DIR/<result stem>.gxgame
                    (a path under target/; off by default)
  --train-record DIR the first-listed arm's searched decisions as a zstd-compressed
                    gxtrain/1 file in DIR/<result stem>.gxtrain.zst (under target/; off by default)
  --train-encoder NAME  the seat encoder those samples read (rows/2)
  --train-all-seats     with --train-record: record searched decisions from every
                        seat, not only the first-listed arm
  --train-all-views     with --train-record: record each sampled position once per
                        live seat's view (non-acting views carry 0 options)
  --train-capped-no-winner with --train-record: record capped games with an
                        explicit no-winner outcome (all seat shares 0)
  --train-pol-min-sims N with --train-record: gate root policy targets (cands)
                        on searches with at least N simulations (default 0: off);
                        faster searches still record state and value targets
  --train-record-leaves N with --train-record: record N mid-game leaf positions
                        per seat per game (uniform over the game, seeded; default 0)
  --train-samples-per-seat K with --train-record: cap root samples at K per seat
                        per game (uniform over the game, seeded; default: uncapped)

SETTINGS of the sequential read (report only; with --seats each arm's, the run
stopping once every arm has a verdict), each as its flag or as its key in the
[rule] table of --rule FILE, never both (docs/eval/README.md, \"The rule table\"):
  --rule FILE             read the keys of FILE's [rule] table
  --rule-read NAME        and [rule.NAME]'s over them
";

/// The usage text: the flags, then every setting's.
pub(super) fn usage() -> String {
    format!("{USAGE}{}", seq::rule::usage())
}

/// `A..B` or `A..=B`, both ends included.
pub(super) fn parse_seeds(text: &str) -> Result<(u64, u64), String> {
    let (a, b) = text
        .split_once("..")
        .ok_or_else(|| format!("--seeds {text}: expected A..B"))?;
    let b = b.strip_prefix('=').unwrap_or(b);
    let a: u64 = a
        .trim()
        .parse()
        .map_err(|_| format!("--seeds {text}: {a:?} is not a seed"))?;
    let b: u64 = b
        .trim()
        .parse()
        .map_err(|_| format!("--seeds {text}: {b:?} is not a seed"))?;
    if b < a {
        return Err(format!("--seeds {text}: B is before A"));
    }
    Ok((a, b))
}

/// `W,X,Y,Z`: four arm names, one per seat, none empty. Commas inside `[...]`
/// arm options (e.g. `signals=life,hand,...`) do not split arms.
pub(super) fn parse_seats(text: &str) -> Result<Vec<String>, String> {
    let mut names = Vec::new();
    let mut depth = 0usize;
    let mut start = 0usize;
    for (i, ch) in text.char_indices() {
        match ch {
            '[' => depth += 1,
            ']' => {
                depth = depth
                    .checked_sub(1)
                    .ok_or_else(|| format!("--seats {text}: unmatched `]`"))?;
            }
            ',' if depth == 0 => {
                names.push(text[start..i].trim().to_owned());
                start = i + 1;
            }
            _ => {}
        }
    }
    if depth != 0 {
        return Err(format!("--seats {text}: unclosed `[`"));
    }
    names.push(text[start..].trim().to_owned());
    if names.iter().any(String::is_empty) {
        return Err(format!("--seats {text}: an empty arm name"));
    }
    if !(2..=N).contains(&names.len()) {
        return Err(format!("--seats {text}: 2 to {N} arm names, one per seat"));
    }
    Ok(names)
}

type ResolvedArms = (String, String, Option<String>, Option<Vec<String>>);

fn resolve_arms(
    candidate: Option<String>,
    field: Option<String>,
    self_check: Option<String>,
    seats: Option<Vec<String>>,
    defaults: Option<&str>,
) -> Result<ResolvedArms, String> {
    let keyed = |n: String| arm::keyed(&n, defaults);
    let (candidate, field) = (candidate.map(keyed), field.map(keyed));
    let (self_check, seats) = (
        self_check.map(keyed),
        seats.map(|s| s.into_iter().map(keyed).collect()),
    );
    if seats.is_some() && (candidate.is_some() || field.is_some() || self_check.is_some()) {
        return Err("--seats names every seat; no --candidate, --field or --self-check".to_owned());
    }
    if self_check.is_some() && (candidate.is_some() || field.is_some()) {
        return Err(
            "--self-check seats its arm in every seat; no --candidate or --field".to_owned(),
        );
    }
    let (candidate, field) = match (&self_check, &seats) {
        (Some(name), _) => (name.clone(), name.clone()),
        (None, Some(_)) => (String::new(), String::new()),
        (None, None) => (
            candidate.ok_or_else(|| format!("--candidate NAME is required\n{}", usage()))?,
            field.ok_or_else(|| format!("--field NAME is required\n{}", usage()))?,
        ),
    };
    Ok((candidate, field, self_check, seats))
}

struct RawFlags {
    candidate: Option<String>,
    field: Option<String>,
    seeds: Option<(u64, u64)>,
    cap: u64,
    turns: Option<u32>,
    count_allocs: bool,
    summary: bool,
    out: Option<PathBuf>,
    commit: Option<String>,
    lists: Option<PathBuf>,
    decks: Option<Vec<String>>,
    deck_pool: Option<PathBuf>,
    deck_schedule: Option<DeckSchedule>,
    deck_split: Option<DeckSplit>,
    deck_holdout: Option<f64>,
    seeds_per_pod: Option<u64>,
    self_check: Option<String>,
    standins: bool,
    seats: Option<Vec<String>>,
    seats_self_check: bool,
    defaults: Option<String>,
    qgap: bool,
    reuse: bool,
    record: Option<PathBuf>,
    train: Option<PathBuf>,
    encoder: Option<String>,
    train_all_seats: bool,
    train_all_views: bool,
    train_capped_no_winner: bool,
    train_pol_min_sims: Option<u32>,
    train_record_leaves: Option<u32>,
    train_samples_per_seat: Option<u32>,
    jobs: usize,
    live: Option<u64>,
    cpu_limit: Option<f64>,
    rotations: Option<usize>,
    game_seats: usize,
    format: FormatId,
    settings: seq::rule::Given,
}

impl Default for RawFlags {
    fn default() -> Self {
        Self {
            candidate: None,
            field: None,
            seeds: None,
            cap: 20_000,
            turns: None,
            count_allocs: false,
            summary: false,
            out: None,
            commit: None,
            lists: None,
            decks: None,
            deck_pool: None,
            deck_schedule: None,
            deck_split: None,
            deck_holdout: None,
            seeds_per_pod: None,
            self_check: None,
            standins: false,
            seats: None,
            seats_self_check: false,
            defaults: None,
            qgap: false,
            reuse: false,
            record: None,
            train: None,
            encoder: None,
            train_all_seats: false,
            train_all_views: false,
            train_capped_no_winner: false,
            train_pol_min_sims: None,
            train_record_leaves: None,
            train_samples_per_seat: None,
            jobs: 1,
            live: None,
            cpu_limit: None,
            rotations: None,
            game_seats: N,
            format: FormatId::Commander,
            settings: seq::rule::Given::default(),
        }
    }
}

/// `--live`'s seconds.
fn parse_secs(value: &str) -> Result<u64, String> {
    (value.parse::<u64>()).map_err(|_| format!("--live {value}: seconds (0 = off) expected"))
}

/// `--cpu-limit`'s seconds.
fn parse_cpu_limit(value: &str) -> Result<f64, String> {
    let secs = value.parse::<f64>().ok();
    secs.filter(|s| s.is_finite() && *s > 0.0)
        .ok_or_else(|| format!("--cpu-limit {value}: CPU seconds > 0 expected"))
}

/// `--turns`'s turn.
fn parse_turns(value: &str) -> Result<u32, String> {
    let turn = value.parse::<u32>().ok();
    turn.filter(|&n| n >= 1)
        .ok_or_else(|| format!("--turns {value}: integer >= 1 expected"))
}

fn parse_pool_flag(flag: &str, value: &str, raw: &mut RawFlags) -> Result<bool, String> {
    match flag {
        "--deck-pool" => raw.deck_pool = Some(PathBuf::from(value)),
        "--deck-schedule" => {
            raw.deck_schedule = Some(DeckSchedule::parse(value).ok_or_else(|| {
                format!("--deck-schedule {value}: expected random or round-robin")
            })?);
        }
        "--deck-split" => {
            raw.deck_split = Some(
                DeckSplit::parse(value)
                    .ok_or_else(|| format!("--deck-split {value}: expected all, train or eval"))?,
            );
        }
        "--deck-holdout" => {
            let f = value
                .parse::<f64>()
                .ok()
                .filter(|f| f.is_finite() && (0.0..1.0).contains(f))
                .ok_or_else(|| format!("--deck-holdout {value}: float in 0.0..1.0 expected"))?;
            raw.deck_holdout = Some(f);
        }
        "--seeds-per-pod" => {
            let n = value
                .parse::<u64>()
                .ok()
                .filter(|&n| n >= 1)
                .ok_or_else(|| format!("--seeds-per-pod {value}: positive integer expected"))?;
            raw.seeds_per_pod = Some(n);
        }
        "--format" => {
            raw.format = match value {
                "commander" => FormatId::Commander,
                "pauper" => FormatId::Pauper,
                _ => return Err(format!("--format {value}: commander or pauper expected")),
            };
        }
        _ => return Ok(false),
    }
    Ok(true)
}

fn validate_pool_flags(raw: &RawFlags) -> Result<(), String> {
    if raw.format == FormatId::Pauper {
        if raw.game_seats != 2 {
            return Err(format!(
                "--format pauper requires --game-seats 2 (got {})",
                raw.game_seats
            ));
        }
        if raw.lists.is_none() && raw.deck_pool.is_none() {
            return Err("--format pauper requires --lists DIR or --deck-pool DIR".to_owned());
        }
    }
    if raw.deck_pool.is_some() {
        if raw.lists.is_some() {
            return Err("--deck-pool cannot be combined with --lists".to_owned());
        }
        if raw.decks.is_some() {
            return Err("--deck-pool cannot be combined with --decks".to_owned());
        }
        if raw.record.is_some() {
            return Err("--deck-pool cannot be combined with --record".to_owned());
        }
        if raw.game_seats != 2 && raw.game_seats != N {
            return Err(format!(
                "--deck-pool requires 2 or {N} seats (--game-seats 2 or --game-seats {N})"
            ));
        }
    } else if raw.deck_schedule.is_some()
        || raw.deck_split.is_some()
        || raw.deck_holdout.is_some()
        || raw.seeds_per_pod.is_some()
    {
        return Err(
            "--deck-schedule, --deck-split, --deck-holdout and --seeds-per-pod require --deck-pool"
                .to_owned(),
        );
    }
    Ok(())
}

fn parse_value(flag: &str, value: &String, raw: &mut RawFlags) -> Result<(), String> {
    if parse_pool_flag(flag, value, raw)? {
        return Ok(());
    }
    parse_flag_value(flag, value, raw)
}

fn parse_flag_value(flag: &str, value: &String, raw: &mut RawFlags) -> Result<(), String> {
    match flag {
        "--candidate" => raw.candidate = Some(value.clone()),
        "--field" => raw.field = Some(value.clone()),
        "--seeds" => raw.seeds = Some(parse_seeds(value)?),
        "--commit" => raw.commit = Some(value.clone()),
        "--cap" => {
            raw.cap = value
                .parse()
                .map_err(|_| format!("--cap {value}: not a count"))?
        }
        "--turns" => raw.turns = Some(parse_turns(value)?),
        "--live" => raw.live = Some(parse_secs(value)?),
        "--cpu-limit" => raw.cpu_limit = Some(parse_cpu_limit(value)?),
        "--jobs" => {
            raw.jobs = value
                .parse::<usize>()
                .ok()
                .filter(|&n| n >= 1)
                .ok_or_else(|| format!("--jobs {value}: positive integer expected"))?
        }
        "--rotations" => {
            raw.rotations = Some(
                value
                    .parse::<usize>()
                    .ok()
                    .filter(|&n| (1..=N).contains(&n))
                    .ok_or_else(|| format!("--rotations {value}: integer in 1..={N} expected"))?,
            )
        }
        "--game-seats" => {
            raw.game_seats = value
                .parse::<usize>()
                .ok()
                .filter(|&n| (2..=N).contains(&n))
                .ok_or_else(|| format!("--game-seats {value}: integer in 2..={N} expected"))?
        }
        "--out" => raw.out = Some(PathBuf::from(value)),
        "--defaults" => raw.defaults = Some(value.clone()),
        "--lists" => raw.lists = Some(PathBuf::from(value)),
        "--decks" => raw.decks = Some(super::game::parse_decks(value)?),
        "--record" => raw.record = Some(PathBuf::from(value)),
        "--train-record" => raw.train = Some(PathBuf::from(value)),
        "--train-encoder" => raw.encoder = Some(value.clone()),
        "--train-pol-min-sims" => {
            raw.train_pol_min_sims = Some(
                value
                    .parse::<u32>()
                    .map_err(|_| format!("--train-pol-min-sims {value}: integer >= 0 expected"))?,
            );
        }
        "--train-record-leaves" => {
            raw.train_record_leaves =
                Some(value.parse::<u32>().map_err(|_| {
                    format!("--train-record-leaves {value}: integer >= 0 expected")
                })?);
        }
        "--train-samples-per-seat" => {
            raw.train_samples_per_seat =
                Some(value.parse::<u32>().map_err(|_| {
                    format!("--train-samples-per-seat {value}: integer >= 0 expected")
                })?);
        }
        "--self-check" => raw.self_check = Some(value.clone()),
        "--seats" => raw.seats = Some(parse_seats(value)?),
        "--report" => match value.as_str() {
            "qgap" => raw.qgap = true,
            "reuse" => raw.reuse = true,
            _ => return Err(format!("--report {value}: qgap or reuse expected")),
        },
        "--standins" => {
            raw.standins = match value.as_str() {
                "true" => true,
                "false" => false,
                _ => return Err(format!("--standins {value}: true or false")),
            }
        }
        other if raw.settings.take(other, value)? => {}
        other => return Err(format!("{other}: not an option\n{}", usage())),
    }
    Ok(())
}

fn validate_raw(raw: &RawFlags, self_check: bool, seats: Option<&[String]>) -> Result<(), String> {
    validate_pool_flags(raw)?;
    if raw.decks.is_some() && raw.lists.is_none() {
        return Err("--decks names four lists of --lists DIR".to_owned());
    }
    if raw.train.is_none() {
        if raw.encoder.is_some() {
            return Err("--train-encoder names the encoder of --train-record DIR".to_owned());
        }
        for (set, flag) in [
            (raw.train_all_seats, "--train-all-seats"),
            (raw.train_all_views, "--train-all-views"),
            (raw.train_capped_no_winner, "--train-capped-no-winner"),
            (raw.train_pol_min_sims.is_some(), "--train-pol-min-sims"),
            (raw.train_record_leaves.is_some(), "--train-record-leaves"),
            (
                raw.train_samples_per_seat.is_some(),
                "--train-samples-per-seat",
            ),
        ] {
            if set {
                return Err(format!("{flag} requires --train-record DIR"));
            }
        }
    }
    let rotations = raw.rotations.unwrap_or(raw.game_seats);
    let gs = raw.game_seats;
    if rotations > gs {
        return Err(format!(
            "--rotations {rotations}: at most --game-seats {gs}"
        ));
    }
    if self_check && rotations != gs {
        return Err(format!(
            "--self-check requires all {gs} rotations (cannot combine with --rotations {rotations})"
        ));
    }
    if let Some(s) = seats
        && s.len() != gs
    {
        return Err(format!(
            "--seats names {} arms; --game-seats is {gs}",
            s.len()
        ));
    }
    if let Some(d) = &raw.decks
        && d.len() != gs
    {
        return Err(format!(
            "--decks names {} lists; --game-seats is {gs}",
            d.len()
        ));
    }
    if raw.seats_self_check {
        match seats {
            None => return Err("--seats-self-check requires --seats W,X,Y,Z".to_owned()),
            Some(s) if !s.iter().all(|n| *n == s[0]) => {
                return Err("--seats-self-check requires four identical arms".to_owned());
            }
            Some(_) => {}
        }
        if rotations != gs {
            return Err(format!(
                "--seats-self-check requires all {gs} rotations (cannot combine with --rotations {rotations})"
            ));
        }
    }
    Ok(())
}

/// The switch `flag` turns on, for a flag that takes no value.
fn toggle<'a>(raw: &'a mut RawFlags, flag: &str) -> Option<&'a mut bool> {
    Some(match flag {
        "--train-all-seats" => &mut raw.train_all_seats,
        "--train-all-views" => &mut raw.train_all_views,
        "--train-capped-no-winner" => &mut raw.train_capped_no_winner,
        "--count-allocs" => &mut raw.count_allocs,
        "--summary" => &mut raw.summary,
        "--seats-self-check" => &mut raw.seats_self_check,
        _ => return None,
    })
}

/// The arguments. `--self-check` reads no sequence: the null is its only verdict.
pub(super) fn parse(args: &[String]) -> Result<Args, String> {
    let mut raw = RawFlags::default();
    let mut i = 0;
    while i < args.len() {
        let flag = args[i].as_str();
        if let Some(on) = toggle(&mut raw, flag) {
            *on = true;
            i += 1;
            continue;
        }
        let value = args
            .get(i + 1)
            .ok_or_else(|| format!("{flag}: a value follows"))?;
        parse_value(flag, value, &mut raw)?;
        i += 2;
    }
    let commit = raw
        .commit
        .take()
        .ok_or_else(|| format!("--commit SHA is required\n{}", usage()))?;
    let seeds = raw
        .seeds
        .ok_or_else(|| format!("--seeds A..B is required\n{}", usage()))?;
    let read = core::mem::take(&mut raw.settings).read(seeds.1 - seeds.0 + 1)?;
    let (candidate, field, self_check, seats) = resolve_arms(
        raw.candidate.take(),
        raw.field.take(),
        raw.self_check.take(),
        raw.seats.take(),
        raw.defaults.as_deref(),
    )?;
    validate_raw(&raw, self_check.is_some(), seats.as_deref())?;
    let checking = self_check.is_some();
    Ok(Args {
        candidate,
        field,
        seeds,
        cap: raw.cap,
        turns: raw.turns,
        count_allocs: raw.count_allocs,
        summary: raw.summary,
        out: raw.out,
        commit,
        lists: raw.lists,
        decks: raw.decks,
        deck_pool: raw.deck_pool,
        deck_schedule: raw.deck_schedule.unwrap_or(DeckSchedule::RoundRobin),
        deck_split: raw.deck_split.unwrap_or(DeckSplit::All),
        deck_holdout: raw.deck_holdout.unwrap_or(0.15),
        seeds_per_pod: raw.seeds_per_pod.unwrap_or(1),
        self_check,
        standins: raw.standins,
        seq: if checking { None } else { read.delta },
        bounds: if checking {
            seq::Bounds::today(1)
        } else {
            read.bounds
        },
        rule: read.source,
        seats,
        seats_self_check: raw.seats_self_check,
        qgap: raw.qgap,
        reuse: raw.reuse,
        record: raw.record,
        train: raw.train,
        encoder: raw.encoder.unwrap_or_else(|| train::ENCODER.to_owned()),
        train_all_seats: raw.train_all_seats,
        train_all_views: raw.train_all_views,
        train_capped_no_winner: raw.train_capped_no_winner,
        train_pol_min_sims: raw.train_pol_min_sims.unwrap_or(0),
        train_record_leaves: raw.train_record_leaves.unwrap_or(0),
        train_samples_per_seat: raw.train_samples_per_seat,
        jobs: raw.jobs,
        cpu_limit: raw.cpu_limit,
        live: raw.live.unwrap_or(5),
        rotations: raw.rotations.unwrap_or(raw.game_seats),
        game_seats: raw.game_seats,
        format: raw.format,
    })
}
