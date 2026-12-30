//! `gx-scenario::run::engine::program::ability`: the `activated` and
//! `triggered` words compiled to ability and trigger rows (CR 602.1,
//! 603.1, 605.1a), with their targets, constant pools and cost parts.
//! A `triggered` word names `enters`, `dies`, `upkeep`, `end`, `gain-life`,
//! `draw` or `cast` (a spell its controller casts, CR 601.2i). Activated
//! and triggered abilities' `target` words (CR 115.1c, 115.1d) compile here
//! through `program::words`; a spell's own targets (CR 115.1a), which may
//! name a spell on the stack, compile in `program`.

use super::super::mutant::Mutation;
use super::{Ids, ScenarioProgram, pips, regs_of, routine, words};
use crate::dsl::{Activated, Def, FilterWords, LegWord, Triggered};
use gx_prog::filter::Filter;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{
    Cond, FlexPip, Leg, On, Pips, Target, Timing, leg, mana_bit, seat, tally, this,
};
use gx_view::ce::part::zone_bit;

/// One triggered ability of a row: event, player relation, object
/// relation and routine, as `gx-compile::layout::TriggerRow`.
pub(super) struct TriggerRow {
    pub(super) on: On,
    pub(super) seat: u8,
    pub(super) this: u8,
    pub(super) batch: bool,
    pub(super) filter: Filter,
    pub(super) ops: Vec<Op>,
    /// Its targets (CR 115.1d, 603.3d) and constant pool.
    pub(super) targets: Vec<Target>,
    pub(super) consts: Vec<u32>,
    /// The routine's `regs` byte, its set registers included.
    pub(super) regs: u8,
    /// The ability can't be countered (CR 603.1a).
    pub(super) cant_be_countered: bool,
}

impl Default for TriggerRow {
    /// Inert trigger row (`On::Step(u8::MAX)` matches no step) for `..Default::default()`
    /// literals so a new field does not break cross-file initializers.
    fn default() -> Self {
        Self {
            on: On::Step(u8::MAX),
            seat: seat::ANY,
            this: this::ANY,
            filter: Filter::ANY,
            ops: Vec::new(),
            targets: Vec::new(),
            consts: Vec::new(),
            regs: 0,
            batch: false,
            cant_be_countered: false,
        }
    }
}

/// Rows per routine band: each band holds `BAND_ROWS * ABILITIES` routine
/// ids, so the bands never meet.
pub(super) const BAND_ROWS: usize = 1024;

/// Routine ids of triggered abilities: `TRIGGER_ROUTINES + row * 8 + i`,
/// one band above every activated ability's.
pub(super) const TRIGGER_ROUTINES: u16 = 0x3000;

/// The `this` byte markers of a counters-put row (`gx-compile::layout::counters`
/// and `gx-view::trig_index::counters` carry the same values): `gx-prog` has
/// no `On` for counters, so the row keeps `On::Enter` as an inert carrier
/// (CR 603.2, 122.1a). `MINUS`/`ONCE` reuse the damage row's `PER_RECIPIENT`
/// and the batch bit; no counters row is damage or a batch.
pub(super) mod counters {
    /// This event is counters being put, not damage.
    pub const THIS: u8 = 0x10;
    /// The counter is -1/-1; clear for +1/+1 (CR 122.1a).
    pub const MINUS: u8 = 0x20;
    /// "This ability triggers only once each turn" (CR 603.2h).
    pub const ONCE: u8 = 0x40;
}

