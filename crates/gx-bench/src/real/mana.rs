//! `gx-bench::real::mana`: the real-card program's mana with a restriction on how it is spent (CR 106.6)
//! as `Program::has_restricted_mana` and `Program::mana_only` of
//! [`super::RealBook`] read them.
//!
//! One flag, built once with the program from each row's routines (an
//! ability's, a trigger's, and the spell's): some `ADD_MANA` whose constant word carries a
//! restriction class (the key's low byte, `gx_state::event::mana::class`). The
//! card-type classes themselves are structural (`gx-compile::routine::mana::class`,
//! decoded by `gx-core` `control/admit.rs`), so the program holds no table of
//! them; any other (`64 + k`) is a row of the table the compile numbered
//! (`gx_compile::filter::Subtypes::mana_only`), passed in here.
//!
//! Cost: built once with the program; a read is one flag.

use gx_compile::filter::Subtypes;
use gx_compile::layout::Row;
use gx_core::mana::typed;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::op::{Arg, Instr, Opcode};
use gx_state::event::mana;

/// Whether the program has any mana fact, and what its restricted mana may be spent on.
pub struct RestrictedMana {
    any: bool,
    /// The rows of what restricted mana may be spent on (`Program::mana_only`): class `64 + k` is `only[k]`.
    only: Vec<gx_prog::mana_only::Row>,
    /// What the mana of a chosen type is for (`Program::typed_mana`).
    of_type: Vec<gx_prog::mana_only::Typed>,
    /// Whether one of them may pay for one copy of a card and not for another.
    apart: bool,
    /// The program's mana riders (`Program::mana_riders`, CR 106.6, 603.7a).
    riders: Vec<gx_prog::mana_rider::Row>,
    /// What the cards ask about where mana came from (`Program::mana_sources`, CR 106.3).
    sources: Vec<gx_prog::filter::Filter>,
    /// The rank, from 1, of each creature subtype id, empty when no card adds mana of the
    /// type its source chose (`Program::creature_rank`, `chosen_type_mana`; CR 106.6).
    ranks: Vec<u8>,
    /// The answer bits beside a rank (`Program::typed_mana_asks`, CR 106.3).
    asks: u8,
}

/// The words with a class byte or the type of a choice that a routine's `ops` add: each `ADD_MANA` whose
/// constant is past the `adds` pairs (always class 0). A counted amount is made of the routine's words: for one,
/// every word with a class byte.
fn added<'a>(ops: &'a [Op], adds: usize, words: &'a [u32]) -> impl Iterator<Item = u32> + 'a {
    let classed = |w: &u32| mana::class(mana::key_of(*w)) != 0;
    ops.iter().flat_map(move |&op| {
        let ins = Instr::decode(op).ok().filter(|i| i.op == Opcode::AddMana);
        let of = match ins.and_then(|i| i.args.get(1).copied()) {
            Some(Arg::Const(k)) => (usize::from(k).checked_sub(adds))
                .and_then(|i| words.get(i..=i))
                .map(|w| (w, true)),
            Some(Arg::Reg(_)) => Some((words, false)),
            _ => None,
        };
        let (list, all) = of.unwrap_or((&[], true));
        list.iter().copied().filter(move |w| all || classed(w))
    })
}

/// [`added`] of every routine of row `r`.
fn row_adds(r: &Row) -> impl Iterator<Item = u32> + '_ {
    let abilities = r.abilities.iter();
    let triggers = r.triggers.iter();
    added(&r.ops, r.adds.len(), &r.words)
        .chain(abilities.flat_map(|a| added(&a.ops, a.adds.len(), &a.words)))
        .chain(triggers.flat_map(|t| added(&t.ops, t.adds.len(), &t.words)))
}

