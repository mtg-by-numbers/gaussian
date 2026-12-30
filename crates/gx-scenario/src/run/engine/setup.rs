//! `gx-scenario::run::engine::setup`: a scenario's game built from its
//! header and `[setup]` lines (docs/hld/16-scenarios.md, "Grammar"): the
//! store, the seats, the cards and the turn.

use gx_view::derive::Program;

use super::*;

impl<G: Layout> Game<G> {
    pub(super) fn new(sc: &Scenario, mutation: Mutation, prog: impl Into<Prog>) -> Self {
        let prog = prog.into();
        // Object counter kinds the checks read (gx-view sba_cand::counter);
        // `PlusCountersUnread` files +1/+1 under another (0x41: no rules
        // meaning, and clear of every id `sba_cand::counter` defines).
        use gx_view::sba_cand::counter as obj;
        let minus = obj::MINUS_ONE;
        let plus = if mutation == Mutation::PlusCountersUnread {
            0x41
        } else {
            obj::PLUS_ONE
        };
        let unread = mutation == Mutation::FinalityIgnored;
        let finality = if unread { 0x42 } else { obj::FINALITY };
        let counters = [
            ("poison", counter::POISON),
            ("rad", counter::RAD),
            ("energy", counter::ENERGY),
            ("experience", counter::EXPERIENCE),
            ("ticket", counter::TICKETS),
            ("+1/+1", plus),
            ("-1/-1", minus),
            ("loyalty", obj::LOYALTY),
            ("defense", obj::DEFENSE),
            ("stun", obj::STUN),
            ("page", obj::PAGE),
            ("shield", obj::SHIELD),
            ("finality", finality),
            ("hone", obj::HONE),
            ("lore", obj::LORE),
            ("level", obj::LEVEL),
            ("charge", obj::CHARGE),
            ("gold", obj::GOLD),
            ("soul", obj::SOUL),
            ("incubation", obj::INCUBATION),
            ("fellowship", obj::FELLOWSHIP),
            ("divinity", obj::DIVINITY),
            ("revival", obj::REVIVAL),
            ("wish", obj::WISH),
            ("bait", obj::BAIT),
            ("stash", obj::STASH),
            ("time", obj::TIME),
        ];
        Game {
            g: G::fresh(),
            d: G::fresh_derived(),
            walk: G::fresh_walk(),
            log: Counts::with_seats(sc.seats),
            tape: ScenarioTape::default(),
            seats: sc.seats,
            handles: BTreeMap::new(),
            cmdr_handles: Vec::new(),
            pinned_handles: BTreeSet::new(),
            awaited_abilities: BTreeMap::new(),
            melds: BTreeMap::new(),
            cards: 0,
            counters: counters
                .iter()
                .map(|(k, v)| (k.to_string(), *v))
                .chain(obj::PT_COUNTERS.iter().map(|&(k, id, _, _)| (k.into(), id)))
                .chain(program::keyword_counters(mutation))
                .chain(plain_counters())
                .chain(rare_counters(&prog))
                .collect(),
            staged: vec![Event::ZERO; G::SLOTS / 2].into_boxed_slice(),
            payload: vec![0u16; 1024].into_boxed_slice(),
            mutation,
            hooks: mutant::HookPlan::of(mutation),
            dealing: false,
            prog,
            decks: Vec::new(),
            may: None,
            abilities: sc.defs.iter().map(|d| d.item.ability.clone()).collect(),
            copy: G::fresh(),
            whole: vec![0u8; G::BLOB_BYTES].into_boxed_slice(),
            redacted: vec![0u8; G::BLOB_BYTES].into_boxed_slice(),
            room: Box::new(gx_blob::redact::Room::ZERO),
            viewed: vec![0u8; G::BLOB_BYTES].into_boxed_slice(),
            deferred: 0,
            pending_scry_bottom: None,
            initial: (0, 0),
            auto_flex: false,
            flex_later: [0; 6],
        }
    }

    /// Builds the game; a refusal carries the line of the setup statement
    /// that caused it, 0 for the header (16 "The run loop").
    #[cfg(test)]
    pub(super) fn setup(sc: &Scenario, mutation: Mutation) -> Result<Self, Lined<Refusal>> {
        Self::setup_with_rng(sc, mutation, None)
    }

