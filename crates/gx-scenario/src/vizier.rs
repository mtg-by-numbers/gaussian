//! `gx-scenario::vizier`: the engine side of the compliance-corpus adapter
//! ([docs/compliance.md](../../../docs/compliance.md); module map in
//! [00-overview](../../../docs/hld/00-overview.md#module-map)).
//!
//! A case read by `gx_oracle::vizier::case` becomes an all-`oracle` scenario
//! set up on [`CoreEngine`]; its actions are answered as scenario actions and
//! driven on to the points the isolated profile names ("Driving" in the
//! doc); the game read once at the end becomes the observation. A fact the
//! engine cannot state is an `unsupported` refusal under a counted kind,
//! never a guessed value.

mod alias;
mod answers;
mod assign;
mod cancels;
mod cast;
mod choice;
mod combat;
mod division;
mod drive;
mod ending;
mod exert;
mod forms;
mod held;
mod left;
mod legs;
mod library;
mod meld;
mod modes;
mod moot;
mod named;
mod observe;
mod ordinals;
mod pay_pick;
mod payment;
mod random_order;
mod reserve;
mod settle;
mod skew;
mod sole;
mod source;
mod special;
mod splice;
mod triggers;
mod turns;
mod types;
mod unasked;
mod units;
mod unscripted;

pub use types::creature_types;

use crate::dsl::{self, Action, Arg, Seat, Verb};
use crate::run::engine::{CombatDivision, ForcedAssign, GameRead, NOT_IN_RELEASE, OUTSIDE_POOL};
use crate::run::{CoreEngine, Engine, Refusal as RunRefusal};
use gx_oracle::vizier::case::{self, Act, Case, Target, Zone};
use gx_oracle::vizier::{Code, Refusal};
use std::collections::BTreeMap;
use std::fmt::Write;

/// The case gives the engine something it never asked for, so a refusal here
/// would be the adapter's own and a pass would prove nothing.
fn never_asked(what: &str) -> Refusal {
    Refusal::unsupported("action:choice-never-asked", what)
}

/// The `capabilities` line: the corpus pin's release names
/// ([`gx_oracle::vizier::CORPUS_RULES`],
/// [`gx_oracle::vizier::CORPUS_ORACLE`]) unless
/// `GX_VIZIER_RULES` or `GX_VIZIER_ORACLE` overrides them.
pub fn capabilities() -> String {
    let env = |k: &str, d: &str| std::env::var(k).unwrap_or_else(|_| d.into());
    gx_oracle::vizier::capabilities(
        &rules(),
        &env("GX_VIZIER_ORACLE", gx_oracle::vizier::CORPUS_ORACLE),
    )
}

/// The rules release the adapter advertises: `GX_VIZIER_RULES`, else the
/// corpus pin.
fn rules() -> String {
    std::env::var("GX_VIZIER_RULES").unwrap_or_else(|_| gx_oracle::vizier::CORPUS_RULES.into())
}

/// Runs one case: its observation text, or why there is none.
pub fn run(src: &str) -> Result<String, Refusal> {
    let case = case::read(src)?;
    let (ran, probes) = run_seeded(&case, 0)?;
    let drew = probes != 0;
    // The corpus draws with `sha256_case_id_v1`, which the adapter cannot
    // reproduce, so an answer that another seed changes is a result the corpus
    // did not mean: counted unsupported, never a mismatch.
    let judged = !matches!(&ran, Err(e) if e.code != Code::Illegal);
    if drew && ran.is_ok() && random_order::pinned(&case.id) {
        return Err(Refusal::unsupported(
            "rng:library-order",
            "the case states an order of a library its game randomised",
        ));
    }
    if drew && judged {
        for salt in 1..=probes {
            let same = match (&ran, run_seeded(&case, salt)) {
                (Ok(obs), Ok((Ok(o), _))) => random_order::canon(&o) == random_order::canon(obs),
                (Err(_), Ok((Err(e), _))) => e.code == Code::Illegal,
                _ => false,
            };
            if !same {
                return Err(Refusal::unsupported(
                    "rng:sha256-case-id",
                    "the answer depends on a random draw the corpus's generator decides",
                ));
            }
        }
    }
    ran.map_err(spent_unasked)
}

