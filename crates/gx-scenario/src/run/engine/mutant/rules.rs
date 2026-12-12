//! `gx-scenario::run::engine::mutant::rules`: the rule-group mutations
//! (603 triggers, 704 state-based actions, 601 casting, the priority checks
//! of 500 to 514). Each emulates a wrong engine around one decision verb:
//! a fact hidden from the verb and restored after it, a stub read as
//! another, or the turn left in another step. A fixture, never a game.

use super::super::{Game, Layout};
use super::Mutation;
use gx_state::event::{Event, EventKind, mana};
use gx_state::zone::{self, status};
use gx_view::trig_index::stub as trig;

group! {
    Rules;
    /// A "one or more" trigger triggers once per object (CR 603.2c).
    BatchTriggerPerObject,
    /// A single-event trigger reads an event group of no members, as if the
    /// group needed a batch word (CR 603.2).
    SingleEventGroupDropped,
    /// An op over several objects emits one batch per object, so a leaving
    /// watcher no longer looks back at the others (CR 603.10a).
    BatchSplit,
    /// State-based actions never see a life total of 0 or less (CR 704.2, 704.5a, 119.6).
    SbaSkipped,
    /// One state-based action per check, not all of them at once (CR 704.3).
    SbaOneAtATime,
    /// Lethal damage is ignored (CR 704.5g).
    LethalIgnored,
    /// Deathtouch damage is ignored (CR 704.5h).
    DeathtouchIgnored,
    /// The deathtouch mark is not consumed by the check that reads it: it
    /// stays while damage stays (CR 704.5h, 702.2b).
    DeathtouchSticks,
    /// A creature's toughness reads at least 1 (CR 704.5f).
    ToughnessFloor,
    /// No card is legendary: the legend rule is skipped (CR 704.5j).
    NoLegendRule,
    /// No card is a planeswalker: 0 loyalty is ignored (CR 704.5i).
    NoLoyaltyCheck,
    /// A token outside the battlefield stays (CR 704.5d).
    TokensStay,
    /// -1/-1 counters are a kind the checks do not read (CR 704.5q).
    CountersKept,
    /// A cast pays nothing: the pool is given back (CR 601.2h).
    FreeCast,
    /// The untap step gives priority (CR 502.4, 500.3).
    PriorityInUntap,
    /// The cleanup step gives priority (CR 514.3).
    PriorityInCleanup,
    /// The upkeep gives no priority: the turn goes on to the draw step (CR 503.1).
    UpkeepWithoutPriority,
    /// A compiled trigger's "this" test is dropped: "when this creature
    /// enters" triggers on any object's move (CR 603.6a).
    TriggerSourceIgnored,
    /// A trigger matches the wrong event: an enters trigger reads as a dies
    /// trigger and the other way round, and a per-recipient damage word as a
    /// blocks trigger (CR 603.2).
    TriggerEventMisread,
    /// A leaves-the-battlefield trigger does not trigger; other triggers do (CR 603.6c).
    LeaveTriggersIgnored,
    /// State-based actions are checked only when the active seat would
    /// receive priority, not when any seat would (CR 704.2).
    SbaActiveSeatOnly,
    /// The cleanup reads no state-based action as performed (its frame's
    /// `sba` byte ignored): no priority after one, no second cleanup (CR 514.3a).
    CleanupNoRecheck,
    /// A departed seat is still in the turn order: each decision verb sees
    /// it in the game, so it gets priority and its turn begins (CR 800.4k).
    LeftSeatTakesTurn,
    /// +1/+1 counters are a kind layer 7c does not read (CR 613.4c).
    PlusCountersUnread,
    /// A batch trigger's event group is dropped before resolution (CR 603.10).
    EventGroupDropped,
    /// A damage trigger's per-recipient bit is ignored: it triggers once per
    /// source and recipient, each with its own amount (CR 603.2, 510.2).
    PerRecipientPerSource,
    /// A program's replacement definitions are no source: every card real
    /// cards serve entries for has none (CR 614.1).
    ProgramReplDefsIgnored,
    /// The player an event named reads as the first seat: a pending row's
    /// subject and the held look-back controller are zeroed, so "that player"
    /// names seat 0 (CR 603.2, 603.10a).
    EventSubjectSeatZeroed,
    /// A "the Nth time this turn" trigger's count is not tested: every draw or
    /// life gain fires it (CR 603.2).
    NthCountsAll,
    /// A resolution's choice between instruction lists is never posed: the
    /// first list is always done (CR 608.2d).
    ChooseOneAlwaysFirst,
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[
    (M::BatchTriggerPerObject, &["603.2c"]),
    (M::BatchSplit, &["603.10a"]),
    (M::SbaSkipped, &["704.5a", "119.6"]),
    (M::SbaOneAtATime, &["704.3"]),
    (M::LethalIgnored, &["704.5g"]),
    (M::DeathtouchIgnored, &["704.5h"]),
    (M::DeathtouchSticks, &["702.12a"]),
    (M::ToughnessFloor, &["704.5f"]),
    (M::NoLegendRule, &["704.5j"]),
    (M::NoLoyaltyCheck, &["704.5i"]),
    (M::TokensStay, &["704.5d", "111.7"]),
    (M::CountersKept, &["704.5q"]),
    (M::FreeCast, &["601.2h"]),
    (M::PriorityInUntap, &["502.4", "500.3"]),
    (M::PriorityInCleanup, &["514.3"]),
    (M::UpkeepWithoutPriority, &["503.1"]),
    (M::TriggerSourceIgnored, &["603.6a"]),
    (M::LeftSeatTakesTurn, &["800.4k"]),
    (M::TriggerEventMisread, &["603.2"]),
    (M::SbaActiveSeatOnly, &["704.2"]),
    (M::PlusCountersUnread, &["613.4c"]),
    (M::CleanupNoRecheck, &["514.3a"]),
    (M::EventGroupDropped, &["603.10"]),
];

/// The module each wrong engine breaks (`Mutation::homes`).
pub const HOMES: &[(M, &str)] = &[
    // +1/+1 counters are layer 7c's, which `gx-view::derive` walks (613.4c).
    (M::PlusCountersUnread, "gx-view::derive"),
];

/// This group's claim-scoped wrong engines, each with its CR ids and the
/// scenario file stems it must kill on an `[expect]` fact: other scenarios
/// citing 603.2 have neither a per-recipient damage trigger to break nor a
/// group read that has no batch word.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    // The stub-card scenarios of CR 603.6c: a compiled (real Oracle) row is not
    // read through `trig_stub`, so only the stub scenarios can die on it.
    (
        M::LeaveTriggersIgnored,
        &["603.6c"],
        &[
            "a-card-put-into-a-graveyard-from-anywhere-does-not-look-back",
            "a-card-put-into-a-graveyard-from-anywhere-hears-another-card-that-dies",
            "a-card-put-into-a-graveyard-from-anywhere-hears-its-own-move",
            "a-card-put-into-a-graveyard-from-anywhere-leaving-with-its-source-hears-neither",
            "a-dies-trigger-finds-its-card-only-in-the-graveyard",
            "dies-trigger-reads-the-move",
        ],
    ),
    (
        M::PerRecipientPerSource,
        &["603.2"],
        &[
            "dealt-damage-by-two-sources-triggers-once",
            "a-creature-dealt-lethal-damage-by-two-blockers-triggers-once",
        ],
    ),
    // Only a scenario whose trigger reads a single-event group reads the
    // empty one, so the row names its three guards rather than every 603.2
    // scenario (16-scenarios.md, "A mutant").
    (
        M::SingleEventGroupDropped,
        &["603.2"],
        &[
            "a-single-enters-trigger-acts-on-that-creature",
            "a-single-dies-trigger-reads-its-held-image",
            "a-trigger-reads-the-entering-creatures-toughness",
        ],
    ),
    // Only a scenario whose body reads "that player" reads the seat, so the
    // row names its two guards rather than every 603.2 scenario.
    (
        M::EventSubjectSeatZeroed,
        &["603.2"],
        &[
            "an-enters-trigger-names-the-entering-creatures-controller",
            "a-dies-trigger-names-the-dying-creatures-controller",
        ],
    ),
    // Only a scenario whose source is a real card rather than a replacement
    // stub has a program entry to lose, so the row names its guard rather
    // than every 614.1 scenario (which serve their entries from stubs).
    (
        M::ProgramReplDefsIgnored,
        &["614.1"],
        &["a-permanent-prevents-combat-damage-to-itself"],
    ),
    // Only a scenario with an "Nth time this turn" trigger has a tally
    // condition to drop, so the row names its guards rather than every 603.2
    // scenario (16-scenarios.md, "A mutant").
    (
        M::NthCountsAll,
        &["603.2"],
        &[
            "second-card-drawn-each-turn",
            "first-life-gain-each-turn",
        ],
    ),
    // Only a scenario with a choice between lists has a choice to skip.
    (
        M::ChooseOneAlwaysFirst,
        &["608.2d"],
        &["choose-one-of-two-on-resolution"],
    ),
];