    /// Builds the game, optionally enabling the deterministic RNG fallback on
    /// its tape before any setup shuffles or draws run.
    pub(super) fn setup_with_rng(
        sc: &Scenario,
        mutation: Mutation,
        rng_fallback: Option<u64>,
    ) -> Result<Self, Lined<Refusal>> {
        let mut prog = if sc.defs.iter().any(|d| d.item.oracle.is_some()) {
            Prog::Real(Box::new(oracle::build(&sc.defs, mutation)?))
        } else {
            let defs: Vec<&dsl::Def> = sc.defs.iter().map(|d| &d.item).collect();
            let p = ScenarioProgram::new(&defs, mutation).map_err(|(i, e)| {
                let line = sc.defs.get(i).map_or(0, |d| d.line);
                let r = match e.strip_prefix("not-impl: ") {
                    Some(m) => not_impl(m),
                    None => refused(e),
                };
                at(line)(r)
            })?;
            Prog::from(p)
        };
        prog.collect_choosable_names(&sc.setup);
        let first = prog.first_free();
        let mut gm = Self::new(sc, mutation, prog);
        gm.cards = first;
        gm.tape.skip_shuffles = mutation == Mutation::ShuffleSkipped;
        if let Some(seed) = rng_fallback {
            gm.tape.enable_rng_fallback(seed);
        }
        for st in &sc.setup {
            if let Setup::Tape(t) = &st.item {
                gm.tape
                    .push(Rec::of(&gm.mutate_tape(t), sc.seats).map_err(at(st.line))?);
            }
        }
        if !(1..=gm.n()).contains(&(sc.seats as usize)) {
            let n = gm.n();
            return Err(at(0)(refused(format!(
                "seats {} on a {n}-seat store",
                sc.seats
            ))));
        }
        // CR 103.4, 119.1: starting life is the format row's (F23).
        let row = format_row(&sc.format).ok_or_else(|| {
            at(0)(refused(format!(
                "format {:?} is not a format row",
                sc.format
            )))
        })?;
        let format_life = gx_prog::format::format(row).map_or(20, |f| i32::from(f.life(sc.seats)));
        let life =
            super::mutant::cr_8_903::start_life(mutation, row, sc.seats).unwrap_or(format_life);
        let life = mutation.ext_start_life(row, sc.seats, life);
        gm.decks = deck::verdicts(sc, row, mutation, gm.prog.deck_facts());
        // A written position has no `GameSetup`: its header takes the seat
        // count and format row directly (13-seat-header bytes 0 and 6).
        gm.g.regions().header.seat_fields[0] = sc.seats;
        if let Some(b) = gm.g.regions().header.seat_fields.get_mut(6) {
            *b = row;
        }
        gm.touched(None, None, facet::TURN | facet::CONTROL);
        if sc.start == dsl::Start::Game {
            let override_life = if life != format_life {
                u32::try_from(life).unwrap_or(0)
            } else {
                0
            };
            gm.dealing = true;
            gm.start_game(sc, row, override_life)?;
        } else {
            for s in 0..sc.seats as usize {
                gm.set_life(s, life);
                gm.record_start_life(s, life);
            }
            gm.position(sc)?;
            gm.name_day_night(sc);
            gm.replace_setup();
        }
        gm.log.clear(); // `events` counts from the first action (16)
        let r = gm.g.regions();
        let libraries = (0..sc.seats).flat_map(|s| {
            let cards = zone::segment(r.order, r.zones, r.index, zone::library(usize::from(s)));
            cards.iter().map(move |&c| (c, s))
        });
        gm.log.libraries(libraries.collect());
        Ok(gm)
    }