/// Which mana paid is compared after the engine paid by itself: the engine was
/// never given the choice the case makes (CR 601.2g).
fn spent_unasked(e: Refusal) -> Refusal {
    let text = e.diagnostic();
    let compared = text.contains("unchosen floating mana") || text.contains("excess chosen mana");
    if e.code == Code::Illegal && compared {
        never_asked("which mana pays, compared after the engine paid")
    } else {
        e
    }
}

/// Extra seeds a case that drew at random is re-run under.
const RNG_PROBES: u64 = 3;

/// The same for a case that calls a coin (CR 705.2): it is sure to hang on a draw
/// with two results, which come out alike four times in one of eight.
const COIN_PROBES: u64 = 16;

/// One run of a case under the seed `salt` selects: its observation or why
/// there is none, and the seeds to run it under again: none unless the engine's
/// own generator answered a draw with several results.
fn run_seeded(case: &Case, salt: u64) -> Result<(Result<String, Refusal>, u64), Refusal> {
    let mut d = Driver::new(case, salt)?;
    let ran = match drive_case(&mut d, case) {
        Err(e) if e.code == Code::Illegal => Err(d.classify_skew(e)),
        Err(e) => Err(e),
        Ok(()) => d.observe(),
    };
    if salt == 0 && crate::run::engine::acted::file().is_some() {
        let ids = def_ids(case);
        let end = if ran.is_ok() { "legal" } else { "other" };
        crate::run::engine::acted::write(&case.id, end, &ids, &d.eng.acted(ids.len()));
    }
    let probes = match d.eng.fallback_draws() {
        (0, 0) => 0,
        _ if d.auto_choice.offers.coin_called => COIN_PROBES,
        _ => RNG_PROBES,
    };
    Ok((ran, probes))
}

fn drive_case(d: &mut Driver<'_>, case: &Case) -> Result<(), Refusal> {
    for (i, a) in case.actions.iter().enumerate() {
        if *a == Act::AssertReplay {
            d.assert_replay(i)?;
        } else {
            d.act(i, a).map_err(|e| skew::early(case, i, e))?;
        }
    }
    d.refuse_unnamed()?;
    d.settle_end()?;
    d.answer_unscripted()?;
    d.refuse_unscripted_rule_choice()?;
    d.settle_owed()
}

impl Driver<'_> {
    /// A case whose last action still asks for the colour of its mana or for its X
    /// names no game (CR 106.1b, 107.3a).
    fn refuse_unnamed(&mut self) -> Result<(), Refusal> {
        let Some(p) = self.pending_choice()? else {
            return Ok(());
        };
        let colours = |w: &&str| gx_oracle::vizier::case::COLOURS.contains(w);
        if p.options == Some(crate::run::engine::Options::OneOf)
            && !p.words.is_empty()
            && p.words.iter().all(colours)
        {
            return Err(Refusal::illegal("the mana needs a colour named"));
        }
        if p.topic == "announce" {
            return Err(Refusal::illegal("an announced number is not named"));
        }
        Ok(())
    }
}

/// Runs one case for a transport: the result code and the bytes to send.
pub fn answer(src: &[u8]) -> (Code, Vec<u8>) {
    let r = std::str::from_utf8(src)
        .map_err(|_| Refusal::invalid("a case that is not UTF-8"))
        .and_then(|s| {
            std::panic::catch_unwind(|| run(s))
                .unwrap_or_else(|_| Err(Refusal::fault("the engine panicked")))
        });
    match r {
        Ok(o) => (Code::Legal, o.into_bytes()),
        Err(e) => (e.code, e.diagnostic().into_bytes()),
    }
}

/// The scenario step word of a profile phase and step.
const STEPS: [(&str, &str, &str); 12] = [
    ("beginning", "untap", "untap"),
    ("beginning", "upkeep", "upkeep"),
    ("beginning", "draw", "draw"),
    ("precombat_main", "none", "main1"),
    ("combat", "beginning_of_combat", "begin-combat"),
    ("combat", "declare_attackers", "attackers"),
    ("combat", "declare_blockers", "blockers"),
    ("combat", "combat_damage", "damage"),
    ("combat", "end_of_combat", "end-combat"),
    ("postcombat_main", "none", "main2"),
    ("ending", "end", "end"),
    ("ending", "cleanup", "cleanup"),
];

