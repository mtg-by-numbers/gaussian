//! Event-group storage and LKI reference counting for "one or more" batch
//! triggers (CR 603.2c, 603.10a, 608.2h; D17).
//!
//! A batch trigger's event group is a contiguous run of up to
//! [`stack_word::MAX_GROUP`] (320) `ObjRef`s in the existing `targets` pool.
//! While the trigger is pending, its handle lives in `Pending.group_at`
//! (`08-pending.toml`), with `pflag::GROUP_LKI` set when each member holds a
//! reference-counted `Lki` row. On `TriggerPut` onto stack object `si`, the
//! handle moves into a `choices` pool run tagged with [`GROUP_TAG`], beside a
//! modal ability's [`MODE_TAG`] words (CR 603.3c, 700.2a): a tagged run is one
//! or two words, never more (`act::lki` keeps a departed source in its own
//! `Lki` row, D17). An ability with a group of one entry and no mode word takes
//! no run: its `choice_at` names the entry ([`stack_word::lone`]; #6576), so 160
//! such abilities do not fill the pool. [`ability_group`] answers for both. `TriggerPut(DROP)` and `PopStack` free the `targets`
//! pool run and release the aggregated LKI references; `CopyStack` clones the
//! run and takes its own LKI references.

use super::*;

/// High-byte tag identifying an event-group handle word in a triggered
/// ability's `choices` pool run.
pub const GROUP_TAG: u32 = 0x4700_0000;
/// High-byte tag identifying a chosen-mode word in a triggered ability's
/// `choices` pool run (CR 603.3c, 700.2a): the low 24 bits hold the mode mask
/// (`1 << m`, as a spell's mode word).
pub const MODE_TAG: u32 = 0x4D00_0000;
/// Mask of a tag word's high byte ([`GROUP_TAG`], [`MODE_TAG`]).
pub const GROUP_TAG_MASK: u32 = 0xFF00_0000;
/// The bits of a tag word beside its high byte.
pub const TAG_BITS: u32 = !GROUP_TAG_MASK;
/// Bit 16 of a group word: every member in the `targets` run holds one LKI
/// reference that `PopStack` releases (and `CopyStack` clones).
pub const GROUP_LKI_BIT: u32 = 1 << 16;
/// Bit 17 of a group word: the one-member group holds a named object for
/// `ctx.event_a` (Ward/Exalted/Flanking or a non-program delayed `named`
/// trigger, CR 603.7, 610.3, 702.21a), rather than a compiled trigger's event
/// group whose `ctx.event_a` carries the event's player seat (CR 603.2,
/// 603.10a, 608.2h).
pub const GROUP_NAMED_BIT: u32 = 1 << 17;

/// Bit 18 of a group word: the last entry of the run is the event's other object (such as the
/// spell a creature became the target of), not a member. Such a word always takes a run of its own.
pub const GROUP_OTHER_BIT: u32 = 1 << 18;

/// Bit 19 of a group word: the last entry of the run is the object that gave the ability (CR
/// 113.10, 201.5a), behind the event's other object. Such a word takes a run of its own too.
pub const GROUP_GIVER_BIT: u32 = 1 << 19;

/// How many entries of a run whose group word is `word` stand behind its members.
const fn behind(word: u32) -> usize {
    (word & (GROUP_OTHER_BIT | GROUP_GIVER_BIT)).count_ones() as usize
}

/// The run word of the members of the group at `group_at`, whose group word has the bits `word`
/// ([`GROUP_OTHER_BIT`], [`GROUP_GIVER_BIT`]); 0 for no member.
pub const fn members_of(group_at: u16, word: u32) -> u16 {
    let k = behind(word);
    if k == 0 {
        return group_at;
    }
    match stack_word::run(group_at) {
        Some((first, n)) if n > k => stack_word::at(first, n - k),
        _ => 0,
    }
}

/// The most tag words a triggered ability's `choices` run holds: its
/// event-group word ([`GROUP_TAG`]) and its chosen mode word ([`MODE_TAG`],
/// CR 603.3c).
pub const MAX_TAG_WORDS: usize = 2;

