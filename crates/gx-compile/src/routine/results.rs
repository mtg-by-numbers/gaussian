//! `gx-compile::routine::results`: what each earlier effect of the body being compiled left in a
//! register, and how a later effect finds it (CR 608.2c, 608.2h, 400.7j).
//!
//! Not here, on purpose: `ObjSet::Entering` (fused into the put, `routine/entering.rs`),
//! `ObjSet::Found` (a number, `routine/m1p_reveal.rs`), the search's set (`found_live`),
//! `ObjSet::Created` (`s0`, keyed by the card data's id) and `ObjSet::Affected` (gathered
//! before its effect, `routine/affected.rs`).
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::Text;
use crate::filter::Refusal;
use gx_ir::effect::{Body, Effect, KEPT};
use gx_ir::filter::{Filter, ObjSet, PlayerRef, PlayerSet, Prop};
use gx_ir::library::Library;
use gx_prog::filter::prop;

/// The refusal for a moved set this compile cannot serve.
pub(crate) const THIS_WAY: &str = "compile:this way set";

/// The offset of a look's taken cards: effect `k`'s take is at `TAKEN + k`, its rest at `k`.
pub(crate) const TAKEN: usize = 64;

/// Where the objects are.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Place {
    /// A set register.
    Set(u8),
    /// One card in a register (a single-card draw or search put, CR 121.6c, 400.7).
    Card(u8),
}

/// Facts about a result that a reader may need.
pub(crate) mod fact {
    pub const YOURS: u8 = 1; // a mill of the ability's controller
    pub const MILLED: u8 = 2; // a mill, or a discard
    pub const DISCARDED: u8 = 4; // a discard: a member may be in another zone (CR 701.9c)
}

/// One result left by an earlier effect.
#[derive(Clone, Copy, Debug)]
pub(super) struct Left {
    at: usize,
    place: Place,
    from: usize,
    /// Some path through effect `at` leaves the register as it was: it is read after the
    /// effect only when no earlier line wrote it.
    stale: bool,
    target: Option<u8>,
}

/// What a body's "this way" reads need while it compiles ([`record_this_way`], [`count_this_way`]).
#[derive(Default)]
pub(super) struct ThisWay {
    /// Bit `k` set: a `Moved*` read in the body reads effect `k`'s move.
    reads: u8,
    /// Bit `k` set: `MovedBefore(k, _)` needs `MOVE_SET` LKI capture (bit 8).
    lki_reads: u8,
    /// The index of the top-level effect being compiled.
    pub(super) at: usize,
    /// The line it starts at ([`ThisWay::begin`]).
    start: usize,
    /// Every result left by an earlier effect (sets, single cards, and target moves).
    left: Vec<Left>,
    /// Bit `k` set: effect `k` is an exile a later return reads (`until::mask`).
    pub(super) returns: u8,
    /// Bit `k` set: that return is at the next end step, not when the source
    /// leaves (`m1p_delayed::mask`).
    ends: u8,
    /// Bit `k` set: `until::exile` compiled effect `k` with its return.
    pub(super) returned: u8,
    /// Each `(k, p)` a later `Sum(p, Moved(k))` reads ([`prop_reads`]).
    props: Vec<(usize, Prop)>,
    /// Each captured read: (effect index, property, the register holding it).
    captured: Vec<(usize, Prop, u8)>,
    /// Each read of a move made right after it, and its register (`look_back`).
    pub(super) kept: Vec<(gx_ir::value::Value, u8)>,
    /// The body's reads of what an earlier move did (`look_back::before`).
    pub(super) reads_back: Vec<gx_ir::value::Value>,
    /// Per-effect fact bits (`fact::*`), indexed by effect `0..8`.
    facts: [u8; 8],
    /// The steps being compiled only read the move of the one before them in
    /// a "may" (`flow::may`): none of them is read itself.
    pub(super) quiet: bool,
    /// The effect being compiled is an `Effect::Kept`'s: its move is read whatever its index.
    keep: bool,
    /// The sets a loop over players gathers its kept moves in, each with its id ([`gather`]).
    gathers: Vec<(u8, u8)>,
    /// The players whose libraries the instruction after the one being compiled shuffles, when
    /// that one puts cards into a library ([`ThisWay::shuffled_next`]).
    shuffles: Option<PlayerSet>,
}

