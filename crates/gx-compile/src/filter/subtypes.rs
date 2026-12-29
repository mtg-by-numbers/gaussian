//! `gx-compile::filter::subtypes`: the program's subtype ids (CR 205.3).

use super::Refusal;

/// First name id reserved for names absent from the program's cards (an
/// unplayed partner card or a token name linked after compilation; CR 201.4,
/// 111.4): disjoint from the ids of cards' names, which stay below it (`gx-bench`'s `name_cards`
/// refuses more cards), and from `0` / `0xFFFF`.
pub const EXTRA_NAME_BASE: u16 = 0xC000;

/// Maximum number of extra names (`0xC000..=0xFFFE`).
pub const EXTRA_NAME_CAP: u16 = 0x3FFF;

/// The program's subtype ids (CR 205.3): the card data's own vocabulary,
/// numbered from 1 in the order the program's cards first name them, so
/// faces and filters compiled with one table agree (02 "Subtypes in faces
/// and filters"). The store never holds a name.
///
/// The table also numbers the program's restricted-mana spell subtypes
/// (`gx_ir::mana::ManaMore::spell_subtype`, CR 106.6): the `k`th distinct one
/// compiled with this table carries restriction class `64 + k` in its mana
/// words, and the program lists its ids in that order
/// ([`Self::mana_subtypes`], `Program::mana_subtypes`).
#[derive(Debug, Default)]
pub struct Subtypes {
    ids: std::cell::RefCell<std::collections::BTreeMap<String, u16>>,
    mana: std::cell::RefCell<Vec<ManaEntry>>,
    granted: std::cell::RefCell<Vec<(gx_prog::filter::Filter, u8)>>,
    /// The program's mana riders: row `r` of `Program::mana_riders` is the
    /// `r`th distinct [`RiderKey`] compiled with this table.
    riders: std::cell::RefCell<Vec<RiderKey>>,
    /// The face being compiled: its riders with the index each trigger rider's
    /// trigger has among the face's granted triggers (`layout::compile`).
    face_riders: std::cell::RefCell<Vec<(RiderKey, Option<u8>)>>,
    /// The program's card names with their name ids (CR 201.4): what a
    /// `Filter::Named` outside a meld set compiles against. Empty and inactive
    /// until [`Self::set_card_names`] is called.
    card_names: std::cell::RefCell<std::collections::BTreeMap<String, u16>>,
    /// Whether [`Self::set_card_names`] gave this table a program's card names.
    has_card_names: std::cell::Cell<bool>,
    /// Number of absent/token names allocated in [`EXTRA_NAME_BASE`..].
    extra_names: std::cell::Cell<u16>,
    /// Whether some object has the protection that others have ([`Self::protections_with`]).
    gives_protection: std::cell::Cell<bool>,
}

/// One place of the program's restricted-mana list (`Program::mana_subtypes`,
/// CR 106.6): a spell subtype, or a card-type restriction that needs a place
/// only for its zone flag.
#[derive(Clone, Debug, PartialEq, Eq)]
struct ManaEntry {
    /// The subtype's name; empty for a pair entry.
    name: String,
    /// A creature spell of the subtype only.
    creature: bool,
    /// Also pays abilities of the subtype's sources.
    ability: bool,
    /// Pays abilities of sources in any zone (CR 109.2c, 113.7).
    any_zone: bool,
    /// The card-type restriction's pair class (1 to 63) for a pair entry, else 0.
    pair: u8,
    /// A prohibition (`MANA_SUB_PROHIBIT`): the `Use` code of the spells it still pays, else 0.
    allow: u8,
    /// A spell property (`MANA_SUB_PROP`): its `SpellProp::code`, else 0.
    prop: u8,
}

/// What names a row of the program's mana riders (CR 106.6): the spells it counts
/// for and what a unit spent on one does. Two riders that agree share a row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RiderKey {
    /// A delayed trigger made for each unit spent (CR 603.7a).
    Trigger(gx_ir::mana::SpentOn, Box<gx_ir::effect::Body>),
    /// Haste for the creature spell the unit is spent on: of this subtype or any,
    /// until the end of the turn or with no end (CR 702.10, 611.2a, 611.2c).
    Haste(Option<String>, gx_ir::mana::RiderUntil),
    /// Mana that does not empty as steps end, for the duration: row 127, class 0xFF
    /// (CR 106.4, 500.5, 514.2), no spell counted.
    Persist(gx_ir::continuous::Duration),
}