/// The group word a [`stack_word::lone`] `choice_at` stands for: what a run of one word would
/// hold. None for any other `choice_at`. The only decoder of that form.
pub fn lone_group_word(choice_at: u16) -> Option<u32> {
    // Engine point (CR 603.2, 608.2c; wrong): the word is read as a run alone, so the ability
    // has lost the object of its event.
    if crate::mutant::on("lone-event-object-unread") {
        return None;
    }
    let (entry, lki, named) = stack_word::lone_of(choice_at)?;
    let named = if named { GROUP_NAMED_BIT } else { 0 };
    Some(encode_group(stack_word::at(entry, 1), lki) | named)
}

/// The `choice_at` that stands for a run of the group word `word` alone, for a group of one
/// entry; none for a longer group, whose word needs its run, and for one with the event's other
/// object or the giver ([`GROUP_OTHER_BIT`], [`GROUP_GIVER_BIT`]), which this form has no bit for.
pub fn lone_choice_at(word: u32) -> Option<u16> {
    if behind(word) != 0 {
        return None;
    }
    let (group_at, lki) = decode_group(word)?;
    match stack_word::run(group_at)? {
        (entry, 1) => Some(stack_word::lone(entry, lki, word & GROUP_NAMED_BIT != 0)),
        _ => None,
    }
}

/// The tag words of stack ability `si`'s `choices` run: a run of
/// [`MAX_TAG_WORDS`] words at most, holding its [`MODE_TAG`] word, its
/// event-group word ([`GROUP_TAG`]) or both (CR 603.3c, 700.2a), the first `n`
/// of the array; for a [`stack_word::lone`] `choice_at` the word it stands for. `None` for a
/// stack object that is not an ability, has no run, or holds a run of
/// another shape. An activated ability's modal pick is a [`MODE_TAG`] word of
/// its run too (CR 602.2b, 700.2a); no other word of an activated run carries
/// a tag byte, so the tag search finds only that.
pub fn ability_tag_run(
    slots: &[Slot],
    choices: &[u32],
    si: usize,
) -> Option<([u32; MAX_TAG_WORDS], usize)> {
    let s = slots.get(si)?;
    if s.stack_source == 0 || s.choice_at == 0 {
        return None;
    }
    let mut w = [0; MAX_TAG_WORDS];
    if let Some(word) = lone_group_word(s.choice_at) {
        *w.first_mut()? = word;
        return Some((w, 1));
    }
    let (first, count) = stack_word::run(s.choice_at)?;
    w.get_mut(..count)?
        .copy_from_slice(choices.get(first..first + count)?);
    Some((w, count))
}

/// The word tagged `tag` ([`GROUP_TAG`], [`MODE_TAG`]) held by stack ability
/// `si`'s `choices` run, if any; the tags are found by their high byte, so the
/// order they were written in does not matter.
pub fn ability_tag_word(slots: &[Slot], choices: &[u32], si: usize, tag: u32) -> Option<u32> {
    let (w, n) = ability_tag_run(slots, choices, si)?;
    let mut tags = w.into_iter().take(n);
    tags.find(|&w| w & GROUP_TAG_MASK == tag)
}

/// The bits of a group word that hold its run word.
pub const GROUP_AT: u32 = 0xFFFF;

/// Encodes `(group_at, has_lki)` as a tagged `choices` pool word.
pub const fn encode_group(group_at: u16, has_lki: bool) -> u32 {
    GROUP_TAG | (if has_lki { GROUP_LKI_BIT } else { 0 }) | (group_at as u32)
}

/// Decodes a tagged `choices` pool word into `(group_at, has_lki)`: the whole run, with the
/// event's other object, for a fold that takes, copies or frees it.
pub const fn decode_group(word: u32) -> Option<(u16, bool)> {
    if word & GROUP_TAG_MASK != GROUP_TAG {
        return None;
    }
    let at = word as u16;
    if at == 0 {
        return None;
    }
    Some((at, word & GROUP_LKI_BIT != 0))
}

