//! `inspect`: open a recorded `gxgame/1` game at a decision, print the state
//! and the options, step, and check the turn hashes.
//!
//! Design: `docs/hld/00-overview.md` (module map row `gx-run`). A position is
//! a record, a game of it and a decision count: [`open`] plays the game from
//! its seed with the recorded choices to that count (the replay `pair::record`
//! checks), comparing the state hash at every turn boundary on the way.
//! Nothing here is called in play, and nothing writes the record.
//!
//! The view is the clairvoyant one: every hand is listed. Objects are named by
//! their position in the listing (`#n`) and cards by their program id, never
//! by name; the ids are those of the run's linked program.

use std::fmt::Write as _;

use gx_blob::StoreCodec;
use gx_core::control::Decision;
use gx_core::legal::class;
use gx_encode::view::{Act, FullView, Named, Object, Pending, Place};
use gx_log::game::{Game, Header, Mark};
use gx_prog::subtype_kinds::ty;
use gx_state::zone::status;

use crate::pair::game::{Live, Tables};
use crate::pair::record;

/// What the turn hashes said on the way to a position.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Checked {
    /// Boundaries at or before the position whose hash was compared.
    pub compared: usize,
    /// How many of them were equal.
    pub equal: usize,
    /// The first boundary that differs, with the hash this build got.
    pub first_bad: Option<(Mark, u64)>,
    /// Boundaries after the position, not compared.
    pub beyond: usize,
}

impl Checked {
    /// One line: equal, or the first turn that differs.
    pub fn line(&self) -> String {
        let tail = format!("{} later turn hashes not compared", self.beyond);
        match &self.first_bad {
            None => format!(
                "turn hashes: {} of {} equal; {tail}",
                self.equal, self.compared
            ),
            Some((m, got)) => format!(
                "turn hashes: DIFFER at turn {} (decision {}): recorded {:#018x}, replayed {got:#018x}; {} of {} equal; {tail}",
                m.turn, m.at, m.hash, self.equal, self.compared
            ),
        }
    }
}

/// Where in a game to stop.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum At {
    /// After this many decisions.
    Decision(u64),
    /// At the first decision of this turn.
    Turn(u32),
    /// After the last recorded decision.
    End,
}

impl At {
    /// `K`, `turn:T` or `end`.
    pub fn parse(s: &str) -> Result<At, String> {
        let bad = || format!("--at {s}: want a decision number, turn:T or end");
        match s {
            "end" => Ok(At::End),
            _ => match s.strip_prefix("turn:") {
                Some(t) => t.parse().map(At::Turn).map_err(|_| bad()),
                None => s.parse().map(At::Decision).map_err(|_| bad()),
            },
        }
    }

    /// The decision count it names in `g`.
    pub fn resolve(self, g: &Game) -> Result<u64, String> {
        match self {
            At::Decision(k) => Ok(k),
            At::End => Ok(g.choices.len() as u64),
            At::Turn(t) => g
                .marks
                .iter()
                .find(|m| m.turn == t)
                .map(|m| m.at)
                .ok_or_else(|| {
                    let turns: Vec<_> = g.marks.iter().map(|m| m.turn.to_string()).collect();
                    format!(
                        "PAST_END: no turn {t} in this game (turns {})",
                        turns.join(",")
                    )
                }),
        }
    }
}

/// Plays `g` from its seed to `at` decisions and returns the game there with
/// what the turn hashes said. `Err` is a choice the engine refuses, or an
/// `at` past the record.
pub fn open(t: &Tables, h: &Header, g: &Game, at: u64) -> Result<(Live, Checked), String> {
    if at > g.choices.len() as u64 {
        return Err(format!(
            "PAST_END: decision {at} is past the record's {} decisions",
            g.choices.len()
        ));
    }
    let mut live = Live::begin_rotated(t, g.seed, record::replay_shift(t, h, g))?;
    let mut buf = vec![0u8; crate::pair::game::St::MAX_BYTES];
    let mut ck = Checked {
        compared: 0,
        equal: 0,
        first_bad: None,
        beyond: g.marks.iter().filter(|m| m.at > at).count(),
    };
    let mut marks = g.marks.iter().filter(|m| m.at <= at).peekable();
    for k in 0..=at {
        while let Some(m) = marks.next_if(|m| m.at == k) {
            let hash = record::state_hash(&live.g, &mut buf);
            ck.compared += 1;
            if hash == m.hash && live.g.turn_plan.turn_no == m.turn {
                ck.equal += 1;
            } else if ck.first_bad.is_none() {
                ck.first_bad = Some((*m, hash));
            }
        }
        if k < at {
            let i = g.choices[k as usize];
            live.apply(t, i).map_err(|e| format!("DIVERGED: {e}"))?;
        }
    }
    Ok((live, ck))
}