fn seat(p: usize) -> Seat {
    Seat(p as u8)
}

/// The Oracle id of the card a word names (CR 201.4), quoted or, where the name is one word, plain; `None` for
/// an unknown card.
fn named_id(word: &str) -> Option<&'static str> {
    crate::run::engine::id_of_name(word.strip_prefix('"').unwrap_or(word))
}

/// The Oracle ids of a case's cards and of those its answers name, in the order of its `def` rows.
fn def_ids(case: &Case) -> Vec<&str> {
    let mut defs: Vec<&str> = case.cards.iter().map(|c| c.oracle.as_str()).collect();
    defs.extend(case.actions.iter().filter_map(|a| match a {
        Act::ChooseWord { word, .. } => named_id(word),
        _ => None,
    }));
    defs.sort_unstable();
    defs.dedup();
    defs
}

/// The scenario text of a case's starting state: one `def` per Oracle id,
/// a handle `@vN` per alias (aliases may hold capitals, handles may not).
fn scenario(case: &Case, handles: &BTreeMap<String, String>) -> Result<String, Refusal> {
    let defs = def_ids(case);
    let mut t = format!(
        "scenario corpus-case\ncites 100.1\nsource import \"corpus\"\nseats {}\n",
        case.labels.len()
    );
    if case.cards.iter().any(|c| c.commander) {
        t.push_str("format commander\n");
    }
    for (i, id) in defs.iter().enumerate() {
        let _ = writeln!(t, "def \"c{i}\" oracle {id}");
    }
    t.push_str("[setup]\n");
    write_players(&mut t, case);
    for c in setup_order(case) {
        let zone = match c.zone {
            Zone::Library => "library",
            Zone::Hand => "hand",
            Zone::Graveyard => "graveyard",
            Zone::Battlefield => "battlefield",
            Zone::Exile => "exile",
            Zone::Command => "command",
        };
        let def = defs.binary_search(&c.oracle.as_str()).unwrap_or(0);
        let _ = write!(
            t,
            "card {} {zone} \"c{def}\" as @{}",
            seat(c.owner),
            handles[&c.alias]
        );
        if let Some(ctl) = c.controller.filter(|&p| p != c.owner) {
            let _ = write!(t, " controller {}", seat(ctl));
        }
        for (on, w) in [
            (c.tapped, " tapped"),
            (c.sick, " sick"),
            (c.commander, " commander"),
            (c.phased_out, " phased-out"),
            (c.back_face, " back-face"),
        ] {
            if on {
                t.push_str(w);
            }
        }
        if c.damage > 0 {
            let _ = write!(t, " damage {}", c.damage);
        }
        for (k, n) in &c.counters {
            let kind = observe::counter_word(k);
            if kind.contains(char::is_whitespace) || kind.contains('"') {
                return Err(Refusal::unsupported("state:counter-kind", k.clone()));
            }
            let _ = write!(t, " counter {kind} {n}");
        }
        t.push('\n');
    }
    for (p, units) in &case.mana {
        for (c, n) in units {
            let sym = ["W", "U", "B", "R", "G"]
                .get(case::COLOURS.iter().position(|k| k == c).unwrap_or(5));
            let mut rem = *n;
            while rem > 0 {
                let chunk = rem.min(255);
                rem -= chunk;
                let _ = write!(t, "mana {} ", seat(*p));
                match sym {
                    Some(s) => (0..chunk).for_each(|_| {
                        let _ = write!(t, "{{{s}}}");
                    }),
                    None => {
                        let _ = write!(t, "{{{chunk}}}");
                    }
                }
                t.push('\n');
            }
        }
    }
    write_turn(&mut t, case)?;
    Ok(t)
}

/// The order the cards of `state` are set up in: permanents by alias, in the
/// places the case wrote permanents, and every other card where it stands (a
/// library's order is a fact). The engine's own payment takes the first of
/// several equal sources (CR 601.2g, 605.3a), and the suite's takes the first
/// by alias.
fn setup_order(case: &Case) -> Vec<&case::Card> {
    let on_field = |c: &&case::Card| c.zone == Zone::Battlefield;
    let mut field: Vec<&case::Card> = case.cards.iter().filter(on_field).collect();
    field.sort_by(|a, b| a.alias.cmp(&b.alias));
    let mut field = field.into_iter();
    let in_place = |c| {
        if on_field(&c) {
            field.next().unwrap_or(c)
        } else {
            c
        }
    };
    case.cards.iter().map(in_place).collect()
}