/// Word offset within a triggered ability's `choices` run that holds its
/// event-group word (0 for a 1-word group-only run, after a mode word for a
/// 2-word run), if any; none when a [`stack_word::lone`] `choice_at` stands for it.
pub fn ability_group_word_offset(slots: &[Slot], choices: &[u32], si: usize) -> Option<usize> {
    if stack_word::lone_of(slots.get(si)?.choice_at).is_some() {
        return None;
    }
    let (w, n) = ability_tag_run(slots, choices, si)?;
    let mut tags = w.into_iter().take(n);
    tags.position(|w| decode_group(w).is_some())
}

/// The members of the event group of stack ability `si`, as `(group_at, has_lki)`, if it has any.
/// The one answer for a reader of the group: the event's other object is no member of it
/// ([`ability_other`]).
pub fn ability_group(slots: &[Slot], choices: &[u32], si: usize) -> Option<(u16, bool)> {
    let word = ability_tag_word(slots, choices, si, GROUP_TAG)?;
    let (at, lki) = decode_group(word)?;
    let at = members_of(at, word);
    (at != 0).then_some((at, lki))
}

/// The entry of the targets pool that holds the event's other object of stack ability `si`, if it
/// has one: a full reference, or the row that keeps what it was, as a member's entry.
pub fn ability_other(slots: &[Slot], choices: &[u32], si: usize) -> Option<usize> {
    let word = ability_tag_word(slots, choices, si, GROUP_TAG)?;
    if word & GROUP_OTHER_BIT == 0 {
        return None;
    }
    let (first, n) = stack_word::run(decode_group(word)?.0)?;
    (first + n).checked_sub(behind(word))
}

/// The entry of the targets pool that holds the object that gave stack ability `si` to its source
/// (CR 113.10, 201.5a), if the ability names it: as [`ability_other`]'s.
pub fn ability_giver(slots: &[Slot], choices: &[u32], si: usize) -> Option<usize> {
    let word = ability_tag_word(slots, choices, si, GROUP_TAG)?;
    if word & GROUP_GIVER_BIT == 0 {
        return None;
    }
    let (first, n) = stack_word::run(decode_group(word)?.0)?;
    Some(first + n - 1)
}

/// The whole run of stack ability `si`'s event group as `(group_at, has_lki)`, the event's other
/// object and the giver with it: for what copies and frees it, and what keeps each as it last was.
pub fn ability_group_whole(slots: &[Slot], choices: &[u32], si: usize) -> Option<(u16, bool)> {
    decode_group(ability_tag_word(slots, choices, si, GROUP_TAG)?)
}

/// Whether stack ability `si`'s event-group word carries [`GROUP_NAMED_BIT`]
/// (its member 0 belongs in `ctx.event_a` as a named object rather than a
/// compiled trigger's event group).
pub fn ability_group_is_named(slots: &[Slot], choices: &[u32], si: usize) -> bool {
    ability_tag_word(slots, choices, si, GROUP_TAG).is_some_and(|w| w & GROUP_NAMED_BIT != 0)
}

/// Maximum distinct LKI rows touched by one trigger: every row of the largest store.
const MAX_LKI: usize = crate::store::n8::LKI_ROWS;
/// The rows a group of [`stack_word::MAX_RUN`] members can touch: those, subject and source.
const SMALL_LKI: usize = 2 + stack_word::MAX_RUN;

/// Aggregated LKI reference adjustments, deduplicated by LKI row so a row
/// referenced multiple times (e.g. both `subject_lki` and group member 0) is
/// checked, journalled, and updated once with its exact total delta.
pub(in crate::event::emit) struct LkiDeltas {
    rows: [(u16, u8); MAX_LKI],
    len: usize,
}

impl LkiDeltas {
    pub(in crate::event::emit) const EMPTY: Self = Self {
        rows: [(NO_LKI, 0); MAX_LKI],
        len: 0,
    };

    pub(in crate::event::emit) fn push(&mut self, row: u16, n: u8) {
        if row == NO_LKI || n == 0 {
            return;
        }
        for (r, count) in self.rows.iter_mut().take(self.len) {
            if *r == row {
                *count = count.saturating_add(n);
                return;
            }
        }
        if let Some(slot) = self.rows.get_mut(self.len) {
            *slot = (row, n);
            self.len += 1;
        }
    }

    pub(in crate::event::emit) fn slice(&self) -> &[(u16, u8)] {
        self.rows.get(..self.len).unwrap_or(&[])
    }
}