/// Whether a batch trigger on `on` carries an event group of objects
/// (CR 603.2c): mirrors `gx-core::trigger::subject_of`, and a damage row's
/// source or recipient object (`gx-core::trigger::dmgtrig::subject`).
fn carries_group(on: On) -> bool {
    match on {
        On::Enter
        | On::Die
        | On::Leave
        | On::LeaveAlive
        | On::ToExile(_)
        | On::LeaveToHand
        | On::ToHand(_)
        | On::ToGraveyard
        | On::Attacks
        | On::EntersAttacking
        | On::Blocks
        | On::Tapped
        | On::Untapped
        | On::Cast
        | On::CopiesSpell
        | On::Discard
        | On::Mills
        | On::Transforms
        | On::Mutates
        | On::TurnedFaceUp
        | On::Plotted
        | On::Countered
        | On::PhasesOut
        | On::PhasesIn
        | On::BecomesMonstrous
        | On::Connives
        | On::Explores
        | On::Exploits
        | On::Fights
        | On::Exerts
        | On::Crewed
        | On::Sacrifice
        | On::LeaveGraveyard
        | On::Damage
        | On::BecomesTarget
        | On::PlayerBecomesTarget
        | On::Activated(_)
        | On::Unattached
        | On::Attached
        | On::ObjectActs(_)
        | On::Designated(_)
        | On::ControlChange
        | On::CreatesToken
        | On::PlaysLand
        | On::PlaysLandFrom(_)
        | On::Counter(_) => true,
        On::Step(_)
        | On::Draw
        | On::GainLife
        | On::LoseLife
        | On::ManifestDread
        | On::RingTempts
        | On::CommitsCrime
        | On::Expend(_)
        | On::Dilemma
        | On::Scries
        | On::Surveils
        | On::Proliferates
        | On::Acts(_)
        | On::CompletesDungeon
        | On::Shuffles
        | On::WinsFlip
        | On::RollsDie
        | On::Amasses
        | On::GetsEnergy
        | On::Room
        | On::OpeningHand(_)
        | On::Unlock
        | On::FullyUnlock
        | On::ExertAttack
        | On::Unblocked
        | On::BlockersDeclared
        | On::ClassLevel
        | On::DayNightChanges
        | On::PlayerLoses
        | On::DamagePrevented
        | On::State
        | On::Chapter => false,
    }
}

/// The trigger-time condition of an `nth-each-turn` word (CR 603.2), as
/// `gx-compile::layout` compiles one: the seat's this-turn tally of a player
/// event or the event object's per-turn link count (`ATTACKS_TURN`), compared
/// with `n`. `NthCountsAll` drops it, so every occurrence fires the trigger.
pub(super) fn nth_cond(word: &str, n: u8, m: Mutation) -> Option<Cond> {
    if m == Mutation::NthCountsAll {
        return None;
    }
    match word {
        "draw" => Some(gx_prog::spell::tally_nth(tally::DRAWS, i16::from(n))),
        "gain-life" => Some(gx_prog::spell::tally_nth(tally::LIFE_GAINED, i16::from(n))),
        // CR 111.2, 603.2: one count per token created.
        "creates-token" => Some(gx_prog::spell::tally_nth(
            tally::TOKENS_CREATED,
            i16::from(n),
        )),
        "attacks" => Some(gx_prog::spell::obj_turn_nth(
            gx_core::marks::link::ATTACKS_TURN,
            gx_prog::filter::cmp::EQ,
            i16::from(n),
        )),
        _ => None,
    }
}

/// Registers the def `i`'s "Nth time this turn" triggers' tally conditions by
/// their routine ids (`Program::trigger_cond`), as `gx-compile::layout` gives
/// a trigger row one (CR 603.2).
pub(super) fn nth_conds(p: &mut ScenarioProgram, d: &Def, i: usize, m: Mutation) {
    for (k, t) in d.triggered.iter().enumerate().take(ABILITIES) {
        let Some(n) = t.nth else { continue };
        if let Some(c) = nth_cond(&t.on, n, m) {
            p.conds
                .insert(TRIGGER_ROUTINES + (i * ABILITIES + k) as u16, c);
        }
    }
}

/// Maps a scenario `triggered` event word to its `(On, seat)` pair.
fn trigger_on(word: &str, mutation: Mutation) -> Result<(On, u8), String> {
    Ok(match word {
        "enters" => (On::Enter, seat::ANY),
        "dies" => (On::Die, seat::ANY),
        "upkeep" => (On::Step(mutation.upkeep_trigger()), seat::YOU),
        "end" => (On::Step(10), seat::YOU),
        "gain-life" => (On::GainLife, seat::YOU),
        "draw" => (On::Draw, seat::YOU),
        // CR 111.2: "whenever you create a token", the creator is "you".
        "creates-token" => (On::CreatesToken, seat::YOU),
        // "Whenever you cast a spell" / "whenever an opponent casts a spell" (CR 601.2i).
        "cast" => (mutation.cast_trigger_on(), seat::YOU),
        "opponent-casts" => (mutation.cast_trigger_on(), seat::OPPONENT),
        // CR 603.2, 122.1a: an inert `On::Enter` row carried by the
        // `counters` marker bits; `gx-view::trig_index` reads them as the
        // `K::AddCounters` event and its counter id.
        // CR 122.6a: a counters-put row may name the player who puts them.
        "counters-put" => (On::Enter, seat::ANY),
        // CR 106.12a, 605.1b: an `On::Tapped` row carried by `FOR_MANA`, run
        // at once by `gx-core`'s tap-for-mana hook; the tapper is "you".
        "tapped-for-mana" => (On::Tapped, seat::YOU),
        w => super::ext_trigger(w, mutation).ok_or_else(|| format!("triggered {w:?}"))?,
    })
}