impl RiderKey {
    /// The key of the trigger rider `w`.
    pub fn trigger(w: &gx_ir::mana::ManaWhenSpent) -> Self {
        Self::Trigger(w.spells.clone(), Box::new(w.body.clone()))
    }

    /// The key of the haste rider `x`.
    pub fn haste(x: &gx_ir::mana::ManaRider) -> Self {
        Self::Haste(x.spell_subtype.clone(), x.until)
    }
}

impl Subtypes {
    /// The restriction class of a spell subtype `name` (CR 106.6, 205.3),
    /// of a creature spell of it when `creature`: `64 + k` for `k` its place
    /// in the program's restricted-mana subtypes, one new place per distinct
    /// quadruple in compile order. `ability` marks a class that also pays the
    /// abilities of sources of the subtype (CR 106.6,
    /// `gx_prog::spell::MANA_SUB_ABILITY`). More than 64 distinct triples refuse
    /// `compile:mana subtypes` (the class byte holds 0 to 255 and the payment
    /// mask `u128` holds classes 0 to 127).
    pub fn mana_class(
        &self,
        name: &str,
        creature: bool,
        ability: bool,
        any_zone: bool,
    ) -> Result<u8, Refusal> {
        self.place(ManaEntry {
            name: name.to_owned(),
            creature,
            ability,
            any_zone,
            pair: 0,
            allow: 0,
            prop: 0,
        })
    }

    /// The restriction class of a card-type restriction whose abilities are of
    /// sources in any zone (CR 106.6, 109.2c, 602.2b): `pair` is its coded pair
    /// (`ManaMore::class`), kept as a place of its own in the list, flagged
    /// `gx_prog::spell::MANA_SUB_PAIR | MANA_SUB_ANY_ZONE`; the same pair is one
    /// place, and it differs from the battlefield-only pair, which has no place.
    pub fn mana_pair_class(&self, pair: u8) -> Result<u8, Refusal> {
        self.place(ManaEntry {
            name: String::new(),
            creature: false,
            ability: false,
            any_zone: true,
            pair,
            allow: 0,
            prop: 0,
        })
    }

    /// The restriction class of a prohibition (CR 106.6, 118.12): mana that
    /// pays the spells of `Use` code `allow` (1 to 7), every ability and every
    /// cost-only frame; its place in the list is flagged `MANA_SUB_PROHIBIT`.
    pub fn mana_prohibit_class(&self, allow: u8) -> Result<u8, Refusal> {
        self.place(ManaEntry {
            name: String::new(),
            creature: false,
            ability: false,
            any_zone: false,
            pair: 0,
            allow,
            prop: 0,
        })
    }

    /// The class of mana that pays only a spell with property `prop` (`SpellProp::code`;
    /// CR 106.6): one place flagged `gx_prog::spell::MANA_SUB_PROP` for each property.
    pub fn mana_prop_class(&self, prop: u8) -> Result<u8, Refusal> {
        self.place(ManaEntry {
            name: String::new(),
            creature: false,
            ability: false,
            any_zone: false,
            pair: 0,
            allow: 0,
            prop,
        })
    }

    fn place(&self, e: ManaEntry) -> Result<u8, Refusal> {
        let mut list = self.mana.borrow_mut();
        let k = match list.iter().position(|x| *x == e) {
            Some(k) => k,
            None => {
                let k = list.len();
                if k >= 64 {
                    return Err("compile:mana subtypes".to_owned());
                }
                list.push(e);
                k
            }
        };
        Ok(64 + u8::try_from(k).map_err(|_| "compile:mana subtypes".to_owned())?)
    }

    /// Notes that rider `key` of the face being compiled has the granted trigger `k`
    /// (a haste rider has none; it is noted once).
    pub fn rider_note(&self, key: RiderKey, k: Option<u8>) {
        let mut list = self.face_riders.borrow_mut();
        if k.is_some() || !list.iter().any(|(x, y)| *x == key && y.is_none()) {
            list.push((key, k));
        }
    }

    /// The face's riders and their granted trigger indexes, in compile order.
    pub fn rider_take(&self) -> Vec<(RiderKey, Option<u8>)> {
        std::mem::take(&mut *self.face_riders.borrow_mut())
    }