/// What the fixture's game begins with: its permanents have been there alike, and with nobody to act the opening hands
/// are held (CR 103.5).
fn begin(eng: &mut CoreEngine, case: &Case) -> Result<(), Refusal> {
    eng.tie_battlefield_timestamps();
    match case.opening.then(|| eng.hold_opening_hands()).flatten() {
        Some(Err(e)) => Err(Refusal::fault(format!("opening hands: {e:?}"))),
        _ => Ok(()),
    }
}

fn write_turn(t: &mut String, case: &Case) -> Result<(), Refusal> {
    // Only a game that has not begun has nobody to act (CR 103.5).
    if case.opening && (case.turn_number != 1 || case.step != "untap") {
        return Err(Refusal::unsupported("state:priority", "available"));
    }
    let step = STEPS
        .iter()
        .find(|s| s.0 == case.phase && s.1 == case.step)
        .ok_or_else(|| {
            Refusal::unsupported("state:turn-step", format!("{} {}", case.phase, case.step))
        })?;
    let _ = writeln!(
        t,
        "turn {} {} number {}",
        seat(case.active),
        step.2,
        case.turn_number
    );
    let _ = write!(t, "priority {}", seat(case.priority));
    if case.priority_passed > 0 {
        let _ = write!(t, " passed {}", case.priority_passed);
    }
    t.push('\n');
    Ok(())
}

fn write_players(t: &mut String, case: &Case) {
    for p in 0..case.labels.len() {
        let life = case
            .life
            .iter()
            .rev()
            .find(|l| l.0 == p)
            .map_or(20, |l| l.1);
        let _ = writeln!(t, "life {} {life}", seat(p));
        for (kw, rows) in [
            ("spells-cast", &case.spells_cast),
            ("lands-played", &case.lands_played),
        ] {
            if let Some(&(_, n)) = rows.iter().rev().find(|r| r.0 == p)
                && n > 0
            {
                let _ = writeln!(t, "{kw} {} {n}", seat(p));
            }
        }
    }
    for (p, kind, n) in &case.player_counters {
        let _ = writeln!(t, "{kind} {} {n}", seat(*p));
    }
}