/// The `FOR_MANA` marker of a mana-ability trigger word (CR 106.12a, 605.1b,
/// 605.4a): without it a plain `Tap` or sacrifice trigger pends and resolves
/// from the stack (`ForManaTriggerUsesStack`).
fn mana_marker(word: &str, mutation: Mutation) -> u8 {
    let marked = matches!(word, "tapped-for-mana" | "you-sacrifice-mana");
    if marked && mutation != Mutation::ForManaTriggerUsesStack {
        this::FOR_MANA
    } else {
        0
    }
}

/// The discard rows read no object filter (CR 701.9a): refuse one by name.
fn discard_filter_refused(t: &Triggered) -> Result<(), String> {
    if matches!(t.on.as_str(), "discard" | "opponent-discards" | "cycle") && t.filter.is_some() {
        return Err(format!("not-impl: {} takes no filter (CR 701.9a)", t.on));
    }
    Ok(())
}

/// CR 702.29c: "when you cycle this card" hears only a cycled discard; CR 603.6a:
/// "enters from a graveyard" hears only a move out of the zone its filter names.
fn cycle_bit(word: &str) -> u8 {
    match word {
        "cycle" => this::CYCLE,
        "enters-from-graveyard" => this::FROM_ZONE,
        _ => 0,
    }
}

/// CR 707.10 broken ([`Mutation::SpellCopyLost`]): a triggered routine's copy
/// op does nothing, as a spell's does.
fn copy_lost(text: &str, m: Mutation) -> String {
    match m == Mutation::SpellCopyLost {
        true => text
            .replace("COPY_STACK_OBJECT_SAME r1, r0, ctx.controller", "RET")
            .replace("COPY_STACK_OBJECT r1, r0, ctx.controller", "RET"),
        false => text.to_string(),
    }
}

/// The filter over a row's subject (CR 109.2, 603.2), with the zone it names: the graveyard an object
/// entered from (CR 603.6a), else the battlefield.
fn row_filter(t: &Triggered, on: On, ids: &mut Ids, mutation: Mutation) -> Result<Filter, String> {
    let from_yard = t.on == "enters-from-graveyard";
    let zone = match on {
        _ if from_yard => zone_bit::GRAVEYARD,
        // An Oracle-lowered becomes-a-target row names no zone; the row's own battlefield test narrows it.
        On::BecomesTarget => 0,
        _ => zone_bit::BATTLEFIELD,
    };
    match &t.filter {
        Some(fw) => words::words_filter(fw, zone, ids, mutation),
        None if from_yard => words::words_filter(&FilterWords::default(), zone, ids, mutation),
        None => Ok(Filter::ANY),
    }
}