/// The row of the persisting mana of class `of` whose source gave the answers `from`: counting down from the row
/// of its own keeps "until when" in the lowest bit.
fn persisting(of: u8, from: u8) -> Option<usize> {
    use gx_prog::mana_rider::{PERSIST_FROM, row_of};
    let at = row_of(of)?.checked_sub(from.checked_mul(2)?)?;
    (at >= PERSIST_FROM).then_some(usize::from(at))
}

impl RestrictedMana {
    /// The mana facts of `rows`: whether any routine adds a restricted unit,
    /// and what it may be spent on (`Subtypes::mana_only`), with the rows that say where a unit came from
    /// ([`Self::mark`]).
    pub fn of(rows: &[Row], st: &Subtypes) -> Result<Self, String> {
        let class = |w: u32| mana::class(mana::key_of(w));
        let any = rows.iter().flat_map(row_adds).any(|w| class(w) != 0);
        // Row `r` is the first face's rider of that class; its trigger's routine is
        // `trigger_routine(face + 1, index)` (`RealBook::trigger_by_routine`).
        let mut riders: Vec<gx_prog::mana_rider::Row> = Vec::new();
        for (k, x) in rows
            .iter()
            .enumerate()
            .flat_map(|(k, f)| f.riders.iter().map(move |x| (k, x)))
        {
            let at = usize::from(x.row);
            riders.resize(riders.len().max(at + 1), Default::default());
            // A rider whose trigger's routine id does not fit is a build error: a trigger
            // never made would be a card that silently does nothing.
            let routine = x.trigger.map_or(0, |t| {
                u16::try_from(k + 1)
                    .ok()
                    .and_then(|k| super::trigger_routine(k, t))
                    .expect("a mana rider's trigger routine id fits u16")
            });
            if let Some(r) = riders.get_mut(at).filter(|r| *r == &Default::default()) {
                *r = gx_prog::mana_rider::Row {
                    spells: x.spells,
                    gives: x.gives,
                    routine,
                    mark: Default::default(),
                };
            }
        }
        let (only, of_type) = (st.mana_only(), st.typed_mana());
        let typed = of_type.iter().map(|r| &r.of_type);
        let other = of_type
            .iter()
            .filter_map(|r| r.any)
            .map(gx_prog::mana_only::Row::spells);
        let apart = gx_prog::mana_only::Row::tells_copies_apart;
        let out = Self {
            any,
            apart: only.iter().chain(typed).any(apart) || other.into_iter().any(|r| apart(&r)),
            only,
            of_type,
            riders,
            sources: st.mana_sources(),
            ranks: Vec::new(),
            asks: 0,
        };
        if out.sources.is_empty() {
            return Ok(out);
        }
        out.mark(rows, st)
    }

