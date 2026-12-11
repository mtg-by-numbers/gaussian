//! The leader's payment script a follower repeats (`--pay-follow`; D13,
//! XPAY2b; design `xpar-payment-design-1204.md` §4.2, §4.3).
//!
//! A leader run (`--pay-trace`, `canon_follow.rs`) writes one `M` record per
//! mana window. A follower run reads those records once, sorts them by the key
//! `(g, k, seat, purpose, n)` and answers every payment window from the row it
//! finds, so two legal payments that differ stop being a difference (CR
//! 601.2g, 601.2h, 605.3a). Anything gaussian cannot follow is an
//! `X follow …` record — a real first difference (design §4.1).
//!
//! No `HashMap`: the rows are a sorted `Vec` searched by binary search, and
//! each row owns at most [`MAX_PAY_STEPS`] fixed-size steps. Reading happens
//! once, before the first game; a window costs one binary search and no
//! allocation.

use gx_oracle::trace::parse_pay;
use gx_prog::spell::FlexPip;
use gx_state::event::mana as unit;

use super::offer::{Offer, parse_set};

/// The most steps one payment records: the leader writer's own cap.
pub(crate) const MAX_PAY_STEPS: usize = 24;
/// Mana types a step or a pool group counts, in `WUBRGC` order (CR 106.1).
pub(crate) const PAY_TYPES: usize = unit::TYPES;

/// A step that made mana (`RRRR/WUBRGC`).
pub(crate) const STEP_MANA: u8 = 0;
/// A convoke or improvise permanent tapped for the payment (CR 702.51a).
pub(crate) const STEP_TAP: u8 = 1;
/// A card exiled for the payment (delve, CR 702.66a).
pub(crate) const STEP_EXILE: u8 = 2;
/// A permanent sacrificed for the payment.
pub(crate) const STEP_SAC: u8 = 3;
/// Life paid for the payment (Phyrexian mana, CR 107.4f), `arg` = the amount.
pub(crate) const STEP_LIFE: u8 = 4;
/// A part the record could not name (`~unknown`): counted, never dropped, and
/// never followed.
pub(crate) const STEP_UNKNOWN: u8 = 5;

/// One step of the leader's payment, in activation order.
#[derive(Clone, Copy)]
pub(crate) struct ScriptStep {
    pub(crate) kind: u8,
    /// The object's canonical ref, or the life amount for [`STEP_LIFE`].
    pub(crate) arg: u16,
    /// Units made, one count per type in `WUBRGC` order (mana steps only).
    pub(crate) mana: [u8; PAY_TYPES],
}

impl ScriptStep {
    const NONE: Self = Self {
        kind: STEP_UNKNOWN,
        arg: 0,
        mana: [0; PAY_TYPES],
    };
}

/// One `M` record, decoded: the payment a leader made in one window.
#[derive(Clone)]
pub(crate) struct ScriptRow {
    game: u32,
    k: u32,
    seat: u8,
    purpose: u64,
    n: u16,
    steps: [ScriptStep; MAX_PAY_STEPS],
    len: u8,
    /// The leader's locked cost at 601.2f, in the `Pips` layout (generic at
    /// lane 7, one count per type at 0..6).
    pub(crate) cost: [u8; 8],
    /// The pool the payment left: unrestricted and restricted counts per type.
    pub(crate) free: [u8; PAY_TYPES],
    pub(crate) held: [u8; PAY_TYPES],
    /// XPAY5: the `(ref, mana type)` set the leader's window offered at its
    /// first pose; `None` when the record has no `offer` trailer, and then the
    /// follower has nothing to compare (report-only data, never an `X`).
    pub(crate) offer: Option<Vec<Offer>>,
}

impl ScriptRow {
    fn key(&self) -> (u32, u32, u8, u64, u16) {
        (self.game, self.k, self.seat, self.purpose, self.n)
    }

    pub(crate) fn steps(&self) -> &[ScriptStep] {
        &self.steps[..usize::from(self.len)]
    }
}

