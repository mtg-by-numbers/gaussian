//! The leader's post-deal shuffle results, kept for the follower (`R` records).
//!
//! A follower replays the leader's answers but draws its own random numbers, so
//! a library shuffle after the deal leaves the two libraries in different
//! orders. The log below sits behind the engine's `Full` journal seam: the
//! engine hands it the order of every `Shuffle` row (`StagedLog::stage`) and
//! every row it appends. A shuffle is shared as a permutation (`order[k]` is
//! the old position of the card now at `k`, CR 701.24a). A library effect that
//! puts cards on the bottom in a random order (CR 401.4) is shared the same way
//! (`BottomRec`, an `R` record with a trailing `b`): its `Chance` rows are the
//! draws that order the cards, and its `LibraryRandomBottom` row the result.
//! Cards that come to the bottom from outside the library (the rest of a
//! cascade, CR 702.85a) have the same draws and one `ZoneMove` row a card; they
//! make the same record.
//! Every other random result (`Chance` rows) still excludes the game.
//!
//! Refs through a shuffle: the leader's canonical refs are per slot
//! (`RefTable::dealt`) and the `Shuffle` fold moves card contents between
//! slots, so after a shuffle the card now at library position `k` carries the
//! ref of the card that was there before. Library cards are hidden, so this is
//! only a naming rule; the gorge follower relabels its own refs the same way
//! when it replays a shared shuffle (`canon_chance.go`, `relabel`).
//!
//! The follower must apply that order to the leader's own pre-shuffle library
//! order, which an engine may disturb before a shuffle without any rule saying
//! so (a search that keeps the found card in place against one that sets it
//! aside). So the log also follows every library-moving row (`LibOp`) from a
//! baseline the adapter gives it (`ChanceLog::set_baseline`), and a shuffle
//! record carries the library's slots as they stood at its row (`before`).
//!
//! Rows staged inside a mark that is later rolled back are dropped with it:
//! `mark` is the log's length and `restore` truncates to it.

use gx_state::event::{Event, EventKind, Purpose};
use gx_state::journal::{FullLog, FullLogError, FullMark, StagedLog};
use gx_state::store::ObjRef;
use gx_state::zone::{self, Pos};

use crate::canon_created::{Births, Made};
use crate::canon_shuffle_follow::{Origins, ShuffleFollow};

/// One shuffle result: the seat whose library was shuffled and its order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ShuffleRec {
    pub seat: u8,
    pub order: Vec<u16>,
    /// The seat's library slots, top first, when its row came (`None` when the
    /// followed moves do not reach the library the adapter reads afterwards).
    pub before: Option<Vec<u16>>,
}

/// One put-on-the-bottom-in-a-random-order result (CR 401.4): `seat`'s cards,
/// listed by slot as the library held them top-down (`before`), went to the
/// bottom as `order` lists them (first listed highest).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BottomRec {
    pub seat: u8,
    pub order: Vec<u16>,
    pub before: Vec<u16>,
}

/// The library order the draws `picks` made `order` from: each pick at step `i`
/// took the card `x` places below position `i` to position `i`, so undoing
/// them last to first gives the list the effect began with. `None` when a pick
/// is out of range.
fn before_picks(order: &[u16], picks: &[u32]) -> Option<Vec<u16>> {
    let mut v = order.to_vec();
    for (i, &x) in picks.iter().enumerate().rev() {
        v.get_mut(i..=i + usize::try_from(x).ok()?)?.rotate_left(1);
    }
    Some(v)
}

/// A row that moves cards through a library or hand (CR 401, 701.24a).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LibOp {
    /// The top card of the seat's library left (a draw into hand).
    Top(u8, u16),
    /// A slot left every library (cast from one, or moved on).
    Out(u16),
    /// A slot moved to `to` at `pos`; a library destination takes it in.
    Move(u16, u8, Pos),
    /// Nothing moves (a draw a bottom record already holds).
    Nop,
}

/// One non-shuffle `Chance` row: a `Pick` keeps `(seat, bound, value)`, a
/// `Flip` keeps `(seat, value)` (CR 705.1), and anything else stays unshared.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ChanceRow {
    Pick(u8, u32, u32),
    Flip(u8, u32),
    Other,
}