/// One case's game and what the driver remembers about it.
struct Driver<'a> {
    case: &'a Case,
    eng: CoreEngine,
    /// Fixture alias (including secondary spell aliases) to engine handle.
    handles: BTreeMap<String, String>,
    /// Engine handle to its canonical observation alias.
    primary: BTreeMap<String, String>,
    /// Next numeric suffix for dynamically bound handles (`vN`).
    next_handle: usize,
    /// Last numeric suffix used for auto-named `$created_token_N` tokens.
    next_token: usize,
    /// The auto-named `created_token_N` handles: action handles only, never
    /// observation aliases (those number the survivors at the end).
    auto_tokens: Vec<String>,
    /// Attack declarations with at least one attacker, per seat.
    attacks: Vec<u32>,
    conceded: Vec<bool>,
    /// The players the last declared attack went at.
    defending: Vec<usize>,
    /// Whether blockers have been declared in the current combat.
    blockers_declared: bool,
    /// Bookkeeping for an in-progress manual payment sequence.
    pay: Option<payment::PayTracker>,
    /// True right after a stack resolution or combat payment rollback where
    /// `gx-core` auto-declines an unpayable cost (CR 118.12, 734.1).
    auto_declined: bool,
    /// A `begin_cast` left the engine's own payment off until the cast ends.
    begun: bool,
    /// The `payment splice` actions the begun cast took.
    spliced: Vec<usize>,
    /// The answers given before their place in the case (`named::optional_cost_said`).
    said: Vec<usize>,
    /// A `false` already read at a three-way option list: the fixture's second
    /// boolean picks between untap and decline (CR 608.2d).
    option_false: bool,
    /// The case said an offered X, and the engine paid it at once: a `payment auto` next is that.
    amount_paid: bool,
    /// The stack depth a final non-`hold` mana ability settles back to at case
    /// end (what it triggered resolves; what was held stays).
    mana_floor: Option<usize>,
    /// The colours named for a mana ability that has not made its mana yet.
    owed: Option<held::Owed>,
    /// The last cast or activation without `hold` stopped to ask another
    /// seat for a target (CR 602.2b, 115.1).
    asked_other: bool,
    /// The stack depth a settling stopped short of at a non-priority decision (a
    /// trigger's target); the choice that answers it resumes settling to it.
    resume_to: Option<usize>,
    /// How many objects the stack held as the cast or activation being driven began.
    depth: usize,
    /// Who said yes to a copy for which seat, and what the copy attacks
    /// (CR 702.116a), since the last action that is no answer.
    copies: Vec<(usize, u8, Target)>,
    /// The index of the fixture action being driven.
    at: usize,
    /// Forced single-recipient combat damage assignments snapshotted for the
    /// current combat damage step (CR 510.1b-d, 702.22j-k).
    forced_assigns: Option<assign::ForcedStep>,
    /// Assignments read before the engine asked for their attacker.
    held_assigns: Vec<assign::HeldAssign>,
    /// Unspent initial-state `mana` per seat (non-expiring across step ends).
    sticky_mana: Vec<[u32; 6]>,
    /// What each seat's mana abilities added, newest last (`source`).
    made: Vec<source::Made>,
    /// The seed variant this run draws under (0 is the case's own).
    salt: u64,
    /// Pre-resolution snapshot for auto-resolved forced discards and singleton Army amass.
    auto_choice: choice::AutoChoiceSnap,
    /// The objects the case's `choose` actions named since its last other
    /// action; a library decision that offers only them orders them.
    picked: Vec<usize>,
    /// What cards put back into a library keep between answers.
    library: library::State,
    /// The seat and the engine's ordinals of the triggers it has ordered and the
    /// engine has not asked to place yet ([`triggers`]).
    order: Option<(usize, Vec<u32>)>,
    /// What the activation under way names and the engine has not asked yet.
    held: Option<held::Held>,
    /// Set in a probe game: the colours the action under way asks, and the
    /// choices of the last one ([`held`]).
    counting: Option<(held::ColourAsks, Vec<u32>)>,
    /// A probe lets a cast pay from its own pool so the game can reach what
    /// asks next after it (CR 601.2g, 601.2h).
    pool_defer_off: bool,
}

impl<'a> Driver<'a> {
    /// The engine with the state of `case` in it.
    fn set_up(
        case: &Case,
        handles: &BTreeMap<String, String>,
        salt: u64,
    ) -> Result<CoreEngine, Refusal> {
        let text = scenario(case, handles)?;
        let sc = dsl::parse(&text).map_err(|p| Refusal::fault(format!("scenario text: {p}")))?;
        let mut eng = CoreEngine::with_rng_fallback(
            case_seed(&text) ^ salt.wrapping_mul(0x9e37_79b9_7f4a_7c15),
        );
        eng.setup(&sc).map_err(|l| match l.item {
            RunRefusal::NotImpl(m) => Refusal::unsupported("engine:not-impl", m),
            RunRefusal::Refused(m) => Refusal::unsupported(setup_refusal_kind(&m), m),
        })?;
        eng.enable_autopay();
        eng.set_auto_flex(true);
        // The newest queued extra turn is taken first, so queue the last first.
        let extra = turns::extra_turns(case.labels.len(), case.active, &case.upcoming);
        for &s in extra.iter().rev() {
            if let Some(Err(e)) = eng.queue_extra_turn(s as u8) {
                return Err(Refusal::fault(format!("extra turn: {e:?}")));
            }
        }
        if let Some(Err(e)) = eng.mark_battlefield_echo() {
            return Err(match e {
                RunRefusal::NotImpl(m) => Refusal::unsupported("engine:not-impl", m),
                RunRefusal::Refused(m) => Refusal::fault(m),
            });
        }
        seed_loyalty(&mut eng, case, handles)?;
        begin(&mut eng, case)?;
        eng.count_turns_begun();
        Ok(eng)
    }