/// What the lookup of one payment window found.
pub(crate) enum Found {
    /// The row's index in the script.
    Row(u16),
    /// A row for this `(g, k, seat, n)` exists, but its `purpose` is this one:
    /// the leader's window is not the window we are paying (design §4.3 step 1).
    Purpose(u64),
    /// The leader has no record of this window.
    None,
}

/// Every `M` record of one leader trace, sorted by `(g, k, seat, purpose, n)`.
#[derive(Clone, Default)]
pub(crate) struct PayScript {
    rows: Vec<ScriptRow>,
    /// Row indices sorted by `(game, seat, purpose)`: the cast a flex announce
    /// belongs to, found before the payment's `k` is known (design §4.3 step 5).
    by_purpose: Vec<u16>,
}

impl PayScript {
    /// Reads every `M` line of a leader trace. A trace with no `M` record is an
    /// empty script: every window then stops with `follow no-script`.
    pub(crate) fn parse(text: &str) -> Result<Self, String> {
        let mut rows = Vec::new();
        for line in text.lines() {
            if !line.starts_with("M\t") {
                continue;
            }
            let rec = parse_pay(line).map_err(|e| format!("bad M record: {e:?}"))?;
            rows.push(row_of(&rec)?);
        }
        rows.sort_unstable_by_key(ScriptRow::key);
        let mut by_purpose: Vec<u16> = (0..rows.len() as u16).collect();
        by_purpose.sort_unstable_by_key(|&i| {
            let r = &rows[usize::from(i)];
            (r.game, r.seat, r.purpose)
        });
        Ok(Self { rows, by_purpose })
    }

    pub(crate) fn len(&self) -> usize {
        self.rows.len()
    }

    pub(crate) fn row(&self, i: u16) -> Option<&ScriptRow> {
        self.rows.get(usize::from(i))
    }

    /// The window keyed `(game, k, seat, purpose, n)` (design §4.3 step 1).
    pub(crate) fn find(&self, game: u32, k: u32, seat: u8, purpose: u64, n: u16) -> Found {
        let key = (game, k, seat, purpose, n);
        if let Ok(i) = self.rows.binary_search_by(|r| r.key().cmp(&key)) {
            return Found::Row(i as u16);
        }
        // The same window under another purpose: the leader and the follower
        // disagree about which cast or activation opened it.
        let lo = self
            .rows
            .partition_point(|r| (r.game, r.k, r.seat) < (game, k, seat));
        for r in self.rows.iter().skip(lo) {
            if (r.game, r.k, r.seat) != (game, k, seat) {
                break;
            }
            if r.n == n {
                return Found::Purpose(r.purpose);
            }
        }
        Found::None
    }

    /// The payment of the cast `purpose` in game `game` by `seat`: the row a
    /// flex announce reads its locked cost from.
    pub(crate) fn by_purpose(&self, game: u32, seat: u8, purpose: u64) -> Option<&ScriptRow> {
        let key = (game, seat, purpose);
        let i = self
            .by_purpose
            .binary_search_by(|&i| {
                let r = &self.rows[usize::from(i)];
                (r.game, r.seat, r.purpose).cmp(&key)
            })
            .ok()?;
        self.row(self.by_purpose[i])
    }
}

fn row_of(rec: &gx_oracle::trace::PayRec<'_>) -> Result<ScriptRow, String> {
    let mut row = ScriptRow {
        game: rec.game,
        k: rec.k,
        seat: rec.seat,
        purpose: rec.purpose,
        n: rec.n,
        steps: [ScriptStep::NONE; MAX_PAY_STEPS],
        len: 0,
        cost: parse_cost(rec.cost).ok_or("bad M cost")?,
        free: [0; PAY_TYPES],
        held: [0; PAY_TYPES],
        offer: rec.offer.map(parse_set),
    };
    if rec.steps != "-" {
        for (i, s) in rec.steps.split(',').enumerate() {
            let Some(step) = parse_step(s) else {
                return Err(format!("bad M step {s}"));
            };
            let Some(dst) = row.steps.get_mut(i) else {
                return Err(format!("M record has more than {MAX_PAY_STEPS} steps"));
            };
            *dst = step;
            row.len += 1;
        }
    }
    let (free, held) = parse_pool(rec.pool).ok_or("bad M pool")?;
    row.free = free;
    row.held = held;
    Ok(row)
}