/// One logged random row.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Row {
    Shuffle(ShuffleRec),
    /// A non-shuffle `Chance` row.
    Chance(ChanceRow),
    /// A `LibraryRandomBottom` row, with its record when the draws before it
    /// explain it (`None`: they do not, and stay counted as unshared).
    Bottom(u8, Vec<u16>, Option<BottomRec>),
    /// The record of the `ZoneMove` rows just before it, which put cards from
    /// outside the library on its bottom in a random order.
    Placed(BottomRec),
    /// A pick whose card was only looked at, with that card's slot.
    Looked(u16),
    One,
    Lib(LibOp),
}

/// The log: random rows since the last flush, plus a staged order waiting for
/// its `Shuffle` row.
pub struct ChanceLog {
    /// Whether shuffles are shared as `R` records (always, outside tests that
    /// check the old exclusion). Off, a shuffle excludes the game as any
    /// random result does.
    pub share: bool,
    rows: Vec<Row>,
    /// Rows taken out by [`Self::take_shuffles`] (the mark positions count them).
    base: u64,
    staged: Option<Vec<u16>>,
    /// Order buffers handed back ([`Self::recycle_order`], a rollback, a flush):
    /// `stage` fills one instead of allocating, so a steady-state game allocates
    /// nothing under the engine frame.
    spare: Vec<Vec<u16>>,
    /// Shuffles ever seen and not rolled back.
    shuffles: u64,
    /// Non-shuffle `Chance` rows ever seen and not rolled back, bottom draws
    /// not counted.
    chances: u64,
    /// Bottom records ever seen and not rolled back, and the draws they hold.
    bottoms: u64,
    bottom_draws: u64,
    /// Picks whose card was only looked at, not rolled back.
    looks: u64,
    /// Picks among one card since the last [`Self::forget_ones`].
    ones: u64,
    /// Generator draws of picks among one card (rolled back ones left out).
    pub one_draws: u64,
    /// Bottom records taken and not yet handed over ([`Self::take_bottoms`]).
    taken: Vec<BottomRec>,
    /// Each seat's library slots, top first, as of the last flush, kept moving
    /// along by [`Self::take_shuffles`]'s replay.
    libs: Vec<Vec<u16>>,
    /// The partner's shuffles this game follows (`--shuffles`), armed after
    /// the deal (`crate::canon_shuffle_follow`).
    pub follow: Option<ShuffleFollow>,
    /// Where the cards shuffled since the last flush stood (while following).
    pub origins: Origins,
    /// The shuffles of this window that already took the partner's result
    /// inside the step (`canon_chance_step.rs`): the seat and its `R` line.
    pub settled: Vec<(u8, String)>,
    /// The creations since the last [`Self::take_made`].
    made: Births,
}

thread_local! {
    /// The log the last finished game left, with its capacity.
    static SPARE_LOG: std::cell::RefCell<Option<ChanceLog>> = const { std::cell::RefCell::new(None) };
}

impl ChanceLog {
    /// The log a game starts with: the one the last game on this thread left
    /// ([`Self::park`]), cleared, else a new one. Its row and order buffers
    /// keep their capacity, so steady-state games allocate nothing under the
    /// engine frame.
    pub fn pooled() -> Self {
        let mut log = SPARE_LOG
            .with(|s| s.borrow_mut().take())
            .unwrap_or_default();
        log.clear();
        log.share = true;
        log.base = 0;
        log
    }

    /// Leaves this log for the thread's next game.
    pub fn park(self) {
        SPARE_LOG.with(|s| *s.borrow_mut() = Some(self));
    }
}

impl Default for ChanceLog {
    fn default() -> Self {
        Self {
            share: true,
            rows: Vec::new(),
            base: 0,
            staged: None,
            spare: Vec::new(),
            shuffles: 0,
            chances: 0,
            bottoms: 0,
            bottom_draws: 0,
            looks: 0,
            ones: 0,
            one_draws: 0,
            taken: Vec::new(),
            libs: Vec::new(),
            follow: None,
            origins: Origins::default(),
            settled: Vec::new(),
            made: Births::default(),
        }
    }
}

/// Applies one library row to `libs`.
fn apply_op(libs: &mut [Vec<u16>], op: LibOp) {
    match op {
        LibOp::Top(seat, _) => {
            if let Some(l) = libs.get_mut(usize::from(seat))
                && !l.is_empty()
            {
                l.remove(0);
            }
        }
        LibOp::Out(slot) => libs.iter_mut().for_each(|l| l.retain(|&x| x != slot)),
        LibOp::Move(slot, to, pos) => {
            libs.iter_mut().for_each(|l| l.retain(|&x| x != slot));
            if let Some(i) = (0..libs.len()).find(|&i| zone::library(i) == to)
                && let Some(l) = libs.get_mut(i)
            {
                let at = match pos {
                    Pos::Top => 0,
                    Pos::Bottom => l.len(),
                    Pos::FromTop(k) => usize::from(k).min(l.len()),
                };
                l.insert(at, slot);
            }
        }
        LibOp::Nop => {}
    }
}