    /// The `[setup]` statements of a game set up at a position.
    pub(super) fn position(&mut self, sc: &Scenario) -> Result<(), Lined<Refusal>> {
        let mut priority = None;
        let mut commanders = [0u8; 8];
        for st in &sc.setup {
            let r = match &st.item {
                Setup::Life(s, n) => int32(*n, "life").map(|v| self.set_life(s.0 as usize, v)),
                Setup::Rad(s, n) => self.seat_counters(*s, gx_state::event::counter::RAD, *n),
                Setup::Poison(s, n) => self.seat_counters(*s, gx_state::event::counter::POISON, *n),
                Setup::Energy(s, n) => self.seat_counters(*s, gx_state::event::counter::ENERGY, *n),
                Setup::Experience(s, n) => {
                    self.seat_counters(*s, gx_state::event::counter::EXPERIENCE, *n)
                }
                Setup::Tickets(s, n) => {
                    self.seat_counters(*s, gx_state::event::counter::TICKETS, *n)
                }
                Setup::SpellsCast(s, n) => {
                    let i = s.0 as usize;
                    if let Some(h) = self.g.regions().history.get_mut(i) {
                        h[gx_state::event::tally::CASTS] = *n;
                        let f = gx_state::event::tally::facet_of(gx_state::event::tally::CASTS);
                        self.touched(None, Some(i), f);
                    }
                    Ok(())
                }
                Setup::LandsPlayed(s, n) => {
                    let i = s.0 as usize;
                    if let Some(seat) = self.g.regions().seats.get_mut(i) {
                        seat.lands_played = *n;
                        self.touched(None, Some(i), facet::TALLY);
                    }
                    Ok(())
                }
                Setup::Card {
                    owner,
                    zone: z,
                    name,
                    copies,
                    handle,
                    flags,
                } => {
                    let cmdr = flags.iter().any(|f| matches!(f, Flag::Commander));
                    if cmdr && *copies > 1 {
                        Err(refused("commander card cannot have multiple copies"))
                    } else {
                        let b = self.cards(owner.0, *z, name, *copies, handle.as_deref(), flags);
                        b.and_then(|first| {
                            if !cmdr {
                                return Ok(());
                            }
                            let k = commanders.get_mut(owner.0 as usize).map_or(3, |n| {
                                *n += 1;
                                *n
                            });
                            self.mark_commander(owner.0, first, handle.as_deref(), k, 0)
                        })
                    }
                }
                Setup::Commander {
                    owner,
                    name,
                    handle,
                    zone: z,
                    chosen,
                } => {
                    let k = commanders.get_mut(owner.0 as usize).map_or(3, |k| {
                        *k += 1;
                        *k
                    });
                    let chosen = mutant::cr_8_903::chosen(self.mutation, *chosen);
                    self.commander(owner.0, name, handle.as_deref(), k, *z, chosen)
                }
                Setup::Turn { seat, step, number } => {
                    self.turn(seat.0, step, *number);
                    Ok(())
                }
                Setup::Priority(s, passed) => {
                    priority = Some((s.0, *passed));
                    Ok(())
                }
                Setup::Tape(_) => Ok(()),
                Setup::Mana(s, m) => self.add_mana(s.0, m),
                // A sideboard card is outside the game (CR 100.4): only the
                // deck check reads it (`deck::sideboard`), as it reads the
                // deck-construction abilities (CR 113.6n, 903.5e).
                Setup::Ext(f) if deck::deck_only(f.word) => Ok(()),
                Setup::Ext(f) => self.ext_setup(f),
            };
            r.map_err(at(st.line))?;
        }
        // `priority` holds whichever order the lines came in (16 imposes none).
        if let Some((p, passed)) = priority {
            if usize::from(passed) >= self.seats as usize {
                return Err(at(0)(refused("priority passed count past live seats")));
            }
            self.g.regions().header.seat_fields[3] = p;
            self.initial.0 = passed;
            self.touched(None, None, facet::TURN | facet::CONTROL);
        }
        Ok(())
    }

    /// CR 702.145d, 702.145g: a position that names no day or night, with a
    /// daybound permanent on the battlefield, is day (a nightbound one alone:
    /// night), as the rule would already have made it. A `day-night` line of
    /// the scenario, `neither` too, is kept.
    fn name_day_night(&mut self, sc: &Scenario) {
        use gx_prog::enter::bound as kw;
        use gx_state::event::emit::face_change::day_night as dn;
        use gx_state::zone::{self, status};
        use gx_view::derive::Program;
        let named = sc
            .setup
            .iter()
            .any(|s| matches!(&s.item, Setup::Ext(f) if f.word == "day-night"));
        if named || self.g.regions().header.day_night != dn::NEITHER {
            return;
        }
        let mut seen = kw::NONE;
        {
            let r = self.g.regions();
            for &si in zone::segment(r.order, r.zones, r.index, zone::battlefield(r.n)) {
                let Some(s) = r.slots.get(usize::from(si)) else {
                    continue;
                };
                if s.status & (status::PHASED_OUT | status::FACE_DOWN) != 0 {
                    continue;
                }
                let k = self.prog.entry(s.card, s.face).bound;
                if k == kw::DAY || (k == kw::NIGHT && seen == kw::NONE) {
                    seen = k;
                }
            }
        }
        let to = match seen {
            kw::DAY => dn::DAY,
            kw::NIGHT => dn::NIGHT,
            _ => return,
        };
        self.g.regions().header.day_night = to;
        self.touched(None, None, facet::TURN);
    }