fn hex(s: &str) -> Option<u16> {
    u16::from_str_radix(s, 16).ok()
}

/// One `steps` element: a mana step `RRRR/WUBRGC`, or one `~tag` part.
fn parse_step(s: &str) -> Option<ScriptStep> {
    let mut step = ScriptStep {
        kind: STEP_MANA,
        arg: 0,
        mana: [0; PAY_TYPES],
    };
    if s == "~unknown" {
        step.kind = STEP_UNKNOWN;
        return Some(step);
    }
    if let Some(rest) = s.strip_prefix('~') {
        let (tag, arg) = rest.split_once(':')?;
        step.kind = match tag {
            "tap" => STEP_TAP,
            "exile" => STEP_EXILE,
            "sac" => STEP_SAC,
            "life" => STEP_LIFE,
            _ => return None,
        };
        step.arg = if step.kind == STEP_LIFE {
            arg.parse().ok()?
        } else {
            hex(arg)?
        };
        return Some(step);
    }
    let (src, counts) = s.split_once('/')?;
    step.arg = hex(src)?;
    if counts.len() != PAY_TYPES {
        return None;
    }
    for (i, b) in counts.bytes().enumerate() {
        step.mana[i] = (b as char).to_digit(16)? as u8;
    }
    Some(step)
}

/// A `cost` field `GG/WUBRGC` in the `Pips` layout: generic at lane 7.
fn parse_cost(s: &str) -> Option<[u8; 8]> {
    let (generic, counts) = s.split_once('/')?;
    if counts.len() != PAY_TYPES {
        return None;
    }
    let mut pips = [0u8; 8];
    pips[7] = u8::try_from(hex(generic)?).ok()?;
    for (i, b) in counts.bytes().enumerate() {
        pips[i] = (b as char).to_digit(16)? as u8;
    }
    Some(pips)
}

/// A `pool` field: the unrestricted `WUBRGC` group and the restricted one.
fn parse_pool(s: &str) -> Option<([u8; PAY_TYPES], [u8; PAY_TYPES])> {
    let mut free = [0u8; PAY_TYPES];
    let mut held = [0u8; PAY_TYPES];
    for group in s.split(',') {
        let (dst, counts) = match group.strip_prefix('r') {
            Some(c) => (&mut held, c),
            None => (&mut free, group),
        };
        if counts.len() != PAY_TYPES {
            return None;
        }
        for (i, b) in counts.bytes().enumerate() {
            dst[i] = (b as char).to_digit(16)? as u8;
        }
    }
    Some((free, held))
}

/// The most `offer` difference lines one run keeps: the runner reports the
/// first 20, so a longer file would only cost memory.
pub(crate) const MAX_OFFER_LINES: usize = 256;

/// The follower's payment state: the open window's row and step, the ordinal
/// of the next window, and the counters the run summary prints.
pub(crate) struct FollowLog {
    /// `--pay-follow`: when false every hook is a branch on this byte.
    on: bool,
    script: PayScript,
    /// The window being paid: its frame, its row, and the next step.
    open: bool,
    frame: u16,
    row: u16,
    step: u8,
    /// Step indices the window does not pose (`~life`, and a `~tap` it does not
    /// offer): checked after the window closes (design §4.3 step 4).
    deferred: [u8; MAX_PAY_STEPS],
    deferred_n: u8,
    /// The game being played: the script's rows are game-keyed.
    game: u32,
    /// The ordinal of the next payment at `n_k` (the leader's `M` `n`).
    n: u16,
    n_k: u32,
    /// The paying seat's life when the window opened (`~life` checks).
    life0: i32,
    /// The frame and Grain Rule 10 code of the cast or activation the adapter
    /// just initiated; a window of any other frame is a tax (`purpose` 0).
    act_frame: u16,
    act_purpose: u64,
    /// The flex announce cursor: the cast frame whose pips are being announced,
    /// how many are settled, and the pips chosen so far (design §4.3 step 5).
    flex_frame: u16,
    /// The card and face the cursor belongs to, so another card on the same
    /// frame slot starts over.
    flex_card: u32,
    flex_idx: u8,
    flex_pips: [u8; 8],
    /// Windows whose leader set differs from gaussian's own canonical set.
    policy_diff: u32,
    /// XPAY5: windows whose leader *offered* a different `(ref, mana type)` set
    /// than this window does, and one `<trace>.offer.tsv` line for each.
    offer_diff: u32,
    offer_lines: Vec<String>,
}