impl ChanceLog {
    /// Forgets everything seen so far (the deal's own shuffles are shared by
    /// the start record).
    pub fn clear(&mut self) {
        self.base += self.rows.len() as u64;
        let mut rows = std::mem::take(&mut self.rows);
        for r in rows.drain(..) {
            self.recycle_row(r);
        }
        self.rows = rows;
        self.libs.clear();
        self.follow = None;
        self.drop_staged();
        self.shuffles = 0;
        self.chances = 0;
        self.bottoms = 0;
        self.bottom_draws = 0;
        self.looks = 0;
        self.ones = 0;
        self.one_draws = 0;
        self.taken.clear();
        self.settled.clear();
        self.made.clear();
    }

    /// Keeps the order buffers of a dropped row.
    fn recycle_row(&mut self, r: Row) {
        match r {
            Row::Shuffle(s) => self.recycle_order(s.order),
            Row::Bottom(_, order, _) => self.recycle_order(order),
            Row::Chance(_) | Row::Lib(_) | Row::Placed(_) | Row::Looked(_) | Row::One => {}
        }
    }

    fn drop_staged(&mut self) {
        if let Some(v) = self.staged.take() {
            self.recycle_order(v);
        }
    }

    /// Hands an order buffer back for `stage` to refill.
    pub fn recycle_order(&mut self, mut v: Vec<u16>) {
        v.clear();
        self.spare.push(v);
    }

    /// A buffer holding `words`: a recycled one when there is one.
    fn order_of(&mut self, words: &[u16]) -> Vec<u16> {
        let mut v = self.spare.pop().unwrap_or_default();
        v.extend_from_slice(words);
        v
    }

    /// Shuffles seen since the last [`Self::clear`], flushed or not.
    pub fn shuffles(&self) -> u64 {
        self.shuffles
    }

    /// Non-shuffle random rows seen since the last [`Self::clear`].
    pub fn chances(&self) -> u64 {
        self.chances
    }

    /// Random draws the shared records explain: one a shuffle, one a bottom
    /// pick, one a look.
    pub fn explained(&self) -> u64 {
        self.shuffles + self.bottom_draws + self.looks
    }

    /// Whether a pick among one card moved the generator since the last
    /// [`Self::forget_ones`] (a rolled back one counts).
    pub fn picked_one(&self) -> bool {
        self.ones > 0
    }

    /// The generator's state after the picks among one card is the new baseline.
    pub fn forget_ones(&mut self) {
        self.ones = 0;
    }

    /// Bottom records seen since the last [`Self::clear`].
    #[cfg(test)]
    pub fn bottoms(&self) -> u64 {
        self.bottoms
    }

    /// The bottom records the last [`Self::take_shuffles`] flushed.
    pub fn take_bottoms(&mut self) -> Vec<BottomRec> {
        std::mem::take(&mut self.taken)
    }

    /// Sets the libraries the following rows move (each seat's slots, top
    /// first): after the deal and after every flush.
    pub fn set_baseline(&mut self, libs: Vec<Vec<u16>>) {
        self.libs = libs;
        self.origins.clear();
    }

    /// The libraries as the replay of the rows taken so far leaves them.
    pub fn followed(&self) -> &[Vec<u16>] {
        &self.libs
    }

    /// Takes the pending shuffles in order, leaving non-shuffle rows (they
    /// stay countable until a rollback drops them).
    pub fn take_shuffles(&mut self) -> Vec<ShuffleRec> {
        let mut out = Vec::new();
        let mut keep = Vec::new();
        let mut rows = std::mem::take(&mut self.rows);
        for r in rows.drain(..) {
            match r {
                Row::Shuffle(mut s) => {
                    self.base += 1;
                    s.before = self
                        .libs
                        .get(usize::from(s.seat))
                        .filter(|l| l.len() == s.order.len())
                        .cloned();
                    if self.follow.is_some() {
                        self.origins.shuffled(s.before.as_deref(), &s.order);
                    }
                    out.push(s);
                }
                Row::Chance(c) => keep.push(Row::Chance(c)),
                Row::Bottom(seat, order, rec) => {
                    self.base += 1;
                    if let Some(l) = self.libs.get_mut(usize::from(seat)) {
                        l.retain(|x| !order.contains(x));
                        l.extend_from_slice(&order);
                    }
                    self.taken.extend(rec);
                    self.recycle_order(order);
                }
                Row::Placed(rec) => {
                    self.base += 1;
                    self.taken.push(rec);
                }
                Row::Looked(_) | Row::One => self.base += 1,
                Row::Lib(op) => {
                    self.base += 1;
                    if let LibOp::Move(slot, ..) = op
                        && self.follow.is_some()
                    {
                        self.origins.place(slot);
                    }
                    apply_op(&mut self.libs, op);
                }
            }
        }
        // Marks refer to positions, so a kept row would shift them: a flush
        // only happens with no mark open (the caller checks), where none do.
        self.base += keep.len() as u64;
        self.rows = rows;
        out
    }