/// Planned LKI hold for one distinct row inside a grouped `TriggerPend`.
#[derive(Clone, Copy)]
struct HoldSlot {
    row: usize,
    fresh: bool,
    refs: u8,
    img: [u8; Lki::SIZE],
    /// The departed object's facts word (D-ARCH1), already canonical for the
    /// shared image.
    facts: Option<u64>,
}

impl HoldSlot {
    const ZERO: Self = Self {
        row: 0,
        fresh: false,
        refs: 0,
        img: [0; Lki::SIZE],
        facts: None,
    };

    /// This row as the fold's counters see it (`spill::kept`).
    fn kept(&self) -> (usize, bool, u32, bool) {
        let facts = self.facts.is_some_and(|w| w != 0);
        (self.row, self.fresh, image_old(&self.img), facts)
    }
}

/// Deduplicated LKI hold plan for a grouped `TriggerPend`.
struct HoldPlan<const L: usize> {
    slots: [HoldSlot; L],
    len: usize,
}

impl<const L: usize> HoldPlan<L> {
    const EMPTY: Self = Self {
        slots: [HoldSlot::ZERO; L],
        len: 0,
    };

    fn add<B: MarkOps>(
        &mut self,
        r: &Regions<'_, B>,
        img: &[u8; Lki::SIZE],
        facts: Option<u64>,
    ) -> Result<u16, EmitError> {
        for s in self.slots.iter_mut().take(self.len) {
            if same_lki(&s.img, img) {
                let base = if s.fresh {
                    0
                } else {
                    r.lki.get(s.row).map_or(0, |l| l.refs)
                };
                if u16::from(base) + u16::from(s.refs) < u16::from(u8::MAX - 1) {
                    s.refs += 1;
                    s.facts = s.facts.or(facts);
                    return Ok(s.row as u16);
                }
            }
        }
        let (row, fresh) = r
            .lki_find_not(img, self.slots.get(..self.len).unwrap_or(&[]))
            .ok_or(lki_full(1))?;
        let slot = self.slots.get_mut(self.len).ok_or(hold_full())?;
        *slot = HoldSlot {
            row,
            fresh,
            refs: 1,
            img: *img,
            facts,
        };
        self.len += 1;
        Ok(row as u16)
    }

    /// The spill entries the write phase takes: one per fresh row with a
    /// nonzero facts word (D-ARCH1).
    fn spill_need(&self) -> usize {
        self.slots
            .iter()
            .take(self.len)
            .filter(|s| s.fresh && s.facts.is_some_and(|w| w != 0))
            .count()
    }
}

/// Planned targets-pool run release (first, end).
pub(in crate::event::emit) type GroupRelease = Option<(usize, usize)>;

/// Planned `TriggerPut` group transfer or drop.
pub(in crate::event::emit) struct PutGroupPlan {
    choice_at: Option<u16>,
    group_word: u32,
    free_run: GroupRelease,
    lki_drops: LkiDeltas,
}

struct ParsedGroup<const N: usize, const L: usize> {
    /// Targets-pool entries to write: live members store their `ObjRef`
    /// (`incarnation != 0`), while members holding LKI store their exact LKI
    /// row index as `ObjRef { slot: row, incarnation: 0 }` (unchanged by
    /// canonical slot rewrite, since `incarnation == 0`, while `lki[row].old`
    /// is rewritten).
    entries: [ObjRef; N],
    count: usize,
    plan: HoldPlan<L>,
    head_lki: [u16; 2],
    /// Where the words end that this reads: a tail of counters may follow ([`kept_tail`]).
    end: usize,
}

