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
use gx_ir::effect::{Body, Destination, Effect, KEPT, Target};
use gx_ir::filter::{Filter, ObjSet, PlayerRef, PlayerSet, Prop};
use gx_ir::library::Library;
use gx_prog::filter::prop;
use gx_prog::op;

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
    pub const EXILED: u8 = 8; // the cards a look exiled, which it does not hide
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
    /// The keys ([`ThisWay::key`]) of the moves that exiled a pile that was then shuffled (CR 701.24a).
    pub(super) piles: Vec<usize>,
    /// The next [`super::mill_this_way`] loop visits its set in a random order.
    pub(super) random: bool,
    /// Bit `k` set: a `Moved*` read in the body reads effect `k`'s move.
    reads: u8,
    /// Bit `k` set: a `Change::CopyOf(ObjRef::Moved(k), _)` reads effect `k`'s single found card.
    copy_one: u8,
    /// Bit `k` set: `MovedBefore(k, _)` needs `MOVE_SET` LKI capture (bit 8).
    lki_reads: u8,
    /// Bit `k` set: of effect `k`'s move only the number of its objects is asked ([`counted_out_of_sight`]).
    ones: u8,
    /// Bit `i` set: a delayed trigger of the body holds what an exile of target `i` made.
    held: u8,
    /// The set register with every card that exile made of target `i` (CR 713.8c).
    became: Vec<(u8, u8)>,
    /// The empty set register for every card a later return of target `i` puts back.
    pub(super) back: Vec<(u8, u8)>,
    /// The index of the top-level effect being compiled.
    pub(super) at: usize,
    /// The line it starts at ([`ThisWay::begin`]).
    start: usize,
    /// Every result left by an earlier effect (sets, single cards, and target moves).
    left: Vec<Left>,
    /// Each register that holds the one member of a kept set, or 0 for none (`Text::moved_operand`).
    pub(super) one: Vec<u8>,
    /// Bit `k` set: effect `k` is an exile a later return reads (`until::mask`).
    pub(super) returns: u8,
    /// For each effect, the event other than the leaving of the source that returns what it exiled (`until::heard`).
    until: Vec<Option<gx_ir::ability::TriggerEvent>>,
    /// Bit `k` set: that return is at the next end step, not when the source
    /// leaves (`m1p_delayed::mask`).
    ends: u8,
    /// Bit `k` set: an instruction other than that return reads effect `k`'s exile (`until::others`).
    also: u8,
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
    /// The id that move is kept under, and whether a branch can skip it ([`ThisWay::moving`]).
    kept_as: Option<(u8, bool)>,
    /// The sets a loop over players gathers its kept moves in, each with its id ([`gather`]).
    gathers: Vec<(u8, u8)>,
    /// The players whose libraries the instruction after the one being compiled shuffles, when
    /// that one puts cards into a library ([`ThisWay::shuffled_next`]).
    shuffles: Option<PlayerSet>,
    /// Every result has a register of its own, and a put leaves the set it made
    /// ([`set_apart`], [`arriving`]): the second compile of a body refused [`THIS_WAY`].
    pub(super) apart: bool,
}

impl ThisWay {
    /// The state for compiling `b`, whose targets are `targets`, with a register of its own for each result when `apart`.
    pub(super) fn new(b: &Body, targets: &[Target], apart: bool) -> ThisWay {
        let ends = super::m1p::delayed::mask(b);
        let (reads, lki_reads) = super::asof::Plan::of(b).this_way();
        let props = prop_reads(b);
        ThisWay {
            apart,
            reads,
            copy_one: copy_one_reads(&b.effects),
            held: super::delayed_trigger::held_targets(&b.effects),
            lki_reads: lki_reads | destroyed_props(b, &props),
            ones: counted_out_of_sight(b, targets),
            returns: super::until::mask(b) | ends,
            until: (0..b.effects.len())
                .map(|k| super::until::heard(b, k))
                .collect(),
            also: super::until::others(b),
            ends,
            props,
            reads_back: (super::targets::reads_back(&b.effects).into_iter())
                .map(|x| x.0)
                .collect(),
            ..ThisWay::default()
        }
    }

