//! `gx-view::chars::scope::entered`: a permanent as it enters, asked the conditions of its own
//! static abilities (CR 614.12, 611.3a). What it is itself is read "as it would exist on the
//! battlefield", but what decides how it enters is considered before it is there: a count of permanents,
//! mana symbols, cards or entries is of the game as it is, without it, or with it in the zone it
//! leaves. The questions are the layer walk's own ([`Board`]).
//!
//! Which conditions can be asked is [`static_cond::Gate::enters`]; `gx-compile` refuses a static
//! that decides what enters (layers 2 to 5) by any other.
//!
//! Design: [06-layers.md](../../../../../docs/hld/06-layers.md) ("Static conditions").

use super::Cx;
use super::board::Board;
use super::compound::Ask;
use super::entries::Entries;
use super::negate::turned;
use crate::ce::part::static_cond;
use crate::chars::ChEntry;
use crate::chars::chosen::Marks;
use crate::derive::{Facts, Program, View};
use core::cell::Cell;
use gx_prog::filter::{self as pf, FilterCx};
use gx_state::store::d06_layers::CeEntry;

/// The permanent that enters.
#[derive(Clone, Copy)]
pub struct Entered<'a> {
    /// The object it becomes.
    pub obj: u32,
    /// What it is there, as far as the layers before its static have made it; its controller too.
    pub entry: ChEntry,
    /// Whether it is a commander, neither a token nor a copy (CR 903.3).
    pub commander: bool,
    /// The facts word it keeps: which alternative cost was paid, among others (CR 118.9).
    pub facts: u64,
    /// The counters of a kind it has as it enters (CR 614.12, 616.1f, 122.6).
    pub counters: &'a dyn Fn(u8) -> i16,
}

/// The game as the current views have it, asked for what enters or for a permanent that is there.
struct Now<'a, 'f> {
    f: &'a Facts<'f>,
    prog: &'a dyn Program,
    chars: &'a View<'a>,
    chosen: Cell<Option<(u32, Marks)>>,
    /// The permanent that enters, which a condition may test itself.
    it: Option<&'a Entered<'a>>,
}

impl Board for Now<'_, '_> {
    fn facts(&self) -> &Facts<'_> {
        self.f
    }

    fn prog(&self) -> &dyn Program {
        self.prog
    }

    fn at(&self, si: usize) -> Option<ChEntry> {
        crate::chars::get(self.chars, si)
    }

    fn cx(&self) -> Cx<'_, '_> {
        let words = self.f.slots.len() / 32;
        Cx {
            f: self.f,
            entries: Entries::Committed(self.chars.chars, self.chars.chars_spill),
            prog: self.prog,
            words,
            stride: words,
            chosen: &self.chosen,
        }
    }

    /// What enters is tested as it would exist there (`SOURCE_MATCHES`, CR 614.12); it has no host.
    fn object_matches(&self, q: &Ask<'_>, ctl: u8) -> Option<bool> {
        let Some(it) = self.it else {
            return Some(super::host::host_matches(self, q, ctl));
        };
        if q.code != static_cond::SOURCE_MATCHES {
            return None;
        }
        if gx_state::mutant::on("entering-own-source-filter-ignored") {
            return Some(true);
        }
        if q.arg.0 != 0 && !gx_state::facts::cast_for(it.facts, u64::from(q.arg.0)) {
            return Some(false);
        }
        let Some(f) = q.filter else {
            return Some(true);
        };
        let mut c = crate::chars::candidate(self.prog, &it.entry, it.obj, f, None);
        c.commander = f.reads_commander() && it.commander;
        if f.reads_counters() {
            c.counters = (it.counters)(f.counter_kind());
        }
        let cx = FilterCx {
            controller: ctl,
            source: it.obj,
            ..FilterCx::default()
        };
        Some(pf::test(f, &c, &cx))
    }
}

/// Whether the condition of static `idx` of `(card, face)`, the negation counted, holds for the
/// permanent `it` that has it and enters (CR 614.12, 611.3a). `None`
/// for a condition that cannot be asked of what enters ([`static_cond::Gate::enters`]).
#[cold]
#[inline(never)]
pub fn holds(
    f: &Facts<'_>,
    prog: &dyn Program,
    chars: &View<'_>,
    it: &Entered<'_>,
    (card, face, idx): (u16, u8, u8),
) -> Option<bool> {
    let code = prog.static_cond(card, face, idx);
    if !static_cond::gate(code).enters {
        return None;
    }
    let e = CeEntry {
        src: it.obj,
        ..crate::ce::entry_from_bytes(&[])
    };
    let mut arg = crate::ce::cond::arg(prog, card, face, idx);
    // Engine point (CR 614.12, wrong): the permanent counts itself, so one fewer is enough.
    if gx_state::mutant::on("entering-own-condition-counts-itself")
        && matches!(
            code,
            static_cond::CONTROLS_AT_LEAST
                | static_cond::DEVOTION_AT_LEAST
                | static_cond::TURN_HISTORY
        )
    {
        arg.1 -= 1;
    }
    let now = Now {
        f,
        prog,
        chars,
        chosen: Cell::new(None),
        it: Some(it),
    };
    let ctl = it.entry.controller();
    let negated = crate::ce::cond::negated(prog, card, face, idx);
    if code == static_cond::COMPOUND {
        let c = prog.static_cond_tree(card, face, idx)?;
        let met = super::compound::compound_entering(&now, &e, ctl, &c)?;
        // Wrong: the compound condition answers the opposite.
        let met = met != gx_state::mutant::on("entering-compound-condition-inverted");
        return Some(met != negated);
    }
    let ask = Ask {
        e: &e,
        code,
        arg,
        filter: prog.static_cond_filter(card, face, idx),
    };
    let met = now.asked(&ask, ctl)?;
    Some(met != negated)
}

/// Whether the condition of static entry `e` of a permanent on the battlefield holds now (CR
/// 611.3a): only an effect that already exists decides what enters (CR 614.12), and a static whose
/// condition fails makes none.
#[cold]
#[inline(never)]
pub fn exists(f: &Facts<'_>, prog: &dyn Program, chars: &View<'_>, e: &CeEntry) -> bool {
    let now = Now {
        f,
        prog,
        chars,
        chosen: Cell::new(None),
        it: None,
    };
    let Some(src) = now.at(usize::from(e.src as u16)) else {
        return false;
    };
    // A code that is decided as the entries are built has none unless it holds.
    let met = now.entry_asked(e, src.controller()).unwrap_or(true);
    turned(&now, e, met)
}