/// [`Mutation::ChooseOneAlwaysFirst`]: `text` with each option choice
/// (`CHOOSE_VALUE rN, #(256 + n), ..`) replaced by `ADD rN, #0, #0`, so the
/// index stays 0, the first list.
pub(in crate::run::engine) fn choose_first(text: &str) -> String {
    let line = |l: &str| -> String {
        let t = l.trim();
        let reg = t.strip_prefix("CHOOSE_VALUE ").and_then(|r| r.split(',').next());
        match reg {
            Some(r) if t.contains("#25") || t.contains("#26") => format!(" ADD {r}, #0, #0"),
            _ => l.to_owned(),
        }
    };
    text.split(';').map(line).collect::<Vec<_>>().join(";")
}

/// The upkeep, untap, draw and cleanup indexes of `dsl::STEPS`.
const UNTAP: u8 = 0;
const UPKEEP: u8 = 1;
const DRAW: u8 = 2;
const CLEANUP: u8 = 11;

/// Facts one decision verb did not see.
#[derive(Default)]
pub(in crate::run::engine) struct Hidden {
    /// (slot, damage, status bits) hidden.
    slots: Vec<(usize, u16, u16)>,
    /// Slots holding a deathtouch mark before the verb (DeathtouchSticks).
    sticky: Vec<usize>,
    /// (pending row, its `reserve` word) before the subject was zeroed
    /// (EventSubjectSeatZeroed).
    subjects: Vec<(usize, u16)>,
    /// (LKI row, its controller) before the controller was zeroed
    /// (EventSubjectSeatZeroed).
    controllers: Vec<(usize, u8)>,
    /// (seat, life) hidden.
    lives: Vec<(usize, i32)>,
    /// Departed seats' bits of the left mask (13-seat-header byte 4) hidden.
    left: u8,
}