    /// Beside each class of mana that `rows` add, plain mana's first, a row for each set of answers its source may
    /// give to what the cards ask (`gx_prog::mana_rider::Mark`, CR 106.3): among the riders for plain mana and
    /// the riders' own, among the restrictions for the rest. More than the tables hold refuse
    /// `compile:mana sources`. Those of the mana that persists stand below its own two rows
    /// (`gx_prog::mana_rider::PERSIST_FROM`). Mana of the creature type its source chose has no such row: its
    /// class byte says both ([`Self::typed`]).
    fn mark(mut self, rows: &[Row], st: &Subtypes) -> Result<Self, String> {
        use gx_prog::mana_rider::{self as rider, Mark, PERSIST_FROM};
        let full = || "compile:mana sources".to_owned();
        let words = rows.iter().flat_map(row_adds).map(mana::key_of);
        let fixed = words.filter(|&k| !mana::of_type(mana::attr(k)));
        let mut classes: Vec<u8> = fixed.map(mana::class).chain([0]).collect();
        classes.sort_unstable();
        classes.dedup();
        let mut next = self.first_free(rows);
        let sets = u8::MAX >> 8usize.saturating_sub(self.sources.len());
        for of in classes {
            for from in 1..=sets {
                let mark = Mark { of, from };
                if of != 0 && !rider::is_rider(of) {
                    let row = match of.checked_sub(gx_prog::mana_only::FIRST) {
                        Some(k) => *self.only.get(usize::from(k)).ok_or_else(full)?,
                        None => st.mana_class_row(of)?,
                    };
                    self.only.push(gx_prog::mana_only::Row { mark, ..row });
                    continue;
                }
                // Mana that persists has no rider, and so no row until some of it is marked.
                let row = rider::row_of(of).and_then(|r| self.riders.get(usize::from(r)));
                let row = row.copied().unwrap_or_default();
                if rider::persists(of) {
                    let at = persisting(of, from).ok_or_else(full)?;
                    self.riders.resize(rider::ROWS, Default::default());
                    self.riders[at] = rider::Row { mark, ..row };
                    continue;
                }
                if next >= usize::from(PERSIST_FROM) {
                    return Err(full());
                }
                if next >= self.riders.len() {
                    self.riders.resize(next + 1, Default::default());
                }
                self.riders[next] = rider::Row { mark, ..row };
                next += 1;
            }
        }
        if self.only.len() > gx_prog::mana_only::ROWS {
            return Err(full());
        }
        // Such a unit is of a class that is not 0, whatever it pays (`Program::has_restricted_mana`).
        self.any = true;
        Ok(self)
    }

    /// The first rider row that no rider of `rows` has, before those of the mana that persists.
    fn first_free(&self, rows: &[Row]) -> usize {
        use gx_prog::mana_rider as rider;
        let mut next = (self.riders.len()).min(usize::from(rider::PERSIST_FROM));
        if self.riders.len() > next {
            let used = |r: &rider::Row| *r != rider::Row::default();
            let own = self.riders.iter().take(next).rposition(used);
            let named = rows
                .iter()
                .flat_map(|r| &r.riders)
                .map(|x| usize::from(x.row));
            let named = named
                .filter(|&r| r < usize::from(rider::PERSIST_FROM))
                .max();
            next = own.max(named).map_or(0, |k| k + 1);
        }
        next
    }

    /// Whether `r` adds mana of the creature type it chose and passes, as printed, a question about where mana
    /// came from.
    fn typed_and_asked(&self, r: &Row) -> bool {
        use gx_prog::filter::{Candidate, object_subtypes, sig, test};
        let printed = Candidate {
            sig: u128::from(r.types) << sig::TYPES
                | u128::from(r.supertypes) << sig::SUPER
                | u128::from(r.colours) << sig::COLOURS,
            mana_value: r.mana_value,
            subtypes: object_subtypes(r.subtypes),
            ..Candidate::default()
        };
        row_adds(r).any(|w| mana::of_type(mana::attr(mana::key_of(w))))
            && (self.sources.iter()).any(|f| test(f, &printed, &Default::default()))
    }

