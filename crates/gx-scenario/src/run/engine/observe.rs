//! `gx-scenario::run::engine::observe`: the facts `CoreEngine` reads from the
//! store for `[expect]` (16-scenarios.md, the run loop's "engine observe").
//!
//! Observation never writes the run's state: counters are read through a
//! one-op `exec` with its own throwaway log and an empty tape.

mod amounts;
mod objects;

use super::{Game, Layout};
use crate::dsl::{Expect, Zone};
use crate::run::Observed;
use gx_state::event::EventKind;
use gx_state::store::{self, ObjRef};
use gx_state::zone::{self, status};

pub(super) fn check(ok: bool, got: String) -> Observed {
    if ok {
        Observed::Holds
    } else {
        Observed::Differs(got)
    }
}

use gx_core::legal::{class, code};

impl<G: Layout> Game<G> {
    /// `observe` for an `[expect]` line. It binds the `await` handles first, so the
    /// line, and a verb (`activate @h`) after it, reads the token (CR 111.1). A
    /// handle that still waits names no object, so no fact about it holds, a
    /// negative one (`stale`, `unattached`, `not-castable`) included.
    pub(super) fn expect(&mut self, e: &Expect) -> Observed {
        super::ext::bind_awaited(self);
        let waits = |h: &&str| {
            self.bound(h)
                .is_some_and(|b| b.obj.incarnation == super::ext::AWAITED)
        };
        match crate::run::expect_handles(e).into_iter().find(waits) {
            Some(h) => Observed::Differs(format!("no object for @{h} yet")),
            None => self.observe(e),
        }
    }

    pub(super) fn observe(&mut self, e: &Expect) -> Observed {
        match e {
            Expect::Life(s, v) => {
                let l = self
                    .g
                    .regions()
                    .seats
                    .get(s.0 as usize)
                    .map_or(0, |x| x.life);
                check(i64::from(l) == *v, format!("life {l}"))
            }
            Expect::Count(s, z, v) => self.count(s.0, *z, *v),
            Expect::Zone(h, z) => self.zone_of(h, *z),
            Expect::Stale(h) | Expect::Live(h) => match self.bound(h) {
                Some(b) => {
                    // CR 800.4a: a spell that only runs its text to the end has ceased to exist.
                    let r = self.g.regions();
                    let left = zone::left_seats(&r.header.seat_fields);
                    let live = store::resolve(r.slots, b.obj)
                        .is_some_and(|si| !zone::ceased(&r.slots[usize::from(si)], r.n, left));
                    check(live == matches!(e, Expect::Live(_)), format!("live {live}"))
                }
                None => Observed::Unknown,
            },
            Expect::Events(kind, v) => {
                let Some(k) = (0..128u8)
                    .filter_map(EventKind::from_u8)
                    .find(|k| k.name() == kind)
                else {
                    return Observed::Differs(format!("no event kind {kind}"));
                };
                let c = self.log.of(k as u8);
                check(c == *v, format!("{c} {kind}"))
            }
            Expect::Lost(s) | Expect::Alive(s) => {
                let left = self.g.regions().header.seat_fields[4] & (1 << s.0) != 0;
                check(left == matches!(e, Expect::Lost(_)), format!("left {left}"))
            }
            // A card that moved is read as its new object (CR 400.7), as
            // `zone` reads it: "it enters tapped" is a fact of the new one.
            Expect::Tapped(h) | Expect::Untapped(h) => {
                match self.live_slot(h).or_else(|| self.follow(h)) {
                    Some(si) => {
                        let t = self.g.regions().slots[si].status & status::TAPPED != 0;
                        check(t == matches!(e, Expect::Tapped(_)), format!("tapped {t}"))
                    }
                    None => Observed::Differs("no live object".into()),
                }
            }
            Expect::Damage(h, v) => self.on_live(h, |g, si| {
                let d = u32::from(g.g.regions().slots[si].damage);
                check(d == *v, format!("damage {d}"))
            }),
            Expect::Counter(h, kind, v) => self.counter(h, kind, *v),
            Expect::Combat(h, f) => self.combat_fact(h, *f),
            Expect::Castable(h, want) => self.plain_castable(h, *want),
            Expect::Offered(..)
            | Expect::Poison(..)
            | Expect::Rad(..)
            | Expect::Energy(..)
            | Expect::Experience(..)
            | Expect::Tickets(..)
            | Expect::Winner(..)
            | Expect::CmdDamage(..)
            | Expect::Deck(..)
            | Expect::Subtype(..) => self.observe_keyword(e),
            Expect::Token(h, name) => self.name_token(h, name),
            Expect::Ext(f) => self.ext_observe(f),
            Expect::TapeEmpty => check(self.tape.is_empty(), "tape not empty".into()),
            Expect::Pool(s, v) => {
                let u = self.pool_units(s.0 as usize);
                check(u == *v, format!("pool {u}"))
            }
            Expect::Power(..) | Expect::Toughness(..) => self.power_or_toughness(e),
            Expect::Loyalty(..) | Expect::Defense(..) => self.loyalty_or_defense(e),
            Expect::Decision(s, kind, step) => self.decision(*s, kind, step.as_deref()),
            Expect::Library(s, hs) => self.library_top(s.0, hs),
            Expect::Mode(h, v) => self.on_stack(h, |g, o| {
                // The mode word is a mask of the chosen modes (05).
                let m = g.choice_word(o, 0);
                check(m == *v, format!("mode mask {m:#b}"))
            }),
            Expect::Share(h, i, v) => self.on_stack(h, |g, o| {
                let s = gx_core::control::cast::share_of(&mut *g.g, o, *i as usize);
                check(u32::from(s) == *v, format!("share {s}"))
            }),
            Expect::NoDecision => match self.pending() {
                Ok(None) => Observed::Holds,
                Ok(Some(d)) => Observed::Differs(format!("p{} {:?}", d.answerer + 1, d.kind)),
                Err(e) => broken("no-decision", e),
            },
            Expect::AttachedTo(..) | Expect::Unattached(_) | Expect::Controller(..) => {
                self.link_fact(e)
            }
            Expect::ChosenType(..)
            | Expect::ChosenColour(..)
            | Expect::ChosenWord(..)
            | Expect::ChosenPlayer(..) => self.entry_choice(e),
            Expect::Picked(want) => self.picked(want),
        }
    }