impl<G: Layout> Game<G> {
    /// A trigger stub id as the mutation reads it; `None`: no stub at all.
    pub(in crate::run::engine) fn trig_stub(&self, id: u16) -> Option<u16> {
        match self.mutation {
            Mutation::LeaveTriggersIgnored
                if matches!(
                    id,
                    trig::DEATH_WATCH | trig::OWN_DEATH_WATCH | trig::BATCH_DEATH_WATCH
                ) =>
            {
                None
            }
            Mutation::TriggerEventMisread
                if matches!(
                    id,
                    trig::DEATH_WATCH | trig::OWN_DEATH_WATCH | trig::BATCH_DEATH_WATCH
                ) =>
            {
                Some(trig::ENTER_WATCH)
            }
            Mutation::NothingTriggers => None,
            Mutation::StateTriggersIgnored if id == trig::NO_CREATURES => None,
            Mutation::BatchTriggerPerObject if id == trig::BATCH_DEATH_WATCH => {
                Some(trig::DEATH_WATCH)
            }
            _ => Some(id),
        }
    }

    /// Hides from a decision verb what the mutation ignores.
    pub(in crate::run::engine) fn hide(&mut self) -> Hidden {
        let mut h = Hidden::default();
        let (dmg, bits) = match self.mutation {
            Mutation::LeftSeatTakesTurn => {
                h.left = self.set_left(0);
                return h;
            }
            Mutation::SbaSkipped | Mutation::SbaOneAtATime => {
                self.hide_lives(&mut h);
                return h;
            }
            Mutation::SbaActiveSeatOnly => {
                // The verb's seat is the priority holder: a pass by the
                // active seat gives priority to another seat, unchecked.
                let r = self.g.regions();
                if r.header.seat_fields[3] == r.turn_plan.active {
                    self.hide_lives(&mut h);
                }
                return h;
            }
            Mutation::LethalIgnored => (true, 0),
            Mutation::DeathtouchIgnored => (false, status::DEATHTOUCHED),
            Mutation::DeathtouchSticks => {
                // The check's clear is not staged: marks seen before the verb
                // are put back after it, where damage is still marked.
                let marked: Vec<usize> = {
                    let r = self.g.regions();
                    (0..r.slots.len())
                        .filter(|&i| !zone::bit(r.free, i))
                        .filter(|&i| {
                            r.slots
                                .get(i)
                                .is_some_and(|s| s.status & status::DEATHTOUCHED != 0)
                        })
                        .collect()
                };
                h.sticky = marked;
                return h;
            }
            Mutation::EventSubjectSeatZeroed => {
                self.hide_subject_seats(&mut h);
                return h;
            }
            Mutation::TokensStay => (false, status::TOKEN),
            _ => return h,
        };
        let n = self.n();
        let live: Vec<usize> = {
            let r = self.g.regions();
            (0..r.slots.len())
                .filter(|&i| !zone::bit(r.free, i))
                .filter(|&i| {
                    !dmg || r
                        .slots
                        .get(i)
                        .is_some_and(|s| s.zone == zone::battlefield(n))
                })
                .collect()
        };
        for si in live {
            let Some(s) = self.g.regions().slots.get(si).copied() else {
                continue;
            };
            let d = if dmg { s.damage } else { 0 };
            let b = s.status & bits;
            if d != 0 || b != 0 {
                h.slots.push((si, d, b));
                self.write_slot(si, |x| {
                    x.damage -= d;
                    x.status &= !b;
                });
            }
        }
        h
    }