impl ThisWay {
    /// The state for compiling `b`.
    pub(super) fn new(b: &Body) -> ThisWay {
        let ends = super::m1p::delayed::mask(b);
        let (reads, lki_reads) = super::asof::Plan::of(b).this_way();
        let props = prop_reads(b);
        ThisWay {
            reads,
            lki_reads: lki_reads | destroyed_props(b, &props),
            returns: super::until::mask(b) | ends,
            ends,
            props,
            reads_back: (super::targets::reads_back(&b.effects).into_iter())
                .map(|x| x.0)
                .collect(),
            ..ThisWay::default()
        }
    }

    /// Begins top-level effect `i` at line `start`.
    pub(super) fn begin(&mut self, i: usize, start: usize) {
        (self.at, self.start) = (i, start);
    }

    /// Notes what follows effect `i` of `list`, the one compiled next.
    pub(super) fn look_ahead(&mut self, list: &[Effect], i: usize) {
        let puts = matches!(list.get(i), Some(Effect::Move(..) | Effect::ChooseCards(_)));
        self.shuffles = match list.get(i + 1) {
            Some(Effect::Library(l)) if puts => match &**l {
                Library::Shuffle(p) => Some(*p),
                _ => None,
            },
            _ => None,
        };
    }

    /// Whether the next instruction shuffles `p`'s library: the order of cards put there now is of
    /// no account, so no one is asked for it (CR 401.4, 701.24a).
    pub(super) fn shuffled_next(&self, p: &PlayerRef) -> bool {
        self.shuffles == Some(PlayerSet::One(*p))
    }

    /// Whether an earlier instruction recorded a move in a set register for a later read.
    pub(crate) fn has_moves(&self) -> bool {
        self.left.iter().any(|l| matches!(l.place, Place::Set(_)))
    }

    /// Whether register `r` holds the one card an earlier effect put, or 0 for none.
    pub(super) fn holds_card(&self, r: u8) -> bool {
        self.left
            .iter()
            .any(|l| matches!(l.place, Place::Card(x) if x == r))
    }

    /// Whether a later return reads the exile of the effect being compiled.
    pub(super) fn returns(&self) -> bool {
        self.at < 8 && self.returns & (1 << self.at) != 0
    }

    /// Whether the return of the exile being compiled is at the next end step.
    pub(super) fn ends(&self) -> bool {
        self.at < 8 && self.ends & (1 << self.at) != 0
    }

    /// Whether some line reads the move of an effect before index `j`.
    pub(super) fn reads_before(&self, j: usize) -> bool {
        let below = 1u16
            .checked_shl(u32::try_from(j).unwrap_or(u32::MAX))
            .map_or(u16::MAX, |b| b - 1);
        u16::from(self.reads) & below != 0
    }

    /// Whether effect `k`'s move captures its members' last-known images
    /// (`MOVE_SET` cause bit 8), so a read folds them after the move.
    pub(super) fn lki_of(&self, k: u8) -> bool {
        k < 8 && self.lki_reads & (1 << k) != 0
    }

    /// Whether a later instruction reads the move of the effect being compiled.
    pub(super) fn read(&self) -> bool {
        self.keep || (!self.quiet && self.at < 8 && self.reads & (1 << self.at) != 0)
    }

    pub(super) fn lki_flag(&self) -> u16 {
        if !self.quiet && self.at < 8 && self.lki_reads & (1 << self.at) != 0 {
            0x100
        } else {
            0
        }
    }

    /// Whether a register `is` answers for holds a property read before a move ([`capture`]).
    pub(super) fn captures(&self, is: impl Fn(u8) -> bool) -> bool {
        self.captured.iter().any(|c| is(c.2))
    }