    fn new(case: &'a Case, salt: u64) -> Result<Self, Refusal> {
        let handles = case
            .cards
            .iter()
            .enumerate()
            .map(|(i, c)| (c.alias.clone(), format!("v{i}")))
            .collect::<BTreeMap<_, _>>();
        if handles.len() != case.cards.len() {
            return Err(Refusal::invalid("an alias declared twice"));
        }
        if case.labels.len() > 8 {
            return Err(Refusal::unsupported(
                "state:players",
                "more than eight players",
            ));
        }
        let eng = Self::set_up(case, &handles, salt)?;
        let primary = handles
            .iter()
            .map(|(a, h)| (h.clone(), a.clone()))
            .collect::<BTreeMap<_, _>>();
        Ok(Self {
            case,
            eng,
            handles,
            primary,
            next_handle: case.cards.len(),
            next_token: 0,
            auto_tokens: Vec::new(),
            attacks: vec![0; case.labels.len()],
            conceded: vec![false; case.labels.len()],
            defending: Vec::new(),
            blockers_declared: false,
            pay: None,
            auto_declined: false,
            begun: false,
            spliced: Vec::new(),
            said: Vec::new(),
            option_false: false,
            amount_paid: false,
            mana_floor: None,
            owed: None,
            asked_other: false,
            depth: 0,
            resume_to: None,
            copies: Vec::new(),
            at: 0,
            forced_assigns: None,
            held_assigns: Vec::new(),
            sticky_mana: units::fixture_mana(case, case.labels.len()),
            made: vec![Vec::new(); case.labels.len()],
            salt,
            auto_choice: choice::AutoChoiceSnap::default(),
            picked: Vec::new(),
            library: library::State::default(),
            order: None,
            held: None,
            counting: None,
            pool_defer_off: false,
        })
    }

    fn read(&mut self) -> Result<GameRead, Refusal> {
        match self.eng.read() {
            Some(Ok(r)) => Ok(r),
            Some(Err(e)) => Err(Refusal::fault(format!("reading the game: {e}"))),
            None => Err(Refusal::fault("no game")),
        }
    }

    /// A replacement or state-based choice (CR 616.1, 903.9b) still open at the
    /// end of a case is one the fixture never scripted: the reference engine
    /// settles it by its own convention, so it is counted unsupported.
    fn refuse_unscripted_rule_choice(&mut self) -> Result<(), Refusal> {
        match self.eng.rule_choice_pending() {
            Some(Ok(true)) => Err(Refusal::unsupported(
                "choice:unscripted-rule",
                "a replacement or state-based choice the case does not script",
            )),
            Some(Err(RunRefusal::Refused(m))) => {
                Err(Refusal::fault(format!("reading the game: {m}")))
            }
            _ => Ok(()),
        }
    }

    fn yes_no_pending(&mut self) -> Result<bool, Refusal> {
        match self.eng.yes_no_pending() {
            Some(Ok(yes)) => Ok(yes),
            Some(Err(RunRefusal::NotImpl(m))) => Err(Refusal::unsupported("engine:not-impl", m)),
            Some(Err(RunRefusal::Refused(m))) => {
                Err(Refusal::fault(format!("reading the game: {m}")))
            }
            None => Err(Refusal::fault("no game")),
        }
    }

    fn singleton_self_cost(&mut self, by: usize, handle: &str) -> Result<bool, Refusal> {
        match self.eng.singleton_self_cost(by as u8, handle) {
            Some(Ok(yes)) => Ok(yes),
            Some(Err(RunRefusal::NotImpl(m))) => Err(Refusal::unsupported("engine:not-impl", m)),
            Some(Err(RunRefusal::Refused(m))) => {
                Err(Refusal::fault(format!("reading the game: {m}")))
            }
            None => Err(Refusal::fault("no game")),
        }
    }

    fn yes_no_accepts(&mut self, handle: &str) -> Result<bool, Refusal> {
        match self.eng.yes_no_accepts(handle) {
            Some(Ok(yes)) => Ok(yes),
            Some(Err(RunRefusal::NotImpl(m))) => Err(Refusal::unsupported("engine:not-impl", m)),
            Some(Err(RunRefusal::Refused(m))) => {
                Err(Refusal::fault(format!("reading the game: {m}")))
            }
            None => Err(Refusal::fault("no game")),
        }
    }