    /// `castable` and `not-castable` ask about one play, the cast of the card's one face
    /// from its hand or the command zone (CR 601.2a). A card elsewhere, or one with more
    /// than one way to cast it, is cast by another action code, which this one never
    /// matches: such a line is an error, not a `not-castable` that holds on any engine.
    fn plain_castable(&mut self, h: &str, want: bool) -> Observed {
        use gx_view::ce::part::{Program, layout};
        let Some(si) = self.live_slot(h) else {
            return Observed::Differs("no live object".into());
        };
        let slot = self.g.regions().slots[si];
        let many = matches!(
            self.prog.layout(slot.card),
            layout::SPLIT
                | layout::MODAL
                | layout::ADVENTURE
                | layout::PROTOTYPE
                | layout::OMEN
                | layout::ROOM
                | layout::BESTOW
                | layout::MUTATE
        );
        let elsewhere = !matches!(self.zone_name(slot.zone), Some(Zone::Hand | Zone::Command));
        if many || elsewhere {
            return Observed::Broken(format!(
                "castable @{h} does not say which cast: use castable-face @{h} N [half|fused|aftermath|..], \
                 castable-yard, castable-turn, castable-impulse, castable-as, or offered cast @{h} as flashback"
            ));
        }
        match self.listed(code(
            class::CAST,
            gx_core::control::cast::operand(si as u16, 0, 0),
        )) {
            Ok(l) => check(l == want, format!("castable {l}")),
            Err(e) => broken("castable", e),
        }
    }

    /// Whether the word `w` is offered by a choice of a counter kind (CR 608.2d) or by an entry
    /// choice (CR 614.1c); `None` at any other question.
    fn word_offered(&mut self, w: &str) -> Result<Option<bool>, crate::run::Refusal> {
        if let Some(c) = self.counter_kind_code(w)? {
            return self.listed(c).map(Some);
        }
        if self.entry_choice_pending()?.is_none() {
            return Ok(None);
        }
        self.entry_choice_offered(w).map(Some)
    }