    /// One past the highest scalar register holding captured properties or drawn cards.
    pub(super) fn live_floor(&self) -> u8 {
        let cap = self
            .captured
            .iter()
            .map(|&(_, _, r)| r + 1)
            .max()
            .unwrap_or(0);
        let drn = self
            .left
            .iter()
            .filter_map(|l| match l.place {
                Place::Card(r) => Some(r + 1),
                Place::Set(_) => None,
            })
            .max()
            .unwrap_or(0);
        let kept = self.kept.iter().map(|k| k.1 + 1).max().unwrap_or(0);
        cap.max(drn).max(kept)
    }

    /// How many results the body has left so far.
    pub(super) fn mark(&self) -> usize {
        self.left.len()
    }

    /// Takes out what the arm compiled since `mark` left: the other arm runs without it
    /// (CR 608.2c). [`ThisWay::rejoin`] puts it back for what follows both.
    pub(super) fn close_arm(&mut self, mark: usize) -> Vec<Left> {
        self.left.split_off(mark)
    }

    pub(super) fn rejoin(&mut self, mark: usize, arm: Vec<Left>) {
        self.left.splice(mark..mark, arm);
    }

    fn first_set(&self, k: usize) -> Option<(u8, usize)> {
        self.left.iter().find_map(|l| match l.place {
            Place::Set(reg) if l.at == k => Some((reg, l.from)),
            _ => None,
        })
    }
}

/// The only writer: records `place` at key `at`, when a later effect reads it
/// (always recorded for a `Pick`'s kept/rest id, `at >= KEPT`).
pub(crate) fn leave(t: &mut Text<'_>, at: usize, place: Place) {
    if at < usize::from(KEPT) && !t.this_way.read() {
        return;
    }
    let from = t.lines.len();
    t.this_way.left.push(Left {
        at,
        place,
        from,
        stale: skipped(place, t),
        target: None,
    });
}