    /// The class byte of a mana rider (CR 106.6): `0x80 | row`, one row for each
    /// distinct [`RiderKey`]; past 126 refuses `compile:mana riders`.
    pub fn rider_class(&self, key: &RiderKey) -> Result<u8, Refusal> {
        if let RiderKey::Persist(d) = key {
            return Ok(match d {
                gx_ir::continuous::Duration::EndOfCombat => {
                    gx_prog::mana_rider::PERSIST_COMBAT_CLASS
                }
                _ => gx_prog::mana_rider::PERSIST_CLASS,
            });
        }
        let mut list = self.riders.borrow_mut();
        let k = list.iter().position(|x| x == key).unwrap_or_else(|| {
            list.push(key.clone());
            list.len() - 1
        });
        u8::try_from(k)
            .ok()
            // Rows 126 and 127 are the persisting units' (`RiderKey::Persist`).
            .filter(|&k| k < gx_prog::mana_rider::PERSIST_COMBAT_ROW)
            .map(gx_prog::mana_rider::class)
            .ok_or_else(|| "compile:mana riders".to_owned())
    }

    /// The program's restricted-mana subtype ids in class order (class
    /// `64 + k` is `mana_subtypes()[k]`), the ids the same table numbers for
    /// faces (`Program::mana_subtypes`), each with
    /// `gx_prog::spell::MANA_SUB_CREATURE` when its class pays only a
    /// creature spell of the subtype, `MANA_SUB_ABILITY` when it also pays
    /// abilities of its sources, `MANA_SUB_ANY_ZONE` when those sources may be
    /// in any zone; a pair entry holds a pair class (`MANA_SUB_PAIR`).
    pub fn mana_subtypes(&self) -> Result<Vec<u16>, Refusal> {
        use gx_prog::spell::{
            MANA_SUB_ABILITY, MANA_SUB_ANY_ZONE, MANA_SUB_CREATURE, MANA_SUB_PAIR,
            MANA_SUB_PROHIBIT, MANA_SUB_PROP,
        };
        let entries = self.mana.borrow().clone();
        entries
            .iter()
            .map(|e| {
                if e.allow != 0 {
                    return Ok(u16::from(e.allow) | MANA_SUB_PAIR | MANA_SUB_PROHIBIT);
                }
                if e.prop != 0 {
                    return Ok(u16::from(e.prop) | MANA_SUB_PAIR | MANA_SUB_PROP);
                }
                let zone = if e.any_zone { MANA_SUB_ANY_ZONE } else { 0 };
                if e.pair != 0 {
                    return Ok(u16::from(e.pair) | MANA_SUB_PAIR | zone);
                }
                let id = self.id(&e.name)?;
                // A subtype id is below every flag.
                if id >= MANA_SUB_PAIR {
                    return Err("compile:mana subtypes".to_owned());
                }
                let creature = if e.creature { MANA_SUB_CREATURE } else { 0 };
                let ability = if e.ability { MANA_SUB_ABILITY } else { 0 };
                Ok(id | creature | ability | zone)
            })
            .collect()
    }

    /// The id (1 to 255) of the protection quality `f` a layer-6 grant names
    /// (CR 702.16a, 613.1f) and of what it `keeps` ([`gx_prog::filter::keeps`]), one new id per
    /// distinct pair in compile order; more than 255 refuse `compile:granted protection qualities`.
    pub fn granted_protection(&self, f: gx_prog::filter::Filter, keeps: u8) -> Result<u8, Refusal> {
        let f = (f, keeps);
        let mut list = self.granted.borrow_mut();
        let k = match list.iter().position(|x| *x == f) {
            Some(k) => k,
            None => {
                list.push(f);
                list.len() - 1
            }
        };
        u8::try_from(k + 1).map_err(|_| "compile:granted protection qualities".to_owned())
    }

    /// The program's granted protection qualities in id order (id `k` is
    /// `granted_protections()[k - 1]`, `Program::granted_protection_filter`).
    pub fn granted_protections(&self) -> Vec<gx_prog::filter::Filter> {
        self.granted
            .borrow()
            .iter()
            .take(255)
            .map(|x| x.0)
            .collect()
    }

    /// Notes that some object of the program has the protection that others have (CR 702.16a, 613.1f).
    pub(crate) fn gives_protection(&self) {
        self.gives_protection.set(true);
    }