    /// [`Mutation::EventSubjectSeatZeroed`]: every pending row's player
    /// subject and every held look-back controller read as seat 0, the first
    /// seat (CR 603.2, 603.10a).
    fn hide_subject_seats(&mut self, h: &mut Hidden) {
        let rows: Vec<(usize, u16)> = {
            let r = self.g.regions();
            (0..r.pending.len())
                .filter(|&i| !zone::bit(r.pending_free, i))
                .filter(|&i| r.pending[i].reserve & 0xFF != 0)
                .map(|i| (i, r.pending[i].reserve))
                .collect()
        };
        for &(i, _) in &rows {
            if let Some(p) = self.g.regions().pending.get_mut(i) {
                p.reserve &= 0xFF00;
            }
        }
        let held: Vec<(usize, u8)> = {
            let r = self.g.regions();
            (0..r.lki.len())
                .filter(|&i| !zone::bit(r.lki_free, i))
                .filter(|&i| r.lki[i].controller() != 0)
                .map(|i| (i, r.lki[i].controller()))
                .collect()
        };
        for &(i, _) in &held {
            if let Some(l) = self.g.regions().lki.get_mut(i) {
                l.set_controller(0);
            }
        }
        if !rows.is_empty() || !held.is_empty() {
            self.touched(None, None, gx_state::event::facet::PENDING);
        }
        h.subjects = rows;
        h.controllers = held;
    }

    fn hide_lives(&mut self, h: &mut Hidden) {
        let seats = self.seats as usize;
        let mut first = true;
        for s in 0..seats {
            let Some(l) = self.g.regions().seats.get(s).map(|x| x.life) else {
                continue;
            };
            if l > 0 {
                continue;
            }
            if first && self.mutation == Mutation::SbaOneAtATime {
                first = false;
                continue;
            }
            h.lives.push((s, l));
            self.set_life(s, 1);
        }
    }

    /// Writes the departed-seat mask, marking the turn facets; returns the old one.
    fn set_left(&mut self, mask: u8) -> u8 {
        let old = self.g.regions().header.seat_fields[4];
        if old != mask {
            self.g.regions().header.seat_fields[4] = mask;
            self.touched(
                None,
                None,
                gx_state::event::facet::TURN | gx_state::event::facet::CONTROL,
            );
        }
        old
    }

    /// Restores what [`Game::hide`] hid, where the object is still there.
    pub(in crate::run::engine) fn unhide(&mut self, h: &Hidden) {
        if h.left != 0 {
            let now = self.g.regions().header.seat_fields[4];
            self.set_left(now | h.left);
        }
        for &(si, d, b) in &h.slots {
            self.write_slot(si, |x| {
                x.damage = x.damage.saturating_add(d);
                x.status |= b;
            });
        }
        for &si in &h.sticky {
            let marked = self.g.regions().slots.get(si).is_some_and(|x| x.damage != 0);
            if marked {
                self.write_slot(si, |x| x.status |= status::DEATHTOUCHED);
            }
        }
        for &(s, l) in &h.lives {
            if self.g.regions().seats.get(s).is_some_and(|x| x.life == 1) {
                self.set_life(s, l);
            }
        }
        for &(i, reserve) in &h.subjects {
            let live = !zone::bit(self.g.regions().pending_free, i);
            if live && let Some(p) = self.g.regions().pending.get_mut(i) {
                p.reserve = reserve;
            }
        }
        for &(i, controller) in &h.controllers {
            let live = !zone::bit(self.g.regions().lki_free, i);
            if live && let Some(l) = self.g.regions().lki.get_mut(i) {
                l.set_controller(controller);
            }
        }
    }