    /// Whether the pending entry choice offers the word `w`: a subtype id a
    /// `kind::TYPE` frame lists, a colour a `kind::COLOUR` frame lists
    /// (CR 614.1c, 614.12, 205.3m, 105.1), or an index a `kind::WORD` frame
    /// lists (CR 614.12b, 607.2f, 702.155b).
    fn entry_choice_offered(&mut self, w: &str) -> Result<bool, crate::run::Refusal> {
        let Some(kind) = self.entry_choice_pending()? else {
            return Ok(false);
        };
        if kind == gx_core::control::choose::kind::COLOUR {
            let Some(i) = gx_core::chosen::colour::index(w) else {
                return Ok(false);
            };
            return self.listed(code(class::CHOOSE, u32::from(i)));
        }
        if kind == gx_core::control::choose::kind::WORD {
            // A word has no rules meaning, so the option is its index; the
            // list says how many there are (two words, or a read-ahead
            // Saga's chapters, CR 702.155b).
            let Some(i) = w.parse::<u8>().ok() else {
                return Ok(false);
            };
            return self.listed(code(class::CHOOSE, u32::from(i)));
        }
        let Some(id) = self.prog.subtype_id(w) else {
            return Ok(false);
        };
        self.listed(code(class::CHOOSE, u32::from(id)))
    }

    /// `offered choose N` where the open question has numbered options (CR 608.2d), `code` their code.
    fn numbered(&mut self, code: Option<u32>, want: bool) -> Observed {
        match code.map(|c| self.listed(c)) {
            Some(Ok(got)) => check(got == want, format!("offered {got}")),
            Some(Err(e)) => broken("offered", e),
            None => Observed::Differs("no live object, or no attacker row".into()),
        }
    }

    /// A this-game count of seat `s`: its fact `of` is `v`.
    fn fact_count(
        &mut self,
        name: &str,
        s: crate::dsl::Seat,
        v: u32,
        of: fn(&gx_state::store::d01_store_identity_zones::SeatFacts) -> u16,
    ) -> Observed {
        let r = self.g.regions();
        let n = r.seat_facts.get(s.0 as usize).map_or(0, of);
        check(u32::from(n) == v, format!("{name} {n}"))
    }

    /// `chosen-type`, `chosen-colour` and `chosen-word`: the creature type,
    /// colour or word index the permanent chose as it entered (CR 614.1c,
    /// 614.12, 614.12b, 205.3m, 105.1, 607.2f), read from the mark on the
    /// object that is there now (CR 400.7).
    fn entry_choice(&mut self, e: &Expect) -> Observed {
        if let Expect::ChosenWord(h, want) = e {
            let Some(si) = self.live_slot(h).or_else(|| self.follow(h)) else {
                return Observed::Differs("no live object".into());
            };
            let got = gx_core::chosen::chosen_word(&mut *self.g, si);
            return check(got == Some(*want), format!("chosen word {got:?}"));
        }
        if let Expect::ChosenPlayer(h, want) = e {
            let Some(si) = self.live_slot(h).or_else(|| self.follow(h)) else {
                return Observed::Differs("no live object".into());
            };
            let got = gx_core::chosen::chosen_player(&mut *self.g, si);
            return check(got == Some(want.0), format!("chosen player {got:?}"));
        }
        let (h, want, is_type) = match e {
            Expect::ChosenType(h, w) => (h, w, true),
            Expect::ChosenColour(h, w) => (h, w, false),
            _ => return Observed::Unknown,
        };
        let Some(si) = self.live_slot(h).or_else(|| self.follow(h)) else {
            return Observed::Differs("no live object".into());
        };
        if is_type {
            let got = gx_core::chosen::chosen_type(&mut *self.g, si);
            let name = got.and_then(|id| self.prog.subtype_name(id));
            check(name == Some(want.as_str()), format!("chosen type {name:?}"))
        } else {
            let got = gx_core::chosen::chosen_colour(&mut *self.g, si);
            let word = got.and_then(gx_core::chosen::colour::word);
            check(
                word.is_some_and(|c| want.len() == 1 && want.starts_with(c)),
                format!("chosen colour {word:?}"),
            )
        }
    }

