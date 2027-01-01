//! `gx-view::chars::values`: how many different values of one property the objects of a set have,
//! and how many of them share one value (CR 109.3, 201.2, 205.3m, 208.1). The one place that
//! folds a set by a property: `COUNT_DISTINCT`, an intervening "if" and a static's condition
//! read it.
//!
//! Design: [06-layers.md](../../../../docs/hld/06-layers.md).

use crate::chars::{self, sig};
use crate::derive::Program;
use crate::sba_cand::{counter::each_kind, ty};
use gx_prog::filter::values;
use gx_prog::subtype_kinds::CREATURE_TYPES;
use gx_prog::table::name::{each, shares, stays};
use gx_state::store::d01_store_identity_zones::{CounterCell, Slot};
use gx_state::store::d06_layers::ChEntry;

/// The most different values told apart.
const MOST: usize = 128;

/// The values met so far of property `prop` (a [`values`] code).
pub struct Values {
    prop: u8,
    /// Types, basic land types or colours, a bit each.
    mask: u32,
    /// Each other value, and how many objects have it.
    seen: [(u32, u16); MOST],
    n: usize,
    /// The objects with every creature type (CR 702.73a).
    all: u16,
}

impl Values {
    pub fn new(prop: u8) -> Self {
        Values {
            prop,
            mask: 0,
            seen: [(0, 0); MOST],
            n: 0,
            all: 0,
        }
    }

    /// Adds object `e`; `None` when it has a value too many, or the property is unknown. `every`
    /// (a wrong engine) takes each object's value for a new one.
    pub fn add(&mut self, prog: &dyn Program, e: &ChEntry, every: bool) -> Option<()> {
        let sig = u128::from_le_bytes(e.signature);
        match self.prop {
            // CR 208.1, 613: power after every effect, by value.
            values::POWERS => return self.note(u32::from(e.power as u16), every),
            // CR 305.6: the basic land types it has; one land can have several.
            values::LAND_TYPES => {
                for (k, &id) in prog.basic_land_subtypes().iter().enumerate() {
                    self.mask |= u32::from(chars::has_subtype(prog, e, id)) << k;
                }
            }
            // CR 205.2a: the card types it has.
            values::CARD_TYPES => self.mask |= sig::type_bits(sig),
            // CR 110.4: the permanent types it has; an instant, a sorcery and kindred are none.
            values::PERMANENT_TYPES => {
                self.mask |= sig::type_bits(sig) & gx_prog::filter::atom::PERMANENT_TYPES;
            }
            // It is in the group of each card type it has.
            values::ONE_CARD_TYPE => {
                let types = sig::type_bits(sig);
                for k in (0..u32::BITS).filter(|k| types >> k & 1 != 0) {
                    self.note(k, every)?;
                }
            }
            // CR 205.2a: all its card types together.
            values::ONE_TYPE_SET => {
                // Engine point: the card types of a card are read one by one, and one is enough.
                let first = gx_state::mutant::on("type-sets-compared-by-one-type");
                let types = sig::type_bits(sig);
                let types = if first {
                    types.isolate_lowest_one()
                } else {
                    types
                };
                return self.note(types, every);
            }
            // CR 105.2: WUBRG; colourless is no colour.
            values::COLOURS => self.mask |= (sig >> gx_prog::filter::sig::COLOURS) as u32 & 0x1F,
            // CR 105.5: the pair of an object of exactly two colours.
            values::COLOUR_PAIRS => return self.add_pair(sig, every),
            // CR 201.2: the names; an object with none shares none.
            values::NAMES | values::ONE_NAME | values::DOOR_NAMES if e.name == 0 => {}
            // CR 201.2a: an object that shares a name with one counted has no new name.
            values::NAMES => {
                let known = |x: &&mut (u32, u16)| !every && shares(x.0, e.name);
                match self.seen.iter_mut().take(self.n).find(known) {
                    // Engine point (CR 201.2b): the object asked first stays.
                    Some(x) if gx_state::mutant::on("two-names-count-in-order") => x.1 += 1,
                    Some(x) if !stays(x.0, e.name, true) => *x = (e.name, 1),
                    Some(_) => {}
                    None => return self.note(e.name, every),
                }
            }
            // It is in the group of each name it has. A locked half of a Room gives it none, so its
            // names are those of its unlocked doors (CR 709.5, 709.5j).
            values::ONE_NAME | values::DOOR_NAMES => {
                return self.add_names(e.name, every);
            }
            // CR 202.3: a land's is 0, a value like any other.
            values::MANA_VALUES => return self.note(u32::from(e.mana_value), every),
            values::CREATURE_TYPES | values::ONE_CREATURE_TYPE => {
                return self.add_creature_types(prog, e, every);
            }
            // CR 205.3j: each planeswalker type it has. "Every creature type" gives none.
            values::PLANESWALKER_TYPES => {
                let walkers = |id: &u16| prog.subtype_types(*id) & ty::PLANESWALKER != 0;
                for id in chars::subtypes(prog, e).into_iter().filter(walkers) {
                    self.note(u32::from(id), every)?;
                }
            }
            _ => return None,
        }
        Some(())
    }