impl FollowLog {
    pub(crate) fn new(on: bool, script: PayScript) -> Self {
        Self {
            on,
            script,
            open: false,
            frame: u16::MAX,
            row: u16::MAX,
            step: 0,
            deferred: [0; MAX_PAY_STEPS],
            deferred_n: 0,
            game: 0,
            n: 0,
            n_k: 0,
            life0: 0,
            act_frame: u16::MAX,
            act_purpose: 0,
            flex_frame: u16::MAX,
            flex_card: 0,
            flex_idx: 0,
            flex_pips: [0; 8],
            policy_diff: 0,
            offer_diff: 0,
            offer_lines: Vec::new(),
        }
    }

    pub(crate) const fn on(&self) -> bool {
        self.on
    }

    pub(crate) const fn policy_diff(&self) -> u32 {
        self.policy_diff
    }

    pub(crate) const fn offer_diff(&self) -> u32 {
        self.offer_diff
    }

    pub(crate) fn offer_lines(&self) -> &[String] {
        &self.offer_lines
    }

    /// Counts one offered-set difference and keeps its line for
    /// `<trace>.offer.tsv` (`g k seat ref-only-leader ref-only-follower`).
    /// Report-only: the caller never stops the game for it.
    pub(super) fn note_offer_diff(
        &mut self,
        game: u32,
        k: u32,
        seat: u8,
        only_leader: &str,
        only_follower: &str,
    ) {
        self.offer_diff = self.offer_diff.saturating_add(1);
        // A run of 20 seeds pays thousands of windows; the runner prints the
        // first 20 differences, so a bounded side file is enough.
        if self.offer_lines.len() < MAX_OFFER_LINES {
            self.offer_lines.push(format!(
                "{game}\t{k}\t{seat}\t{only_leader}\t{only_follower}"
            ));
        }
    }

    pub(crate) fn script_len(&self) -> usize {
        self.script.len()
    }

    /// The paying seat's life when the window opened (`~life` checks).
    pub(crate) const fn life0(&self) -> i32 {
        self.life0
    }

    pub(super) fn bump_policy(&mut self) {
        self.policy_diff = self.policy_diff.saturating_add(1);
    }

    pub(super) fn note_action(&mut self, at: u16, purpose: u64) {
        self.act_frame = at;
        self.act_purpose = purpose;
    }

    /// The `purpose` of the window posed by frame `at`.
    pub(crate) fn purpose_at(&self, at: u16) -> u64 {
        if self.act_frame == at {
            self.act_purpose
        } else {
            0
        }
    }

    pub(crate) fn is_open(&self, frame: u16) -> bool {
        self.open && self.frame == frame
    }

    /// Opens the window posed by frame `frame`: finds its row and takes the
    /// window's ordinal. A window already open for that frame keeps its step.
    pub(crate) fn begin(&mut self, game: u32, frame: u16, k: u32, seat: u8, life: i32) -> Found {
        self.game = game;
        let purpose = self.purpose_at(frame);
        if self.n_k != k {
            self.n_k = k;
            self.n = 0;
        }
        let found = self.script.find(self.game, k, seat, purpose, self.n);
        if let Found::Row(i) = found {
            self.open = true;
            self.frame = frame;
            self.row = i;
            self.step = 0;
            self.deferred_n = 0;
            self.life0 = life;
            self.n = self.n.saturating_add(1);
        }
        found
    }