impl<B: MarkOps> Regions<'_, B> {
    /// Finds an existing matching row under the ceiling that the plan has not
    /// already claimed, or the lowest free row not already claimed as `fresh`
    /// in `claimed`.
    fn lki_find_not(&self, img: &[u8; Lki::SIZE], claimed: &[HoldSlot]) -> Option<(usize, bool)> {
        let rows = self.lki.len();
        let old = image_old(img);
        let shared = used_rows(self.lki_free, rows).find(|&i| {
            self.lki.get(i).is_some_and(|l| {
                l.old == old
                    && l.refs < u8::MAX - 1
                    && image_eq(l, &lki_from_bytes(img))
                    && !claimed.iter().any(|c| !c.fresh && c.row == i)
            })
        });
        if let Some(i) = shared {
            return Some((i, false));
        }
        (0..rows)
            .find(|&i| is_free(self.lki_free, i) && !claimed.iter().any(|c| c.fresh && c.row == i))
            .map(|i| (i, true))
    }

    /// Collects stored LKI row indices of a group's `targets` run into `deltas`
    /// (one ref per `incarnation == 0` entry). Returns `Err(BadOperand)` if
    /// `require` is set and a referenced row is out of bounds or free.
    pub(in crate::event::emit) fn push_group_lki(
        &self,
        group_at: u16,
        deltas: &mut LkiDeltas,
        require: Option<K>,
    ) -> Result<(), EmitError> {
        let Some((first, count)) = stack_word::run(group_at) else {
            return Ok(());
        };
        let end = (first + count).min(self.targets.len());
        for i in first..end {
            let Some(&t) = self.targets.get(i) else {
                continue;
            };
            if t.incarnation != 0 {
                continue;
            }
            let row = usize::from(t.slot);
            if row >= self.lki.len() || is_free(self.lki_free, row) {
                if let Some(k) = require {
                    return Err(EmitError::BadOperand(k));
                }
                continue;
            }
            deltas.push(t.slot, 1);
        }
        Ok(())
    }

    /// Journals a targets-pool group run before [`Self::group_run_free_put`].
    pub(in crate::event::emit) fn group_run_free_save(
        &mut self,
        group_at: u16,
        ev: u16,
    ) -> Result<GroupRelease, EmitError> {
        let Some((first, count)) = stack_word::run(group_at) else {
            return Ok(None);
        };
        let end = (first + count).min(self.targets.len());
        for i in first..end {
            self.save_word(pool::TARGETS, i, ev)?;
        }
        self.save_free_words(first, end, ev)?;
        Ok(Some((first, end)))
    }

    /// Frees a targets-pool group run planned by [`Self::group_run_free_save`].
    pub(in crate::event::emit) fn group_run_free_put(&mut self, plan: GroupRelease) {
        let Some((first, end)) = plan else {
            return;
        };
        for i in first..end {
            if let Some(t) = self.targets.get_mut(i) {
                *t = ObjRef::NONE;
            }
            self.put_free(i, true);
        }
    }

    /// Journals all aggregated LKI drops in `deltas` and their freed patches.
    pub(in crate::event::emit) fn lki_deltas_release_save(
        &mut self,
        deltas: &LkiDeltas,
        extra_patch: u8,
        k: K,
        ev: u16,
    ) -> Result<(), EmitError> {
        let mut p_ids = [0u8; MAX_LKI + 1];
        let mut n = 0;
        if extra_patch != 0
            && let Some(dst) = p_ids.first_mut()
        {
            *dst = extra_patch;
            n = 1;
        }
        for &(row, cnt) in deltas.slice() {
            let p = self.lki_patch_drop(row, cnt);
            if p != 0
                && let Some(dst) = p_ids.get_mut(n)
            {
                *dst = p;
                n += 1;
            }
            self.lki_release_save(row, cnt, ev)?;
        }
        self.patch_drops_save(p_ids.get(..n).unwrap_or(&[]), k, ev)
    }

    /// Applies all aggregated LKI drops in `deltas`.
    pub(in crate::event::emit) fn lki_deltas_release_put(&mut self, deltas: &LkiDeltas) {
        for &(row, n) in deltas.slice() {
            self.lki_release_put(row, n);
        }
    }

    /// Parses a grouped `TriggerPend` payload into its member `ObjRef`s and
    /// deduplicated LKI hold plan. The last `behind` entries are no members: such an object
    /// may be a member too (a creature that dealt damage to itself).
    fn parse_group_pend<const N: usize, const L: usize>(
        &self,
        ev: &Event,
        words: &[u16],
        behind: usize,
    ) -> Result<ParsedGroup<N, L>, EmitError> {
        let bad = EmitError::BadOperand(K::TriggerPend);
        let both = ev.cause & pend::SOURCE_IS_SUBJECT != 0;
        let has_group_lki = ev.cause & pend::GROUP_LKI != 0;
        let mut next = RECORD_WORDS;
        let (subject, sub_facts) = if ev.cause & pend::SUBJECT_LKI != 0 {
            let img = words.get(next..).ok_or(bad)?;
            next += LKI_WORDS;
            let w = Some(words_to_bytes::<{ Lki::SIZE }>(img).ok_or(bad)?);
            (w, facts_at(ev, words, &mut next, pend::SUBJECT_FACTS)?)
        } else {
            (None, None)
        };
        let (source, src_facts) = if ev.cause & pend::SOURCE_LKI != 0 {
            let img = words.get(next..).ok_or(bad)?;
            next += LKI_WORDS;
            let w = Some(words_to_bytes::<{ Lki::SIZE }>(img).ok_or(bad)?);
            (w, facts_at(ev, words, &mut next, pend::SOURCE_FACTS)?)
        } else {
            (None, None)
        };
        let source = if both { subject } else { source };
        let count = usize::from(*words.get(next).ok_or(bad)?);
        next += 1;
        if count == 0 {
            return Err(bad);
        }
        if count > N {
            return Err(EmitError::Capacity(CapacityExceeded {
                what: Capacity::Pool,
                need: count as u32,
                free: N as u32,
            }));
        }
        let mut entries = [ObjRef::NONE; N];
        for idx in 0..count {
            let lo = *words.get(next).ok_or(bad)?;
            let hi = *words.get(next + 1).ok_or(bad)?;
            next += 2;
            let v = u32::from(lo) | u32::from(hi) << 16;
            let obj = ObjRef::from_u32(v);
            let twice = || entries.iter().take(idx).any(|&prev| prev == obj);
            if obj.incarnation == 0 || (idx + behind < count && twice()) {
                return Err(bad);
            }
            if let Some(dst) = entries.get_mut(idx) {
                *dst = obj;
            }
        }
        let mut plan = HoldPlan::<L>::EMPTY;
        let sub_row = match &subject {
            Some(img) => plan.add(self, img, sub_facts)?,
            None => NO_LKI,
        };
        let src_row = match &source {
            Some(img) => plan.add(self, img, src_facts)?,
            None => NO_LKI,
        };
        if has_group_lki {
            let has_facts = ev.cause & pend::GROUP_FACTS != 0;
            for entry in entries.iter_mut().take(count) {
                let img = words.get(next..).ok_or(bad)?;
                next += LKI_WORDS;
                let facts = if has_facts {
                    let w = words.get(next..).ok_or(bad)?;
                    next += crate::facts::WORDS;
                    Some(crate::facts::from_words(w).ok_or(bad)?)
                } else {
                    None
                };
                let b = words_to_bytes::<{ Lki::SIZE }>(img).ok_or(bad)?;
                let img_old = lki_from_bytes(&b).old;
                // `old == 0` marks a member that remained live in a mixed
                // group: keep its live ObjRef (`incarnation != 0`) with no LKI.
                if img_old == 0 {
                    continue;
                }
                if img_old != entry.to_u32() {
                    return Err(bad);
                }
                let row = plan.add(self, &b, facts)?;
                *entry = ObjRef {
                    slot: row,
                    incarnation: 0,
                };
            }
        }
        Ok(ParsedGroup {
            entries,
            count,
            plan,
            head_lki: [sub_row, src_row],
            end: next,
        })
    }

    /// Cold path of `TriggerPend` when `ev.cause & pend::GROUP != 0`, with working memory
    /// for the group's size.
    #[cold]
    #[inline(never)]
    pub(super) fn fold_trigger_pend_group(
        &mut self,
        ev: &Event,
        words: &[u16],
        p: Pending,
        row: usize,
    ) -> Result<(ObjRef, Touched), EmitError> {
        let on = |b: u8, n: usize| if ev.cause & b != 0 { n } else { 0 };
        let images = on(pend::SUBJECT_LKI, LKI_WORDS) + on(pend::SOURCE_LKI, LKI_WORDS);
        let facts = on(pend::SUBJECT_FACTS, crate::facts::WORDS)
            + on(pend::SOURCE_FACTS, crate::facts::WORDS);
        let count = words.get(RECORD_WORDS + images + facts);
        if count.is_some_and(|&n| usize::from(n) > stack_word::MAX_RUN) {
            self.pend_group::<{ stack_word::MAX_GROUP }, MAX_LKI>(ev, words, p, row)
        } else {
            self.pend_group::<{ stack_word::MAX_RUN }, SMALL_LKI>(ev, words, p, row)
        }
    }

    /// The fold of a grouped `TriggerPend` of at most `N` members and `L` LKI rows: allocates
    /// a `targets` pool run for the group's members, holds LKI rows for any
    /// departed subject, source, and (with `pend::GROUP_LKI`) group members,
    /// and writes the pending row with `group_at` set. All checks and journal
    /// saves run before the first write.
    #[inline(never)]
    fn pend_group<const N: usize, const L: usize>(
        &mut self,
        ev: &Event,
        words: &[u16],
        mut p: Pending,
        row: usize,
    ) -> Result<(ObjRef, Touched), EmitError> {
        let ParsedGroup {
            entries,
            count,
            plan,
            head_lki: [sub_row, src_row],
            end,
        } = self.parse_group_pend::<N, L>(ev, words, behind(p.ends()))?;
        let first = self.find_run(count)?;
        // Journal everything before writing anything.
        let mut spills = Spills::EMPTY;
        self.spill_reserve(&mut spills, plan.spill_need(), ev.batch)?;
        let tail = kept_tail(ev, words, end)?;
        let rows = plan.slots.get(..plan.len).unwrap_or(&[]);
        let kept = || rows.iter().map(HoldSlot::kept);
        self.kept_save(&mut spills, tail, kept, ev.batch)?;
        // What the source was attacking as it left (`ev.b`; CR 608.2h).
        let source = rows
            .iter()
            .map(|s| (s.row, s.fresh))
            .find(|s| s.0 == usize::from(src_row));
        if let Some(at) = source {
            self.attacked_save(at, ev.b, ev.batch)?;
        }
        let mut p_ids = [0u8; L];
        for (dst, s) in p_ids.iter_mut().zip(plan.slots.iter().take(plan.len)) {
            *dst = lki::lki_img_patch_fresh(s.fresh, &s.img);
        }
        self.patch_holds_save(
            p_ids.get(..plan.len).unwrap_or(&[]),
            K::TriggerPend,
            ev.batch,
        )?;
        for s in plan.slots.iter().take(plan.len) {
            self.lki_save(s.row, s.fresh, ev.batch)?;
        }
        self.save_free_words(first, first + count, ev.batch)?;
        for i in first..first + count {
            self.save_word(pool::TARGETS, i, ev.batch)?;
        }
        self.pending_save(row, ev.batch)?;
        let (mark, turn) = self.record_marks(&p, ev.batch)?;
        // Write everything.
        for s in plan.slots.iter().take(plan.len) {
            self.lki_hold(s.row, s.fresh, &s.img, s.refs, s.facts, &mut spills);
        }
        self.attacked_put(usize::from(src_row), ev.b);
        self.kept_put(&mut spills, tail, kept);
        for (i, &entry) in entries.iter().take(count).enumerate() {
            if let Some(t) = self.targets.get_mut(first + i) {
                *t = entry;
            }
            self.put_free(first + i, false);
        }
        p.subject_lki = sub_row;
        p.source_lki = src_row;
        p.group_at = stack_word::at(first, count);
        if ev.cause & pend::GROUP_LKI != 0 {
            p.flags |= pflag::GROUP_LKI;
        } else {
            p.flags &= !pflag::GROUP_LKI;
        }
        self.set_bit(region::PENDING, target::PENDING_FREE, row, false);
        self.mark_put(mark, p.source, p.ability, true);
        // Engine point (CR 603.2h): a trigger that holds an event group does not spend its limit.
        if !crate::mutant::on("grouped-trigger-spends-no-limit") {
            self.mark_turn_put(turn, p.source, p.ability);
        }
        if let Some(x) = self.pending.get_mut(row) {
            *x = p;
        }
        Ok((
            ObjRef::NONE,
            Touched {
                group: true,
                ..Touched::default()
            },
        ))
    }

    /// Cold path of `TriggerPut` when `p.group_at != 0`: plans and journals
    /// either transferring the group handle into stack object `si`'s `choices`
    /// run (on PUT) or freeing the `targets` run and releasing all LKI holds
    /// (on DROP).
    #[cold]
    #[inline(never)]
    pub(super) fn trigger_put_group_save(
        &mut self,
        p: &Pending,
        held: Option<usize>,
        ev: u16,
    ) -> Result<PutGroupPlan, EmitError> {
        let has_lki = p.flags & pflag::GROUP_LKI != 0;
        let named_bit = if p.flags & pflag::PROGRAM == 0 {
            GROUP_NAMED_BIT
        } else {
            0
        };
        if let Some(si) = held {
            if self.slots.get(si).is_none_or(|s| s.choice_at != 0) {
                return Err(EmitError::BadOperand(K::TriggerPut));
            }
            let group_word = encode_group(p.group_at, has_lki) | named_bit | p.ends();
            let choice_at = match lone_choice_at(group_word) {
                Some(at) => at,
                None => {
                    let at = self.choice_find_run(1)?;
                    self.choice_save_free(at, at + 1, ev)?;
                    self.save_word(pool::CHOICES, at, ev)?;
                    stack_word::at(at, 1)
                }
            };
            self.save_slot(si, slot_at::CHOICE_AT, 2, ev)?;
            return Ok(PutGroupPlan {
                choice_at: Some(choice_at),
                group_word,
                free_run: None,
                lki_drops: LkiDeltas::EMPTY,
            });
        }
        let free_run = self.group_run_free_save(p.group_at, ev)?;
        let mut lki_drops = LkiDeltas::EMPTY;
        lki_drops.push(p.subject_lki, 1);
        lki_drops.push(p.source_lki, 1);
        if has_lki {
            self.push_group_lki(p.group_at, &mut lki_drops, None)?;
        }
        self.lki_deltas_release_save(&lki_drops, 0, K::TriggerPut, ev)?;
        Ok(PutGroupPlan {
            choice_at: None,
            group_word: 0,
            free_run,
            lki_drops,
        })
    }

    /// Applies the write half of [`Self::trigger_put_group_save`].
    #[cold]
    #[inline(never)]
    pub(super) fn trigger_put_group_put(&mut self, held: Option<usize>, plan: PutGroupPlan) {
        if let (Some(si), Some(at)) = (held, plan.choice_at) {
            if let Some((first, _)) = stack_word::run(at) {
                self.choice_put_free(first, false);
                if let Some(w) = self.choices.get_mut(first) {
                    *w = plan.group_word;
                }
            }
            if let Some(sl) = self.slots.get_mut(si) {
                sl.choice_at = at;
            }
        } else {
            self.group_run_free_put(plan.free_run);
            self.lki_deltas_release_put(&plan.lki_drops);
        }
    }

    /// Journals freeing a stack ability's event-group `targets` run and all
    /// LKI holds (`ability_lki` + group LKI rows) on `PopStack`.
    #[cold]
    #[inline(never)]
    pub(in crate::event::emit) fn pop_stack_group_save(
        &mut self,
        si: usize,
        lki: [u16; 2],
        group: (u16, bool),
        pop_patch: u8,
        ev: u16,
    ) -> Result<(GroupRelease, LkiDeltas), EmitError> {
        let _ = si;
        let (group_at, has_lki) = group;
        let free_run = self.group_run_free_save(group_at, ev)?;
        let mut drops = LkiDeltas::EMPTY;
        drops.push(lki[0], 1);
        drops.push(lki[1], 1);
        if has_lki {
            self.push_group_lki(group_at, &mut drops, None)?;
        }
        self.lki_deltas_release_save(&drops, pop_patch, K::PopStack, ev)?;
        Ok((free_run, drops))
    }

    /// Applies the write half of [`Self::pop_stack_group_save`].
    #[cold]
    #[inline(never)]
    pub(in crate::event::emit) fn pop_stack_group_put(
        &mut self,
        (free_run, drops): (GroupRelease, LkiDeltas),
    ) {
        self.group_run_free_put(free_run);
        self.lki_deltas_release_put(&drops);
    }
}
