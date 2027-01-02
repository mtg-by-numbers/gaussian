//! `gx-compile::filter::subtypes`: the program's subtype ids (CR 205.3).

use super::Refusal;

/// First name id reserved for names absent from the program's cards (an
/// unplayed partner card or a token name linked after compilation; CR 201.4,
/// 111.4): disjoint from the ids of cards' names, which stay below it (`gx-bench`'s `name_cards`
/// refuses more cards), and from `0` / `0xFFFF`.
pub const EXTRA_NAME_BASE: u16 = 0xC000;

/// Maximum number of extra names (`0xC000..=0xEFFE`): a word past them is a name made by stickers
/// (`gx_prog::table::name::MADE`).
pub const EXTRA_NAME_CAP: u16 = 0x2FFF;

/// The program's subtype ids (CR 205.3): the card data's own vocabulary,
/// numbered from 1 in the order the program's cards first name them, so
/// faces and filters compiled with one table agree (02 "Subtypes in faces
/// and filters"). The store never holds a name.
///
/// The table also holds what the program's restricted mana may be spent on (`gx_ir::mana::Only`, CR 106.6): a unit
/// of the `k`th distinct row compiled with this table has the class `64 + k` ([`Self::mana_only`],
/// `Program::mana_only`).
#[derive(Debug, Default)]
pub struct Subtypes {
    ids: std::cell::RefCell<std::collections::BTreeMap<String, u16>>,
    mana: std::cell::RefCell<Vec<gx_prog::mana_only::Row>>,
    /// What its mana of a chosen type is for ([`Self::typed_mana_row`]).
    typed_mana: std::cell::RefCell<Vec<gx_prog::mana_only::Typed>>,
    /// What the program's cards ask about where mana came from ([`Self::mana_source`]).
    sources: std::cell::RefCell<Vec<gx_prog::filter::Filter>>,
    /// The rare counter names its cards use ([`Self::rare_counter`]), each at its place.
    rare_counters: std::cell::RefCell<Vec<u8>>,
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

/// What names a row of the program's mana riders (CR 106.6): the spells it counts
/// for and what a unit spent on one does. Two riders that agree share a row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RiderKey {
    /// What each unit does to a spell it is spent on.
    Mark(gx_ir::mana::Mark),
    /// Mana that does not empty as steps end, for the duration: row 127, class 0xFF
    /// (CR 106.4, 500.5, 514.2), no spell counted.
    Persist(gx_ir::continuous::Duration),
}

impl Subtypes {
    /// The class of the mana that `row` says what may be spent on: `64 + k` for `k` its place in the program's
    /// table, one for each distinct row in compile order. More than 64 refuse `compile:mana subtypes` (the
    /// payment mask holds the classes 0 to 127).
    pub fn mana_row(&self, row: gx_prog::mana_only::Row) -> Result<u8, Refusal> {
        use gx_prog::mana_only::{ROWS, class};
        let mut list = self.mana.borrow_mut();
        let k = list.iter().position(|x| *x == row).unwrap_or(list.len());
        if k >= ROWS {
            return Err("compile:mana subtypes".to_owned());
        }
        if k == list.len() {
            list.push(row);
        }
        Ok(class(k as u8))
    }

    /// The place of `row` among the program's rows of mana of a chosen type (`Program::typed_mana`), one for each
    /// distinct row in compile order. A fourth refuses `compile:mana chosen type`.
    pub fn typed_mana_row(&self, row: gx_prog::mana_only::Typed) -> Result<u8, Refusal> {
        let mut list = self.typed_mana.borrow_mut();
        let k = list.iter().position(|x| *x == row).unwrap_or(list.len());
        if k >= gx_prog::mana_only::TYPED_ROWS {
            return Err("compile:mana chosen type".to_owned());
        }
        if k == list.len() {
            list.push(row);
        }
        Ok(k as u8)
    }

    /// The program's rows of mana of a chosen type ([`Self::typed_mana_row`]).
    pub fn typed_mana(&self) -> Vec<gx_prog::mana_only::Typed> {
        self.typed_mana.borrow().clone()
    }

    /// Empties the rows of what restricted mana may be spent on, and nothing else: for one that judges card after
    /// card, each as a program of its own would. Never between two cards of one program, whose classes would mix.
    pub fn next_judged(&self) {
        self.mana.borrow_mut().clear();
        self.typed_mana.borrow_mut().clear();
        self.sources.borrow_mut().clear();
        self.rare_counters.borrow_mut().clear();
    }