/// Compiles the effect of an `Effect::Kept` with `body` and records what it moved under `id`,
/// the only name a later instruction has for it in or after a branch (CR 608.2c).
pub(super) fn keep(
    id: u8,
    t: &mut Text<'_>,
    body: impl FnOnce(&mut Text<'_>) -> Result<(), Refusal>,
) -> Result<(), Refusal> {
    // A loop over players would leave the last pass's objects alone in the register.
    let into = t.this_way.gathers.iter().find(|g| g.0 == id).map(|g| g.1);
    if (!t.bound.is_empty() && into.is_none()) || t.batched || has_set(usize::from(id), t) {
        return Err("engine:kept move in a loop or batch".into());
    }
    let (mark, start) = (t.this_way.mark(), t.this_way.start);
    (t.this_way.keep, t.this_way.start) = (true, t.lines.len());
    let done = body(t);
    (t.this_way.keep, t.this_way.start) = (false, start);
    done?;
    let Some(left) = t.this_way.left.get(mark).copied() else {
        return Err("engine:kept move".into());
    };
    let place = match left.place {
        // The set stays unrecorded until the loop ends ([`gather`]).
        Place::Set(r) if into.is_some() => {
            let into = into.unwrap_or(r);
            t.lines.push(format!("SET_OP s{into}, s{r}, #2"));
            t.this_way.left.truncate(mark);
            return Ok(());
        }
        Place::Card(r) if into.is_some() => {
            let into = into.unwrap_or(r);
            t.lines.push(format!("SET_ADD s{into}, r{r}, #0"));
            t.this_way.left.truncate(mark);
            return Ok(());
        }
        Place::Set(_) => left.place,
        // One card, or none: a set of it, for a count or a read of the card as it was.
        Place::Card(r) => {
            let s = super::sacrifice::free_set(t, "kept move")?;
            t.lines.push(format!("SET_OP s{s}, s{s}, #0"));
            t.lines.push(format!("SET_ADD s{s}, r{r}, #0"));
            Place::Set(s)
        }
    };
    leave(t, usize::from(id), place);
    Ok(())
}

/// Compiles a loop over players with `body` as its instructions: each `Effect::Kept` in it adds what
/// it moved to one set, emptied before the first pass, that holds what all passes moved once the
/// loop is done (CR 608.2c).
pub(super) fn gather(
    body: &[Effect],
    t: &mut Text<'_>,
    run: impl FnOnce(&mut Text<'_>) -> Result<(), Refusal>,
) -> Result<(), Refusal> {
    let outer = t.this_way.gathers.len();
    for e in crate::walk::all(body) {
        if let Effect::Kept(id, _) = e {
            // Never `s0` or `s1`: a search, a choice or a look in the loop writes them in each pass.
            let s = super::sacrifice::free_set_past_library(t, "kept move")?;
            t.lines.push(format!("SET_OP s{s}, s{s}, #0"));
            t.this_way.gathers.push((*id, s));
        }
    }
    let done = run(t);
    let kept = t.this_way.gathers.split_off(outer);
    done?;
    for (id, s) in kept {
        leave(t, usize::from(id), Place::Set(s));
    }
    Ok(())
}

/// Records the cards the search just compiled found, in `s0`: a later test reads them where they
/// are (CR 701.23a, 608.2c).
pub(super) fn found(t: &mut Text<'_>) {
    leave(t, t.this_way.at, Place::Set(0));
}

/// Whether the effect being compiled can end without writing `place` while an earlier effect
/// wrote it: a "may" or an "if" not taken moves nothing (CR 608.2c, 608.2d), and a later read
/// would find what the earlier effect left there.
fn skipped(place: Place, t: &Text<'_>) -> bool {
    // The line that empties it.
    let (name, clear) = match place {
        Place::Set(r) => (format!("s{r}"), format!("SET_OP s{r}, s{r}, #0")),
        Place::Card(r) => (format!("r{r}"), format!("LOAD r{r}, #0")),
    };
    let (before, own) = t.lines.split_at(t.this_way.start.min(t.lines.len()));
    let first = own
        .iter()
        .find(|l| **l == clear || l.is_empty() || l.starts_with("JUMP"));
    first.is_some_and(|l| *l != clear)
        && before.iter().any(|l| {
            l.split(|ch: char| !ch.is_ascii_alphanumeric())
                .any(|w| w == name)
        })
}

/// The one target of the newest set result at the current effect (CR 400.7j).
pub(crate) fn leave_target(t: &mut Text<'_>, target: u8) {
    let at = t.this_way.at;
    if let Some(l) = t
        .this_way
        .left
        .iter_mut()
        .rev()
        .find(|l| l.at == at && matches!(l.place, Place::Set(_)))
    {
        l.target = Some(target);
    }
}

/// Records fact bits (`fact::*`) on the current effect.
pub(crate) fn note(t: &mut Text<'_>, bits: u8) {
    if let Some(f) = t.this_way.facts.get_mut(t.this_way.at) {
        *f |= bits;
    }
}

/// Notes that the effect being compiled discarded the last `MOVE_SET`'s cards, `yours` where the ability's
/// controller did (CR 701.9a).
pub(super) fn record_discard(t: &mut Text<'_>, yours: bool) {
    record_this_way(t);
    let whose = if yours { fact::YOURS } else { 0 };
    note(t, fact::MILLED | fact::DISCARDED | whose);
}

/// Moves the result of the current effect that sits in `Set(from)` to `Set(to)`.
pub(crate) fn moved_to(t: &mut Text<'_>, from: u8, to: u8) -> bool {
    let at = t.this_way.at;
    let Some(l) = t
        .this_way
        .left
        .iter_mut()
        .find(|l| l.at == at && l.place == Place::Set(from))
    else {
        return false;
    };
    l.place = Place::Set(to);
    l.from = t.lines.len();
    true
}

/// The set register at key `k`, when no line since changed it.
pub(crate) fn set_at(k: usize, allow_batched: bool, t: &Text<'_>) -> Result<u8, Refusal> {
    let Some((reg, from)) = t.this_way.first_set(k) else {
        return Err(THIS_WAY.into());
    };
    if k != t.this_way.at && t.this_way.left.iter().any(|l| l.at == k && l.stale) {
        return Err(THIS_WAY.into());
    }
    let name = format!("s{reg}");
    let set_op_dst = format!("SET_OP {name},");
    let touched = t.lines[from..]
        .iter()
        .filter(|l| {
            !l.starts_with("COUNT_SET ")
                && !l.starts_with("FOR_EACH_IN ")
                && !(l.starts_with("SET_OP ") && !l.starts_with(&set_op_dst))
        })
        .any(|l| {
            (reg == 0 && l.starts_with("SEARCH "))
                || l.split(|ch: char| !ch.is_ascii_alphanumeric())
                    .any(|w| w == name)
        });
    if (!allow_batched && t.batched) || touched {
        return Err(THIS_WAY.into());
    }
    Ok(reg)
}

/// How many set registers are recorded at key `k`.
pub(crate) fn set_count(k: usize, t: &Text<'_>) -> usize {
    t.this_way
        .left
        .iter()
        .filter(|l| l.at == k && matches!(l.place, Place::Set(_)))
        .count()
}

/// Whether a set is recorded at `k` at all.
pub(crate) fn has_set(k: usize, t: &Text<'_>) -> bool {
    set_count(k, t) > 0
}

/// Whether the current effect recorded a set in register `reg`.
pub(crate) fn has_set_in(t: &Text<'_>, reg: u8) -> bool {
    let at = t.this_way.at;
    t.this_way
        .left
        .iter()
        .any(|l| l.at == at && l.place == Place::Set(reg))
}

/// Whether a `BATCH_OPEN` was emitted after the set at key `k` was recorded.
pub(crate) fn batched_since(k: usize, t: &Text<'_>) -> bool {
    t.this_way
        .first_set(k)
        .is_some_and(|(_, from)| t.lines[from..].iter().any(|line| line == "BATCH_OPEN"))
}

/// The register of the one card at key `k`.
fn card_at(k: usize, t: &Text<'_>) -> Option<u8> {
    t.this_way.left.iter().find_map(|l| match l.place {
        Place::Card(reg) if l.at == k && (k == t.this_way.at || !l.stale) => Some(reg),
        _ => None,
    })
}

/// What an earlier instruction left for a moved-set form (`Moved`, `MovedWhere`, `MovedBefore`).
#[derive(Clone, Copy)]
pub(crate) struct Read<'a> {
    pub k: u8,
    pub filter: Option<&'a Filter>,
    pub before: bool,
}

impl<'a> Read<'a> {
    pub(crate) fn filter_or_any(&self) -> &'a Filter {
        self.filter.unwrap_or(&Filter::Any)
    }

    /// Lazy single-card register lookup (draw or search put); `None` on `MovedBefore`.
    pub(crate) fn card(&self, t: &Text<'_>) -> Option<u8> {
        (!self.before).then(|| card_at(usize::from(self.k), t))?
    }

    pub(crate) fn set(&self, t: &Text<'_>) -> Result<u8, Refusal> {
        moved_reg(self.k, t)
    }

    pub(crate) fn bit(&self) -> u8 {
        1u8.checked_shl(u32::from(self.k)).unwrap_or(0)
    }
}