    /// Whether the body is compiled with a register of its own for each result.
    pub(super) fn is_apart(&self) -> bool {
        self.apart
    }

    /// Begins top-level effect `i` at line `start`.
    pub(super) fn begin(&mut self, i: usize, start: usize) {
        (self.at, self.start) = (i, start);
    }

    /// Gives up the registers of the properties that none of the effects `later` reads: only the step that
    /// moved the objects did (CR 608.2h).
    pub(super) fn forget(&mut self, later: &[Effect]) {
        if self.captured.is_empty() {
            return;
        }
        let reads = sums(later);
        self.captured.retain(|c| reads.contains(&(c.0, c.1)));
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

    /// Whether an earlier instruction recorded a move, in a set register or in the register of
    /// one card, for a later read (CR 608.2c).
    pub(crate) fn has_moves(&self) -> bool {
        self.left
            .iter()
            .any(|l| matches!(l.place, Place::Set(_) | Place::Card(_)))
    }

    /// Whether register `r` holds the one card an earlier effect put, or 0 for none.
    pub(super) fn holds_card(&self, r: u8) -> bool {
        let card = |l: &Left| matches!(l.place, Place::Card(x) if x == r);
        self.one.contains(&r) || self.left.iter().any(card)
    }

    /// Whether a later return reads the exile of the effect being compiled.
    pub(super) fn returns(&self) -> bool {
        self.at < 8 && self.returns & (1 << self.at) != 0
    }

    /// The event other than the leaving of the source that returns what is being exiled.
    pub(super) fn until(&self) -> Option<&gx_ir::ability::TriggerEvent> {
        self.until.get(self.at)?.as_ref()
    }

    /// Whether an instruction beside the return reads the exile being compiled.
    pub(super) fn read_beside_return(&self) -> bool {
        self.at < 8 && self.also & (1 << self.at) != 0
    }

    /// Whether the return of the exile being compiled is at the next end step.
    pub(super) fn ends(&self) -> bool {
        self.at < 8 && self.ends & (1 << self.at) != 0
    }

    /// Whether a delayed trigger of the body holds what an exile of target `i` made.
    pub(super) fn holds(&self, i: u8) -> bool {
        self.held & 1u8.checked_shl(u32::from(i)).unwrap_or(0) != 0
    }

    /// Notes that `s{set}` has every card the exile, or the return, of target `i` made.
    pub(super) fn note_became(&mut self, i: u8, set: u8) {
        self.became.push((i, set));
    }

    /// The set register with every card the last exile or return of target `i` made.
    pub(super) fn became(&self, i: u8) -> Option<u8> {
        self.became.iter().rev().find(|b| b.0 == i).map(|b| b.1)
    }

    /// The empty set register for the cards that target `i` comes back as, if a delayed trigger holds them.
    pub(super) fn comes_back(&self, i: u8) -> Option<u8> {
        self.back.iter().find(|b| b.0 == i).map(|b| b.1)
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

    /// Whether a later `Change::CopyOf` reads the single card of the effect being compiled.
    pub(super) fn reads_copy(&self) -> bool {
        !self.quiet && self.at < 8 && self.copy_one & (1 << self.at) != 0
    }

    /// Whether a later instruction reads the move of the effect being compiled.
    pub(super) fn read(&self) -> bool {
        self.keep || (!self.quiet && self.at < 8 && self.reads & (1 << self.at) != 0)
    }

    /// The result key later instructions name for the effect being compiled: its kept id when
    /// inside an `Effect::Kept`, else its body index.
    pub(super) fn key(&self) -> usize {
        self.kept_as.map_or(self.at, |(id, _)| usize::from(id))
    }

    /// What the `MOVE_SET` of the effect being compiled has to keep, in its cause operand: the image of each object
    /// it moves, one card for each permanent, both or neither.
    pub(super) fn lki_flag(&self) -> u16 {
        let asks = |m: u8| !self.quiet && self.at < 8 && m & (1 << self.at) != 0;
        (u16::from(asks(self.lki_reads)) << 8) | (u16::from(asks(self.ones)) * op::ONE_FOR_EACH)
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

    /// Whether a read of the objects of key `k` means the move being compiled into `lines`: `Some`
    /// of whether a branch or a "may" can skip that move, which leaves its registers unwritten.
    pub(super) fn moving(&self, k: usize, lines: &[String]) -> Option<bool> {
        let own = lines.get(self.start..).unwrap_or(&[]);
        let skips = own.iter().any(|l| l.is_empty() || l.starts_with("JUMP"));
        match self.kept_as {
            Some((id, arm)) if usize::from(id) == k || self.at == k => Some(skips || arm),
            _ => (self.at == k).then_some(skips),
        }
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
fn keep(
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
    t.this_way.kept_as = Some((
        id,
        t.this_way.moving(t.this_way.at, &t.lines).unwrap_or(false),
    ));
    (t.this_way.keep, t.this_way.start) = (true, t.lines.len());
    let done = body(t);
    (t.this_way.keep, t.this_way.start) = (false, start);
    t.this_way.kept_as = None;
    done?;
    let Some(left) = t.this_way.left.get(mark).copied() else {
        // A put leaves its set only in the second compile ([`arriving`]), which this refusal asks for.
        return Err(THIS_WAY.into());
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

/// Compiles the instruction `e` of an `Effect::Kept` with what it did kept under `id`.
pub(super) fn kept(
    id: u8,
    e: &Effect,
    c: &mut super::Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    match e {
        Effect::Counter(..) | Effect::CounterWhen { .. } => countered(id, e, c, t),
        _ => keep(id, t, |t| super::line(e, c, t)),
    }
}

/// A register for a count an instruction leaves: when a branch `skips` that instruction the count
/// stays as it was, which is 0 only in a register no line wrote.
pub(super) fn count_reg(skips: bool, t: &mut Text<'_>) -> Result<u8, Refusal> {
    let mut n = t.reg()?;
    while skips && named(&t.lines, &format!("r{n}")) {
        n = t.reg()?;
    }
    Ok(n)
}

/// Compiles a counter kept under `id`: how many it countered is taken right after it, for each later
/// `Count(Moved(id))` (CR 701.6a, 608.2c). A spell or ability that is countered leaves the stack, and
/// so every set, wherever it is put instead; one that can't be countered stays in both. An effect
/// that replaces "would be countered" would take a spell off the stack uncountered: none is lowered
/// (`ReplacementEvent::Countered`), and the one that is first must be asked here.
fn countered(id: u8, e: &Effect, c: &mut super::Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let set = match e {
        Effect::Counter(set, _) | Effect::CounterWhen { on: set, .. } => set,
        _ => return Err("engine:kept move".into()),
    };
    if !t.bound.is_empty() || t.batched {
        return Err("engine:kept move in a loop or batch".into());
    }
    let skips = (t.this_way.moving(t.this_way.at, &t.lines)).unwrap_or(false);
    let n = count_reg(skips, t)?;
    let mark = t.next;
    let s = super::sacrifice::free_set_past_library(t, "kept counter")?;
    t.lines.push(format!("SET_OP s{s}, s{s}, #0"));
    super::mill_this_way::collect_into(set, s, c, t)?;
    t.lines.push(format!("COUNT_SET r{n}, s{s}, #0"));
    c.regs = c.regs.max(t.next);
    t.next = mark;
    super::line(e, c, t)?;
    let left = t.reg()?;
    // Scenario mutant: a spell that can't be countered counts as countered.
    if !crate::toggle::on("counted-though-not-countered") {
        t.lines.push(format!("COUNT_SET r{left}, s{s}, #0"));
        t.lines.push(format!("SUB r{n}, r{n}, r{left}"));
    }
    c.regs = c.regs.max(t.next);
    t.next = mark;
    let read = gx_ir::value::Value::Count(Box::new(ObjSet::Moved(id)));
    t.this_way.kept.push((read, n));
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
    // A pass of a body done again begins with it emptied, whatever was written before (CR 608.2c).
    let pass = t.again.map_or(0, |p| p.body.min(before.len()));
    let from = if before[..pass].contains(&clear) {
        pass
    } else {
        0
    };
    first.is_some_and(|l| *l != clear) && named(&before[from..], &name)
}

/// Whether one of `lines` names the register `name`; one that none names holds 0 or no object.
pub(super) fn named(lines: &[String], name: &str) -> bool {
    lines.iter().any(|l| {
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

/// Copies each result of the effect just compiled out of `s0` and `s1`, which a later search, look
/// or choice writes, into a register of its own (CR 608.2c), when the body asks for it
/// ([`ThisWay::apart`]).
pub(super) fn set_apart(t: &mut Text<'_>) -> Result<(), Refusal> {
    let low = |l: &&Left| matches!(l.place, Place::Set(0 | 1));
    let keys: Vec<usize> = (t.this_way.left.iter().filter(low)).map(|l| l.at).collect();
    for k in keys {
        if !t.this_way.apart || set_count(k, t) != 1 {
            continue;
        }
        let Ok(from) = set_at(k, true, t) else {
            continue;
        };
        let to = super::sacrifice::free_set_past_library(t, "kept move")?;
        // Wrong compile (scenario mutant, CR 608.2c): the later instruction reads an empty set.
        let how = u8::from(!crate::toggle::on("result-set-apart-is-empty"));
        t.lines.push(format!("SET_OP s{to}, s{from}, #{how}"));
        let now = t.lines.len();
        for l in t.this_way.left.iter_mut().filter(|l| l.at == k) {
            (l.place, l.from) = (Place::Set(to), now);
        }
    }
    Ok(())
}

/// Empties each set register the effect being compiled left, for a wrong compile (scenario mutant).
pub(super) fn empty_left(t: &mut Text<'_>) {
    let at = t.this_way.at;
    for l in t.this_way.left.iter_mut().filter(|l| l.at == at) {
        if let Place::Set(r) = l.place {
            t.lines.push(format!("SET_OP s{r}, s{r}, #0"));
            l.from = t.lines.len();
        }
    }
}

/// The line `at` was written again at the end of the text: a result recorded right after it is read
/// from there on.
pub(super) fn line_moved(at: usize, t: &mut Text<'_>) {
    let now = t.lines.len();
    for l in t.this_way.left.iter_mut().filter(|l| l.from == at + 1) {
        l.from = now;
    }
}

/// A line was put in at `at`: the results recorded behind it are one line further down.
pub(super) fn line_added(at: usize, t: &mut Text<'_>) {
    for l in t.this_way.left.iter_mut().filter(|l| l.from > at) {
        l.from += 1;
    }
}

/// Collects what the put compiled next puts onto the battlefield, when a later instruction reads
/// it and the body asks for it ([`ThisWay::apart`]); [`arrived`] records it.
pub(super) fn arriving(t: &mut Text<'_>) -> Result<Option<(u8, usize)>, Refusal> {
    if !t.this_way.apart || !t.this_way.read() || t.batched {
        return Ok(None);
    }
    let all = super::sacrifice::free_set_past_library(t, "put")?;
    t.lines.push(format!("COLLECT_NEXT s{all}"));
    Ok(Some((all, t.lines.len())))
}

/// The step `step` of one batch, and the objects it really acts on, `what` one of `gx_state`'s
/// `COLLECT_*`, left for a later instruction (CR 608.2c): what was prevented or did not happen is in no
/// row, and so in no set. Without such an instruction the step alone.
pub(super) fn acting(
    what: u16,
    c: &mut super::Compiled,
    t: &mut Text<'_>,
    step: impl FnOnce(&mut super::Compiled, &mut Text<'_>) -> Result<(), Refusal>,
) -> Result<(), Refusal> {
    // A part of a batch, or of a loop over players, leaves nothing of its own: the batch does, when all
    // of it is such a step.
    let lines = |op: &str| t.lines.iter().filter(|l| *l == op).count();
    let part = t.batched || !t.bound.is_empty() || lines("BATCH_OPEN") > lines("BATCH_CLOSE");
    // How much, or whom, of the players: asked of this step alone.
    let much = super::arith::asked(t);
    // What this instruction left first is what is read: a mill, then damage for each of those cards.
    let read = t.this_way.read() && !has_set(t.this_way.at, t);
    if !(read || much) || part {
        return step(c, t);
    }
    let all = super::sacrifice::free_set_past_library(t, "acted on")?;
    // Emptied by its name, so that the step takes no register the next line's number hides.
    t.lines.push(format!("SET_OP s{all}, s{all}, #0"));
    t.lines
        .push(format!("COLLECT_NEXT #{}", what | u16::from(all)));
    let start = t.lines.len();
    step(c, t)?;
    let own = &t.lines[start..];
    let lines = |op: &str| own.iter().filter(|l| l.starts_with(op)).count();
    // One batch is collected: the whole step has to be one.
    let batches = lines("BATCH_OPEN");
    if lines("COLLECT_NEXT ") != 0
        || batches > 1
        || batches == 0
            && (lines("DEAL_DAMAGE") + lines("ADD_COUNTERS") != 1 || lines("FOR_EACH") != 0)
    {
        return Err(THIS_WAY.into());
    }
    if much {
        super::arith::dealt(t)?;
    }
    if !t.this_way.read() {
        return Ok(());
    }
    // Copied, since a step that did nothing leaves the collecting set waiting for the next batch.
    let to = super::sacrifice::free_set_past_library(t, "acted on")?;
    t.lines.push(format!("SET_OP s{to}, s{all}, #1"));
    leave(t, t.this_way.at, Place::Set(to));
    Ok(())
}

/// Leaves the objects the put since [`arriving`] made for a later read: those that arrived on the
/// battlefield, as the objects they are there (CR 400.7, 608.2c, 614.1a). They are copied out of the
/// collecting set, which a put of nothing leaves waiting for the next move.
pub(super) fn arrived(
    since: Option<(u8, usize)>,
    c: &mut super::Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let Some((all, start)) = since else {
        return Ok(());
    };
    let own = &t.lines[start..];
    let lines = |op: &str| own.iter().filter(|l| l.starts_with(op)).count();
    // One batch is collected: the whole put has to be one.
    if lines("COLLECT_NEXT ") != 0
        || lines("BATCH_OPEN") > 1
        || lines("BATCH_OPEN") == 0 && lines("PUT_ONTO_BATTLEFIELD ") != 1
    {
        return Err(THIS_WAY.into());
    }
    let to = super::sacrifice::free_set_past_library(t, "put")?;
    t.lines.push(format!("SET_OP s{to}, s{to}, #0"));
    let mark = t.next;
    let there = Filter::Zone(gx_ir::filter::Zone::Battlefield);
    // Wrong compile (scenario mutant, CR 608.2c): the later instruction reads an empty set.
    let lost = crate::toggle::on("put-set-is-empty");
    let from = if lost { to } else { all };
    super::mill_this_way::each_in(from, Some(&there), false, c, t, |o, lines| {
        lines.push(format!("SET_ADD s{to}, {o}, #0"));
    })?;
    t.release(mark, c);
    leave(t, t.this_way.at, Place::Set(to));
    Ok(())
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

/// Notes your discard for the number a reflexive trigger takes along, which no later instruction
/// reads (CR 603.12, 608.2h).
pub(super) fn record_carried(t: &mut Text<'_>) {
    let was = std::mem::replace(&mut t.this_way.keep, true);
    record_discard(t, true);
    t.this_way.keep = was;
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

/// The set at key `k` is what its register holds from here on: a choice among piles changes which
/// objects are the pile chosen (CR 700.3).
pub(crate) fn renewed(k: usize, t: &mut Text<'_>) {
    let from = t.lines.len();
    for l in t.this_way.left.iter_mut().filter(|l| l.at == k) {
        l.from = from;
    }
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

/// Bitmask of `k < 8` whose `ObjRef::Moved(k)` is read by a `Change::CopyOf` in `effects`.
fn copy_one_reads(effects: &[Effect]) -> u8 {
    let text = format!("{effects:?}");
    (0..8u8).fold(0, |m, k| {
        if text.contains(&format!("CopyOf(Moved({k})")) {
            m | (1 << k)
        } else {
            m
        }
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
        One(_) | Zone { .. } | EventGroup | Created(_) | Without(..) | Union(_) => return None,
        Found(_) | ChosenUpTo(_) | Held | RunWord | Affected(_) | Entering(_) | Top(_)
        | CreatedWhere(..) | EventGroupWhere(_) => {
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
    // A pick's kept set is written by the choice itself, so an open batch holds back nothing of it
    // (CR 101.4).
    set_at(usize::from(k), super::pick::kept(k), t)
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
    // CR 713.8e, 731.3: the objects that moved, not the cards.
    t.lines.push(format!("COUNT_SET r{d}, s{reg}, #1"));
    Ok(format!("r{d}"))
}

/// Each `(k, p)` the body reads as `Sum(p, Moved(k))`: "that creature's
/// toughness" after the sacrifice at effect `k` (CR 608.2h). Read from the
/// effects' debug text so every effect kind is covered without a walker of
/// its own: a read this misses finds no capture and refuses at the read
/// ([`moved_prop`]), and one it finds in a nested body only costs ops.
fn prop_reads(b: &Body) -> Vec<(usize, Prop)> {
    sums(&b.effects)
}

/// Each `(k, p)` that `effects` read as `Sum(p, Moved(k))`.
fn sums(effects: &[Effect]) -> Vec<(usize, Prop)> {
    let text = format!("{effects:?}");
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

/// Bit `k` set: effect `k` returns permanents to a hand and all that is asked of them later is `Count(Moved(k))`, how
/// many they were. The cards of a melded or merged one are told from others in a public zone alone, so the move
/// gathers one card for each permanent ([`op::ONE_FOR_EACH`]; CR 713.8e, 731.3).
fn counted_out_of_sight(b: &Body, targets: &[Target]) -> u8 {
    let text = format!("{:?}", b.effects);
    let returns = |e: &&Effect| matches!(e, Effect::Move(s, Destination::Hand) if super::look_back::permanents(s, targets));
    let counted = |k: usize| {
        let reads = ["Moved", "MovedBefore", "MovedWhere"].map(|w| {
            let read = |end: char| text.matches(&format!("{w}({k}{end}")).count();
            read(')') + read(',')
        });
        let counts = text.matches(&format!("Count(Moved({k}))")).count();
        counts != 0 && reads.iter().sum::<usize>() == counts
    };
    (b.effects.iter().take(8).enumerate())
        .filter(|&(k, _)| counted(k))
        .filter(|(_, e)| {
            crate::walk::all(core::slice::from_ref(*e))
                .iter()
                .any(returns)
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
        Prop::StationPower => prop::STATION_POWER,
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
            // Wrong compile (scenario mutant, CR 608.2h): a total is the greatest one alone.
            let op = match crate::toggle::on("revealed-total-is-the-greatest") {
                true => "MAX",
                false => "ADD",
            };
            t.lines.push(format!("{op} r{d}, r{d}, r{v}"));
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