    /// `attached`, `unattached` and `controller`: facts read where the
    /// handle's card is now (`follow`).
    fn link_fact(&mut self, e: &Expect) -> Observed {
        match e {
            Expect::AttachedTo(a, h) => {
                let host = self.follow(h);
                match self.attached_slot(a) {
                    Ok(at) => check(at.is_some() && at == host, format!("attached to {at:?}")),
                    Err(o) => o,
                }
            }
            Expect::Unattached(a) => match self.attached_slot(a) {
                Ok(at) => check(at.is_none(), format!("attached to {at:?}")),
                Err(o) => o,
            },
            Expect::Controller(h, seat) => match self.follow(h) {
                Some(si) => {
                    let c = self.g.regions().slots.get(si).map(|s| s.controller());
                    check(c == Some(seat.0), format!("controller {c:?}"))
                }
                None => Observed::Differs("the card is in no zone".into()),
            },
            _ => Observed::Unknown,
        }
    }

    /// Whether slot `si` has subtype `name` (id `id`) after layer 4
    /// (CR 205.3a, 613.1d, 205.3m, 702.73a), with its cells for the report.
    fn has_subtype_entry(
        &mut self,
        si: usize,
        name: &str,
        id: Option<u16>,
    ) -> Option<(bool, gx_prog::filter::ObjectSubtypes)> {
        use gx_prog::subtype_kinds::{kind_of, ty};
        use gx_view::derive::Buffer;
        gx_view::chars::pull(&*self.g, &mut *self.d, &self.prog, &mut *self.walk).ok()?;
        let v = self.d.view();
        let e = gx_view::chars::get(&v, si)?;
        let st = gx_view::chars::subtypes(&self.prog, &e);
        let has = match id {
            Some(i) => gx_view::chars::has_subtype(&self.prog, &e, i),
            None => {
                e.flags & gx_view::chars::ch_flag::ALL_CREATURE_TYPES != 0
                    && kind_of(name) & (ty::CREATURE | ty::KINDRED) != 0
            }
        };
        Some((has, st))
    }

    /// The slot of the live object the handle's card is attached to, wherever
    /// the card is now (`follow`); `None` when it is attached to nothing live
    /// (CR 701.3, 400.7: a link to a departed host names nothing).
    fn attached_slot(&mut self, a: &str) -> Result<Option<usize>, Observed> {
        let Some(si) = self.follow(a) else {
            return Err(Observed::Differs("no card".into()));
        };
        let slots = self.g.regions().slots;
        let link = slots.get(si).map_or(ObjRef::NONE.to_u32(), |s| s.attached);
        Ok(gx_state::store::resolve(slots, ObjRef::from_u32(link)).map(usize::from))
    }

    /// `power` and `toughness`: the permanent's current values after the
    /// layers (CR 208.1).
    fn power_or_toughness(&mut self, e: &Expect) -> Observed {
        let (h, v) = match e {
            Expect::Power(h, v) | Expect::Toughness(h, v) => (h, v),
            _ => return Observed::Unknown,
        };
        let power = matches!(e, Expect::Power(..));
        self.on_live(h, |g, si| match g.pt(si) {
            Some((p, t)) => {
                let got = if power { p } else { t };
                check(i64::from(got) == *v, format!("{got}"))
            }
            None => Observed::Broken("power and toughness: chars failed".into()),
        })
    }

    /// Whether `seat`'s counter of kind `what`, read by `of`, is `want`.
    fn seat_count(
        &mut self,
        what: &str,
        seat: crate::dsl::Seat,
        want: u32,
        of: fn(&gx_state::store::d01_store_identity_zones::Seat) -> u16,
    ) -> Observed {
        let n = self.g.regions().seats.get(seat.0 as usize).map_or(0, of);
        check(u32::from(n) == want, format!("{what} {n}"))
    }