/// Answers the posed decision with each of `picks` in turn (indexes into its
/// legal list), off the record. `Err` names the first pick that is out of range.
pub fn choose(t: &Tables, live: &mut Live, picks: &[u16]) -> Result<(), String> {
    for &i in picks {
        if live.over {
            return Err("PAST_END: the game is over".to_owned());
        }
        if i >= live.dec.count {
            return Err(format!(
                "choice {i} is out of range: {} options at decision {}",
                live.dec.count, live.decisions
            ));
        }
        live.apply(t, i).map_err(|e| format!("DIVERGED: {e}"))?;
    }
    Ok(())
}

/// The one-paragraph summary of a position.
pub fn summary(live: &mut Live, t: &Tables) -> String {
    let at = live.decisions;
    if live.over {
        return format!("decision {at}: the game is over");
    }
    live.with_view(t, |v, d| {
        format!(
            "decision {at}: turn {} step {}, active seat {}, priority seat {}, stack {}, {} {:?} for seat {}",
            v.turn(),
            v.step(),
            v.abs(v.active()),
            v.abs(v.priority()),
            v.stack_len(),
            d.count,
            d.kind,
            d.answerer
        )
    })
}

fn types(m: u16) -> String {
    let names = [
        (ty::ARTIFACT, "artifact"),
        (ty::BATTLE, "battle"),
        (ty::CREATURE, "creature"),
        (ty::ENCHANTMENT, "enchantment"),
        (ty::INSTANT, "instant"),
        (ty::KINDRED, "kindred"),
        (ty::LAND, "land"),
        (ty::PLANESWALKER, "planeswalker"),
        (ty::SORCERY, "sorcery"),
    ];
    let v: Vec<_> = names
        .iter()
        .filter(|(b, _)| m & b != 0)
        .map(|(_, n)| *n)
        .collect();
    v.join("/")
}

fn flags(s: u16) -> String {
    let names = [
        (status::TAPPED, "tapped"),
        (status::FACE_DOWN, "face-down"),
        (status::PHASED_OUT, "phased-out"),
        (status::TOKEN, "token"),
        (status::COPY, "copy"),
        (status::SICK, "sick"),
        (status::ATTACKING, "attacking"),
        (status::BLOCKING, "blocking"),
    ];
    let v: Vec<_> = names
        .iter()
        .filter(|(b, _)| s & b != 0)
        .map(|(_, n)| *n)
        .collect();
    v.join(",")
}

fn place(o: &Object, v: &FullView<'_>) -> String {
    let who = |r| format!(" of seat {}", v.abs(r));
    match o.place {
        Place::Battlefield => "battlefield".into(),
        Place::Stack => "stack".into(),
        Place::Exile => "exile".into(),
        Place::Command => "command".into(),
        Place::Graveyard => format!("graveyard{}", o.zone_seat.map_or(String::new(), who)),
        Place::Hand => format!("hand{}", o.zone_seat.map_or(String::new(), who)),
        Place::Library => format!("library{}", o.zone_seat.map_or(String::new(), who)),
    }
}

fn object_line(o: &Object, v: &FullView<'_>) -> String {
    let mut s = format!(
        "  #{} card {} ctl {} own {}",
        o.at,
        o.card,
        v.abs(o.controller),
        v.abs(o.owner)
    );
    let f = flags(o.status);
    if !f.is_empty() {
        let _ = write!(s, " [{f}]");
    }
    let t = types(o.types);
    if !t.is_empty() {
        let _ = write!(s, " {t}");
    }
    if o.place == Place::Battlefield && o.types & ty::CREATURE != 0 {
        let _ = write!(s, " {}/{}", o.power, o.toughness);
    }
    if o.damage > 0 {
        let _ = write!(s, " damage {}", o.damage);
    }
    for (k, n) in o.counters.iter().filter(|c| c.1 > 0) {
        let _ = write!(s, " counter{k}x{n}");
    }
    if o.commander {
        s += " commander";
    }
    if let Some(a) = o.attached {
        let _ = write!(s, " on #{a}");
    }
    s
}