    /// Logs a `LibraryRandomBottom` row. When the `k - 1` rows before it are
    /// this seat's picks at bounds `k` down to 2 (what `random_library` draws),
    /// they become part of its record and stop counting as unshared.
    fn bottom_row(&mut self, seat: u8, order: Vec<u16>) {
        let k = order.len();
        let from = self.rows.len().saturating_sub(k.saturating_sub(1));
        let picks: Option<Vec<u32>> = (k >= 2 && self.rows.len() >= k - 1)
            .then(|| {
                self.rows[from..]
                    .iter()
                    .zip((2..=k as u32).rev())
                    .map(|(r, bound)| match r {
                        Row::Chance(ChanceRow::Pick(s, a, b))
                            if *s == seat && *a == bound && *b < bound =>
                        {
                            Some(*b)
                        }
                        _ => None,
                    })
                    .collect()
            })
            .flatten();
        let rec = picks
            .and_then(|p| before_picks(&order, &p))
            .map(|before| BottomRec {
                seat,
                order: order.clone(),
                before,
            });
        if rec.is_some() {
            for r in &mut self.rows[from..] {
                *r = Row::Lib(LibOp::Nop);
            }
            self.chances -= k as u64 - 1;
            self.bottoms += 1;
            self.bottom_draws += k as u64 - 1;
        }
        self.rows.push(Row::Bottom(seat, order, rec));
    }

    fn tail(&self) -> u64 {
        self.base + self.rows.len() as u64
    }
}

impl FullLog for ChanceLog {
    fn staged(&mut self) -> Option<&mut dyn StagedLog> {
        Some(self)
    }
    fn append(&mut self, ev: &Event) {
        self.looked_card(ev);
        match ev.event_kind() {
            Some(EventKind::Shuffle) => {
                let order = self.staged.take().unwrap_or_default();
                self.shuffles += 1;
                self.rows.push(Row::Shuffle(ShuffleRec {
                    seat: ev.seat(),
                    order,
                    before: None,
                }));
            }
            Some(EventKind::Draw) if ev.a != 0 => {
                let slot = ObjRef::from_u32(ev.a).slot;
                self.rows.push(Row::Lib(LibOp::Top(ev.seat(), slot)));
            }
            Some(EventKind::PushSpell) => {
                let slot = ObjRef::from_u32(ev.a).slot;
                self.rows.push(Row::Lib(LibOp::Out(slot)));
            }
            Some(EventKind::ZoneMove) => {
                let (to, pos) = zone::unpack_dest(ev.c());
                let slot = ObjRef::from_u32(ev.a).slot;
                self.made.zone_move(ev, self.base + self.rows.len() as u64);
                self.rows.push(Row::Lib(LibOp::Move(slot, to, pos)));
                if pos == Pos::Bottom {
                    self.placed_rows(to);
                }
            }
            Some(EventKind::LibraryRandomBottom) => {
                let order = self.staged.take().unwrap_or_default();
                self.bottom_row(ev.seat(), order);
            }
            // A pick among one is no random result: every engine gets the same.
            Some(EventKind::Chance) if ev.a == 1 => {
                self.ones += 1;
                self.one_draws += 1;
                self.rows.push(Row::One);
            }
            Some(EventKind::Chance) => {
                self.chances += 1;
                let row = if ev.cause == Purpose::Pick as u8 || ev.cause == Purpose::Order as u8 {
                    ChanceRow::Pick(ev.seat(), ev.a, ev.b)
                } else if ev.cause == Purpose::Coin as u8 && ev.a == 2 {
                    ChanceRow::Flip(ev.seat(), ev.b)
                } else {
                    ChanceRow::Other
                };
                self.rows.push(Row::Chance(row));
            }
            _ => {}
        }
    }
    fn mark(&self) -> FullMark {
        FullMark {
            ring_tail: self.tail(),
            chain_hash: 0,
        }
    }
    fn check(&self, mark: FullMark) -> Result<(), FullLogError> {
        let tail = self.tail();
        if mark.ring_tail > tail {
            return Err(FullLogError::Ahead {
                mark: mark.ring_tail,
                tail,
            });
        }
        Ok(())
    }
    fn restore(&mut self, mark: FullMark) -> Result<(), FullLogError> {
        self.check(mark)?;
        let keep = mark.ring_tail.saturating_sub(self.base) as usize;
        while self.rows.len() > keep {
            let Some(r) = self.rows.pop() else { break };
            match &r {
                Row::Shuffle(_) => self.shuffles -= 1,
                Row::Chance(_) => self.chances -= 1,
                Row::Looked(_) => self.looks -= 1,
                Row::Bottom(_, _, Some(b)) | Row::Placed(b) => {
                    self.bottoms -= 1;
                    self.bottom_draws -= b.order.len() as u64 - 1;
                }
                Row::One => self.one_draws -= 1,
                Row::Bottom(..) | Row::Lib(_) => {}
            }
            self.recycle_row(r);
        }
        self.made.restore(mark.ring_tail);
        self.drop_staged();
        Ok(())
    }
}