    /// `offered`, `not-offered`, `poison` and `winner` (16 "Grammar").
    fn observe_keyword(&mut self, e: &Expect) -> Observed {
        match e {
            Expect::Offered(want, verb, args) => {
                // `offered amount LO..HI` / `amount N`: the numbers an amount
                // choice lists (CR 510.1c, 702.19b, 601.2d).
                if let (crate::dsl::Verb::Choose, [crate::dsl::Arg::Word(w), rest @ ..]) =
                    (*verb, args.as_slice())
                    && w == "amount"
                {
                    return self.amounts_offered(*want, rest);
                }
                if let (crate::dsl::Verb::Choose, [crate::dsl::Arg::Name(name)]) =
                    (*verb, args.as_slice())
                {
                    return match self.name_choice_offered(name) {
                        Ok(got) => check(got == *want, format!("offered {got}")),
                        Err(e) => broken("offered", e),
                    };
                }
                // `offered choose Goblin` / `offered choose U` in an entry
                // choice (CR 614.1c, 205.3m, 105.1); `choose done` is the
                // library search's and names no subtype.
                if let (crate::dsl::Verb::Choose, [crate::dsl::Arg::Word(w)]) =
                    (*verb, args.as_slice())
                    && w != "done"
                {
                    match self.word_offered(w) {
                        Ok(Some(got)) => return check(got == *want, format!("offered {got}")),
                        Ok(None) => {}
                        Err(e) => return broken("offered", e),
                    }
                }
                // A number, yes or no at a question for a player, an object or a target names none. The number
                // of `offered mode N` is no word and asks for a mode.
                let number = match (*verb, args.as_slice()) {
                    (crate::dsl::Verb::Choose, [crate::dsl::Arg::Word(w)]) => match w.as_str() {
                        "yes" => Some(1),
                        "no" => Some(0),
                        digits => digits.parse().ok(),
                    },
                    _ => None,
                };
                let numbered = match number.map(|n| self.number_code(n)).transpose() {
                    Err(e) => return broken("offered", e),
                    Ok(code) => code,
                };
                match self.offered_codes(*verb, args) {
                    // An object that is gone, and that no slot stands for, is no option (CR 609.7a).
                    None if !*want && self.gone_choice(*verb, args) => Observed::Holds,
                    None => self.numbered(numbered, *want),
                    Some([a, b]) => match (self.listed(a), self.listed(b)) {
                        (Ok(x), Ok(y)) => check((x || y) == *want, format!("offered {}", x || y)),
                        (Err(e), _) | (_, Err(e)) => broken("offered", e),
                    },
                }
            }
            Expect::CmdDamage(s, h, v) => {
                let Some(si) = self.follow(h) else {
                    return Observed::Differs("no such card".into());
                };
                let row = 2 * self.n();
                let r = self.g.regions();
                let cell = r.slots.get(si).and_then(|x| {
                    let k = gx_state::event::emit::commander::index_of(x.cmdr)?;
                    r.cmd_damage
                        .get(s.0 as usize * row + 2 * x.owner() as usize + k)
                });
                match cell {
                    Some(&d) => check(u32::from(d) == *v, format!("cmd-damage {d}")),
                    None => Observed::Differs("not a commander".into()),
                }
            }
            Expect::Poison(s, v) => self.seat_count("poison", *s, *v, |x| x.poison),
            Expect::Rad(s, v) => self.seat_count("rad", *s, *v, |x| x.rad),
            Expect::Energy(s, v) => self.seat_count("energy", *s, *v, |x| x.energy),
            Expect::Tickets(s, v) => self.fact_count("tickets", *s, *v, |f| f.tickets),
            Expect::Experience(s, v) => self.fact_count("experience", *s, *v, |f| f.experience),
            Expect::Winner(s) => {
                use gx_state::store::d13_multiplayer::SeatHeader;
                let r = self.g.regions();
                let at = |o: usize| r.header.seat_fields.get(o).copied().unwrap_or(0);
                let over = at(core::mem::offset_of!(SeatHeader, flags))
                    & gx_core::control::GAME_OVER_FLAG
                    != 0;
                let w = at(core::mem::offset_of!(SeatHeader, winners));
                let want = s.map_or(0, |s| 1u8 << s.0);
                check(
                    over && w == want,
                    format!("game over {over}, winners {w:#b}"),
                )
            }
            Expect::Subtype(h, name, want) => {
                let id = self.prog.subtype_id(name);
                self.on_live(h, |g, si| match g.has_subtype_entry(si, name, id) {
                    Some((has, st)) => check(has == *want, format!("subtype ids {st:?}")),
                    // As power and toughness.
                    None => Observed::Broken("subtype: chars failed".into()),
                })
            }
            Expect::Deck(s, want) => match self.decks.get(usize::from(s.0)) {
                Some(v) => check(v == want, format!("deck {v}")),
                None => Observed::Unknown,
            },
            _ => Observed::Unknown,
        }
    }