/// The state at the posed decision: the turn, every seat's numbers and every
/// listed object by zone. Cards are program ids; hidden cards are listed too.
pub fn state(live: &mut Live, t: &Tables) -> String {
    live.with_view(t, |v, _| {
        let mut out = format!(
            "turn {} step {} active seat {} priority seat {} stack {}\n",
            v.turn(),
            v.step(),
            v.abs(v.active()),
            v.abs(v.priority()),
            v.stack_len()
        );
        let objs: Vec<Object> = v.objects().collect();
        for s in 0..v.seats() as u8 {
            let f = v.seat_facts(v.rel(s));
            let _ = writeln!(
                out,
                "seat {s}: life {} hand {} library {} graveyard {} mana WUBRGC {:?} poison {} commander damage {}{}",
                f.life,
                f.hand,
                f.library,
                f.graveyard,
                f.mana,
                f.poison,
                f.commander_damage,
                if f.left { " LEFT" } else { "" }
            );
        }
        let mut zones: Vec<String> = objs.iter().map(|o| place(o, v)).collect();
        zones.sort();
        zones.dedup();
        for z in zones {
            let _ = writeln!(out, "{z}:");
            for o in objs.iter().filter(|o| place(o, v) == z) {
                let _ = writeln!(out, "{}", object_line(o, v));
            }
        }
        out
    })
}

fn class_name(c: u8) -> &'static str {
    match c {
        class::PASS => "pass",
        class::KEEP => "keep",
        class::MULLIGAN => "mulligan",
        class::SPECIAL => "special",
        class::MANA => "mana",
        class::CAST => "cast",
        class::ACTIVATE => "activate",
        class::CHOOSE => "choose",
        class::ORDER => "order",
        class::ATTACK => "attack",
        class::BLOCK => "block",
        class::DONE => "done",
        _ => "?",
    }
}

fn named(n: Named, objs: &[Object], v: &FullView<'_>) -> Option<String> {
    match n {
        Named::None => None,
        Named::Seat(r) => Some(format!("seat {}", v.abs(r))),
        Named::Object(a) => Some(match objs.iter().find(|o| o.at == a) {
            Some(o) => format!("#{a} (card {} in {})", o.card, place(o, v)),
            None => format!("#{a}"),
        }),
        Named::Unlisted => Some("an unlisted object".into()),
        Named::Card { card, nth } => Some(format!("library card {card} (copy {nth})")),
        Named::NameRange { first, count } => Some(format!("names {first}..{}", first + count)),
    }
}

fn act_line(i: usize, code: u32, a: &Act, objs: &[Object], v: &FullView<'_>) -> String {
    let mut s = format!("  [{i}] {} {code:#010x}", class_name(a.class));
    let parts = [
        ("", named(a.subject, objs, v)),
        ("at ", named(a.target, objs, v)),
        ("blocking ", named(a.attacker, objs, v)),
    ];
    for (p, n) in parts {
        if let Some(n) = n {
            let _ = write!(s, " {p}{n}");
        }
    }
    if matches!(a.class, class::MANA | class::ACTIVATE) {
        let _ = write!(s, " ability {}", a.ability);
    }
    if a.face != 0 {
        let _ = write!(s, " face {}", a.face);
    }
    if a.mode != 0 {
        let _ = write!(s, " mode {}", a.mode);
    }
    if a.value >= 0 {
        let _ = write!(s, " value {}", a.value);
    }
    s
}

/// The posed decision's options, at most `rows` of them: the kind, the
/// answering seat and each legal action by index, with what it names.
pub fn options(live: &mut Live, t: &Tables, rows: usize) -> String {
    if live.over {
        return "the game is over: no decision is posed".to_owned();
    }
    let codes = live.codes(t);
    live.with_view(t, |v, d: &Decision| {
        let mut out = format!(
            "decision kind {:?} topic {:?}, seat {} answers, {} options\n",
            d.kind,
            d.topic,
            d.answerer,
            codes.len()
        );
        let objs: Vec<Object> = v.objects().collect();
        let p = Pending::of(d, &codes);
        match v.options(&p) {
            Ok(o) => {
                for (i, (&c, a)) in codes.iter().zip(o.iter()).enumerate().take(rows) {
                    let _ = writeln!(out, "{}", act_line(i, c, &a, &objs, v));
                }
            }
            Err(e) => {
                let _ = writeln!(out, "  (not decoded: {e:?})");
            }
        }
        if codes.len() > rows {
            let _ = writeln!(out, "  ... {} more (--rows)", codes.len() - rows);
        }
        out
    })
}
