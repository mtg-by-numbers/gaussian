//! `gx-scenario::run::engine::acted`: what each real card of a run did, read
//! from the events the game kept (docs/hld/16-scenarios.md, "Which cards a
//! run plays"). A card that lies in a library proves nothing about itself, so
//! the count of proven cards reads this and never the `def` lines.
//!
//! One word per thing done: `S` cast and resolved (`C` cast only), `L` played
//! as a land, `A<face>.<i>` its activated ability `i` resolved (`a` put on
//! the stack only), `T<face>.<i>` its triggered ability (`t` the same), `M`
//! made mana, `K` attacked, `B` blocked, `U` turned face up, `F<face>` was on
//! the battlefield with that face. `N<face>.<letters>` lists the abilities it
//! has (`m` mana, `a` activated, `t` triggered). `X` marks an ability no printed face has
//! (a granted one), which is not the card's own.

use super::{CoreEngine, Either, Game, Layout};
use gx_state::event::{Event, EventKind as K, push_ability};
use gx_state::store::ObjRef;
use gx_state::zone::{self, Cause};
use gx_view::ce::part::Program;
use std::collections::BTreeSet;
use std::sync::OnceLock;

/// Rows kept per game; a longer run stops noting (its first acts stand).
const CAP: usize = 4096;

/// One kept row: its place in the log, so a rollback drops it, and the event.
#[derive(Clone, Copy, Debug)]
struct Row {
    at: u64,
    ev: Event,
    /// The card and face of the object the row is about, once known.
    card: Option<(u16, u8)>,
}

/// The acts of one game, in order.
#[derive(Clone, Debug)]
pub struct Acts {
    rows: Vec<Row>,
    /// Rows before this one have their card.
    known: usize,
    /// `(card, face)` seen on the battlefield.
    field: BTreeSet<(u16, u8)>,
}

impl Default for Acts {
    fn default() -> Self {
        Acts {
            rows: Vec::with_capacity(CAP),
            known: 0,
            field: BTreeSet::new(),
        }
    }
}

impl Acts {
    /// Notes `ev`, the log's row `at`, when it is an act (it never allocates).
    pub(super) fn note(&mut self, at: u64, ev: &Event) {
        let Some(k) = K::from_u8(ev.kind) else { return };
        let act = match k {
            K::PushSpell | K::PushAbility | K::DeclareAttacker | K::DeclareBlocker => true,
            K::Tap | K::AddMana | K::TurnFaceUp => true,
            K::PopStack => ev.cause == Cause::Resolve as u8,
            K::ZoneMove => ev.cause == Cause::Resolve as u8 || ev.cause == Cause::Play as u8,
            _ => false,
        };
        if act && self.rows.len() < CAP {
            self.rows.push(Row {
                at,
                ev: *ev,
                card: None,
            });
        }
    }

    /// Drops the rows from log row `tail` on (a rollback).
    pub(super) fn undo(&mut self, tail: u64) {
        while self.rows.last().is_some_and(|r| r.at >= tail) {
            self.rows.pop();
        }
        self.known = self.known.min(self.rows.len());
    }

    /// Forgets every row.
    pub(super) fn clear(&mut self) {
        self.rows.clear();
        self.known = 0;
        self.field.clear();
    }
}

/// The object an act is about: a stack ability's source, else its own object.
fn subject(ev: &Event) -> ObjRef {
    ObjRef::from_u32(if ev.kind == K::PushAbility as u8 {
        ev.b
    } else {
        ev.a
    })
}

impl<G: Layout> Game<G> {
    /// Finds the card of each new row while its object is still in its slot,
    /// and the cards on the battlefield.
    pub(super) fn note_acts(&mut self) {
        let field = zone::battlefield(self.n());
        let r = self.g.regions();
        let acts = &mut self.log.acts;
        for row in acts.rows.iter_mut().skip(acts.known) {
            let s = r.slots.get(usize::from(subject(&row.ev).slot));
            row.card = s.map(|s| (s.card, s.face));
        }
        acts.known = acts.rows.len();
        let on = r.slots.iter().filter(|s| s.zone == field && s.card != 0);
        acts.field.extend(on.map(|s| (s.card, s.face)));
    }

    /// The words of every card row, sorted: `(card id, word)`.
    fn acted(&self) -> BTreeSet<(u16, String)> {
        let acts = &self.log.acts;
        let mut out: BTreeSet<(u16, String)> = acts
            .field
            .iter()
            .map(|&(c, f)| (c, format!("F{f}")))
            .collect();
        for (i, row) in acts.rows.iter().enumerate() {
            let Some((card, _)) = row.card else { continue };
            let later = &acts.rows[i + 1..];
            let w = match K::from_u8(row.ev.kind) {
                Some(K::PushSpell) => {
                    let done = resolves(later, row.ev.a, K::ZoneMove);
                    let face = row.ev.c[0];
                    format!("{}{face}", if done { 'S' } else { 'C' })
                }
                Some(K::PushAbility) => {
                    let done = resolves(later, row.ev.a, K::PopStack);
                    self.ability_word(card, &row.ev, done)
                }
                Some(K::ZoneMove) if row.ev.cause == Cause::Play as u8 => "L".into(),
                Some(K::DeclareAttacker) if row.ev.flags() & 1 == 0 => "K".into(),
                Some(K::DeclareBlocker) if row.ev.flags() & 2 == 0 => "B".into(),
                Some(K::TurnFaceUp) => "U".into(),
                Some(K::Tap) if later.first().is_some_and(|n| n.ev.kind == K::AddMana as u8) => {
                    "M".into()
                }
                _ => continue,
            };
            out.insert((card, w));
        }
        let seen: BTreeSet<u16> = out.iter().map(|&(c, _)| c).collect();
        for card in seen {
            for face in 0..4 {
                let has = self.abilities_of(card, face);
                if !has.is_empty() {
                    out.insert((card, format!("N{face}.{has}")));
                }
            }
        }
        out
    }