    pub(crate) fn row(&self) -> Option<&ScriptRow> {
        self.script.row(self.row)
    }

    /// The step the window takes next, or `None` when every step was taken.
    pub(crate) fn next_step(&self) -> Option<ScriptStep> {
        self.row()
            .and_then(|r| r.steps().get(usize::from(self.step)).copied())
    }

    pub(crate) fn advance(&mut self) {
        self.step = self.step.saturating_add(1);
    }

    /// Defers the next step to the close of the window (design §4.3 step 4).
    pub(crate) fn defer(&mut self) {
        if let Some(dst) = self.deferred.get_mut(usize::from(self.deferred_n)) {
            *dst = self.step;
            self.deferred_n += 1;
        }
        self.advance();
    }

    pub(crate) fn steps_left(&self) -> bool {
        self.row()
            .is_some_and(|r| usize::from(self.step) < r.steps().len())
    }

    /// The steps the window never posed, which the close of the window checks.
    pub(crate) fn deferred(&self) -> impl Iterator<Item = ScriptStep> + '_ {
        self.deferred[..usize::from(self.deferred_n)]
            .iter()
            .filter_map(|&i| {
                self.row()
                    .and_then(|r| r.steps().get(usize::from(i)).copied())
            })
    }

    /// The mana refs of the row, sorted: the set gaussian's own plan is
    /// compared against (`pay_policy_diff`).
    pub(crate) fn mana_refs(&self, out: &mut [u16; MAX_PAY_STEPS]) -> usize {
        let mut n = 0usize;
        if let Some(r) = self.row() {
            for s in r.steps() {
                if matches!(s.kind, STEP_MANA | STEP_TAP | STEP_EXILE)
                    && let Some(dst) = out.get_mut(n)
                {
                    *dst = s.arg;
                    n += 1;
                }
            }
        }
        out[..n].sort_unstable();
        n
    }

    /// Closes the window: the next window at this `k` is the next ordinal.
    pub(crate) fn clear(&mut self) {
        self.open = false;
        self.frame = u16::MAX;
        self.row = u16::MAX;
        self.step = 0;
        self.deferred_n = 0;
    }

    /// The next flex pip to announce on frame `frame`, restarting the cursor
    /// when another cast asks (design §4.3 step 5).
    pub(crate) fn flex_next(&mut self, frame: u16, card: u32, base: [u8; 8]) -> u8 {
        if self.flex_frame != frame || self.flex_card != card {
            self.flex_frame = frame;
            self.flex_card = card;
            self.flex_idx = 0;
            self.flex_pips = base;
        }
        self.flex_idx
    }

    /// Forgets the flex pips of a cast that is done, so the next flex cast
    /// to take the same frame slot starts at its first pip.
    pub(crate) fn flex_restart(&mut self) {
        self.flex_frame = u16::MAX;
    }

    /// Records option `opt` for the pending flex pip `pip`.
    pub(crate) fn flex_take(&mut self, pip: FlexPip, opt: u8) {
        let mut life = 0u16;
        pip.apply(opt, &mut self.flex_pips, &mut life);
        self.flex_idx = self.flex_idx.saturating_add(1);
    }

    /// The pips settled so far, for the announce's own match test.
    pub(crate) fn flex_pips(&self) -> [u8; 8] {
        self.flex_pips
    }

    /// The locked cost the leader's payment of the cast `purpose` reached: the
    /// split a flex announce has to imply (design §4.3 step 5). The announce
    /// comes before the window, so this row is found by its `purpose` alone.
    pub(crate) fn cost_for(&self, game: u32, seat: u8, purpose: u64) -> Option<[u8; 8]> {
        self.script.by_purpose(game, seat, purpose).map(|r| r.cost)
    }
}

#[cfg(test)]
#[path = "canon_follow_script_tests.rs"]
mod tests;