    fn combat_division(&mut self) -> Result<Option<CombatDivision>, Refusal> {
        match self.eng.combat_division() {
            Some(Ok(dv)) => Ok(dv),
            Some(Err(RunRefusal::NotImpl(m))) => Err(Refusal::unsupported("engine:not-impl", m)),
            Some(Err(RunRefusal::Refused(m))) => {
                Err(Refusal::fault(format!("reading the game: {m}")))
            }
            None => Err(Refusal::fault("no game")),
        }
    }

    fn combat_forced_assigns(&mut self) -> Result<Vec<ForcedAssign>, Refusal> {
        match self.eng.combat_forced_assigns() {
            Some(Ok(fs)) => Ok(fs),
            Some(Err(RunRefusal::NotImpl(m))) => Err(Refusal::unsupported("engine:not-impl", m)),
            Some(Err(RunRefusal::Refused(m))) => {
                Err(Refusal::fault(format!("reading the game: {m}")))
            }
            None => Err(Refusal::fault("no game")),
        }
    }

    fn handle(&self, alias: &str) -> Result<Arg, Refusal> {
        self.handles
            .get(alias)
            .map(|h| Arg::Handle(h.clone()))
            .ok_or_else(|| Refusal::unsupported("action:unknown-alias", format!("${alias}")))
    }

    /// Binds a secondary spell alias (`cast $card as $spell`) to `card`'s
    /// engine handle without overwriting `card`'s canonical observation alias.
    fn alias_spell(&mut self, card: &str, alias: &str) -> Result<(), Refusal> {
        let h = self
            .handles
            .get(card)
            .cloned()
            .ok_or_else(|| Refusal::unsupported("action:unknown-alias", format!("${card}")))?;
        self.handles.insert(alias.to_string(), h);
        Ok(())
    }

    /// Pins a fresh engine handle for a created token or stack ability at
    /// `slot` and records `alias` as its canonical observation alias.
    fn bind_created(&mut self, alias: &str, slot: usize) {
        let h = format!("v{}", self.next_handle);
        self.next_handle += 1;
        if self.eng.bind_slot(&h, slot) {
            self.handles.insert(alias.to_string(), h.clone());
            self.primary.insert(h, alias.to_string());
        }
    }

    /// Assigns `$created_token_N` action handles to any battlefield tokens not
    /// yet named by `creating`, so subsequent actions can target or attack
    /// with them.
    fn bind_unnamed_tokens(&mut self) {
        let mut fresh = false;
        for slot in self.eng.unbound_tokens() {
            let alias = loop {
                self.next_token += 1;
                let name = format!("created_token_{}", self.next_token);
                if !self.handles.contains_key(&name) {
                    break name;
                }
            };
            let h = format!("v{}", self.next_handle);
            self.next_handle += 1;
            if self.eng.bind_slot(&h, slot) {
                self.handles.insert(alias.clone(), h);
                self.auto_tokens.push(alias);
                fresh = true;
            }
        }
        if fresh {
            self.order_tokens_by_slot();
        }
    }

    /// The corpus numbers a token no fixture named in object-arena order, the
    /// order of the final observation ([`token_aliases`]), not the order the
    /// tokens appeared in: a token made later can take an arena slot an
    /// earlier object freed and so be `$created_token_1` (a case that names
    /// it mid-way names it by that number). The live auto tokens are named
    /// again in slot order, as the observation will name them, skipping
    /// aliases a fixture or `creating` holds; a dead token's name is dropped.
    fn order_tokens_by_slot(&mut self) {
        let mut live: Vec<(usize, String)> = Vec::new();
        for a in std::mem::take(&mut self.auto_tokens) {
            if let Some(h) = self.handles.remove(&a)
                && let Some(slot) = self.eng.handle_slot(&h)
            {
                live.push((slot, h));
            }
        }
        live.sort_by_key(|(slot, _)| *slot);
        self.next_token = 0;
        for (_, h) in live {
            let alias = loop {
                self.next_token += 1;
                let name = format!("created_token_{}", self.next_token);
                if !self.handles.contains_key(&name) {
                    break name;
                }
            };
            self.handles.insert(alias.clone(), h);
            self.auto_tokens.push(alias);
        }
    }