    /// Adds each creature type of `e` (CR 205.3m), or that it has them all (CR 702.73a).
    fn add_creature_types(&mut self, prog: &dyn Program, e: &ChEntry, every: bool) -> Option<()> {
        if e.flags & chars::ch_flag::ALL_CREATURE_TYPES != 0 {
            self.all += 1;
            return Some(());
        }
        let types = chars::creature_types_of(prog, chars::subtypes(prog, e), false);
        for (k, &id) in types.iter().enumerate() {
            // Once for each type, whatever wrote it there twice.
            if id != 0 && !types.iter().take(k).any(|&t| t == id) {
                self.note(u32::from(id), every)?;
            }
        }
        Some(())
    }

    /// Adds the kinds of counters on slot `s` (CR 122.1), for [`values::COUNTER_KINDS`]; `None` as
    /// [`Self::add`] has it.
    pub fn add_counters(&mut self, pool: &[CounterCell], s: &Slot, every: bool) -> Option<()> {
        let mut all = Some(());
        each_kind(pool, s, |id, _| {
            all = all.and(self.note(u32::from(id), every));
        });
        all
    }

    /// Adds the colour pair of an object with signature `sig`, when it is exactly two colours (CR 105.5).
    fn add_pair(&mut self, sig: u128, every: bool) -> Option<()> {
        let of = (sig >> gx_prog::filter::sig::COLOURS) as u32 & 0x1F;
        // Engine point: an object of three colours or more is a pair too.
        let many = gx_state::mutant::on("colour-pairs-of-any-gold-object");
        if of.count_ones() == 2 || many && of.count_ones() > 2 {
            return self.note(of, every);
        }
        Some(())
    }

    /// Adds each name of an object by itself.
    fn add_names(&mut self, name: u32, every: bool) -> Option<()> {
        // Engine point (CR 709.5): a Room with both doors unlocked has one name.
        let one =
            self.prop == values::DOOR_NAMES && gx_state::mutant::on("door-names-one-for-each-room");
        let names = each(name).into_iter().filter(|&n| n != 0);
        for n in names.take(if one { 1 } else { 2 }) {
            self.note(n, every)?;
        }
        Some(())
    }

    fn note(&mut self, v: u32, every: bool) -> Option<()> {
        if let Some(x) = self.seen.iter_mut().take(self.n).find(|x| x.0 == v)
            && !every
        {
            x.1 += 1;
            return Some(());
        }
        *self.seen.get_mut(self.n)? = (v, 1);
        self.n += 1;
        Some(())
    }

    /// The number asked for.
    pub fn number(&self) -> u32 {
        match self.prop {
            values::LAND_TYPES | values::CARD_TYPES | values::PERMANENT_TYPES | values::COLOURS => {
                self.mask.count_ones()
            }
            values::CREATURE_TYPES if self.all > 0 => CREATURE_TYPES,
            // CR 702.73a: an object with every creature type is in each type's group.
            values::ONE_NAME
            | values::ONE_CREATURE_TYPE
            | values::ONE_CARD_TYPE
            | values::ONE_TYPE_SET => {
                // Engine point: an object with every creature type is in no group.
                let all = if gx_state::mutant::on("largest-group-skips-changelings") {
                    0
                } else {
                    self.all
                };
                let most = self.seen.iter().map(|x| x.1).max().unwrap_or(0);
                u32::from(most) + u32::from(all)
            }
            _ => self.n as u32,
        }
    }
}
