//! `gx-scenario::run::engine::observe`: the facts `CoreEngine` reads from the
//! store for `[expect]` (16-scenarios.md, the run loop's "engine observe").
//!
//! Observation never writes the run's state: counters are read through a
//! one-op `exec` with its own throwaway log and an empty tape.

use super::tape::ScenarioTape;
use super::{Counts, Game, Layout};
use crate::dsl::{Expect, Zone};
use crate::run::Observed;
use gx_core::exec::{Context, Exec, Routine, Work};
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::op::{Arg as OpArg, Instr, Opcode};
use gx_state::event::EventKind;
use gx_state::journal::Full;
use gx_state::store::{self, ObjRef};
use gx_state::zone::{self, status};

fn check(ok: bool, got: String) -> Observed {
    if ok {
        Observed::Holds
    } else {
        Observed::Differs(got)
    }
}

use gx_core::legal::{class, code};

impl<G: Layout> Game<G> {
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
                    let live = store::resolve(self.g.regions().slots, b.obj).is_some();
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
            Expect::Castable(h, want) => match self.live_slot(h) {
                None => Observed::Differs("no live object".into()),
                Some(si) => match self.listed(code(
                    class::CAST,
                    gx_core::control::cast::operand(si as u16, 0, 0),
                )) {
                    Ok(l) => check(l == *want, format!("castable {l}")),
                    Err(e) => broken("castable", e),
                },
            },
            Expect::Offered(..)
            | Expect::Poison(..)
            | Expect::Rad(..)
            | Expect::Winner(..)
            | Expect::CmdDamage(..)
            | Expect::Deck(..)
            | Expect::Subtype(..) => self.observe_keyword(e),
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
            Expect::ChosenType(..) | Expect::ChosenColour(..) | Expect::ChosenWord(..) => {
                self.entry_choice(e)
            }
            Expect::Picked(want) => self.picked(want),
        }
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

    /// `offered`, `not-offered`, `poison` and `winner` (16 "Grammar").
    fn observe_keyword(&mut self, e: &Expect) -> Observed {
        match e {
            Expect::Offered(want, verb, args) => {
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
                    match self.entry_choice_pending() {
                        Ok(Some(_)) => {
                            return match self.entry_choice_offered(w) {
                                Ok(got) => check(got == *want, format!("offered {got}")),
                                Err(e) => broken("offered", e),
                            };
                        }
                        Ok(None) => {}
                        Err(e) => return broken("offered", e),
                    }
                }
                match self.offered_codes(*verb, args) {
                    None => Observed::Differs("no live object, or no attacker row".into()),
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
            Expect::Poison(s, v) => {
                let p = self
                    .g
                    .regions()
                    .seats
                    .get(s.0 as usize)
                    .map_or(0, |x| x.poison);
                check(u32::from(p) == *v, format!("poison {p}"))
            }
            Expect::Rad(s, v) => {
                let r = self
                    .g
                    .regions()
                    .seats
                    .get(s.0 as usize)
                    .map_or(0, |x| x.rad);
                check(u32::from(r) == *v, format!("rad {r}"))
            }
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
                    // As power and toughness (REVIEW-328 F6).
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
            printed_or_counted(&facts, &self.prog, si, true)
        } else {
            printed_or_counted(&facts, &self.prog, si, false)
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
    pub(super) fn picked(&mut self, want: &[crate::dsl::Pick]) -> Observed {
        use crate::dsl::Pick;
        let mut want_cards: Vec<u16> = Vec::with_capacity(want.len());
        for p in want {
            let Pick::Card(h) = p else {
                want_cards.push(gx_view::seat_view::UNKNOWN_CARD);
                continue;
            };
            let Some(b) = self.bound(h) else {
                return Observed::Differs(format!("@{h} is not named in [setup]"));
            };
            want_cards.push(b.card);
        }
        let d = match self.pending() {
            Ok(Some(d)) => d,
            Ok(None) => return Observed::Differs("no decision: the game is over".into()),
            Err(e) => return broken("picked", e),
        };
        let n = self.n();
        let mut got: Vec<u16> = Vec::new();
        {
            let r = self.g.regions();
            let Some(f) = gx_core::control::frame_at(r.frames, r.control.used, d.frame) else {
                return Observed::Differs("the decision's frame is gone".into());
            };
            let at = usize::from(f.at);
            let Some(count) =
                gx_view::seat_view::round_picks(r.frames, at, r.slots, d.answerer, n, |_, card| {
                    got.push(card)
                })
            else {
                return Observed::Differs("the decision is no APNAP round over objects".into());
            };
            if count != got.len() {
                return Observed::Broken("round_picks counted its own calls wrong".into());
            }
        }
        want_cards.sort_unstable();
        got.sort_unstable();
        let ok = want_cards == got;
        let shown: Vec<String> = got.iter().map(|&c| self.card_word(c)).collect();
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

impl<G: Layout> Game<G> {
    /// A fact about the live object a handle named; a stale handle differs (CR 400.7).
    /// A fact about the object a handle named: the setup object while it is
    /// still live, else the slot that holds the handle's card now (`follow`,
    /// CR 400.7: a move makes a new object, so the setup reference goes stale,
    /// as `zone` and `tapped` already read it).
    fn on_live(&mut self, h: &str, f: impl FnOnce(&mut Self, usize) -> Observed) -> Observed {
        match self.live_slot(h).or_else(|| self.follow(h)) {
            Some(si) => f(self, si),
            None => Observed::Differs("no live object".into()),
        }
    }

    /// A fact about the stack object the handle's card is now (CR 601.2a:
    /// a cast moves the card, so the setup reference is stale).
    fn on_stack(&mut self, h: &str, f: impl FnOnce(&mut Self, ObjRef) -> Observed) -> Observed {
        let Some(si) = self.follow(h) else {
            return Observed::Differs("the card is in no zone".into());
        };
        let n = self.n();
        let s = self.g.regions().slots[si];
        if s.zone != zone::stack(n) {
            return Observed::Differs("not on the stack".into());
        }
        let o = ObjRef {
            slot: si as u16,
            incarnation: s.incarnation,
        };
        f(self, o)
    }

    /// `library SEAT @h...`: the library's top cards are the handles' cards,
    /// in order, found by card id (a shuffle permutes slots, D20).
    fn library_top(&mut self, seat: u8, hs: &[String]) -> Observed {
        let want: Vec<Option<u16>> = hs.iter().map(|h| self.bound(h).map(|b| b.card)).collect();
        let zn = zone::library(seat as usize);
        let r = self.g.regions();
        let got: Vec<u16> = zone::segment(r.order, r.zones, r.index, zn)
            .iter()
            .take(hs.len())
            .filter_map(|&sl| r.slots.get(sl as usize).map(|s| s.card))
            .collect();
        let ok = got.len() == want.len() && got.iter().zip(&want).all(|(g, w)| Some(*g) == *w);
        check(ok, format!("top card ids {got:?}"))
    }

    /// Word `w` of a stack object's choice run (05: the mode word, then
    /// the shares), 0 when it has none.
    fn choice_word(&mut self, o: ObjRef, w: usize) -> u32 {
        use gx_state::event::stack_word;
        let r = self.g.regions();
        r.slots
            .get(o.slot as usize)
            .and_then(|s| stack_word::run(s.choice_at))
            .filter(|&(_, n)| w < n)
            .and_then(|(first, _)| r.choices.get(first + w).copied())
            .unwrap_or(0)
    }

    fn count(&mut self, seat: u8, z: Zone, v: u32) -> Observed {
        use gx_view::derive::Buffer;
        let zn = self.zone_number(z, seat as usize);
        let seg: Vec<u16> = {
            let r = self.g.regions();
            zone::segment(r.order, r.zones, r.index, zn).to_vec()
        };
        let c = match z {
            Zone::Library | Zone::Hand | Zone::Graveyard => seg.len(),
            // CR 108.4, 110.2: the battlefield and the stack count what the
            // seat controls after layer 2 (D12, REVIEW-main F38); exile and
            // the command zone, where nothing has a controller, what it owns
            // (CR 108.4a; REVIEW-228 F11).
            Zone::Battlefield | Zone::Stack => {
                if let Err(e) =
                    gx_view::chars::pull(&*self.g, &mut *self.d, &self.prog, &mut *self.walk)
                {
                    return Observed::Broken(format!("count: chars pull failed: {e:?}"));
                }
                let v = self.d.view();
                seg.iter()
                    .filter(|&&sl| {
                        gx_view::chars::get(&v, usize::from(sl))
                            .is_some_and(|e| e.controller() == seat)
                    })
                    .count()
            }
            _ => {
                let r = self.g.regions();
                seg.iter()
                    .filter(|&&sl| r.slots.get(sl as usize).is_some_and(|s| s.owner() == seat))
                    .count()
            }
        };
        check(c == v as usize, format!("count {c}"))
    }

    /// The zone of the card a handle named, wherever it went: the card is
    /// found by its identity, not by its setup slot (D20: a shuffle permutes
    /// cards across library slots; CR 400.7: a move makes a new object).
    fn zone_of(&mut self, h: &str, z: Zone) -> Observed {
        let Some(si) = self.follow(h) else {
            return Observed::Differs("the card is in no zone".into());
        };
        let zn = self.g.regions().slots[si].zone;
        let got = self.zone_name(zn);
        check(got == Some(z), format!("zone {got:?}"))
    }

    fn counter(&mut self, h: &str, kind: &str, v: u32) -> Observed {
        let Some(si) = self.live_slot(h) else {
            return Observed::Differs("no live object".into());
        };
        // A kind no statement named was never added: the live object has none.
        let Some(&id) = self.counters.get(kind) else {
            return check(v == 0, format!("no {kind} counters"));
        };
        let o = ObjRef {
            slot: si as u16,
            incarnation: self.g.regions().slots[si].incarnation,
        };
        match self.count_counters(o, id) {
            Some(n) => check(n == v, format!("{n} {kind}")),
            None => Observed::Broken(format!("counter: counting {kind} failed")),
        }
    }

    /// COUNT_COUNTERS through exec, so the reader is the interpreter's; its
    /// log and tape are throwaways, so observing changes nothing the run reads.
    fn count_counters(&mut self, o: ObjRef, id: u8) -> Option<u32> {
        let ins = Instr::new(
            Opcode::CountCounters,
            OpArg::Reg(0),
            OpArg::Reg(1),
            OpArg::Imm(u16::from(id)),
        );
        let ops = [ins.encode().ok()?, Op::ZERO];
        let mut log = Counts::default();
        let mut tape = ScenarioTape::default();
        let mut ex = Exec::new(
            Context::default(),
            Work {
                staged: &mut self.staged,
                payload: &mut self.payload,
                derive: gx_view::derive::PullCx::new(&self.prog, &mut *self.walk),
            },
        );
        ex.regs.r[1] = o.to_u32();
        let r = ex.run::<Full, Counts, G, ScenarioTape>(
            &mut self.g,
            &mut self.d,
            &mut log,
            &mut tape,
            &Routine {
                ops: &ops,
                consts: &[],
            },
            4,
        );
        r.ok().map(|_| ex.regs.r[0])
    }
}

/// An engine error met while observing (F36): the scenario fails, it is
/// never counted `dry`.
fn broken(what: &str, e: crate::run::Refusal) -> Observed {
    Observed::Broken(format!("{what}: the engine failed while observing: {e}"))
}

/// The loyalty (`loyalty`) or defense of slot `slot` (CR 306.5, 310.4): its
/// counters while it is on the battlefield (CR 306.5c, 310.4c; a phased-out
/// permanent is still on it, CR 702.26b), and the number printed on its card
/// in every other zone (CR 306.5a, 310.4a; `Program::printed_loyalty` and
/// `printed_defense`). Only the `loyalty @h N` and `defense @h N` words ask.
fn printed_or_counted(
    f: &gx_view::derive::Facts<'_>,
    prog: &dyn gx_view::ce::part::Program,
    slot: usize,
    loyalty: bool,
) -> Option<i16> {
    use gx_view::sba_cand::counter;
    let s = f.slots.get(slot)?;
    Some(if s.zone == zone::battlefield(f.n) {
        let id = if loyalty {
            counter::LOYALTY
        } else {
            counter::DEFENSE
        };
        counter::counters_of(f, s, id) as i16
    } else if loyalty {
        prog.printed_loyalty(s.card, s.face)
    } else {
        prog.printed_defense(s.card, s.face)
    })
}