    /// The fixture's and `creating`'s aliases: handles minus the auto-named
    /// tokens, whose observed numbers are assigned at the end.
    fn named_handles(&self) -> BTreeMap<String, String> {
        let mut m = self.handles.clone();
        for a in &self.auto_tokens {
            m.remove(a);
        }
        m
    }

    /// Answers one decision with a scenario action.
    fn apply(&mut self, by: usize, verb: Verb, args: Vec<Arg>) -> Result<(), Refusal> {
        self.eng.rebind_handles();
        let before_step = self.eng.turn_step();
        // A pass or an answer can finish an ability that adds mana.
        let resolving = match verb {
            Verb::Pass | Verb::Choose => self.resolving()?,
            _ => None,
        };
        // A pass or an answer can resolve what is on the stack.
        let mut stack = Vec::new();
        let since = self.eng.auto_choice_log().map_or(0, |(tail, _)| tail);
        if matches!(verb, Verb::Pass | Verb::Choose) {
            stack = self.offers_on_stack()?;
        }
        let a = Action {
            seat: seat(by),
            verb,
            args,
        };
        self.eng.apply(&a).map(|_| ()).map_err(refusal)?;
        self.note_resolved(stack, since, (verb == Verb::Choose).then_some(by));
        // A case that means other mana pays the cost itself (CR 118.3a).
        self.eng.spend_or_refuse().map_err(refusal)?;
        self.sync_sticky_mana(before_step)?;
        self.made_resolving(resolving)
    }
}

/// What the engine refuses, as the adapter reports it.
fn refusal(e: RunRefusal) -> Refusal {
    match e {
        RunRefusal::NotImpl(m) => Refusal::unsupported("engine:not-impl", m),
        RunRefusal::Refused(m) => Refusal::illegal(m),
    }
}

/// CR 306.5b: a planeswalker the fixture places on the battlefield without an
/// explicit loyalty counter starts with its printed loyalty.
fn seed_loyalty(
    eng: &mut CoreEngine,
    case: &Case,
    handles: &BTreeMap<String, String>,
) -> Result<(), Refusal> {
    for c in &case.cards {
        let explicit = c
            .counters
            .iter()
            .any(|(k, _)| k.eq_ignore_ascii_case("loyalty"));
        if c.zone == Zone::Battlefield
            && !explicit
            && let Some(Err(e)) = eng.seed_printed_loyalty(&handles[&c.alias])
        {
            return Err(match e {
                RunRefusal::NotImpl(m) => Refusal::unsupported("engine:not-impl", m),
                RunRefusal::Refused(m) => Refusal::fault(m),
            });
        }
    }
    Ok(())
}

/// Deterministic FNV-1a 64-bit seed from a case's starting scenario text,
/// independent of actions so `checkpoint` and `assert_replay` match.
fn case_seed(text: &str) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in text.as_bytes() {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}

/// Maps a setup refusal message to its counted refusal kind so an unknown or
/// out-of-pool Oracle id is never counted as a lowering gap.
fn setup_refusal_kind(msg: &str) -> &'static str {
    if msg.starts_with("oracle id ") && msg.ends_with(NOT_IN_RELEASE) {
        "setup:unknown-oracle-id"
    } else if msg.starts_with("oracle id ") && msg.ends_with(OUTSIDE_POOL) {
        "setup:outside-pool"
    } else {
        "setup:refused"
    }
}

#[cfg(test)]
mod tests {
    use super::setup_refusal_kind;

    #[test]
    fn setup_refusal_kind_separates_unknown_and_outside_pool() {
        assert_eq!(
            setup_refusal_kind("oracle id abc: not in the card-data release"),
            "setup:unknown-oracle-id"
        );
        assert_eq!(
            setup_refusal_kind("oracle id abc: outside the census pool"),
            "setup:outside-pool"
        );
        assert_eq!(
            setup_refusal_kind("oracle id abc: not lowered"),
            "setup:refused"
        );
        assert_eq!(
            setup_refusal_kind("oracle id abc: not lowered: Operation::ChooseObjects, X::Y"),
            "setup:refused"
        );
        assert_eq!(setup_refusal_kind("some other refusal"), "setup:refused");
    }
}