impl ChanceLog {
    /// Each object created since the last call, in order.
    pub fn take_made(&mut self) -> std::vec::Drain<'_, Made> {
        self.made.drain()
    }
}

impl StagedLog for ChanceLog {
    fn stage(&mut self, ev: &Event, words: &[u16]) {
        // Only a `Shuffle`'s order matters here; the other staged payloads
        // (frame bodies, records) are not copied.
        match ev.event_kind() {
            Some(EventKind::Shuffle) => {
                self.drop_staged();
                self.staged = Some(self.order_of(words));
            }
            // The count word, then the slots.
            Some(EventKind::LibraryRandomBottom) => {
                self.drop_staged();
                self.staged = Some(self.order_of(words.get(1..).unwrap_or_default()));
            }
            _ => {}
        }
    }
}

/// `R\t<game>\t<k>\t<seat>\t<len>\t<perm>[\t<refs>]`: one shuffle result as a
/// side record (never in the digest). `perm` is comma-separated decimal old
/// positions, empty for an empty library. `refs`, when the leader knows its
/// library as the shuffle found it, names each old position's card by its
/// canonical ref (top first, decimal), so the follower applies `perm` to the
/// leader's order and not to its own.
pub fn r_line(game: u32, k: u32, rec: &ShuffleRec, refs: Option<&[u16]>) -> String {
    let perm: Vec<String> = rec.order.iter().map(u16::to_string).collect();
    let mut line = format!(
        "R\t{game}\t{k}\t{}\t{}\t{}",
        rec.seat,
        rec.order.len(),
        perm.join(",")
    );
    if let Some(refs) = refs {
        let refs: Vec<String> = refs.iter().map(u16::to_string).collect();
        line.push('\t');
        line.push_str(&refs.join(","));
    }
    line
}

/// `R\t<game>\t<k>\t<seat>\t<len>\t<perm>\t<refs>\tb`: one bottom order as a
/// side record. `refs` names the cards in the order the effect began with
/// (top first); `perm[j]` is the place in that order of the card now `j`th
/// from the top of the bottomed cards. `None` when `refs` do not name the
/// record's cards.
pub fn r_bottom_line(game: u32, k: u32, rec: &BottomRec, refs: &[u16]) -> Option<String> {
    if refs.len() != rec.before.len() {
        return None;
    }
    let perm = rec
        .order
        .iter()
        .map(|s| {
            rec.before
                .iter()
                .position(|b| b == s)
                .map(|i| i.to_string())
        })
        .collect::<Option<Vec<_>>>()?;
    let refs: Vec<String> = refs.iter().map(u16::to_string).collect();
    Some(format!(
        "R\t{game}\t{k}\t{}\t{}\t{}\t{}\tb",
        rec.seat,
        rec.order.len(),
        perm.join(","),
        refs.join(",")
    ))
}

#[path = "canon_chance_draws.rs"]
mod draws;
#[path = "canon_chance_placed.rs"]
mod placed;
pub use draws::StepDraw;

#[cfg(test)]
mod tests {
    use super::*;