    /// The table of a program whose rare counter names are `list` (`gx_ir::effect::RARE_COUNTERS` indexes): their
    /// places go by the names, so the order of the cards does not matter.
    #[must_use]
    pub fn with_rare_counters(mut list: Vec<u8>) -> Self {
        list.sort_unstable();
        list.dedup();
        Self {
            rare_counters: list.into(),
            ..Self::default()
        }
    }

    /// The counter-pool id of rare counter name `i` in this program (CR 122.1): the place it has, or the next
    /// free one. An eleventh name refuses `compile:rare counter names`.
    pub fn rare_counter(&self, i: u8) -> Result<u8, Refusal> {
        let mut list = self.rare_counters.borrow_mut();
        let k = list.iter().position(|&x| x == i).unwrap_or(list.len());
        // Scoped wrong compile (CR 122.1): two such names are one kind of counter.
        let place = if crate::toggle::on("rare-counters-share-one-place") {
            0
        } else {
            k
        };
        let id = gx_ir::effect::RARE_PLACES.get(place).copied();
        let id = id.ok_or_else(|| "compile:rare counter names".to_owned())?;
        if k == list.len() {
            list.push(i);
        }
        Ok(id)
    }

    /// The program's rare counter names in the order of their places.
    pub fn rare_counters(&self) -> Vec<u8> {
        self.rare_counters.borrow().clone()
    }

    /// The query code of the mana that came from what `f` names (CR 106.3): `FROM + k` for question `k` of the
    /// program, one for each distinct filter in compile order. A filter that reads more of the source than what
    /// it is refuses `engine:mana source`, a ninth question `compile:mana sources`.
    pub fn mana_source(&self, f: &gx_ir::filter::Filter) -> Result<u8, Refusal> {
        match self.mana_source_of(f)? {
            (k, false) => Ok(k),
            (_, true) => Err("engine:mana source".to_owned()),
        }
    }

    /// [`Self::mana_source`] where the asking ability's source can be asked too, and whether `f` is that very
    /// permanent: the question is then of its name (`gx_prog::mana_rider::of_itself`), and no other may ask of a name.
    pub fn mana_source_of(&self, f: &gx_ir::filter::Filter) -> Result<(u8, bool), Refusal> {
        use gx_ir::filter::{Filter, ObjRef};
        let itself = match f {
            Filter::AllOf(v) => match v.as_slice() {
                [name @ Filter::Named(_), Filter::SameObject(ObjRef::Source)] => Some(name),
                _ => None,
            },
            _ => None,
        };
        let k = self.mana_question(itself.unwrap_or(f), itself.is_some())?;
        Ok((k, itself.is_some()))
    }

    /// The query code of question `f`, of a name exactly when `named`.
    fn mana_question(&self, f: &gx_ir::filter::Filter, named: bool) -> Result<u8, Refusal> {
        let f = super::compile_with(f, super::Site::Other, self, 0)?;
        if !named && gx_prog::mana_only::Row::spells(f).tells_copies_apart() {
            return Err("engine:mana source".to_owned());
        }
        if (gx_prog::mana_rider::of_itself(&[f]) != 0) != named {
            return Err("engine:mana source".to_owned());
        }
        let mut list = self.sources.borrow_mut();
        let k = list.iter().position(|x| *x == f).unwrap_or(list.len());
        if k >= gx_prog::mana_rider::SOURCES {
            return Err("compile:mana sources".to_owned());
        }
        if k == list.len() {
            list.push(f);
        }
        Ok(gx_prog::filter::mana_spent::FROM + k as u8)
    }

    /// The questions about where mana came from (`Program::mana_sources`).
    pub fn mana_sources(&self) -> Vec<gx_prog::filter::Filter> {
        self.sources.borrow().clone()
    }

    /// What the mana of class `c`, 1 to 63, may be spent on, as a row of the program's table (CR 106.6).
    pub fn mana_class_row(&self, c: u8) -> Result<gx_prog::mana_only::Row, Refusal> {
        crate::routine::mana::class::as_row(c, self)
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
    /// distinct [`RiderKey`]; past 96 refuses `compile:mana riders`.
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
            // The rows from there on are the persisting units' (`RiderKey::Persist`).
            .filter(|&k| k < gx_prog::mana_rider::PERSIST_FROM)
            .map(gx_prog::mana_rider::class)
            .ok_or_else(|| "compile:mana riders".to_owned())
    }

    /// What the program's restricted mana may be spent on, in class order (`Program::mana_only`).
    pub fn mana_only(&self) -> Vec<gx_prog::mana_only::Row> {
        self.mana.borrow().clone()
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
        // Atom values are i16: ids stay below 2^14.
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