/// A `triggered` ability's row; under `TriggerSourceIgnored` its "this"
/// test is dropped (CR 603.6a broken).
fn trigger_row(t: &Triggered, ids: &mut Ids, mutation: Mutation) -> Result<TriggerRow, String> {
    let (on, mut seat) = trigger_on(&t.on, mutation)?;
    // CR 122.6, 122.6a: "whenever you put counters" hears only the counters
    // that player put, which the entry names on the row it stages.
    if t.on == "counters-put" || t.on == "tapped-for-mana" {
        seat = match t.by.as_deref() {
            Some("you") => seat::YOU,
            Some("opponent") => seat::OPPONENT,
            _ => seat,
        };
    }
    discard_filter_refused(t)?;
    let has_group = t.aim.filters.iter().any(|f| f.event_group);
    if has_group {
        let (raw_on, _) = trigger_on(&t.on, Mutation::None)?;
        if !carries_group(raw_on) || (t.batch && matches!(raw_on, On::Damage)) {
            return Err(format!(
                "not-impl: event-group requires a batch trigger with an object subject, not {:?} (CR 603.2c)",
                t.on
            ));
        }
    }
    let on = mutation.cr61_on(on);
    let batch = t.batch && mutation != Mutation::BatchTriggerPerObject;
    // CR 603.2: a single-event trigger reads a group of one member, so only
    // `SingleEventGroupDropped` takes that read away.
    let reads_group = has_group && (batch || mutation != Mutation::SingleEventGroupDropped);
    let mut this = if mutation == Mutation::TriggerSourceIgnored {
        this::ANY
    } else {
        t.this
    } | if batch { this::BATCH } else { 0 }
        | if reads_group { this::GROUP } else { 0 }
        | super::cr2_combat::this_bits(&t.on, mutation);
    this |= mana_marker(&t.on, mutation);
    this |= cycle_bit(&t.on);
    if t.on == "counters-put" {
        this |= counters::THIS;
        if t.counter.as_deref() == Some("minus-one") {
            this |= counters::MINUS;
        }
        // CR 603.2h: the wrong engine ignores the once-each-turn limit.
        if t.once && mutation != Mutation::CountersTriggerIgnoresItsLimit {
            this |= counters::ONCE;
        }
    } else if t.once && mutation != Mutation::TriggerIgnoresOnceEachTurn {
        // CR 603.2h: the wrong engine ignores the once-each-turn limit.
        this |= this::ONCE_EACH_TURN;
    }
    let targets = if mutation == Mutation::TriggerTargetsDropped {
        Vec::new()
    } else {
        words::ability_targets(&t.aim, ids, mutation)?
    };
    let filter = row_filter(t, on, ids, mutation)?;
    Ok(TriggerRow {
        on,
        seat,
        this,
        batch,
        cant_be_countered: t.cant_be_countered,
        filter,
        ops: routine(Some(&words::text(&copy_lost(&t.does, mutation), mutation)))?,
        regs: regs_of(Some(&t.does)),
        consts: words::pool(
            t.adds
                .iter()
                .map(|m| mana_word(m))
                .collect::<Result<_, _>>()?,
            &t.aim.filters,
            ids,
            mutation,
        )?,
        targets,
    })
}

/// One activated ability of a row (CR 602.1): its cost, its effect and
/// its targets (CR 115.1c), which an `equip` ability and a def's
/// `activated ... target` word both fill.
#[derive(Default)]
pub(super) struct AbilityRow {
    pub(super) cost: Pips,
    pub(super) tap: bool,
    pub(super) mana: bool,
    /// Its targets (an equip ability's creature you control, CR 702.6a).
    pub(super) targets: Vec<Target>,
    /// Sorcery timing ("activate only as a sorcery", CR 602.5d).
    pub(super) timing: Timing,
    pub(super) ops: Vec<Op>,
    pub(super) consts: Vec<u32>,
    pub(super) regs: u8,
    /// Cost parts past mana and `{T}` (CR 602.2b).
    pub(super) legs: Vec<Leg>,
    /// Zone the ability works from: 0 battlefield, `1 | 0x80` cycling in hand (CR 702.29a).
    pub(super) zone: u8,
    /// Any player may activate it (`any-player`, CR 602.2).
    pub(super) any_player: bool,
}

/// Routine ids of activated abilities: `ABILITY_ROUTINES + row * 8 + i`,
/// above every spell row's `row + 1` (at most [`BAND_ROWS`] rows).
pub(super) const ABILITY_ROUTINES: u16 = 0x1000;

/// Activated abilities per def.
pub(super) const ABILITIES: usize = 8;

/// One `adds` mana word with spending restriction `class` (0 = unrestricted,
/// CR 106.6): a single mana type's units (`{R}`, `{G}{G}`, `{2}` as colourless),
/// as `gx-state::event::mana::word`.
pub(super) fn mana_word_with(m: &str, class: u8) -> Result<u32, String> {
    use gx_state::event::mana;
    let p = pips(m, true)?;
    let mut kinds = p.iter().enumerate().filter(|(_, n)| **n > 0);
    match (kinds.next(), kinds.next()) {
        (Some((ty, &n)), None) if ty < mana::TYPES => {
            Ok(mana::word(mana::key(class, ty as u8, mana::GENERIC), n))
        }
        _ => Err(format!("adds {m}: one mana type per word")),
    }
}