/// Any moved-set form (`Moved`, `MovedWhere`, `MovedBefore`).
pub(crate) fn any<'a>(set: &'a ObjSet) -> Option<Read<'a>> {
    use ObjSet::*;
    let (k, filter, before) = match set {
        Moved(k) => (*k, None, false),
        MovedWhere(k, f) => (*k, Some(&**f), false),
        MovedBefore(k, f) => (*k, Some(&**f), true),
        One(_) | Zone { .. } | EventGroup | Created(_) | Union(_) => return None,
        Found(_) | ChosenUpTo(_) | Held | RunWord | Affected(_) | Entering(_) | Top(_) => {
            return None;
        }
    };
    Some(Read { k, filter, before })
}

pub(crate) fn read<'a>(set: &'a ObjSet) -> Option<Read<'a>> {
    any(set).filter(|r| !r.before)
}

pub(crate) fn plain<'a>(set: &'a ObjSet) -> Option<Read<'a>> {
    read(set).filter(|r| r.filter.is_none())
}

/// `(k, filter)` when `set` names a live moved set rather than an unfiltered single card.
pub(crate) fn as_set<'a>(set: &'a ObjSet, t: &Text<'_>) -> Option<(u8, &'a Filter)> {
    let r = read(set)?;
    (r.filter.is_some() || r.card(t).is_none()).then(|| (r.k, r.filter_or_any()))
}