    /// `token @h "NAME"`: binds `h` to the newest unnamed battlefield token `name` describes.
    fn name_token(&mut self, h: &str, name: &str) -> Observed {
        let (size, sub) = match name.split_once(' ') {
            Some((size, sub)) => (Some(size), Some(sub)),
            None if name.contains('/') => (Some(name), None),
            None => (None, Some(name)),
        };
        let size = match size.map(|s| s.split_once('/').map(|(p, t)| (p.parse(), t.parse()))) {
            None => None,
            Some(Some((Ok(p), Ok(t)))) => Some((p, t)),
            Some(_) => return Observed::Broken(format!("token: not a size in {name:?}")),
        };
        let id = sub.and_then(|w| self.prog.subtype_id(w));
        let mut newest = None;
        for si in self.unbound_tokens() {
            if size.is_some() && self.pt(si) != size {
                continue;
            }
            if let Some(w) = sub
                && !self
                    .has_subtype_entry(si, w, id)
                    .is_some_and(|(has, _)| has)
            {
                continue;
            }
            let at = self.g.regions().slots.get(si).map_or(0, |s| s.timestamp);
            if newest.is_none_or(|(best, _)| at > best) {
                newest = Some((at, si));
            }
        }
        match newest {
            Some((_, si)) if self.bind_slot(h, si) => Observed::Holds,
            _ => Observed::Differs(format!("no unnamed token {name:?}")),
        }
    }

    /// Loyalty and defense (CR 306.5, 310.4): the object's loyalty or defense
    /// counters while it is on the battlefield (CR 306.5c, 310.4c), and the
    /// number printed on its card in every other zone (CR 306.5a, 310.4a).
    fn loyalty_or_defense(&mut self, e: &Expect) -> Observed {
        let (h, want, loyalty) = match e {
            Expect::Loyalty(h, v) => (h, *v, true),
            Expect::Defense(h, v) => (h, *v, false),
            _ => return Observed::Unknown,
        };
        if let Err(err) = gx_view::chars::pull(&*self.g, &mut *self.d, &self.prog, &mut *self.walk)
        {
            return Observed::Broken(format!("loyalty: chars pull failed: {err:?}"));
        }
        let Some(si) = self.live_slot(h).or_else(|| self.follow(h)) else {
            return Observed::Differs("no live object".into());
        };
        let facts = self.g.facts();
        let got = if loyalty {
            objects::printed_or_counted(&facts, &self.prog, si, true)
        } else {
            objects::printed_or_counted(&facts, &self.prog, si, false)
        };
        let what = if loyalty { "loyalty" } else { "defense" };
        match got {
            Some(n) if i64::from(n) == want => Observed::Holds,
            Some(n) => Observed::Differs(format!("{what} {n}")),
            None => Observed::Broken(format!("{what}: no such slot")),
        }
    }

    /// Power and toughness after layer 7, from `chars` (CR 208, 613.4).
    pub(super) fn pt(&mut self, si: usize) -> Option<(i16, i16)> {
        use gx_view::derive::Buffer;
        gx_view::chars::pull(&*self.g, &mut *self.d, &self.prog, &mut *self.walk).ok()?;
        let v = self.d.view();
        Some((
            gx_view::chars::power(&v, si)?,
            gx_view::chars::toughness(&v, si)?,
        ))
    }

    /// `decision SEAT KIND [STEP]`: who is asked, what, and in which step.
    pub(super) fn decision(
        &mut self,
        s: crate::dsl::Seat,
        kind: &str,
        step: Option<&str>,
    ) -> Observed {
        // An optional `op` held at its choice is the pending decision (`may`).
        if let Some(m) = self.may {
            let ok = m.seat == s.0 && kind == "choose" && step.is_none();
            return check(ok, format!("p{} choose (op ... may)", m.seat + 1));
        }
        let d = match self.pending() {
            Ok(Some(d)) => d,
            Ok(None) => return Observed::Differs("no decision: the game is over".into()),
            Err(e) => return broken("decision", e),
        };
        let name = kind_name(d.kind);
        let cursor = usize::from(self.g.regions().turn_plan.cursor);
        let at = crate::dsl::STEPS.get(cursor).copied().unwrap_or("?");
        let ok = d.answerer == s.0 && name == kind && step.is_none_or(|w| w == at);
        check(ok, format!("p{} {name} in {at}", d.answerer + 1))
    }