    fn shuffle_ev(seat: u8) -> Event {
        Event::shuffle(0, seat, 0, gx_state::event::SourceFlag::Rng)
    }

    #[test]
    fn staged_order_rides_the_shuffle_row() {
        let mut l = ChanceLog::default();
        let ev = shuffle_ev(1);
        l.stage(&ev, &[2, 0, 1]);
        l.append(&ev);
        assert_eq!((l.shuffles(), l.chances()), (1, 0));
        let got = l.take_shuffles();
        assert_eq!(
            got,
            vec![ShuffleRec {
                seat: 1,
                order: vec![2, 0, 1],
                before: None
            }]
        );
        assert!(l.take_shuffles().is_empty());
        assert_eq!(l.shuffles(), 1);
    }

    #[test]
    fn rollback_drops_rows_after_the_mark() {
        let mut l = ChanceLog::default();
        let a = shuffle_ev(0);
        l.stage(&a, &[1, 0]);
        l.append(&a);
        let m = l.mark();
        let b = shuffle_ev(1);
        l.stage(&b, &[0]);
        l.append(&b);
        l.append(&Event::new(EventKind::Chance, 0));
        assert_eq!((l.shuffles(), l.chances()), (2, 1));
        l.restore(m).unwrap();
        assert_eq!((l.shuffles(), l.chances()), (1, 0));
        let got = l.take_shuffles();
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].order, vec![1, 0]);
        // A mark past the tail is refused.
        assert!(
            l.check(FullMark {
                ring_tail: 99,
                chain_hash: 0
            })
            .is_err()
        );
    }

    #[test]
    fn clear_forgets_the_deal() {
        let mut l = ChanceLog::default();
        let a = shuffle_ev(0);
        l.stage(&a, &[0]);
        l.append(&a);
        l.append(&Event::new(EventKind::Chance, 0));
        l.clear();
        assert_eq!((l.shuffles(), l.chances()), (0, 0));
        assert!(l.take_shuffles().is_empty());
    }

    #[test]
    fn other_rows_are_ignored() {
        let mut l = ChanceLog::default();
        l.append(&Event::new(EventKind::MarkOpen, 0));
        assert_eq!((l.shuffles(), l.chances()), (0, 0));
    }

    #[test]
    fn r_line_format() {
        let r = ShuffleRec {
            seat: 1,
            order: vec![2, 0, 1],
            before: None,
        };
        assert_eq!(r_line(7, 3, &r, None), "R\t7\t3\t1\t3\t2,0,1");
        assert_eq!(
            r_line(7, 3, &r, Some(&[30, 31, 29])),
            "R\t7\t3\t1\t3\t2,0,1\t30,31,29"
        );
        let e = ShuffleRec {
            seat: 0,
            order: vec![],
            before: None,
        };
        assert_eq!(r_line(7, 3, &e, None), "R\t7\t3\t0\t0\t");
    }

    #[test]
    fn shuffle_finds_the_library_as_the_moves_left_it() {
        // Slots 10..14 are one library; a card is drawn, another set aside to
        // the bottom, the shuffle comes, and the set-aside one goes on top.
        let mut l = ChanceLog::default();
        l.set_baseline(vec![vec![10, 11, 12, 13, 14]]);
        l.append(&Event::draw(
            0,
            0,
            ObjRef {
                slot: 10,
                incarnation: 0,
            }
            .to_u32(),
        ));
        let mv = |slot: u16, pos| {
            Event::zone_move(
                0,
                ObjRef {
                    slot,
                    incarnation: 0,
                }
                .to_u32(),
                zone::pack_dest(zone::library(0), pos),
                zone::Cause::Effect,
            )
        };
        l.append(&mv(12, Pos::Bottom));
        let sh = shuffle_ev(0);
        l.stage(&sh, &[2, 0, 1, 3]);
        l.append(&sh);
        l.append(&mv(12, Pos::Top));
        let got = l.take_shuffles();
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].before, Some(vec![11, 13, 14, 12]));
        assert_eq!(l.followed(), &[vec![12, 11, 13, 14]]);
    }

    #[test]
    fn a_library_of_another_length_is_not_claimed() {
        let mut l = ChanceLog::default();
        l.set_baseline(vec![vec![1, 2, 3]]);
        let sh = shuffle_ev(0);
        l.stage(&sh, &[1, 0]);
        l.append(&sh);
        assert_eq!(l.take_shuffles()[0].before, None);
    }
}

#[cfg(test)]
#[path = "canon_chance_bottom_tests.rs"]
mod bottom_tests;