/// The target of the move at `k`.
pub(crate) fn target_at(k: usize, t: &Text<'_>) -> Option<u8> {
    t.this_way
        .left
        .iter()
        .find_map(|l| (l.at == k).then_some(l.target).flatten())
}

/// The facts of effect `k`.
pub(crate) fn facts(k: u8, t: &Text<'_>) -> u8 {
    t.this_way.facts.get(usize::from(k)).copied().unwrap_or(0)
}

/// Notes that the effect being compiled left its move in the last `MOVE_SET`'s set register.
pub(super) fn record_this_way(t: &mut Text<'_>) {
    let Some(reg) = t.lines.last().and_then(|l| {
        l.strip_prefix("MOVE_SET s")?
            .split(',')
            .next()?
            .parse::<u8>()
            .ok()
    }) else {
        return;
    };
    leave(t, t.this_way.at, Place::Set(reg));
}

/// Notes that the effect being compiled left its moved objects in set register `reg`.
pub(super) fn record_this_way_reg(t: &mut Text<'_>, reg: u8) {
    leave(t, t.this_way.at, Place::Set(reg));
}

/// The set register effect `k` left, when nothing since has changed it.
pub(super) fn moved_reg(k: u8, t: &Text<'_>) -> Result<u8, Refusal> {
    set_at(usize::from(k), false, t)
}

/// `Count(Moved(k))`: the size of the set effect `k`'s move left.
pub(super) fn count_this_way(k: u8, t: &mut Text<'_>) -> Result<String, Refusal> {
    let reg = moved_reg(k, t)?;
    // Scenario mutant: the moved set is read as empty, as when the move kept no set.
    if crate::toggle::on("moved-count-reads-empty") {
        return Ok("#0".into());
    }
    // Scenario mutant: the sacrifice nobody could make counts as made.
    if crate::toggle::on("moved-count-never-none") {
        return Ok("#1".into());
    }
    let d = t.reg()?;
    t.lines.push(format!("COUNT_SET r{d}, s{reg}, #0"));
    Ok(format!("r{d}"))
}

/// Each `(k, p)` the body reads as `Sum(p, Moved(k))`: "that creature's
/// toughness" after the sacrifice at effect `k` (CR 608.2h). Read from the
/// effects' debug text so every effect kind is covered without a walker of
/// its own: a read this misses finds no capture and refuses at the read
/// ([`moved_prop`]), and one it finds in a nested body only costs ops.
fn prop_reads(b: &Body) -> Vec<(usize, Prop)> {
    let text = format!("{:?}", b.effects);
    let mut out = Vec::new();
    for k in 0..8usize {
        for (p, name) in [
            (Prop::Power, "Power"),
            (Prop::Toughness, "Toughness"),
            (Prop::ManaValue, "ManaValue"),
        ] {
            if text.contains(&format!("Sum({name}, Moved({k}))")) {
                out.push((k, p));
            }
        }
    }
    out
}

/// Bit `k` set: effect `k` is a destroy whose members' property a later
/// `Sum(p, Moved(k))` reads. A destroy may spare a member (indestructible, a
/// regeneration shield), so the read is not captured before the move but
/// folded after it over the members that moved, each as it last existed
/// (`MOVE_SET` cause bit 8; CR 608.2h, 701.8a, 701.19a).
fn destroyed_props(b: &Body, props: &[(usize, Prop)]) -> u8 {
    // Scenario mutant: the read is captured before the destroy, a spared
    // member included (`mill_this_way::destroy_this_way`).
    if crate::toggle::on("destroyed-sum-before-move") {
        return 0;
    }
    props
        .iter()
        .filter(|(k, _)| {
            *k < 8
                && matches!(
                    b.effects.get(*k),
                    Some(Effect::Destroy(_) | Effect::DestroyNoRegen(_))
                )
        })
        .fold(0, |m, (k, _)| m | 1 << k)
}