    /// [`Self::granted_protections`] and [`Self::granted_keeps`], with the qualities that the faces
    /// `rows` print where an effect can give any of them ([`Self::gives_protection`]).
    pub fn protections_with(
        &self,
        rows: &[crate::layout::Row],
    ) -> (Vec<gx_prog::filter::Filter>, Vec<u8>) {
        let (mut filters, mut keeps) = (self.granted_protections(), self.granted_keeps());
        let printed = rows.iter().flat_map(|r| &r.protection_filters);
        for f in printed.filter(|_| self.gives_protection.get()) {
            let none = gx_prog::filter::keeps::NONE;
            let held = filters
                .iter()
                .zip(&keeps)
                .any(|(g, k)| g == f && *k == none);
            if !held && !f.reads_chosen() && filters.len() < 255 {
                filters.push(*f);
                keeps.push(none);
            }
        }
        (filters, keeps)
    }

    /// What each of [`Self::granted_protections`] keeps (`Program::granted_protection_keeps`).
    pub fn granted_keeps(&self) -> Vec<u8> {
        self.granted
            .borrow()
            .iter()
            .take(255)
            .map(|x| x.1)
            .collect()
    }

    /// The id of subtype `name`, given a new one on first use.
    pub fn id(&self, name: &str) -> Result<u16, Refusal> {
        let mut ids = self.ids.borrow_mut();
        if let Some(&i) = ids.get(name) {
            return Ok(i);
        }
        // Atom values are i16 and two flag bits ride a `mana_subtypes`
        // entry: ids stay below 2^14.
        let i = u16::try_from(ids.len() + 1)
            .ok()
            .filter(|&i| i < 0x4000)
            .ok_or_else(|| "compile:subtype ids".to_owned())?;
        ids.insert(name.to_owned(), i);
        Ok(i)
    }

    /// Gives the table the program's card names: `(name, name id)` pairs; a name
    /// listed twice keeps its first id (CR 201.4). Marks the table active so
    /// [`Self::resolve_card_name`] also assigns stable ids to absent cards and
    /// token names linked afterwards.
    pub fn set_card_names<'a>(&self, names: impl IntoIterator<Item = (&'a str, u16)>) {
        self.has_card_names.set(true);
        let mut m = self.card_names.borrow_mut();
        for (n, id) in names {
            m.entry(n.to_owned()).or_insert(id);
        }
    }

    /// The name id of the card named `name` (CR 201.4), if already recorded in
    /// the table.
    pub fn card_name(&self, name: &str) -> Option<u16> {
        self.card_names.borrow().get(name).copied()
    }

    /// Resolves `name` to its program name id (CR 201.4, 111.4): returns `None`
    /// when [`Self::set_card_names`] was never called; otherwise returns the
    /// recorded id or allocates one fresh non-zero id in
    /// `EXTRA_NAME_BASE..=0xFFFE` so an absent card matches nothing and a token
    /// linked afterwards shares the same id.
    pub fn resolve_card_name(&self, name: &str) -> Option<u16> {
        if !self.has_card_names.get() {
            return None;
        }
        let mut m = self.card_names.borrow_mut();
        if let Some(&id) = m.get(name) {
            return Some(id);
        }
        let k = self.extra_names.get();
        if k >= EXTRA_NAME_CAP {
            return None;
        }
        self.extra_names.set(k + 1);
        let id = EXTRA_NAME_BASE + k;
        m.insert(name.to_owned(), id);
        Some(id)
    }

    /// Every card and extra name recorded in the table with its name id.
    pub fn card_names(&self) -> Vec<(String, u16)> {
        self.card_names
            .borrow()
            .iter()
            .map(|(n, &id)| (n.clone(), id))
            .collect()
    }

    /// The id of subtype `name`, or `0` if no card has named it.
    pub fn lookup(&self, name: &str) -> u16 {
        self.ids.borrow().get(name).copied().unwrap_or(0)
    }

    /// Every name given so far with its id, in id order.
    pub fn names(&self) -> Vec<(String, u16)> {
        let mut v: Vec<_> = self
            .ids
            .borrow()
            .iter()
            .map(|(n, i)| (n.clone(), *i))
            .collect();
        v.sort_by_key(|x| x.1);
        v
    }

    /// Ids given so far.
    pub fn len(&self) -> usize {
        self.ids.borrow().len()
    }

    /// Whether no id was given.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}