    /// `rad SEAT N`: `n` counters of seat-counter kind `id` on that seat, as
    /// one `AddCounters` (CR 122.1i; the seat is the event's seat, 03).
    pub(super) fn seat_counters(
        &mut self,
        s: crate::dsl::Seat,
        id: u8,
        n: u32,
    ) -> Result<(), Refusal> {
        if n == 0 {
            return Ok(());
        }
        let n = u16::try_from(n).map_err(|_| refused(format!("counter {id} past 65535")))?;
        let ev = Event::new(EventKind::AddCounters, 0)
            .with_seat(s.0)
            .with_c(u32::from(id) | u32::from(n) << 8);
        self.emit(ev).map(|_| ())
    }

    /// A starting life total: a write, not a gain or loss (CR 103.4, 119.1),
    /// so it moves no this-turn tally.
    pub(super) fn set_life(&mut self, seat: usize, life: i32) {
        if let Some(s) = self.g.regions().seats.get_mut(seat) {
            s.life = life;
            self.touched(None, Some(seat), facet::LIFE);
        }
    }

    /// Records `seat`'s starting life total in its facts (`START_LIFE`,
    /// `gx_state::facts`), as the `GameSetup` batch does in a dealt game
    /// (CR 103.4, 119.1): a written position has no `GameSetup`, so a
    /// condition over the start needs the base recorded here.
    pub(super) fn record_start_life(&mut self, seat: usize, life: i32) {
        let Ok(life) = u8::try_from(life) else {
            return;
        };
        if let Some(f) = self.g.regions().seat_facts.get_mut(seat) {
            f.start_life = life;
            self.touched(None, Some(seat), facet::DESIGNATION);
        }
    }

    pub(super) fn cards(
        &mut self,
        owner: u8,
        z: Zone,
        name: &str,
        copies: u32,
        handle: Option<&str>,
        flags: &[Flag],
    ) -> Result<Bound, Refusal> {
        // CR 108.4a: only the battlefield and the stack have controllers.
        if !matches!(z, Zone::Battlefield | Zone::Stack)
            && flags.iter().any(|f| matches!(f, Flag::Controller(_)))
        {
            return Err(refused(format!(
                "controller in {z:?}: only a permanent or a stack object has one"
            )));
        }
        if z != Zone::Battlefield
            && flags
                .iter()
                .any(|f| matches!(f, Flag::PhasedOut | Flag::BackFace))
        {
            return Err(refused(format!(
                "phased-out or back-face in {z:?}: only a permanent on the battlefield"
            )));
        }
        let to = self.zone_number(z, owner as usize);
        let mut first = None;
        for i in 0..copies.max(1) {
            let b = self.create(owner, to, name)?;
            if i == 0 {
                first = Some(b);
                if let Some(h) = handle {
                    self.handles.insert(h.to_string(), b);
                }
            }
            self.flags(b.obj, flags)?;
            // CR 310.9a: a non-Siege battle set up directly on the battlefield
            // starts with its controller as its protector.
            if z == Zone::Battlefield {
                let si = b.obj.slot as usize;
                let (card, face, ctl) = {
                    let s = self.g.regions().slots[si];
                    (s.card, s.face, s.controller())
                };
                let is_battle =
                    gx_view::ce::part::Program::face(&self.prog, card, face).types & (1 << 1) != 0;
                let siege_id = gx_view::ce::part::Program::siege_subtype(&self.prog);
                let is_siege = siege_id != 0
                    && gx_view::ce::part::Program::subtypes(&self.prog, card, face)
                        .contains(&siege_id);
                if is_battle && !is_siege {
                    self.write_slot(si, |s| {
                        s.cmdr = gx_state::event::emit::with_protector(s.cmdr, Some(ctl));
                    });
                }
            }
            // A card set up on the stack is a spell (CR 112.1): it resolves
            // with its def's spell routine, as `PushSpell` would name it.
            if let (Zone::Stack, Some(row)) = (z, self.prog.def_of(name)) {
                let routine = u16::try_from(row + 1).unwrap_or(u16::MAX);
                self.write_slot(b.obj.slot as usize, |s| s.stack_ability = routine);
            }
        }
        first.ok_or_else(|| refused("no card created"))
    }