/// The prop code of `p` (`GET`'s operand).
fn prop_code(p: Prop) -> u8 {
    match p {
        Prop::Power => prop::POWER,
        Prop::Toughness => prop::TOUGHNESS,
        Prop::ManaValue => prop::MANA_VALUE,
        Prop::ColorCount => prop::COLOR_COUNT,
    }
}

/// Reads each property a later instruction reads of the objects chosen into
/// set register `s`, before they move: the sum over its members as they last
/// existed on the battlefield (CR 608.2h). `many`: the set can hold several
/// members, so each read adds into its register.
pub(super) fn capture(s: u8, many: bool, t: &mut Text<'_>) -> Result<(), Refusal> {
    capture_at(t.this_way.at, s, many, t)
}

/// [`capture`] recorded under key `at` (an effect index, or `KEPT + r` for a pick).
pub(super) fn capture_at(at: usize, s: u8, many: bool, t: &mut Text<'_>) -> Result<(), Refusal> {
    let wanted: Vec<Prop> = t
        .this_way
        .props
        .iter()
        .filter(|(k, _)| *k == at)
        .map(|(_, p)| *p)
        .collect();
    if wanted.is_empty() {
        return Ok(());
    }
    // One loop register, and one register per property read. A set of at most
    // one member (one player, one pick) reads with a plain `GET`; one of
    // several adds each member's read into the register through a scratch
    // one. An empty set leaves 0.
    let o = t.reg()?;
    let regs = wanted
        .iter()
        .map(|_| t.reg())
        .collect::<Result<Vec<u8>, Refusal>>()?;
    for &d in &regs {
        t.lines.push(format!("LOAD r{d}, #0"));
    }
    let head = t.pc();
    t.lines.push(String::new());
    let tmp = if many { Some(t.reg()?) } else { None };
    for (p, d) in wanted.iter().zip(&regs) {
        if let Some(v) = tmp {
            t.lines.push(format!("GET r{v}, r{o}, #{}", prop_code(*p)));
            t.lines.push(format!("ADD r{d}, r{d}, r{v}"));
        } else {
            t.lines.push(format!("GET r{d}, r{o}, #{}", prop_code(*p)));
        }
        t.this_way.captured.push((at, *p, *d));
    }
    t.lines.push(format!("NEXT #{head}"));
    let end = t.pc();
    if let Some(l) = t.lines.get_mut(head) {
        *l = format!("FOR_EACH_IN r{o}, s{s}, #{end}");
    }
    Ok(())
}

/// `p` of the one object in set register `s`, in the register a reflexive trigger takes along
/// (CR 603.12, 608.2h): called before the set moves, 0 for an empty set or a number below 0
/// (CR 107.1b).
pub(super) fn carry(s: u8, p: Prop, t: &mut Text<'_>) -> Result<u8, Refusal> {
    const AT: usize = usize::MAX;
    t.this_way.props.push((AT, p));
    let read = capture_at(AT, s, false, t);
    t.this_way.props.pop();
    read?;
    let (.., r) = t.this_way.captured.pop().ok_or(THIS_WAY)?;
    t.lines.push(format!("MAX r{r}, r{r}, #0"));
    Ok(r)
}

/// `Sum(p, Moved(k))`: the register effect `k`'s sacrifice read `p` into
/// before the move ([`capture`]); `compile:this way set` when it read none.
pub(super) fn moved_prop(k: u8, p: Prop, t: &Text<'_>) -> Result<String, Refusal> {
    t.this_way
        .captured
        .iter()
        .find(|c| c.0 == usize::from(k) && c.1 == p)
        .map(|c| format!("r{}", c.2))
        .ok_or_else(|| THIS_WAY.into())
}