/// One unrestricted `adds` mana word: a single mana type's units (`{R}`,
/// `{G}{G}`, `{2}` as colourless), as `gx-state::event::mana::word`.
pub(super) fn mana_word(m: &str) -> Result<u32, String> {
    mana_word_with(m, 0)
}

/// The 605.1a mana-ability bit of an effect (gx-prog `mana_bit`): no target
/// (`targets`: the ability has some; a targeted ability is never one), an
/// `ADD_MANA`, no loyalty cost, and no card moved to or from a library
/// (`DRAW`, `MILL`, `SHUFFLE`, `SEARCH`).
pub(super) fn mana_ability(ops: &[Op], targets: bool, mutation: Mutation) -> bool {
    mana_ability_of(ops, targets, false, mutation)
}

fn mana_ability_of(ops: &[Op], targets: bool, loyalty: bool, mutation: Mutation) -> bool {
    use gx_prog::op::{Instr, Opcode};
    let codes = || {
        ops.iter()
            .filter_map(|o| Instr::decode(*o).ok().map(|i| i.op))
    };
    let adds = codes().any(|c| c == Opcode::AddMana);
    let library = codes().any(|c| {
        matches!(
            c,
            Opcode::Draw | Opcode::Mill | Opcode::Shuffle | Opcode::Search
        )
    });
    match mutation {
        Mutation::ManaBitIgnored => false,
        Mutation::AbilityWithoutStack | Mutation::ActivatedResolvesAtOnce => !targets,
        Mutation::TargetedManaAbility => mana_bit(false, adds, loyalty, library),
        _ => mana_bit(targets, adds, loyalty, library),
    }
}

/// The symbol a hybrid or Phyrexian leg carries as the wrong engine reads it:
/// [`Mutation::HybridSymbolOneColour`] compiles the first option as the
/// second's colour, so an option the pool cannot pay reads as payable
/// (CR 107.4e broken).
const fn leg_symbol(f: FlexPip, mutation: Mutation) -> FlexPip {
    match mutation {
        Mutation::HybridSymbolOneColour => FlexPip { a: f.b, ..f },
        _ => f,
    }
}

fn ability_row(a: &Activated, ids: &mut Ids, mutation: Mutation) -> Result<AbilityRow, String> {
    let ops = routine(Some(&words::text(&a.does, mutation)))?;
    // Under `RestrictionIgnored` every restricted unit carries class 0, so it
    // pays any spell (CR 106.6 broken).
    let class = match mutation {
        Mutation::RestrictionIgnored => 0,
        _ => a.class,
    };
    let adds = a
        .adds
        .iter()
        .map(|m| mana_word_with(m, class))
        .collect::<Result<_, _>>()?;
    let targets = if mutation == Mutation::AbilityTargetsDropped {
        Vec::new()
    } else {
        words::ability_targets(&a.aim, ids, mutation)?
    };
    let is_loyalty = a
        .costs
        .iter()
        .any(|l| matches!(l, LegWord::LoyaltyAdd(_) | LegWord::LoyaltyRemove(_)));
    let loyalty_bit = is_loyalty && mutation != Mutation::LoyaltyCostDropped;
    let loyalty_drop_timing = is_loyalty
        && matches!(
            mutation,
            Mutation::LoyaltyCostDropped | Mutation::LoyaltyRestrictionsDropped
        );
    // CR 107.4e, 107.4f, 602.2b: each hybrid or Phyrexian symbol is a leg
    // the activator announces, in printed order, before the other legs.
    let (fixed, flex, x) = super::pips::split_flex(&a.cost)?;
    // CR 107.3a, 107.3k: the `{X}` symbols are one announced leg.
    let mut legs: Vec<Leg> = (x > 0)
        .then_some(Leg {
            kind: leg::X_MANA,
            n: x,
            filter: Filter::ANY,
        })
        .into_iter()
        .collect();
    legs.extend(
        flex.iter()
            .filter(|_| mutation != Mutation::FlexSymbolDropped)
            .map(|f| Leg {
                kind: leg::FLEX_PIP,
                n: leg_symbol(*f, mutation).pack(),
                filter: Filter::ANY,
            }),
    );
    legs.extend(words::legs(a, ids, mutation)?);
    let mana = mana_ability_of(&ops, !targets.is_empty(), loyalty_bit, mutation);
    if mana && a.any_player {
        return Err("any-player: a mana ability stays its controller's (CR 605.3)".into());
    }
    Ok(AbilityRow {
        cost: pips(
            if mutation == Mutation::ActivationCostDropped {
                ""
            } else {
                &fixed
            },
            false,
        )?,
        tap: a.tap
            && mutation != Mutation::TapSymbolDropped
            && mutation != Mutation::OutlastUntapped,
        mana,
        consts: words::pool(adds, &a.aim.filters, ids, mutation)?,
        regs: regs_of(Some(&a.does)),
        ops,
        legs,
        zone: 0,
        any_player: a.any_player,
        targets,
        timing: if (a.sorcery
            && !loyalty_drop_timing
            && !matches!(
                mutation,
                Mutation::ActivateAnyTime | Mutation::RestrictionDropped | Mutation::OutlastAnyTime
            ))
            || (a.instant && mutation == Mutation::InstantAbilityAsSorcery)
        {
            Timing::Sorcery
        } else {
            Timing::Instant
        },
    })
}