    /// After a verb that began a turn and stopped in its upkeep: the turn
    /// left in the step the mutation gives priority in (502.4, 514.3, 503.1).
    pub(in crate::run::engine) fn turn_mutation(&mut self, turns: u32) {
        let to = match self.mutation {
            Mutation::PriorityInUntap => UNTAP,
            Mutation::PriorityInCleanup => CLEANUP,
            Mutation::UpkeepWithoutPriority => DRAW,
            _ => return,
        };
        let began = self.log.of(EventKind::TurnBegin as u8) > turns;
        if !began || self.g.regions().turn_plan.cursor != UPKEEP {
            return;
        }
        self.g.regions().turn_plan.cursor = to;
        self.touched(None, None, gx_state::event::facet::TURN_PLAN);
    }

    /// [`Mutation::EventGroupDropped`]: clears the tagged event-group handle
    /// from `store.choices` on every stack ability so `Resolve` reads no event
    /// group (breaks the stack-carry path, CR 603.10).
    pub(in crate::run::engine) fn drop_event_groups(&mut self) {
        if self.mutation != Mutation::EventGroupDropped {
            return;
        }
        let r = self.g.regions();
        let stack = zone::segment(r.order, r.zones, r.index, zone::stack(r.n));
        let mut clear = Vec::new();
        for &slot in stack {
            let si = usize::from(slot);
            if let Some(off) = gx_state::event::emit::ability_group_word_offset(r.slots, r.choices, si)
                && let Some(s) = r.slots.get(si)
                && let Some((first, _)) = gx_state::event::stack_word::run(s.choice_at)
            {
                clear.push(first + off);
            }
        }
        for idx in clear {
            if let Some(w) = r.choices.get_mut(idx) {
                *w = 0;
            }
        }
    }

    /// The pool's cells, for [`Mutation::FreeCast`].
    pub(in crate::run::engine) fn pool_cells(&mut self, seat: usize) -> [u32; mana::CELLS] {
        let mut out = [0u32; mana::CELLS];
        if let Some(s) = self.g.regions().seats.get(seat) {
            for (i, c) in out.iter_mut().enumerate() {
                *c = mana::cell(&s.mana_pool, i);
            }
        }
        out
    }

    /// Gives back every unit a cast spent: the pool as before (601.2h broken).
    pub(in crate::run::engine) fn refund(&mut self, seat: u8, before: &[u32; mana::CELLS]) {
        if self.mutation != Mutation::FreeCast {
            return;
        }
        let now = self.pool_cells(seat as usize);
        for &c in before.iter().filter(|c| mana::count(**c) > 0) {
            let key = mana::key_of(c);
            let left: u16 = now
                .iter()
                .filter(|x| mana::key_of(**x) == key)
                .map(|x| mana::count(*x))
                .sum();
            let spent = mana::count(c).saturating_sub(left);
            if spent > 0 {
                let ev = Event::new(EventKind::AddMana, 0)
                    .with_seat(seat)
                    .with_c(mana::word(key, spent.min(255) as u8));
                let _ = self.emit(ev);
            }
        }
    }
}

impl<G: Layout> Game<G> {
    /// [`Mutation::CleanupNoRecheck`]: priority given in a cleanup step is
    /// passed by every seat at once, as an engine that read no action
    /// performed would give none, so the turn goes on past the cleanup.
    pub(in crate::run::engine) fn cleanup_mutation(&mut self) -> Result<(), crate::run::Refusal> {
        if self.mutation != Mutation::CleanupNoRecheck {
            return Ok(());
        }
        for _ in 0..16 {
            if self.g.regions().turn_plan.cursor != CLEANUP {
                return Ok(());
            }
            let Some(d) = self.pending()? else {
                return Ok(());
            };
            if d.kind != gx_core::control::DecisionKind::Priority {
                return Ok(());
            }
            let pass = crate::dsl::Action {
                seat: crate::dsl::Seat(d.answerer),
                verb: crate::dsl::Verb::Pass,
                args: Vec::new(),
            };
            let ans = super::super::verbs::Answer {
                want: gx_core::legal::code(gx_core::legal::class::PASS, 0),
                alt: None,
                kind: super::super::verbs::Kind::Verb,
            };
            self.answer(&pass, ans)?;
        }
        Ok(())
    }
}