    /// `picked @h... hidden...`: the objects the open APNAP round has
    /// picked so far, as the pending decision's seat sees them (CR 101.4b,
    /// 101.4a) through `gx_view::seat_view::round_picks`. A pick the seat
    /// knows must be the card its handle named; one 101.4a leaves face down
    /// must be `hidden` (shown as a card, never by its name). Compared as a
    /// multiset: 101.4b is about what the seat knows, not the slot order.
    /// In a vote each object has the number of its votes too, and for a vote
    /// for a word `picked N...` is the votes for each (CR 701.38).
    pub(super) fn picked(&mut self, want: &[crate::dsl::Pick]) -> Observed {
        use crate::dsl::Pick;
        let mut want_cards: Vec<(u16, u32)> = Vec::with_capacity(want.len());
        let mut words: Vec<u32> = Vec::new();
        for p in want {
            let (h, votes) = match p {
                Pick::Card(h, votes) => (h, *votes),
                Pick::Hidden => {
                    want_cards.push((gx_view::seat_view::UNKNOWN_CARD, 0));
                    continue;
                }
                Pick::Word(n) => {
                    words.push(*n);
                    continue;
                }
            };
            let Some(b) = self.bound(h) else {
                return Observed::Differs(format!("@{h} is not named in [setup]"));
            };
            want_cards.push((b.card, votes));
        }
        let d = match self.pending() {
            Ok(Some(d)) => d,
            Ok(None) => return Observed::Differs("no decision: the game is over".into()),
            Err(e) => return broken("picked", e),
        };
        let n = self.n();
        let mut got: Vec<(u16, u32)> = Vec::new();
        {
            let r = self.g.regions();
            let Some(f) = gx_core::control::frame_at(r.frames, r.control.used, d.frame) else {
                return Observed::Differs("the decision's frame is gone".into());
            };
            let at = usize::from(f.at);
            if !words.is_empty() {
                let told = gx_view::seat_view::word_votes(r.frames, at, words.len());
                let told: Option<Vec<u32>> = told.map(Iterator::collect);
                let ok = told.as_ref() == Some(&words) && want_cards.is_empty();
                return check(ok, format!("votes {told:?}"));
            }
            let seat = d.answerer;
            let Some(count) = gx_view::seat_view::round_picks(
                r.frames,
                at,
                r.slots,
                seat,
                n,
                |_, card, votes| got.push((card, votes)),
            ) else {
                return Observed::Differs("the decision is no APNAP round over objects".into());
            };
            if count != got.len() {
                return Observed::Broken("round_picks counted its own calls wrong".into());
            }
        }
        want_cards.sort_unstable();
        got.sort_unstable();
        let ok = want_cards == got;
        let shown: Vec<String> = got
            .iter()
            .map(|&(c, votes)| match votes {
                0 => self.card_word(c),
                n => format!("{} {n}", self.card_word(c)),
            })
            .collect();
        check(ok, format!("picked {}: {}", got.len(), shown.join(", ")))
    }

    /// A card id as a scenario word: its handle when one names it, else
    /// "a card" for a face-down pick (CR 101.4a), else its number.
    fn card_word(&self, card: u16) -> String {
        if card == gx_view::seat_view::UNKNOWN_CARD {
            return "a card".into();
        }
        match self.handles.iter().find(|(_, b)| b.card == card) {
            Some((h, _)) => format!("@{h}"),
            None => format!("card {card}"),
        }
    }
}

/// A decision kind's scenario word (16 "Grammar": `decision SEAT KIND`).
pub(super) fn kind_name(k: gx_core::control::DecisionKind) -> &'static str {
    use gx_core::control::DecisionKind as K;
    match k {
        K::Priority => "priority",
        K::Choose => "choose",
        K::TriggerOrder => "trigger-order",
        K::DeclareAttackers => "attackers",
        K::DeclareBlockers => "blockers",
        K::Mulligan => "mulligan",
    }
}

/// An engine error met while observing (F36): the scenario fails, it is
/// never counted `dry`.
pub(super) fn broken(what: &str, e: crate::run::Refusal) -> Observed {
    Observed::Broken(format!("{what}: the engine failed while observing: {e}"))
}