/// A def's activated abilities, in printed order.
pub(super) fn activated(
    list: &[Activated],
    ids: &mut Ids,
    m: Mutation,
) -> Result<Vec<AbilityRow>, String> {
    list.iter().map(|a| ability_row(a, ids, m)).collect()
}

/// A def's triggered abilities, at most [`ABILITIES`].
pub(super) fn triggered(
    list: &[Triggered],
    ids: &mut Ids,
    m: Mutation,
) -> Result<Vec<TriggerRow>, String> {
    if list.len() > ABILITIES {
        return Err(format!("at most {ABILITIES} triggered abilities"));
    }
    let keep = if m == Mutation::BattleCryInstancesRedundant {
        1
    } else {
        usize::MAX
    };
    list.iter()
        .take(keep)
        .map(|t| trigger_row(t, ids, m))
        .collect()
}

/// A def's granted triggered abilities, numbered by routine after its `own`
/// ones: at most [`ABILITIES`] own and granted together a row (CR 113.10,
/// 613.1f).
pub(super) fn granted(
    list: &[Triggered],
    own: usize,
    ids: &mut Ids,
    m: Mutation,
) -> Result<Vec<TriggerRow>, String> {
    if own + list.len() > ABILITIES {
        return Err(format!(
            "at most {ABILITIES} triggered abilities, own and granted"
        ));
    }
    list.iter().map(|t| trigger_row(t, ids, m)).collect()
}

/// CR 700.10: a def that asks for a permanent that was activated this turn
/// needs the activations counted, which also marks each source.
pub(super) fn activations(tally: &mut gx_prog::spell::tally::Clamp, defs: &[&crate::dsl::Def]) {
    let asks = |d: &&crate::dsl::Def| {
        (d.wheres.iter()).any(|(_, w)| matches!(w, crate::dsl::Where::ActivatedThisTurn))
    };
    if defs.iter().any(asks) {
        tally.unbounded(gx_prog::spell::tally::ACTIVATIONS);
    }
}

/// The tallies its trigger conditions compare (`Program::tally_clamp`), and
/// every tally a routine reads with `GET_TALLY`, kept whole: the comparison is
/// not parsed (CR 104.4b, 733.4, 500.4).
pub(super) fn tally_of(
    conds: &std::collections::BTreeMap<u16, Cond>,
    rows: &[super::row::Row],
) -> gx_prog::spell::tally::Clamp {
    let mut all = gx_prog::spell::tally::Clamp::MASKED;
    conds.values().for_each(|c| all.row(c));
    let mut reads = |ops: &[Op]| {
        for op in ops {
            if op.opcode == gx_prog::op::Opcode::GetTally as u8 {
                all.unbounded(op.c);
            }
        }
    };
    for r in rows {
        reads(&r.ops);
        r.abilities.iter().for_each(|a| reads(&a.ops));
        r.triggers.iter().for_each(|t| reads(&t.ops));
    }
    // CR 700.17: a dilemma trigger needs the tally counted.
    if rows
        .iter()
        .flat_map(|r| &r.triggers)
        .any(|t| t.on == On::Dilemma)
    {
        all.unbounded(gx_prog::spell::tally::DILEMMAS);
    }
    // CR 700.14: an expend trigger needs the mana tally counted.
    for t in rows.iter().flat_map(|r| &r.triggers) {
        if let On::Expend(n) = t.on {
            all.compares(gx_prog::spell::tally::CAST_MANA, i32::from(n));
        }
    }
    all
}