    /// Ranks the creature types the program names when some card adds mana of the type its source
    /// chose (CR 106.6, 205.3m): from 1 to 125, in id order. The types no card or filter
    /// names share the last rank (`unnamed`): a player may choose one, and then only an
    /// object of every creature type is of it (CR 702.73a). A program of more than 125 named types
    /// (the whole pool, no game's program) leaves the rest unranked, and their mana is a capacity
    /// stall. At most 23 rows of restricted mana beside them (17 beside rows of their own), else
    /// `compile:chosen mana types`. `mech` names each subtype id's card types and the basic lands.
    ///
    /// The questions about where mana came from (CR 106.3) take the class byte's top bits, one each, and leave the
    /// ranks the rest (`gx_core::mana::typed`). When they do not leave enough, no unit says it: a card that makes
    /// such mana and passes a question as it is printed refuses `compile:mana sources`, and a unit whose source
    /// came to pass one is a capacity stall as it is made.
    pub fn typed(mut self, rows: &[Row], mech: &super::mech::Facts) -> Result<Self, String> {
        let of_type = |w: u32| mana::of_type(mana::attr(mana::key_of(w)));
        if !rows.iter().flat_map(row_adds).any(of_type) {
            return Ok(self);
        }
        let most = match self.of_type.is_empty() {
            true => typed::FIXED_MAX,
            false => typed::FIXED_BESIDE_ROWS,
        };
        if self.only.len() > most {
            return Err(format!(
                "compile:chosen mana types: more than {most} restrictions"
            ));
        }
        let basics = mech.basics();
        let creature = |id: u16| {
            use gx_prog::subtype_kinds::ty;
            // The default test of `Program::is_creature_subtype`.
            match mech.subtype_types(id) {
                0 => !basics.contains(&id),
                kind => kind & (ty::CREATURE | ty::KINDRED) != 0,
            }
        };
        self.ranks = vec![0; usize::from(mech.subtype_id_end())];
        let named = (1..mech.named_end()).filter(|&id| creature(id)).count();
        let bits = self.sources.len() as u8;
        let fits = bits <= typed::ASKS_MAX && named < usize::from(typed::unnamed(bits));
        self.asks = if fits { bits } else { 0 };
        if !fits && rows.iter().any(|r| self.typed_and_asked(r)) {
            return Err("compile:mana sources".to_owned());
        }
        let last = typed::unnamed(self.asks);
        let mut n = 0u8;
        for (id, r) in (0..)
            .zip(&mut self.ranks)
            .filter(|(id, _)| *id != 0 && creature(*id))
        {
            if id >= mech.named_end() {
                *r = last;
            } else if n < last - 1 {
                n += 1;
                *r = n;
            }
        }
        Ok(self)
    }

    /// The rank of creature subtype `id`, 0 for none (`Program::creature_rank`).
    pub fn rank(&self, id: u16) -> u8 {
        self.ranks.get(usize::from(id)).copied().unwrap_or(0)
    }

    /// The answer bits beside a rank (`Program::typed_mana_asks`).
    pub fn asks(&self) -> u8 {
        self.asks
    }

    /// Whether some card adds mana of the type its source chose (`Program::chosen_type_mana`).
    pub fn chosen_type(&self) -> bool {
        !self.ranks.is_empty()
    }

    /// Whether some card has one (`Program::has_restricted_mana`).
    pub fn any(&self) -> bool {
        self.any
    }

    /// The program's mana riders (`Program::mana_riders`).
    pub fn riders(&self) -> &[gx_prog::mana_rider::Row] {
        &self.riders
    }

    /// What the cards ask about where mana came from (`Program::mana_sources`).
    pub fn sources(&self) -> &[gx_prog::filter::Filter] {
        &self.sources
    }

    /// What the program's restricted mana may be spent on (`Program::mana_only`).
    pub fn only(&self) -> &[gx_prog::mana_only::Row] {
        &self.only
    }

    /// What the mana of a chosen type is for (`Program::typed_mana`).
    pub fn of_type(&self) -> &[gx_prog::mana_only::Typed] {
        &self.of_type
    }

    /// Whether some row may pay for one copy of a card and not for another (`Program::mana_tells_copies_apart`).
    pub fn tells_copies_apart(&self) -> bool {
        self.apart
    }
}

/// The `Program` methods of mana limited to the creature type its source chose (CR 106.6),
/// read from `$s.mana`.
macro_rules! typed_methods {
    ($s:ident) => {
        fn creature_rank(&$s, id: u16) -> u8 {
            $s.mana.rank(id)
        }
        fn typed_mana_asks(&$s) -> u8 {
            $s.mana.asks()
        }
        fn chosen_type_mana(&$s) -> bool {
            $s.mana.chosen_type()
        }
        fn typed_mana(&$s) -> &[gx_prog::mana_only::Typed] {
            $s.mana.of_type()
        }
    };
}
pub(crate) use typed_methods;