    /// The abilities face `face` of `card` has: a letter for each, `m` a mana
    /// ability, `a` another activated one, `t` a triggered one.
    fn abilities_of(&self, card: u16, face: u8) -> String {
        let act = (0..32).map_while(|i| self.prog.ability(card, face, i));
        let trig = (0..32).map_while(|i| self.prog.trigger(card, face, i));
        act.map(|a| if a.mana { 'm' } else { 'a' })
            .chain(trig.map(|_| 't'))
            .collect()
    }

    /// `A` or `T` with the face and the number of the ability whose routine
    /// the stack object names; `X` when no face of the card has it.
    fn ability_word(&self, card: u16, ev: &Event, done: bool) -> String {
        let routine = u16::from_le_bytes([ev.c[0], ev.c[1]]);
        let activated = ev.flags() & push_ability::ACTIVATED_FLAG != 0;
        for face in 0..4 {
            for i in 0..32 {
                let r = if activated {
                    self.prog.ability(card, face, i).map(|a| a.effect.routine)
                } else {
                    self.prog.trigger(card, face, i).map(|t| t.effect.routine)
                };
                match r {
                    Some(r) if r == routine => {
                        let w = match (activated, done) {
                            (true, true) => 'A',
                            (true, false) => 'a',
                            (false, true) => 'T',
                            (false, false) => 't',
                        };
                        return format!("{w}{face}.{i}");
                    }
                    Some(_) => {}
                    None => break,
                }
            }
        }
        "X".into()
    }
}

/// Whether the stack object `obj` resolved in `later`, before its slot was
/// given to another object.
fn resolves(later: &[Row], obj: u32, by: K) -> bool {
    let slot = ObjRef::from_u32(obj).slot;
    later
        .iter()
        .find(|r| {
            let k = r.ev.kind;
            ObjRef::from_u32(r.ev.a).slot == slot
                && (k == by as u8 || k == K::PushSpell as u8 || k == K::PushAbility as u8)
        })
        .is_some_and(|r| r.ev.kind == by as u8 && r.ev.cause == Cause::Resolve as u8)
}

impl CoreEngine {
    /// What each card row of the current game did: `(def row, words)`, only
    /// the scenario's own `def` rows (a token is no card).
    pub fn acted(&self, defs: usize) -> Vec<(usize, Vec<String>)> {
        let all = match &self.game {
            Some(Either::N2(g)) => g.acted(),
            Some(Either::N4(g)) => g.acted(),
            Some(Either::N8(g)) => g.acted(),
            None => BTreeSet::new(),
        };
        let mut out: Vec<(usize, Vec<String>)> = Vec::new();
        for (card, w) in all {
            let row = usize::from(card).wrapping_sub(1);
            if row >= defs {
                continue;
            }
            match out.last_mut() {
                Some((r, ws)) if *r == row => ws.push(w),
                _ => out.push((row, vec![w])),
            }
        }
        out
    }
}

/// The file `GX_ACTED` names, opened once to append; `None` when it is unset.
pub fn file() -> Option<&'static std::fs::File> {
    static FILE: OnceLock<Option<std::fs::File>> = OnceLock::new();
    FILE.get_or_init(|| {
        let path = std::env::var_os("GX_ACTED")?;
        std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .ok()
    })
    .as_ref()
}

/// Appends the run of `sc` on the real engine to [`file`], if there is one; `acted` is [`CoreEngine::acted`].
pub fn note(
    (label, name): (&str, &str),
    sc: &crate::dsl::Scenario,
    end: &str,
    acted: impl FnOnce(usize) -> Vec<(usize, Vec<String>)>,
) {
    if label != "real" || file().is_none() {
        return;
    }
    let defs = sc.defs.iter();
    let ids: Vec<&str> = (defs.map(|d| d.item.oracle.as_deref().unwrap_or_default())).collect();
    write(name, end, &ids, &acted(ids.len()));
}

/// Appends one run to [`file`]: its name, how it ended, and `id=words` for
/// each card that did anything. One write, so runs side by side do not mix.
pub fn write(name: &str, end: &str, ids: &[&str], acted: &[(usize, Vec<String>)]) {
    use std::io::Write;
    let Some(mut f) = file() else { return };
    let mut line = format!("{name}\t{end}\t");
    for (row, words) in acted {
        if let Some(id) = ids.get(*row).filter(|id| !id.is_empty()) {
            line.push_str(&format!("{id}={} ", words.join(",")));
        }
    }
    line.push('\n');
    let _ = f.write_all(line.as_bytes());
}