    /// A prevention shield on `seat`'s damage written into the first free
    /// shield row: `amount` of it, or all of it, ending at its first use
    /// when `once` (CR 615.7, 615.8).
    pub(super) fn add_shield(
        &mut self,
        seat: u8,
        amount: Option<u32>,
        once: bool,
    ) -> Result<(), Refusal> {
        use gx_state::event::emit::shield_flag;
        use gx_state::store::d07_replacement::Shield;
        let remaining = match amount {
            None => 0xFFFF,
            Some(n) => u16::try_from(n).map_err(|_| refused("a shield amount is below 65535"))?,
        };
        let r = self.g.regions();
        let row = (0..r.shields.len())
            .find(|&k| {
                r.shields_free
                    .get(k / 32)
                    .is_some_and(|w| w & (1 << (k % 32)) != 0)
            })
            .ok_or_else(|| refused("no free shield row"))?;
        r.shields[row] = Shield {
            recipient: u32::from(seat),
            source: u32::from(seat),
            remaining,
            flags: if once && self.mutation != Mutation::ShieldNeverOnce {
                shield_flag::ONCE
            } else {
                0
            },
            ..Shield::ZERO
        };
        r.shields_free[row / 32] &= !(1 << (row % 32));
        self.touched(None, None, facet::SHIELDS);
        Ok(())
    }

    /// A regeneration shield on `obj` written into the first free shield row:
    /// its next destruction is replaced with tap, clear damage and remove from
    /// combat (CR 701.19a).
    pub(super) fn add_regen_shield(&mut self, obj: ObjRef) -> Result<(), Refusal> {
        use gx_state::event::emit::shield_flag;
        use gx_state::store::d07_replacement::Shield;
        let r = self.g.regions();
        let row = (0..r.shields.len())
            .find(|&k| {
                r.shields_free
                    .get(k / 32)
                    .is_some_and(|w| w & (1 << (k % 32)) != 0)
            })
            .ok_or_else(|| refused("no free shield row"))?;
        let id = obj.to_u32();
        let (remaining, flags) = match self.mutation {
            Mutation::RegenIgnored => (0, 0),
            Mutation::RegenNeverOnce => (0xFFFF, shield_flag::REGENERATION),
            _ => (1, shield_flag::REGENERATION | shield_flag::ONCE),
        };
        r.shields[row] = Shield {
            recipient: id,
            source: id,
            remaining,
            flags,
            ..Shield::ZERO
        };
        r.shields_free[row / 32] &= !(1 << (row % 32));
        self.touched(None, None, facet::SHIELDS);
        Ok(())
    }

    pub(super) fn turn(&mut self, seat: u8, step: &str, number: u32) {
        let cursor = dsl::STEPS.iter().position(|s| *s == step).unwrap_or(0);
        let r = self.g.regions();
        r.turn_plan.turn_no = number.max(1);
        r.turn_plan.active = seat;
        r.turn_plan.cursor = cursor as u8;
        if cursor >= 4
            && let Some(p) = r.combat.get_mut(gx_state::event::emit::combat_at::PHASE_IX)
        {
            *p = 1;
        }
        r.header.seat_fields[1] = seat;
        r.header.seat_fields[2] = seat;
        r.header.seat_fields[3] = seat;
        self.touched(None, None, facet::TURN | facet::CONTROL | facet::TURN_PLAN);
    }
}

/// The scenario names of the rare counter names the program's cards use (`Program::rare_counters`).
fn rare_counters(prog: &Prog) -> impl Iterator<Item = (String, u8)> {
    use gx_front::ir::effect::{RARE_COUNTERS, RARE_PLACES};
    let names = prog.rare_counters().iter().zip(RARE_PLACES);
    names.filter_map(|(&i, id)| Some((RARE_COUNTERS.get(usize::from(i))?.to_lowercase(), id)))
}

/// The scenario names of the counters with no rules meaning of their own
/// (CR 122.1): `oil`, `quest`, ..., each the kind's counter-pool id.
fn plain_counters() -> impl Iterator<Item = (String, u8)> {
    gx_front::ir::effect::PLAIN_COUNTERS
        .iter()
        .zip(0u8..)
        .filter_map(|(n, i)| {
            gx_front::ir::effect::plain_counter_id(i).map(|id| (n.to_lowercase(), id))
        })
}
