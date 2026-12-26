//! `canon_map`: the engine-neutral half of the third-party engine's canonical adapter.
//!
//! Design: the bot-policy design note (untracked, under `.spike/`) section 4 (parity runs); the vocabulary and the policy are
//! `canon.rs` and `trace.rs` (gaussian's `gx-oracle`), compiled here as sibling modules so both Rust
//! engines run one copy of the policy code. Nothing in this file names the engine: `xengine.rs` turns
//! the engine's requests into the plain records below and the chosen record back into an answer.
//!
//! Holds: the start line as a per-seat card order; object refs for dealt and created objects; options as
//! plain records, sorted into canonical options and back; the canonical payment rule over plain
//! `{source ref, produces}` records; elision; per-creature attack and block declarations; the decision
//! session that writes the trace.

use std::collections::HashMap;
use std::hash::Hash;
use std::fmt::Write as _;

use crate::canon::{
    CanonCtx, Projection, CanonFixed, CanonPolicy, CanonRandom, FLAG_KICKED, MAX_SEATS, REF_NONE, ROLLING_INIT, StartGame, act,
    created_ref, dealt_ref, flag_owner, fnv1a64, fnv1a64_update, kind, options_hash, owner_flag, pack, rolling,
    unpack,
};
use crate::trace::{
    CharsBytesRec, CharsRec, DecisionRec, EndRec, ExceptionClass, ExceptionRec, Header, OptionsRec, PayRec, PermChars, PoolRec,
    ProjectionBytesRec, ViewMode, ZonesRec, chars_byte_len, chars_bytes, chars_hash, write_pay,
};

// ---------------------------------------------------------------------------------------------
// The start line.

/// One seat's deal: deck file name, the deck indices in play order and how many of them are the hand.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SeatDeal {
    pub deck: String,
    /// Commander indices (`pos` `0..commanders.len()`).
    pub commanders: Vec<usize>,
    /// Opening hand then library top first: the order a no-shuffle deal deals them.
    pub order: Vec<usize>,
    pub hand_len: usize,
}

/// One game's deal from a start line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Deal {
    pub game: u32,
    pub seed: u64,
    pub first: u8,
    pub life: i32,
    pub seats: Vec<SeatDeal>,
}

impl Deal {
    /// Canonical ref of the `i`-th card of `seat`'s `order` (commanders take the first positions).
    pub fn ref_of(&self, seat: usize, i: usize) -> u16 {
        dealt_ref(seat as u8, (self.seats[seat].commanders.len() + i) as u8)
    }
}

/// Parses one start line (`canon.rs`'s start-file contract).
pub fn parse_start(line: &str) -> Result<Deal, String> {
    let g = StartGame::parse(line.trim()).map_err(|e| format!("start line: {e}"))?;
    let mut seats = Vec::new();
    for s in g.seats() {
        let to_idx = |v: &[u16]| v.iter().map(|&i| usize::from(i)).collect::<Vec<_>>();
        seats.push(SeatDeal {
            deck: s.deck().to_string(),
            commanders: to_idx(s.commanders()),
            order: s.hand().iter().chain(s.library()).map(|&i| usize::from(i)).collect(),
            hand_len: s.hand().len(),
        });
    }
    if usize::from(g.first) >= seats.len() {
        return Err(format!("start line: first seat {} of {}", g.first, seats.len()));
    }
    Ok(Deal { game: g.game, seed: g.seed, first: g.first, life: g.life, seats })
}

/// The card names of a seat's `order`, from the expanded deck list (index `i` of the start line).
pub fn names_in_order(seat: &SeatDeal, deck: &[String]) -> Result<Vec<String>, String> {
    seat.order
        .iter()
        .map(|&i| deck.get(i).cloned().ok_or(format!("{}: card index {i} past the {} cards listed", seat.deck, deck.len())))
        .collect()
}

// ---------------------------------------------------------------------------------------------
// Refs.

/// Engine object id (any `Copy + Eq + Hash` key the glue has) to canonical ref.
#[derive(Debug)]
pub struct RefMap<K> {
    refs: HashMap<K, u16>,
    /// The objects each dealt card has been, the one it is now last: the ones whose next move is still to be followed.
    live: Vec<(Vec<K>, u16)>,
    created: u16,
}

impl<K> Default for RefMap<K> {
    fn default() -> Self {
        RefMap { refs: HashMap::new(), live: Vec::new(), created: 0 }
    }
}

impl<K: Copy + Eq + Hash> RefMap<K> {
    /// Records a dealt object at its canonical ref.
    pub fn deal(&mut self, id: K, r: u16) {
        self.refs.insert(id, r);
        self.live.push((vec![id], r));
    }

    /// Follows every dealt card to the object it is now: `became(id)` is the object `id` turned into. A move the engine
    /// has taken back since (a cast that could not be paid, CR 733.1) is taken back here first: the engine gives the
    /// object's id to the next object it makes, which would otherwise pass for two cards (#6122).
    pub fn follow(&mut self, became: impl Fn(K) -> Option<K>) {
        for (ids, r) in self.live.iter_mut() {
            let kept = ids.windows(2).take_while(|w| became(w[0]) == Some(w[1])).count() + 1;
            for gone in ids.drain(kept..) {
                if self.refs.get(&gone) == Some(r) {
                    self.refs.remove(&gone);
                }
            }
        }
        for (ids, r) in self.live.iter_mut() {
            while let Some(next) = ids.last().and_then(|&id| became(id)).filter(|n| !ids.contains(n)) {
                ids.push(next);
                self.refs.insert(next, *r);
            }
        }
    }

    /// The ref of a known object.
    pub fn get(&self, id: K) -> Option<u16> {
        self.refs.get(&id).copied()
    }

    /// Gives refs to a batch of objects created together (`(id, source ref)`): sorted by source ref, then
    /// as listed. Objects already known keep their refs.
    pub fn create(&mut self, batch: &[(K, u16)]) {
        let mut fresh: Vec<(K, u16)> = batch.iter().copied().filter(|(id, _)| !self.refs.contains_key(id)).collect();
        fresh.sort_by_key(|&(_, src)| src);
        for (id, _) in fresh {
            if !self.refs.contains_key(&id) {
                self.refs.insert(id, created_ref(self.created));
                self.created += 1;
            }
        }
    }

    /// The ref of `id`, giving it the next created ref when it is new (made by `source`).
    pub fn get_or_create(&mut self, id: K, source: u16) -> u16 {
        self.create(&[(id, source)]);
        self.refs.get(&id).copied().unwrap_or(REF_NONE)
    }

    /// Gives each of `ids` the ref beside it (a shuffled library: see [`observed_shuffle`]).
    pub fn relabel(&mut self, ids: &[K], refs: &[u16]) {
        for (&id, &r) in ids.iter().zip(refs) {
            self.refs.insert(id, r);
            if let Some(e) = self.live.iter_mut().find(|e| e.0.last() == Some(&id)) {
                e.1 = r;
            }
        }
    }
}

/// The cards of a library that was shuffled, in the order its positions are named by (CR 701.24a): those it already
/// held in their old order (`before`, top first, by ref), under the ones put in from elsewhere by rising ref
/// (CR 701.24b). Cards that left in between (a search) are not in it. `None` when a card of `after`, the library
/// now, has no ref or two have the same.
pub fn shuffled_cards(before: &[u16], after: &[u16]) -> Option<Vec<u16>> {
    let mut old: Vec<u16> = after.iter().copied().filter(|r| !before.contains(r)).collect();
    old.sort_unstable();
    old.extend(before.iter().copied().filter(|r| after.contains(r)));
    (old.len() == after.len() && !after.contains(&REF_NONE)).then_some(old)
}

/// The `N` line of a play left out of the option list at decision `k` because the payment rule finds no plan for it:
/// game, `k`, turn, seat, act, source ref, `x`, 1 for a kicked cast, 1 where a copy of the game found a payment.
pub fn left_out_line(game: u32, k: u32, turn: u16, seat: u8, rec: &OptRec, found: bool) -> String {
    format!("N\t{game}\t{k}\t{turn}\t{seat}\t{}\t{}\t{}\t{}\t{}", rec.kind, rec.source, rec.ability, u8::from(rec.kicked), u8::from(found))
}

/// A card partner B's own data reads otherwise than gaussian's, whose game the glue works round: that card only, and only
/// the one fault its issue names. Every use is a `J` record ([`worked_round_line`]).
pub struct KnownFault {
    pub issue: u32,
    /// [`card_name_key`] of the card's name; its Oracle id is the issue's row in `parity/game-labels.tsv`.
    pub card: u64,
    /// The mana cost gaussian's data prints, where the fault is a generic mana missing from it: the generic part, then
    /// `W, U, B, R, G, colorless`.
    pub printed: Option<(u32, [u32; 6])>,
}

pub const KNOWN_FAULTS: [KnownFault; 2] = [
    // Partner B reads a land without the supertype as legendary and asks the legend rule over two of them (CR 704.5j).
    KnownFault { issue: 6129, card: 0x896f_eb22_952d_2b58, printed: None },
    // Its cost of a creature is one generic mana under the printed one (CR 202.1, 601.2f).
    KnownFault { issue: 6130, card: 0x5cc4_6f1e_e6ed_1b84, printed: Some((4, [0, 0, 2, 0, 0, 0])) },
];

/// How [`KNOWN_FAULTS`] names a card: by a hash, so that no card name is written here.
pub fn card_name_key(name: &str) -> u64 {
    fnv1a64(name.as_bytes())
}

/// Whether `issue` is a fault of partner B's data for `card` ([`card_name_key`]).
pub fn known_fault(issue: u32, card: u64) -> bool {
    KNOWN_FAULTS.iter().any(|f| f.issue == issue && f.card == card)
}

/// Whether the legend rule's question over `cards` ([`card_name_key`]) is only partner B's fault #6129: every one of them is
/// that land, which is not legendary in gaussian's data. One other card among them, and it is posed as any other.
pub fn legend_rule_misread(mut cards: impl Iterator<Item = u64>) -> bool {
    cards.next().is_some_and(|c| known_fault(6129, c)) && cards.all(|c| known_fault(6129, c))
}

/// How much generic mana partner B's cost of `card` ([`card_name_key`]) lacks by fault #6130: 1 for that card at exactly one
/// generic mana under the printed cost. 0 for any other card and any other cost, whose difference shows in the lists.
pub fn generic_short(card: u64, generic: u32, symbols: &[u32]) -> u32 {
    let short = |f: &KnownFault| f.issue == 6130 && f.card == card && f.printed.is_some_and(|(g, s)| generic + 1 == g && s[..] == *symbols);
    u32::from(KNOWN_FAULTS.iter().any(short))
}

/// The `J` record of one use of the workaround for `issue` by `seat` at the decision count `k`, about the object `source`.
pub fn worked_round_line(game: u32, k: u32, issue: u32, seat: u8, source: u16) -> String {
    format!("J\t{game}\t{k}\t{issue}\t{seat}\t{source}")
}

/// A cast or activation being made: what is asked and answered until the next priority decision, for the `T` record of
/// one that is taken back (#6122).
#[derive(Clone, Debug, Default)]
pub struct Play {
    pub k: u32,
    pub seat: u8,
    pub act: u8,
    pub source: u16,
    /// The glue's payment rule found no plan and gave the play up.
    pub no_plan: bool,
    pub steps: Vec<String>,
}

impl Play {
    /// The steps kept: a play answered more often than that is a loop, whose start says enough.
    pub const STEPS: usize = 60;

    /// One question partner B asked during the play (its kind, and what a payment still owes) and the answer.
    pub fn step(&mut self, asked: &str, answer: &str) {
        if self.steps.len() < Self::STEPS {
            let clean = |s: &str| s.replace(|c: char| c.is_whitespace(), "");
            self.steps.push(format!("{}={}", clean(asked), clean(answer)));
        }
    }

    /// The `T` line, `None` for a play that was made. `undone`: its card is still where it was cast from.
    pub fn taken_back(&self, game: u32, undone: bool) -> Option<String> {
        let by = if self.no_plan { "glue" } else { "engine" };
        (self.no_plan || undone).then(|| format!("T\t{game}\t{}\t{}\t{}\t{}\t{by}\t{}", self.k, self.seat, self.act, self.source, self.steps.join(" ")))
    }
}

/// What one answer to a payment's question did, for its `M` record.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PaymentStepNote {
    /// A mana ability of the source with this ref was activated.
    Mana(u16),
    /// This permanent was tapped for the cost (convoke, improvise).
    Tap(u16),
    /// This card was exiled for the cost (delve).
    Exile(u16),
    /// The payment was confirmed: it is over unless the engine asks about it again.
    Confirm,
    /// Given up or declined: no payment.
    GiveUp,
    /// Nothing the record names (floating mana assigned, an `{X}` raised).
    Other,
}

/// A payment the glue is answering, for its `M` record (`trace/pay.rs`, #6122).
#[derive(Clone, Debug)]
pub struct PaymentNote {
    k: u32,
    seat: u8,
    pub purpose: u64,
    cost: String,
    steps: Vec<String>,
    /// The source activated last and the pool before it: what it added is known at the next question.
    tapped: Option<(u16, [u32; 6])>,
    pub confirmed: bool,
}

/// Six mana counts as the record's hex digits, `W, U, B, R, G, colorless`, a count over 15 read as 15.
fn mana_digits(counts: impl Iterator<Item = u32>) -> String {
    counts.map(|n| format!("{:x}", n.min(0xf))).collect()
}

impl PaymentNote {
    /// A payment begun at decision count `k`. `owed` is what the engine asks at its first question: the locked cost less the
    /// floating mana it takes off by itself, `flex` symbols (hybrid, `{2/c}`, Phyrexian) with no split yet, which the cost
    /// field has no room for: the steps then hold `~unknown`.
    pub fn new(k: u32, seat: u8, purpose: u64, owed: Option<(&Owed, usize)>) -> Self {
        let (cost, whole) = match owed {
            Some((o, flex)) => {
                let counts = o.colored.iter().chain([&o.colorless]).map(|&n| u32::from(n));
                (format!("{:02x}/{}", o.generic.min(0xff), mana_digits(counts)), flex == 0)
            }
            None => ("00/000000".into(), false),
        };
        PaymentNote { k, seat, purpose, cost, steps: if whole { Vec::new() } else { vec!["~unknown".into()] }, tapped: None, confirmed: false }
    }

    /// Reads what the last source activated added, at the payment's next question or its end. A source that seems to have
    /// added nothing made restricted mana, which the engine's pool row leaves out.
    pub fn settle(&mut self, pool: &[u32; 6]) {
        if let Some((source, before)) = self.tapped.take() {
            self.steps.push(format!("{source:04x}/{}", mana_digits(pool.iter().zip(before).map(|(now, was)| now.saturating_sub(was)))));
        }
    }

    /// Notes one answer, `pool` the floating mana when it was asked.
    pub fn step(&mut self, made: PaymentStepNote, pool: &[u32; 6]) {
        self.confirmed = made == PaymentStepNote::Confirm;
        match made {
            PaymentStepNote::Mana(r) => self.tapped = Some((r, *pool)),
            PaymentStepNote::Tap(r) => self.steps.push(format!("~tap:{r:04x}")),
            PaymentStepNote::Exile(r) => self.steps.push(format!("~exile:{r:04x}")),
            PaymentStepNote::Confirm | PaymentStepNote::GiveUp | PaymentStepNote::Other => {}
        }
    }

    /// The `M` line, `n` the ordinal of the payment at its `k` and `pool` the floating mana once it is over.
    pub fn line(&self, game: u32, n: u16, pool: &[u32; 6]) -> String {
        let steps = if self.steps.is_empty() { "-".to_string() } else { self.steps.join(",") };
        let pool = mana_digits(pool.iter().copied());
        let mut line = String::new();
        let _ = write_pay(&PayRec { game, k: self.k, seat: self.seat, purpose: self.purpose, n, steps: &steps, cost: &self.cost, pool: &pool, offer: None }, &mut line);
        line
    }

    pub fn k(&self) -> u32 {
        self.k
    }

    pub fn seat(&self) -> u8 {
        self.seat
    }
}

/// The `R` line of a library shuffle the engine made (CR 701.24a), in gaussian's format (`canon_chance.rs`
/// `r_line`), for gaussian to follow (`--shuffles`; #3733): `before` is the seat's library by ref, top first,
/// before the answer that shuffled it, and `after` the same library after it; [`shuffled_cards`] gives the old
/// positions. `None` when it cannot.
pub fn observed_shuffle(game: u32, k: u32, seat: u8, before: &[u16], after: &[u16]) -> Option<String> {
    let old = shuffled_cards(before, after)?;
    let perm: Vec<String> = after.iter().map(|r| old.iter().position(|o| o == r).map(|i| i.to_string())).collect::<Option<_>>()?;
    let mut line = format!("R\t{game}\t{k}\t{seat}\t{}\t{}", after.len(), perm.join(","));
    if !old.is_empty() {
        let refs: Vec<String> = old.iter().map(u16::to_string).collect();
        line.push('\t');
        line.push_str(&refs.join(","));
    }
    Some(line)
}

/// The `R … b` line of two or more cards an answer put on the bottom of `seat`'s library (CR 401.4), in gaussian's
/// format (`canon_chance.rs` `r_bottom_line`), for gaussian to follow where it orders them at random. `before` and
/// `after` are the library by ref, top first; the cards are the fewest at the bottom without which the rest of
/// `after` stands in its old order. `None` when there are none, or one has no ref.
pub fn observed_bottom(game: u32, k: u32, seat: u8, before: &[u16], after: &[u16]) -> Option<String> {
    let in_place = |top: &[u16]| before.iter().filter(|r| top.contains(r)).eq(top.iter());
    let m = (0..=after.len()).find(|&m| in_place(&after[..after.len() - m]))?;
    bottom_line(game, k, seat, &after[after.len() - m..])
}

/// The most cards of a library that one look can put on its bottom, all of them.
pub const SMALL_LIBRARY: usize = 12;

/// The whole of a small library as a bottom order. All of it put there in a random order can look like one card moved,
/// so a changed library of at most [`SMALL_LIBRARY`] cards is written whole too; without a line it lies as before.
pub fn observed_whole(game: u32, k: u32, seat: u8, after: &[u16]) -> Option<String> {
    (after.len() <= SMALL_LIBRARY).then(|| bottom_line(game, k, seat, after))?
}

/// Whether something of `before`, a zone's objects, is no longer in it `after`: an object that moves is a new one
/// (CR 400.7), and others may have come in its place.
pub fn any_left<T: PartialEq>(before: &[T], after: &[T]) -> bool {
    before.iter().any(|o| !after.contains(o))
}

/// The `R … c` line of the cards an answer moved from a hand to its owner's graveyard, in the order they lie there,
/// the first one put there first: `hand` by ref before the answer, `yard` the graveyard after it. Then those moved to
/// `exile`: a card with madness is discarded there (CR 702.35a). `None` for no card.
pub fn observed_discard(game: u32, k: u32, seat: u8, hand: &[u16], (yard, exile): (&[u16], &[u16])) -> Option<String> {
    let gone: Vec<u16> = yard.iter().chain(exile).copied().filter(|r| *r != REF_NONE && hand.contains(r)).collect();
    let list = |v: Vec<String>| v.join(",");
    let places = list((0..gone.len()).map(|i| i.to_string()).collect());
    let refs = list(gone.iter().map(u16::to_string).collect());
    (!gone.is_empty()).then(|| format!("R\t{game}\t{k}\t{seat}\t{}\t{places}\t{refs}\tc", gone.len()))
}

/// The `R … f` line of a coin flip the engine made (CR 705.1, 705.2), for gaussian to follow (`--shuffles`):
/// `0` for heads / won (matching gaussian's `FLIP` draw value, `gx-state::rng::flip_coin`), `1` for tails / lost.
pub fn observed_flip(game: u32, k: u32, seat: u8, won_or_heads: bool) -> String {
    format!("R\t{game}\t{k}\t{seat}\t1\t{}\tf", u8::from(!won_or_heads))
}

fn bottom_line(game: u32, k: u32, seat: u8, cards: &[u16]) -> Option<String> {
    let m = cards.len();
    if m < 2 || cards.contains(&REF_NONE) {
        return None;
    }
    let mut old = cards.to_vec();
    old.sort_unstable();
    old.dedup();
    let perm: Vec<String> = cards.iter().filter_map(|r| old.iter().position(|o| o == r)).map(|i| i.to_string()).collect();
    let refs: Vec<String> = old.iter().map(u16::to_string).collect();
    (old.len() == m).then(|| format!("R\t{game}\t{k}\t{seat}\t{m}\t{}\t{}\tb", perm.join(","), refs.join(",")))
}

// ---------------------------------------------------------------------------------------------
// Options.

/// One option as a plain record. `kind` is a `canon::act` byte; `owner` is the owner seat of the object
/// the flags describe (`target` for `TARGET` and `ATTACK`, else `source`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct OptRec {
    pub kind: u8,
    pub source: u16,
    pub target: u16,
    /// Cast face or alternative-cost ordinal, activated ability ordinal, or trigger occurrence.
    pub ability: u16,
    /// Mode ordinal (`MODE`) or chosen number (`NUMBER`).
    pub mode: u16,
    pub owner: Option<u8>,
    /// A `CAST` that pays its one kicker (`canon::FLAG_KICKED`).
    pub kicked: bool,
}

impl OptRec {
    pub fn new(kind: u8) -> Self {
        OptRec { kind, ..OptRec::default() }
    }

    fn x(&self) -> u16 {
        if matches!(self.kind, act::MODE | act::NUMBER) { self.mode } else { self.ability }
    }

    /// The canonical action code.
    pub fn encode(&self) -> u64 {
        let kicked = if self.kicked { FLAG_KICKED } else { 0 };
        pack(self.kind, self.source, self.target, self.x(), owner_flag(self.owner) | kicked)
    }

    /// The record of a canonical action code.
    pub fn decode(code: u64) -> Self {
        let u = unpack(code);
        let counted = matches!(u.act, act::MODE | act::NUMBER);
        OptRec {
            kind: u.act,
            source: u.a,
            target: u.b,
            ability: if counted { 0 } else { u.x },
            mode: if counted { u.x } else { 0 },
            owner: flag_owner(u.flags),
            kicked: u.flags & FLAG_KICKED != 0,
        }
    }
}

/// Sorted canonical options and, for each, the index of the record it came from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Canonical {
    pub codes: Vec<u64>,
    pub origin: Vec<usize>,
}

/// Sorts records into canonical options (ascending code, ties in listed order).
pub fn canonicalize(recs: &[OptRec]) -> Canonical {
    let mut v: Vec<(u64, usize)> = recs.iter().enumerate().map(|(i, r)| (r.encode(), i)).collect();
    v.sort_unstable();
    Canonical { codes: v.iter().map(|p| p.0).collect(), origin: v.iter().map(|p| p.1).collect() }
}

/// The records of sorted canonical options, back from codes.
pub fn records_of(codes: &[u64]) -> Vec<OptRec> {
    codes.iter().map(|&c| OptRec::decode(c)).collect()
}

/// The `purpose` word of a decision: the asking act, its source ref and its owner flag.
///
/// Grain rule 10: a decision asked while a cast or activation is in progress is
/// `pack(CAST or ACTIVATE, the object's ref, 0, 0, owner_flag)`, a trigger-placement decision is
/// `pack(ORDER, the trigger's source ref, 0, 0, owner_flag)`, and every other decision is `0` (priority,
/// combat declarations, and choices made while a spell or ability resolves).
pub fn purpose_of(asking: u8, source: u16, owner: Option<u8>) -> u64 {
    match asking {
        act::CAST | act::ACTIVATE | act::ORDER => pack(asking, source, 0, 0, owner_flag(owner)),
        _ => 0,
    }
}

/// The `purpose` word of a decision with no owner flag.
pub fn purpose(asking: u8, source: u16) -> u64 {
    purpose_of(asking, source, None)
}

/// Whether a decision with `n` options is answered without being posed (decision elision).
pub fn elides(n: usize) -> bool {
    n == 1
}

/// The most declarations of attackers one turn may see taken back (CR 508.1, 733: a cost to attack left unpaid) before the
/// driver ends the game as excluded. gaussian poses only the attacks it can pay for, so a take-back already parts from it;
/// left unbounded, each retry re-runs the step with every earlier one and the game's memory grows without end.
pub const MAX_ATTACK_TAKE_BACKS: u32 = 3;

/// The declarations of attackers taken back this turn (`MAX_ATTACK_TAKE_BACKS`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TakeBacks {
    turn: u32,
    n: u32,
}

impl TakeBacks {
    /// Notes one declaration of attackers asked on `turn`, `taken_back` when it is asked again after one was taken back;
    /// true once the turn has seen more than `MAX_ATTACK_TAKE_BACKS`.
    pub fn over(&mut self, turn: u32, taken_back: bool) -> bool {
        if turn != self.turn {
            *self = TakeBacks { turn, n: 0 };
        }
        self.n += u32::from(taken_back);
        self.n > MAX_ATTACK_TAKE_BACKS
    }
}
/// The most decisions one turn may ask before the driver ends the game as excluded. No rule ends such a turn: this only
/// stops a policy that repeats a free action (a `{0}` ability activated at every priority) without end, while each answer
/// costs the engine more than the last. The longest turn seen to end recorded 13,829.
pub const MAX_TURN_DECISIONS: u32 = 20_000;

/// The decisions asked this turn (`MAX_TURN_DECISIONS`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TurnDecisions {
    turn: u32,
    n: u32,
}

impl TurnDecisions {
    /// Notes one decision asked on `turn`; true once the turn has asked more than `MAX_TURN_DECISIONS`.
    pub fn over(&mut self, turn: u32) -> bool {
        if turn != self.turn {
            *self = TurnDecisions { turn, n: 0 };
        }
        self.n += 1;
        self.n > MAX_TURN_DECISIONS
    }
}


/// Attack declaration of one creature: an `ATTACK` per defender (ascending as listed), then `NO_ATTACK`.
///
/// An `ATTACK` carries the defender's owner flag (in `b`); `NO_ATTACK` carries none, so its flags word is
/// `0` (`parity/golden/policy.tsv`). `_owner` is the attacking creature's owner, which the contract packs
/// nowhere in a declaration.
pub fn attack_recs(creature: u16, _owner: Option<u8>, defenders: &[(u16, Option<u8>)]) -> Vec<OptRec> {
    let mut v: Vec<OptRec> = defenders
        .iter()
        .map(|&(d, o)| OptRec { kind: act::ATTACK, source: creature, target: d, owner: o, ..OptRec::default() })
        .collect();
    v.push(OptRec { kind: act::NO_ATTACK, source: creature, ..OptRec::default() });
    v
}

/// The block declaration's pick list for one blocker (grain rule 4): a `BLOCK` per attacker it may block, then
/// `DONE` while the declaration may close. `NO_BLOCK` is retired: no block decision lists it (#3167).
pub fn block_recs(blocker: u16, owner: Option<u8>, attackers: &[(u16, Option<u8>)]) -> Vec<OptRec> {
    let mut v: Vec<OptRec> = attackers
        .iter()
        .map(|&(a, _)| OptRec { kind: act::BLOCK, source: blocker, target: a, owner, ..OptRec::default() })
        .collect();
    v.push(OptRec::new(act::DONE));
    v
}

/// How many of `n` looked-at cards an `ARRANGE` may send away (to the bottom or the graveyard), from the
/// bounds the engine gives each end: `(top_min, top_max)` for the library top and `(away_min, away_max)` for
/// the other end, either max `u32::MAX` for "the rest". `None` when no split satisfies both.
pub fn away_bounds(n: usize, top: (u32, u32), away: (u32, u32)) -> Option<(usize, usize)> {
    let cap = |v: u32| (v as usize).min(n);
    let lo = (away.0 as usize).max(n - cap(top.1));
    let hi = cap(away.1).min(n.checked_sub(top.0 as usize)?);
    (lo <= hi).then_some((lo, hi))
}

/// Which destinations the card with `rest` cards still to ask after it may take, when `away` cards already
/// leave and `lo..=hi` of them must leave in all: `(top, leave)`. A destination the bounds force is the only
/// one true, and is then elided (grain rule 3; gaussian's `canon_arrange.rs` asks the same).
pub fn arrange_destinations(away: usize, rest: usize, lo: usize, hi: usize) -> (bool, bool) {
    (away + rest >= lo, away < hi)
}

/// The canonical `ACTIVATE` ordinal of the ability at printed `index`: the number of activated, non-mana
/// abilities printed before it. `kinds` is one entry per printed ability, `true` for one the contract lists
/// as an option. `None` when the ability at `index` is not one (a static, triggered or mana ability), or
/// when `index` is past the end: the engine's index counts every ability, the contract only these.
pub fn ability_ordinal(kinds: &[bool], index: usize) -> Option<u16> {
    if !*kinds.get(index)? {
        return None;
    }
    u16::try_from(kinds[..index].iter().filter(|&&k| k).count()).ok()
}

/// Creatures in the order they are asked: ascending ref (`(ref, index into the caller's list)`).
pub fn creature_order(refs: &[u16]) -> Vec<(u16, usize)> {
    let mut v: Vec<(u16, usize)> = refs.iter().copied().zip(0..).collect();
    v.sort_unstable();
    v
}

// ---------------------------------------------------------------------------------------------
// The canonical payment rule.

/// `produces` bit of a color, in `W, U, B, R, G` order.
pub const fn color_bit(color: usize) -> u8 {
    1 << color
}
/// `produces` bit of colorless mana.
pub const COLORLESS: u8 = 1 << 5;
/// `produces` bit of a non-mana `{1}`-only source (improvise, delve, colorless convoke; CR 702.51a, 702.66a, 702.126a).
pub const GENERIC_ONLY: u8 = 1 << 6;
/// Beside the kinds in `produces`: mana that only activates abilities, where a spell is paid. It pays the mana cost of a
/// mana ability ([`costed_plan`]) and nothing else (CR 106.6, 605.1a).
pub const FOR_COSTS: u8 = 1 << 7;
/// Ref a mana pool entry is paid from: ahead of every source (it is already made).
pub const POOL_REF: u16 = 0;

/// A source of mana, as a plain record: its ref, what one tap can make (one mana per tap), whether an option
/// names it, and whether it is currently a creature.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PaySource {
    pub source: u16,
    /// Bits for the five colors, plus `COLORLESS` when a tap makes `{C}`.
    pub produces: u8,
    /// Whether a listed action option names this source (an `AssignMana` option, or a mana ability's
    /// activation), so the step is paid through that option. False for a bare pool entry, which only stands
    /// in for the affordability test: there is no action to take for it.
    pub opt: bool,
    /// Whether the source is currently a creature (`canon.rs`, grain rule 2a).
    pub creature: bool,
}

/// Lets every source pay as though its mana were of another kind (CR 609.4b): `Some(true)` any type (a source
/// pays every symbol, `{C}` included), `Some(false)` any colour (a source pays every colour, and keeps its
/// `{C}`); a source that makes nothing stays so.
pub fn widen(sources: &mut [PaySource], any: Option<bool>) {
    let Some(any_type) = any else { return };
    for s in sources.iter_mut().filter(|s| (s.produces & ALL_MANA) != 0) {
        s.produces |= if any_type { ALL_MANA } else { 0b1_1111 };
    }
}

/// What a counted yield ("Add {G} for each Elf on the battlefield", CR 106.1) counts, read off the words after
/// "for each": the noun, and whether only the permanents the seat controls count (" you control") or those of
/// every player (" on the battlefield"). `None` for any other wording or a noun of more than one word.
pub fn counted_noun(rest: &str) -> Option<(&str, bool)> {
    let (noun, mine) = match (rest.split_once(" you control"), rest.split_once(" on the battlefield")) {
        (Some((n, _)), _) => (n, true),
        (None, Some((n, _))) => (n, false),
        _ => return None,
    };
    // "Each creature you control with defender" counts some of them only.
    let whole = !rest.contains(" you control with");
    (whole && !noun.is_empty() && !noun.contains(' ')).then_some((noun, mine))
}

/// The mana the one "Add" of a card's text prints, a colour bit per unit: `{T}, Exile a card from your graveyard: Add
/// {R}.` makes one red. `None` for no such line, two of them, a choice, or an amount that is not printed.
pub fn printed_yield(text: &str) -> Option<Vec<u8>> {
    let mut lines = text.lines().filter(|l| l.contains(": Add "));
    let (line, None) = (lines.next()?, lines.next()) else { return None };
    let (units, rest) = symbol_units(line.split_once(": Add ")?.1)?;
    (!units.is_empty() && rest.starts_with('.') && !line.contains(" instead")).then_some(units)
}

/// The units of a yield whose colours are picked one by one as the mana is added (CR 106.1b, 605.3b), each as the colour
/// bits it may take: "Add {W}{W}, {W}{U}, or {U}{U}" and "Add five mana in any combination of colors" (or of `{R}` and/or
/// `{G}`). `None` for any other text of an ability.
pub fn combined_yield(text: &str) -> Option<Vec<u8>> {
    let adds = text.split_once(": Add ")?.1;
    if let Some((n, of)) = adds.split_once(" mana in any combination of ") {
        const WORDS: [&str; 4] = ["two", "three", "four", "five"];
        let n = WORDS.iter().position(|w| *w == n).map(|i| i + 2).or_else(|| n.parse().ok())?;
        let of = of.split('.').next()?;
        let named = of.split(", ").flat_map(|s| s.split(" and/or ")).try_fold(0, |m, s| Some(m | symbol_units(s.trim_start_matches("and/or ")).filter(|u| u.1.is_empty())?.0.first()?));
        return Some(vec![if of == "colors" { 0b1_1111 } else { named? }; n]);
    }
    let (aa, rest) = symbol_units(adds)?;
    let (ab, rest) = symbol_units(rest.strip_prefix(", ")?)?;
    let (bb, rest) = symbol_units(rest.strip_prefix(", or ")?)?;
    let (&[a, a2], &[b, b2]) = (aa.as_slice(), bb.as_slice()) else { return None };
    (a == a2 && b == b2 && ab == [a, b] && rest.trim_end_matches('.').is_empty()).then(|| vec![a | b; 2])
}

/// The budget and the weight of each mode of a spell whose modes cost pawprints and may be chosen again ("Choose up to
/// five {P} worth of modes. You may choose the same mode more than once.", CR 700.2d, 700.2i, 107.18), in printed order.
/// `None` for any other text.
pub fn pawprint_modes(text: &str) -> Option<(u32, Vec<u32>)> {
    const WORDS: [&str; 6] = ["one", "two", "three", "four", "five", "six"];
    let lo = text.to_ascii_lowercase();
    let rest = lo.split_once("choose up to ")?.1;
    let (n, rest) = rest.split_once(" {p} worth of modes")?;
    if !rest.contains("same mode more than once") {
        return None;
    }
    let budget = WORDS.iter().position(|w| *w == n).map(|i| i as u32 + 1).or_else(|| n.parse().ok())?;
    let weights: Vec<u32> = text
        .lines()
        .map(|l| l.trim_start_matches(['\u{2022}', ' ']))
        .filter(|l| l.starts_with("{P}"))
        .map(|l| l.split('\u{2014}').next().unwrap_or("").matches("{P}").count() as u32)
        .collect();
    (!weights.is_empty()).then_some((budget, weights))
}

/// Which of `choices` colour bits each of `n` units of one activation takes: the first spread, most of the first colour
/// first (gaussian's order: "{W}{W}, {W}{U}, or {U}{U}"), that with `pool` and what is to come (`later`) pays `plan`, else
/// the first of all. Indices into `choices`.
pub fn spread_units(choices: &[u8], n: usize, pool: &[u32; 6], later: &[PaySource], plan: Plan) -> Vec<usize> {
    let mut at = vec![0; n];
    loop {
        let mut srcs = floating((0..6).flat_map(|i| std::iter::repeat_n(1u8 << i, pool[i] as usize)));
        srcs.extend(floating(at.iter().map(|&i| choices[i])));
        srcs.extend(later);
        if plan(&srcs).is_some() {
            return at;
        }
        let Some(i) = at.iter().rposition(|&c| c + 1 < choices.len()) else { return vec![0; n] };
        let next = at[i] + 1;
        at[i..].fill(next);
    }
}

/// The mana symbols (`{G}`, `{C}`) a text starts with, a colour bit each, and what follows them. `None` for a symbol that
/// names no one colour or `{C}`.
fn symbol_units(mut rest: &str) -> Option<(Vec<u8>, &str)> {
    let mut units = Vec::new();
    while let Some((sym, more)) = rest.strip_prefix('{').and_then(|r| r.split_once('}')) {
        units.push(match sym {
            "W" => color_bit(0),
            "U" => color_bit(1),
            "B" => color_bit(2),
            "R" => color_bit(3),
            "G" => color_bit(4),
            "C" => COLORLESS,
            _ => return None,
        });
        rest = more;
    }
    Some((units, rest))
}

/// A permanent's "Whenever you sacrifice ..., add {X}." lines (CR 605.1b, 605.4a): the noun of what it hears (`artifact`,
/// `creature`, `land`, `permanent`), whether that is "another" one, and the mana it adds, a colour bit per unit. A line
/// that adds anything but fixed symbols, or adds them only by a choice or under a condition, is none.
pub fn sacrifice_adds(text: &str) -> Vec<(&str, bool, Vec<u8>)> {
    text.lines()
        .filter_map(|l| {
            let (_, rest) = l.split_once("henever you sacrifice ")?;
            // "..., put a counter on this creature and add {R}." adds it as surely; a choice or a condition may not.
            let (what, does) = rest.split_once(", ")?;
            let add = does.strip_prefix("add ").or_else(|| does.split_once(" and add ").map(|(_, a)| a))?;
            if [" if ", " may ", " unless ", "instead"].iter().any(|w| does.contains(w)) {
                return None;
            }
            let (another, noun) = match what.strip_prefix("another ") {
                Some(n) => (true, n),
                None => (false, what.strip_prefix("an ").or_else(|| what.strip_prefix("a "))?),
            };
            let (units, rest) = symbol_units(add)?;
            (!units.is_empty() && rest == "." && !noun.contains(' ')).then_some((noun, another, units))
        })
        .collect()
}

/// The units of a yield of two or more kinds of mana, a colour bit each, for `times` activations: `adds` is the amount of
/// each kind (W U B R G, colourless). `None` for one kind: its units are all alike.
pub fn stated_units(adds: &[u32], times: u32) -> Option<Vec<u8>> {
    let one: Vec<u8> = adds.iter().enumerate().flat_map(|(i, &n)| std::iter::repeat_n(if i < 5 { color_bit(i) } else { COLORLESS }, n as usize)).collect();
    (adds.iter().filter(|&&n| n > 0).count() > 1).then(|| one.repeat(times as usize))
}

/// Whether a mana ability of the text is paid with counters of its own source (CR 118.3).
pub fn pays_with_counters(text: &str) -> bool {
    text.lines().filter_map(|l| l.split_once(": Add ")).any(|(cost, _)| {
        let cost = cost.to_ascii_lowercase();
        cost.contains("remove ") && cost.contains(" counter")
    })
}

/// Whether a text adds mana when a permanent is tapped for mana (CR 605.1b, 106.12a):
/// `"Whenever you tap ... for ..., add ..."`, `"Whenever a player taps ... for ..., ... add ..."`,
/// or `"Whenever ... is tapped for mana, ... add ..."`. When `own` is false (an opponent's
/// permanent), only triggers that can add mana to another player match.
pub fn taps_add_more_for(text: &str, own: bool) -> bool {
    text.lines().any(|l| {
        let Some((_, rest)) = l.split_once("henever ") else { return false };
        let Some((cond, effect)) = rest.split_once(", ") else { return false };
        let adds = effect.starts_with("add ") || effect.contains(" add ") || effect.contains(" adds ");
        if !adds {
            return false;
        }
        if let Some(after) = cond.strip_prefix("you tap ") {
            own && after.contains(" for ")
        } else if let Some(after) = cond.strip_prefix("a player taps ") {
            after.contains(" for ")
        } else {
            cond.contains(" is tapped for mana")
        }
    })
}

/// Whether a text adds mana whenever a permanent is tapped for mana (CR 605.1b, 106.12a).
pub fn taps_add_more(text: &str) -> bool {
    taps_add_more_for(text, true)
}

/// Combines per-colour-choice yields probed for one mana ability (CR 605.4a): units present in every
/// choice's yield (e.g. a fixed `{G}` or any-colour bonus from an Aura on a dual land) keep their
/// bitmask, while the remaining units are ORed across choices.
pub fn combine_color_yields(each: &[Vec<u8>]) -> Option<Vec<u8>> {
    let first = each.first()?;
    let n = first.len();
    if n == 0 || !each.iter().all(|u| u.len() == n) {
        return None;
    }
    let mut rem: Vec<Vec<u8>> = each.to_vec();
    let mut fixed = Vec::new();
    for &u in first {
        if rem[1..].iter().all(|v| v.contains(&u)) {
            for v in &mut rem {
                if let Some(pos) = v.iter().position(|&x| x == u) {
                    v.remove(pos);
                }
            }
            fixed.push(u);
        }
    }
    let any = rem.iter().flatten().fold(0u8, |m, &b| m | b);
    let mut out = vec![any; rem[0].len()];
    out.extend(fixed);
    Some(out)
}

/// Whether a text says "you may X. If you do, A. Otherwise, B" in one paragraph: declining has a consequence, so the
/// question is `PAY` / `DECLINE` and not `YES` / `NO` (CR 118.12).
pub fn declining_does_something(text: &str) -> bool {
    text.lines().any(|l| {
        let l = l.to_ascii_lowercase();
        l.split_once("you may ").and_then(|(_, rest)| rest.split_once(". if you do, ")).is_some_and(|(_, rest)| rest.contains(". otherwise, "))
    })
}

/// A card an activation or cast additional cost takes from its controller's hand or graveyard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CostCard {
    Hand,
    HandCreature,
    Graveyard,
    GraveyardCreature,
    GraveyardInstantOrSorcery,
}

/// The cards the cost of the `ordinal`-th activated ability a text prints takes, mana abilities not counted: of which kind,
/// how many, and whether the ability's own card is none of them ("exile another creature card from your graveyard").
/// `None` for a cost that takes none, or a text with fewer abilities written out ("{cost}: effect").
pub fn cost_cards(text: &str, ordinal: u16) -> Option<(CostCard, usize, bool)> {
    let cost = printed_cost(text, ordinal)?;
    let many = |verb: &str, noun: &str, from: &str| {
        let numbers = [("a", 1), ("an", 1), ("another", 1), ("two", 2), ("three", 3), ("four", 4), ("five", 5)];
        numbers.into_iter().find(|(w, n)| cost.contains(&format!("{verb} {w} {noun}card{}{from}", if *n > 1 { "s" } else { "" })))
    };
    let kinds = [
        ("discard", "creature ", "", CostCard::HandCreature),
        ("discard", "", "", CostCard::Hand),
        ("exile", "creature ", " from your graveyard", CostCard::GraveyardCreature),
        ("exile", "instant or sorcery ", " from your graveyard", CostCard::GraveyardInstantOrSorcery),
        ("exile", "", " from your graveyard", CostCard::Graveyard),
    ];
    kinds.into_iter().find_map(|(verb, noun, from, kind)| many(verb, noun, from).map(|(w, n)| (kind, n, w == "another")))
}

/// The hand cards a spell's mandatory additional cost takes ("As an additional cost to cast this spell, discard a
/// card.", CR 601.2a, 601.2b, 601.2h): always excludes the spell card itself (`another == true`), since casting moves
/// the spell to the stack before its costs are paid. `None` for an optional or "or" additional cost.
pub fn cast_cost_cards(text: &str) -> Option<(CostCard, usize, bool)> {
    let clause = text.lines().find_map(|l| {
        let lo = l.trim().to_ascii_lowercase();
        let rest = lo.strip_prefix("as an additional cost to cast this spell, ")?;
        let clause = rest.split('.').next()?;
        (!clause.contains(" or ") && !clause.contains("you may") && !clause.contains("unless")).then_some(clause.to_string())
    })?;
    let numbers = [("a", 1), ("two", 2), ("three", 3), ("four", 4), ("five", 5)];
    let kinds = [("creature ", CostCard::HandCreature), ("", CostCard::Hand)];
    kinds.into_iter().find_map(|(noun, kind)| {
        numbers
            .into_iter()
            .find(|(w, n)| clause.contains(&format!("discard {w} {noun}card{}", if *n > 1 { "s" } else { "" })))
            .map(|(_, n)| (kind, n, true))
    })
}

/// The life the same cost takes, which a player with less cannot pay (CR 118.3b, 119.4).
pub fn cost_life(text: &str, ordinal: u16) -> Option<u32> {
    printed_cost(text, ordinal)?.split("pay ").skip(1).find_map(|t| t.split_once(" life")?.0.parse().ok())
}

/// Whether the text prints an ability whose cost taps other permanents.
pub fn taps_untapped(text: &str) -> bool {
    text.lines().filter_map(|l| l.split_once(": ")).any(|(cost, _)| !cost.contains(['"', '(']) && cost.to_ascii_lowercase().contains(" untapped "))
}

/// Whether `text`, of one ability, is a mana ability whose cost has a forage (CR 701.61a, 605.1a).
pub fn forages_for_mana(text: &str) -> bool {
    text.split_once(": ").is_some_and(|(cost, effect)| effect.starts_with("Add ") && cost.split(", ").any(|c| c.eq_ignore_ascii_case("forage")))
}

/// Whether a forage can be paid by a player with `foods` Foods free for it and `cards` cards in the graveyard: it
/// sacrifices one Food or exiles three cards (CR 701.61a).
pub fn can_forage(foods: usize, cards: usize) -> bool {
    foods > 0 || cards >= 3
}

/// Whether a split ability line is one [`printed_cost`] counts: a station line, or an activated non-mana ability.
fn is_printed(&(cost, effect): &(&str, &str)) -> bool {
    // A station line is an activated ability (CR 702.184a), its cost in its reminder text.
    cost.starts_with("Station (") || !effect.starts_with("Add ") && !cost.contains(['"', '('])
}

/// The "N" of the "N+ |" striation the `ordinal`-th activated ability `text` prints (counted as [`printed_cost`] does)
/// is under: the abilities after a "N+ |" line belong to it until the next one, and the permanent has them only with N
/// or more charge counters (CR 721.2a, 721.2b). `None` for one above any striation, the station line itself included
/// (CR 702.184a), or a text with fewer abilities.
pub fn station_threshold(text: &str, ordinal: u16) -> Option<u32> {
    let mut threshold = None;
    let mut seen = 0;
    for line in text.lines() {
        if let Some((n, _)) = line.split_once("+ |")
            && let Ok(n) = n.trim().parse::<u32>()
        {
            threshold = Some(n);
        }
        if line.split_once(": ").is_some_and(|p| is_printed(&p)) {
            if seen == ordinal {
                return threshold;
            }
            seen += 1;
        }
    }
    None
}

/// The cost of the `ordinal`-th activated ability `text` prints, as [`cost_cards`] counts them, in lower case.
fn printed_cost(text: &str, ordinal: u16) -> Option<String> {
    let printed = |p: &(&str, &str)| is_printed(p);
    let mut abilities = text.lines().filter_map(|l| l.split_once(": ")).filter(printed);
    Some(abilities.nth(usize::from(ordinal))?.0.to_ascii_lowercase())
}

/// Whether the text ties `X` to a target's mana value: "target spell with mana value X" does; "each permanent with mana
/// value X" and "mana value X or less" do not.
pub fn x_is_a_targets(text: &str) -> bool {
    text.split("target ").skip(1).any(|t| t.split(['.', '\n']).next().is_some_and(|c| c.contains("mana value X") && !c.contains("mana value X or")))
}

/// Filters candidate `X` values (`xs`, already bounded by mana payment) against the pending announcement's
/// `least..=most` bounds and a per-value `stands` predicate that probes whether partner B accepts `X` without
/// rolling back and with enough legal candidates for every required target step (CR 601.2b-c, 602.2b, 107.3).
/// Returns the standing values in order, or `None` when none stand.
pub fn standing_x_values(xs: &[u32], least: u32, most: u32, mut stands: impl FnMut(u32) -> bool) -> Option<Vec<u32>> {
    let kept: Vec<u32> = xs.iter().copied().filter(|&x| (least..=most).contains(&x) && stands(x)).collect();
    (!kept.is_empty()).then_some(kept)
}

/// The values of `X` a spell whose target is fixed by it ("Counter target spell with mana value X") can take: the
/// mana values of its candidate targets, each once, in order. `None` when its text does not tie `X` to a target's
/// mana value, or it has no candidate target, so no value is fixed (CR 601.2b, 601.2c).
pub fn fixed_x_values(text: &str, target_mana_values: &[u32]) -> Option<Vec<u32>> {
    if !x_is_a_targets(text) || target_mana_values.is_empty() {
        return None;
    }
    let mut out: Vec<u32> = Vec::new();
    for &v in target_mana_values {
        if !out.contains(&v) {
            out.push(v);
        }
    }
    Some(out)
}

/// What is owed: colored symbols in `W, U, B, R, G` order, then `{C}` symbols, then generic.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Owed {
    pub colored: [u8; 5],
    pub colorless: u8,
    pub generic: u32,
}

/// One step of the rule.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pick {
    /// Pay `sources[index]`; `Some(color)` toward a colored symbol, `None` toward `{C}` or generic.
    Source(usize, Option<usize>),
    /// Nothing is owed.
    Done,
    /// What is owed next has no unused source.
    Short,
}

const ALL_MANA: u8 = 0b0011_1111;
const ALL_PAY: u8 = ALL_MANA | GENERIC_ONLY;
const PLAN_BUDGET: u32 = 200_000;

struct PermCand {
    source: u16,
    creature: bool,
    produces: u8,
    entries: Vec<usize>,
}

fn owed_needs(owed: &Owed) -> ([u32; 6], u32) {
    let [w, u, b, r, g] = owed.colored.map(u32::from);
    let need = [w, u, b, r, g, u32::from(owed.colorless)];
    (need, need.iter().sum::<u32>() + owed.generic)
}

/// Exact feasibility test by Hall's theorem over the six specific mana types (`W, U, B, R, G, C`).
fn can_pay_masks(need: &[u32; 6], total_owed: u32, counts: &[u32; 64], total_sources: u32) -> bool {
    if total_sources < total_owed {
        return false;
    }
    let active = (0..6u8).fold(0u8, |a, t| if need[usize::from(t)] > 0 { a | (1 << t) } else { a });
    let mut sub = active;
    while sub > 0 {
        let req: u32 = (0..6).filter(|&t| sub & (1 << t) != 0).map(|t| need[t]).sum();
        let avail: u32 = counts.iter().enumerate().skip(1).filter(|&(m, _)| (m as u8) & sub != 0).map(|(_, &c)| c).sum();
        if avail < req {
            return false;
        }
        sub = (sub - 1) & active;
    }
    true
}

/// Partitions unused producing sources into pool entries (`(!opt, idx)`) and permanents grouped by ascending ref.
fn group_sources(sources: &[PaySource], used: &[bool]) -> (Vec<usize>, Vec<PermCand>) {
    let (mut pool, mut non_pool) = (Vec::new(), Vec::new());
    for (i, s) in sources.iter().enumerate() {
        if !used.get(i).copied().unwrap_or(false) && (s.produces & ALL_PAY) != 0 {
            if s.source == POOL_REF { pool.push(i); } else { non_pool.push(i); }
        }
    }
    pool.sort_by_key(|&i| (!sources[i].opt, i));
    non_pool.sort_by_key(|&i| (sources[i].source, !sources[i].opt, i));
    let mut perms: Vec<PermCand> = Vec::new();
    for i in non_pool {
        let (s, m) = (sources[i], sources[i].produces & ALL_PAY);
        if let Some(last) = perms.last_mut().filter(|p| p.source == s.source) {
            last.creature |= s.creature;
            last.produces |= m;
            last.entries.push(i);
        } else {
            perms.push(PermCand { source: s.source, creature: s.creature, produces: m, entries: vec![i] });
        }
    }
    (pool, perms)
}

fn can_pay(owed: &Owed, sources: &[PaySource]) -> bool {
    let (need, total_owed) = owed_needs(owed);
    if total_owed == 0 {
        return true;
    }
    let (pool, perms) = group_sources(sources, &[]);
    let mut counts = [0u32; 64];
    for &i in &pool { counts[usize::from(sources[i].produces & ALL_MANA)] += 1; }
    for p in &perms { counts[usize::from(p.produces & ALL_MANA)] += 1; }
    can_pay_masks(&need, total_owed, &counts, (pool.len() + perms.len()) as u32)
}

struct PaySearch<'a> {
    perms: &'a [PermCand],
    suf_cnt: Vec<[u32; 2]>,
    suf_ty: Vec<[[u32; 6]; 2]>,
    need: [u32; 6],
    total_owed: u32,
    counts: [u32; 64],
    cur_total: u32,
    cur_ty: [u32; 6],
    skipped: [bool; 128],
    picked: Vec<usize>,
    budget: u32,
}

impl<'a> PaySearch<'a> {
    fn dfs(&mut self, idx: usize, rem_nc: u32, rem_c: u32) -> bool {
        if rem_nc == 0 && rem_c == 0 {
            return can_pay_masks(&self.need, self.total_owed, &self.counts, self.cur_total);
        }
        if self.budget == 0 || idx >= self.perms.len() || rem_nc > self.suf_cnt[idx][0] || rem_c > self.suf_cnt[idx][1] {
            return false;
        }
        if (0..6).any(|t| self.need[t] > 0 && self.cur_ty[t] + rem_nc.min(self.suf_ty[idx][0][t]) + rem_c.min(self.suf_ty[idx][1][t]) < self.need[t]) {
            return false;
        }
        self.budget -= 1;
        let p = &self.perms[idx];
        let m = usize::from(p.produces & ALL_MANA);
        let cls = (usize::from(p.creature) << 6) | m;
        let want = if p.creature { rem_c > 0 } else { rem_nc > 0 };
        // Include first for strict ascending ref order; skip if an identical `(creature, produces)` was excluded.
        if want && !self.skipped[cls] {
            self.counts[m] += 1;
            self.cur_total += 1;
            for t in 0..6 { if p.produces & (1 << t) != 0 { self.cur_ty[t] += 1; } }
            self.picked.push(idx);
            if self.dfs(idx + 1, rem_nc - u32::from(!p.creature), rem_c - u32::from(p.creature)) {
                return true;
            }
            self.picked.pop();
            for t in 0..6 { if p.produces & (1 << t) != 0 { self.cur_ty[t] -= 1; } }
            self.cur_total -= 1;
            self.counts[m] -= 1;
        }
        let prev = self.skipped[cls];
        self.skipped[cls] = true;
        let found = self.dfs(idx + 1, rem_nc, rem_c);
        self.skipped[cls] = prev;
        found
    }
}

fn try_drop(need: &[u32; 6], total_owed: u32, counts: &mut [u32; 64], cur_total: &mut u32, mask: u8) -> bool {
    let m = usize::from(mask & ALL_MANA);
    counts[m] -= 1;
    *cur_total -= 1;
    if can_pay_masks(need, total_owed, counts, *cur_total) {
        return true;
    }
    counts[m] += 1;
    *cur_total += 1;
    false
}

fn fallback_set(need: &[u32; 6], total_owed: u32, pool_counts: &[u32; 64], pool_total: u32, perms: &[PermCand]) -> Vec<usize> {
    let mut counts = *pool_counts;
    for p in perms { counts[usize::from(p.produces & ALL_MANA)] += 1; }
    let (mut cur_total, mut keep) = (pool_total + perms.len() as u32, vec![true; perms.len()]);
    for drop_c in [true, false] {
        for i in (0..perms.len()).rev().filter(|&i| perms[i].creature == drop_c) {
            if try_drop(need, total_owed, &mut counts, &mut cur_total, perms[i].produces) {
                keep[i] = false;
            }
        }
    }
    (0..perms.len()).filter(|&i| keep[i]).collect()
}

fn augment(u: usize, masks: &[u8], slots: &[(Option<usize>, u8)], seen: &mut [bool], match_slot: &mut [Option<usize>]) -> bool {
    for free_only in [true, false] {
        for s in 0..slots.len() {
            if !seen[s] && (masks[u] & slots[s].1) != 0 && (!free_only || match_slot[s].is_none()) {
                seen[s] = true;
                if match_slot[s].is_none_or(|prev| augment(prev, masks, slots, seen, match_slot)) {
                    match_slot[s] = Some(u);
                    return true;
                }
            }
        }
    }
    false
}

/// Plans the full payment over unused `sources` by `canon.rs` grain rule 2: fewest creatures, fewest sources,
/// ascending refs; pool entries first (`opt: true` before `opt: false`), then chosen sources in ascending ref order.
fn plan_unused(owed: &Owed, sources: &[PaySource], used: &[bool]) -> Option<Vec<(usize, Option<usize>)>> {
    let (need, total_owed) = owed_needs(owed);
    if total_owed == 0 {
        return Some(Vec::new());
    }
    let (pool, perms) = group_sources(sources, used);
    let (mut pool_counts, mut pool_ty) = ([0u32; 64], [0u32; 6]);
    for &i in &pool {
        let m = sources[i].produces & ALL_MANA;
        pool_counts[usize::from(m)] += 1;
        for (t, pt) in pool_ty.iter_mut().enumerate() { if m & (1 << t) != 0 { *pt += 1; } }
    }
    let pool_total = pool.len() as u32;
    let mut all_counts = pool_counts;
    for p in &perms { all_counts[usize::from(p.produces & ALL_MANA)] += 1; }
    if !can_pay_masks(&need, total_owed, &all_counts, pool_total + perms.len() as u32) {
        return None;
    }

    let picked_perms = if can_pay_masks(&need, total_owed, &pool_counts, pool_total) {
        Vec::new()
    } else {
        let n = perms.len();
        let (mut suf_cnt, mut suf_ty) = (vec![[0u32; 2]; n + 1], vec![[[0u32; 6]; 2]; n + 1]);
        for i in (0..n).rev() {
            suf_cnt[i] = suf_cnt[i + 1];
            suf_ty[i] = suf_ty[i + 1];
            let k = usize::from(perms[i].creature);
            suf_cnt[i][k] += 1;
            for t in 0..6 { if perms[i].produces & (1 << t) != 0 { suf_ty[i][k][t] += 1; } }
        }
        let (min_k, max_k) = (total_owed.saturating_sub(pool_total).max(1), (n as u32).min(total_owed));
        let (max_nc, max_c) = (suf_cnt[0][0], suf_cnt[0][1].min(max_k));
        let mut s = PaySearch {
            perms: &perms, suf_cnt, suf_ty, need, total_owed, counts: pool_counts,
            cur_total: pool_total, cur_ty: pool_ty, skipped: [false; 128], picked: Vec::new(), budget: PLAN_BUDGET,
        };
        let mut found = None;
        'outer: for target_c in 0..=max_c {
            for target_k in target_c.max(min_k)..=max_k {
                let target_nc = target_k - target_c;
                if target_nc > max_nc { continue; }
                (s.counts, s.cur_total, s.cur_ty, s.skipped) = (pool_counts, pool_total, pool_ty, [false; 128]);
                s.picked.clear();
                if s.dfs(0, target_nc, target_c) { found = Some(std::mem::take(&mut s.picked)); break 'outer; }
                if s.budget == 0 { break 'outer; }
            }
        }
        found.unwrap_or_else(|| fallback_set(&need, total_owed, &pool_counts, pool_total, &perms))
    };

    // Keep highest-priority pool entries (`opt: true`, then lowest index) needed alongside `picked_perms`.
    let mut counts = pool_counts;
    for &pi in &picked_perms { counts[usize::from(perms[pi].produces & ALL_MANA)] += 1; }
    let (mut cur_total, mut keep_pool) = (pool_total + picked_perms.len() as u32, vec![true; pool.len()]);
    for j in (0..pool.len()).rev() {
        if try_drop(&need, total_owed, &mut counts, &mut cur_total, sources[pool[j]].produces) {
            keep_pool[j] = false;
        }
    }
    let chosen_pool: Vec<usize> = pool.into_iter().zip(keep_pool).filter(|&(_, k)| k).map(|(i, _)| i).collect();

    // Order chosen sources (pool first, then permanents in ascending ref order) and match each to a symbol.
    let mut masks: Vec<u8> = chosen_pool.iter().map(|&i| sources[i].produces & ALL_PAY).collect();
    masks.extend(picked_perms.iter().map(|&pi| perms[pi].produces));
    let mut slots: Vec<(Option<usize>, u8)> = Vec::with_capacity(total_owed as usize);
    for c in 0..5 { slots.extend(std::iter::repeat_n((Some(c), color_bit(c)), need[c] as usize)); }
    slots.extend(std::iter::repeat_n((None, COLORLESS), need[5] as usize));
    slots.extend(std::iter::repeat_n((None, ALL_PAY), owed.generic as usize));
    let mut match_slot: Vec<Option<usize>> = vec![None; slots.len()];
    for u in 0..masks.len() {
        let mut seen = vec![false; slots.len()];
        if !augment(u, &masks, &slots, &mut seen, &mut match_slot) { return None; }
    }
    let mut slot_of = vec![0usize; masks.len()];
    for (s, m) in match_slot.into_iter().enumerate() { if let Some(u) = m { slot_of[u] = s; } }
    let steps = slot_of.into_iter().enumerate().map(|(u, s)| {
        let (sym, req_mask) = slots[s];
        let orig = if u < chosen_pool.len() {
            chosen_pool[u]
        } else {
            let p = &perms[picked_perms[u - chosen_pool.len()]];
            p.entries.iter().copied().find(|&i| (sources[i].produces & req_mask) != 0).unwrap_or(p.entries[0])
        };
        (orig, sym)
    }).collect();
    Some(steps)
}

/// The rule's next step (`canon.rs`, grain rule 2): among all sets of unused sources that pay `owed` with the
/// pool, picks the set smallest by (a) fewest creature sources, (b) fewest sources, (c) ascending refs, and
/// returns the first step in ascending ref order (pool entries first, `opt: true` before `opt: false`).
pub fn next_payment(owed: &Owed, sources: &[PaySource], used: &[bool]) -> Pick {
    if owed.colored == [0; 5] && owed.colorless == 0 && owed.generic == 0 {
        return Pick::Done;
    }
    match plan_unused(owed, sources, used) {
        Some(steps) => steps.first().map_or(Pick::Done, |&(i, sym)| Pick::Source(i, sym)),
        None => Pick::Short,
    }
}

/// The whole payment of `owed` by `canon.rs` grain rule 2: `(source index, symbol paid)` with pool entries
/// first and chosen permanents in ascending ref order, or `None` when no set of unused sources pays `owed`.
/// A permanent (a non-pool ref) pays once, however many abilities it lists.
pub fn plan_payment(owed: &Owed, sources: &[PaySource]) -> Option<Vec<(usize, Option<usize>)>> {
    plan_unused(owed, sources, &[])
}

/// Where the payment of a cast stands in partner B. A convoke, improvise or delve cast is paid in two phases
/// (CR 601.2g before 601.2h, 702.51a, 702.66a, 702.126a): its tap and exile options are listed only once the mana
/// abilities are done, which confirming says or which follows when none is left.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PayPhase {
    /// `remaining` is net of the mana made so far: the pool does not count again.
    Net,
    /// Net too, with the creatures, artifacts or graveyard cards that may still pay not listed yet: they count
    /// in the plan, and confirming ends the phase.
    Mana,
    /// `remaining` is the cost less the taps and exiles made, the pool still whole: the pool counts.
    Tap,
}

impl PayPhase {
    /// `keyword`: the spell has convoke, improvise or delve; `lists_taps`: a tap or an exile is on offer, as it also is
    /// where another permanent gives the spell improvise; `mana_left`: a mana ability is; `confirm`: confirming is.
    pub fn of(keyword: bool, lists_taps: bool, mana_left: bool, confirm: bool) -> PayPhase {
        match ((keyword || lists_taps) && confirm, mana_left) {
            (false, _) => PayPhase::Net,
            (true, true) => PayPhase::Mana,
            (true, false) => PayPhase::Tap,
        }
    }

    /// Whether partner B's `remaining` is the whole cost so floating mana (both the pool row and restricted
    /// mana held in `Canon::held`) must be added back to the sources: true only in `PayPhase::Tap` (`Net` and
    /// `Mana` already deduct floating/made mana from `remaining`).
    pub fn counts_pool(self) -> bool {
        matches!(self, PayPhase::Tap)
    }
}

/// Whether a permanent's static text grants `(convoke, improvise, delve)` to a spell you cast with
/// `spell_types` (`canon::view_types` bitmask) and `spell_colors` (W U B R G bits `0..=4`; CR 702.51a,
/// 702.66a, 702.126a, 613.1f). Unrecognized qualifiers, conditions, zone limits, and activated abilities
/// stay false so nothing is over-granted.
pub fn granted_pay_with(text: &str, spell_types: u8, spell_colors: u8) -> (bool, bool, bool) {
    use crate::canon::view_types as v;
    let mut plain = String::with_capacity(text.len());
    let mut depth = 0u32;
    for ch in text.chars() {
        match ch {
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            _ if depth == 0 => plain.push(ch.to_ascii_lowercase()),
            _ => {}
        }
    }
    let word_matches = |w: &str| -> Option<bool> {
        Some(match w {
            "creature" => spell_types & v::CREATURE != 0,
            "noncreature" => spell_types & v::CREATURE == 0,
            "artifact" => spell_types & v::ARTIFACT != 0,
            "nonartifact" => spell_types & v::ARTIFACT == 0,
            "enchantment" => spell_types & v::ENCHANTMENT != 0,
            "nonenchantment" => spell_types & v::ENCHANTMENT == 0,
            "instant" => spell_types & v::INSTANT != 0,
            "sorcery" => spell_types & v::SORCERY != 0,
            "planeswalker" => spell_types & v::PLANESWALKER != 0,
            "battle" => spell_types & v::BATTLE != 0,
            "permanent" => spell_types & (v::CREATURE | v::ARTIFACT | v::ENCHANTMENT | v::PLANESWALKER | v::BATTLE | v::LAND) != 0,
            "nonpermanent" => spell_types & (v::INSTANT | v::SORCERY) != 0,
            "white" => spell_colors & color_bit(0) != 0,
            "blue" => spell_colors & color_bit(1) != 0,
            "black" => spell_colors & color_bit(2) != 0,
            "red" => spell_colors & color_bit(3) != 0,
            "green" => spell_colors & color_bit(4) != 0,
            "colorless" => (spell_colors & 0b1_1111) == 0,
            "multicolored" => (spell_colors & 0b1_1111).count_ones() >= 2,
            "monocolored" => (spell_colors & 0b1_1111).count_ones() == 1,
            _ => return None,
        })
    };
    let qualifier_matches = |qual: &str| -> bool {
        let qual = qual.trim();
        if qual.is_empty() {
            return true;
        }
        let mut any_match = false;
        let mut any_clause = false;
        for part in qual.split(',') {
            for sub in part.split(" and ").flat_map(|p| p.split(" or ")) {
                let sub = sub.trim();
                if sub.is_empty() {
                    continue;
                }
                any_clause = true;
                let mut clause_ok = true;
                for w in sub.split_whitespace() {
                    match word_matches(w) {
                        Some(m) => clause_ok &= m,
                        None => return false,
                    }
                }
                any_match |= clause_ok;
            }
        }
        any_clause && any_match
    };
    let (mut convoke, mut improvise, mut delve) = (false, false, false);
    for sentence in plain.split(['.', '\n']) {
        let s = sentence.trim();
        if s.contains(':') || s.contains("this turn") {
            continue;
        }
        let Some((before, after)) = s.split_once("spells you cast have ") else { continue };
        if !qualifier_matches(before) {
            continue;
        }
        for w in after.split(|c: char| !c.is_ascii_alphanumeric()) {
            match w {
                "convoke" => convoke = true,
                "improvise" => improvise = true,
                "delve" => delve = true,
                _ => {}
            }
        }
    }
    (convoke, improvise, delve)
}

/// How many units of one kind of mana the pool holds for a payment. Partner B's pool row (`shown`) leaves out mana with a
/// restriction (CR 106.6), which has a payment option of its own beside that of the mana shown: with two, `takes` counts them.
pub fn pool_units(shown: u32, options: usize, takes: impl FnOnce() -> u32) -> u32 {
    if shown > 0 && options > 1 { takes().max(shown) } else { shown }
}

/// Next step of a payment plan (`canon.rs`, grain rule 2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PayDecision {
    Act(usize, Option<usize>),
    Confirm,
    Short,
}

/// Picks the first actionable step of `plan_payment(owed, sources)` (`actionable[i] == true`); returns
/// `Confirm` when the plan needs none of them: the pool covers it, or only what the tap phase lists does.
/// `pains` is the life each source takes (empty for none): it decides which abilities of the chosen sources pay.
pub fn next_pay_decision(owed: &Owed, sources: &[PaySource], pains: &[u32], actionable: &[bool]) -> PayDecision {
    let Some(steps) = pay_steps(owed, sources, pains) else { return PayDecision::Short };
    match steps.into_iter().find(|&(i, _)| actionable.get(i).copied().unwrap_or(false)) {
        Some((i, sym)) => PayDecision::Act(i, sym),
        None => PayDecision::Confirm,
    }
}

/// Whether partner B's payment question `ask` is a "you may pay; if you do" (`YES` / `NO`) and not a payment whose
/// decline has a consequence (`PAY` / `DECLINE`, CR 118.12), as gaussian poses them: "pay {cost} to <effect>?" is the
/// first; a bare "pay {cost}?" (an upkeep cost, a ward), "pay {cost}, or ..." and "pay {cost} to avoid ..." are the
/// second. The cost is the placeholder or its own symbols.
pub fn pays_for_an_effect(ask: &str) -> bool {
    let Some((_, mut rest)) = ask.split_once("pay {") else { return false };
    while let Some((_, after)) = rest.split_once('}') {
        rest = after;
        match rest.strip_prefix('{') {
            Some(next) => rest = next,
            None => break,
        }
    }
    let rest = rest.trim();
    !(rest.is_empty() || rest == "?" || rest.starts_with("to avoid ") || ask.contains(", or "))
}

/// What partner B's own words say of declining a payment (CR 118.12, #6614): `Some(true)` where it has a consequence
/// (`UNLESS`: "If you don't, ...", "pay {cost} so that you don't ...", a ward's, also where the spell can't be countered,
/// CR 702.21a), `Some(false)` where paying only gains something
/// (`YES` / `NO`: "If you do, ...", "When you do, ..."), `None` where they do not say.
pub fn declining_costs(ask: &str, detail: &str) -> Option<bool> {
    if detail.starts_with("If you don't, ") || ask.contains(" so that you don't ") || ask.ends_with(" can't be countered") {
        return Some(true);
    }
    ["If you do, ", "When you do, "].iter().any(|w| detail.starts_with(w)).then_some(false)
}

/// Whether a card's text offers its one optional non-mana act — forage, collect evidence, or tapping untapped
/// permanents — as "you may [act]. If/When you do," (CR 608.2d, 603.12, 701.61a, 701.59a) with no "unless",
/// "if you don't", or "otherwise" (CR 118.12): gaussian poses that choice as `CHOOSE` `YES` / `NO`, not `UNLESS`
/// (`PAY` / `DECLINE`). Reminder text in parentheses is stripped so a keyword's reminder neither hides the ability
/// nor matches on its own.
pub fn may_then(text: &str) -> bool {
    if text.to_ascii_lowercase().contains(" unless ") {
        return false;
    }
    let mut stripped = String::with_capacity(text.len());
    let mut depth = 0u32;
    for ch in text.chars() {
        match ch {
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            _ if depth == 0 => stripped.push(ch.to_ascii_lowercase()),
            _ => {}
        }
    }
    if stripped.contains("if you don't") || stripped.contains("otherwise") || stripped.matches("you may ").count() != 1 {
        return false;
    }
    let Some((_, rest)) = stripped.split_once("you may ") else { return false };
    let Some((act, next)) = rest.split_once(". ") else { return false };
    let act = act.trim();
    let is_act = act == "forage"
        || act.starts_with("collect evidence ")
        || (act.starts_with("tap ") && act.contains(" untapped ") && !act.contains("pay ") && !act.contains('{'));
    is_act && (next.starts_with("when you do,") || next.starts_with("if you do,"))
}

/// Whether partner B's yes or no question is an endure (CR 701.63a): counters on the permanent or a Spirit token.
pub fn is_endure(verb: &str, ask: &str) -> bool {
    verb == "PutCounters" && ask.contains("instead of creating a Spirit token")
}

/// Whether a card's text offers another outcome under a condition ("If [condition], you may ... instead.", CR 608.2d):
/// gaussian asks `YES` (the other outcome) / `NO`, partner B which of the two. A replacement effect ("would", CR 614.1a)
/// is another question.
pub fn may_instead(text: &str) -> bool {
    text.split(['.', '\n']).any(|s| s.trim_start().starts_with("If ") && s.contains(", you may ") && s.ends_with(" instead") && !s.contains(" would "))
}

/// Endure's choice as gaussian asks it (CR 701.63a, #6990): `CHOOSE` `YES` (the counters) / `NO` (the token), purpose 0.
pub fn decide_endure(sess: &mut Session, seat: u8, at: &At) -> bool {
    sess.decide(seat, kind::CHOOSE, 0, &[OptRec::new(act::YES), OptRec::new(act::NO)], at).unwrap_or(0) == 0
}

/// The `X` of a payment asked as something resolves ("you may pay {X}. If you do, ...", CR 107.3, 118.12, 608.2d), as
/// gaussian asks it after the `YES`: `CHOOSE` over the `NUMBER`s 0 to the greatest that can be paid, purpose 0.
/// `payable` is asked of each number in turn, to the first no.
pub fn decide_payment_x(sess: &mut Session, seat: u8, payable: impl FnMut(&u32) -> bool, most: u32, at: &At) -> u32 {
    let recs: Vec<OptRec> = (0..=most).take_while(payable).map(|x| OptRec { mode: x as u16, ..OptRec::new(act::NUMBER) }).collect();
    sess.decide(seat, kind::CHOOSE, 0, &recs, at).map_or(0, |i| u32::from(recs[i].mode))
}

/// Whether a spell's required additional cost names an `X` ("pay X life", "sacrifice X creatures", "discard X cards",
/// "exile X cards", "tap X untapped ...", "pay {X}"; CR 601.2b, 107.3a, 118.3): the X is announced with the cast.
pub fn additional_cost_pays_x(text: &str) -> bool {
    let mut plain = String::with_capacity(text.len());
    let mut depth = 0u32;
    for ch in text.chars() {
        match ch {
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            _ if depth == 0 => plain.push(ch.to_ascii_lowercase()),
            _ => {}
        }
    }
    let needle = "as an additional cost to cast this spell, ";
    let mut rest = plain.as_str();
    while let Some((_, after)) = rest.split_once(needle) {
        let clause = after.split(['.', '\n']).next().unwrap_or("");
        if clause.split(|c: char| !c.is_ascii_alphanumeric()).any(|w| w == "x") {
            return true;
        }
        rest = after;
    }
    false
}

/// Index of the cheapest payable additional-cost alternative (`(non_mana_payable, total_mana)`; CR 601.2b, 601.2f,
/// 118.8), breaking ties by lowest index; `None` when no alternative's non-mana cost can be paid.
pub fn cheapest_payable_choice(choices: &[(bool, u32)]) -> Option<usize> {
    choices.iter().enumerate().filter(|(_, (ok, _))| *ok).min_by_key(|&(i, &(_, mana))| (mana, i)).map(|(i, _)| i)
}

/// Whether a card's required additional cost is mana or something else ("pay {4} or sacrifice a creature", in either
/// order; CR 601.2b, 118.8).
pub fn mana_or_another_cost(text: &str) -> bool {
    let lo = text.to_ascii_lowercase();
    let clause = lo.split_once("as an additional cost to cast this spell, ").map_or("", |(_, rest)| rest.split('.').next().unwrap_or(""));
    (clause.starts_with("pay {") && clause.contains(" or ")) || clause.contains(" or pay {")
}

/// Every step of the payment [`next_pay_decision`] takes the first of; `None` when nothing pays.
pub fn pay_steps(owed: &Owed, sources: &[PaySource], pains: &[u32]) -> Option<Vec<(usize, Option<usize>)>> {
    let steps = plan_payment(owed, sources)?;
    Some(if pains.iter().any(|&p| p > 0) { least_life(owed, sources, pains, steps) } else { steps })
}

/// Which `n` of `fits` (the refs of the objects that can pay a mana ability's cost) a payment gives up
/// (`canon.rs`, grain rule 2): one at a time the lowest ref that is not in `waits`, the sources still to be
/// activated, else the lowest. `None` when there are too few.
pub fn given_up(fits: &[u16], n: usize, waits: &[u16]) -> Option<Vec<usize>> {
    let mut order: Vec<usize> = (0..fits.len()).collect();
    order.sort_by_key(|&i| (waits.contains(&fits[i]), fits[i]));
    order.truncate(n);
    (order.len() == n).then_some(order)
}

/// `steps` with the same permanents, each tapped by the ability that makes the whole payment cost the least life,
/// then by the first printed, permanent by permanent in ref order (`canon.rs`, grain rule 2).
fn least_life(owed: &Owed, sources: &[PaySource], pains: &[u32], steps: Vec<(usize, Option<usize>)>) -> Vec<(usize, Option<usize>)> {
    let (pool, taps): (Vec<_>, Vec<_>) = steps.iter().copied().partition(|&(i, _)| sources[i].source == POOL_REF);
    let mut need = [0u32; 7];
    for c in 0..5 { need[c] = u32::from(owed.colored[c]); }
    (need[5], need[6]) = (u32::from(owed.colorless), owed.generic);
    for &(i, sym) in &pool {
        let slot = sym.unwrap_or(if need[5] > 0 && sources[i].produces & COLORLESS != 0 { 5 } else { 6 });
        need[slot] = need[slot].saturating_sub(1);
    }
    let mut refs: Vec<u16> = taps.iter().map(|&(i, _)| sources[i].source).collect();
    refs.sort_unstable();
    let mut search = LifeSearch { sources, pains, refs: &refs, best: None, budget: 20_000 };
    search.run(need, 0, &mut Vec::new());
    match search.best {
        Some((_, found)) => pool.into_iter().chain(found).collect(),
        None => steps,
    }
}

struct LifeSearch<'a> {
    sources: &'a [PaySource],
    pains: &'a [u32],
    refs: &'a [u16],
    best: Option<(u32, Vec<(usize, Option<usize>)>)>,
    budget: u32,
}

impl LifeSearch<'_> {
    /// Assigns permanent `taken.len()` and on; `need` is what is owed yet (`W, U, B, R, G, C`, generic).
    fn run(&mut self, need: [u32; 7], life: u32, taken: &mut Vec<(usize, Option<usize>)>) {
        if self.budget == 0 || self.best.as_ref().is_some_and(|b| life >= b.0) {
            return;
        }
        self.budget -= 1;
        let Some(&r) = self.refs.get(taken.len()) else {
            if need.iter().all(|&n| n == 0) { self.best = Some((life, taken.clone())); }
            return;
        };
        for (i, s) in self.sources.iter().enumerate().filter(|(_, s)| s.source == r) {
            for slot in (0..7).filter(|&t| need[t] > 0 && (t == 6 || s.produces & (1 << t) != 0)) {
                let mut left = need;
                left[slot] -= 1;
                taken.push((i, (slot < 5).then_some(slot)));
                self.run(left, life + self.pains.get(i).copied().unwrap_or(0), taken);
                taken.pop();
            }
        }
    }
}

/// One hybrid, monocolored hybrid or Phyrexian symbol (CR 107.4e, 107.4f) as gaussian's flex pip
/// (`gx_prog::spell::FlexPip`): its ways in gaussian's order, colors indexed `W, U, B, R, G`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Flex {
    /// `{a/b}`, `a` printed first: way 0 is `a`, way 1 is `b`.
    Hybrid(usize, usize),
    /// `{2/c}`: way 0 is `c`, way 1 two generic.
    Two(usize),
    /// `{c/P}`: way 0 is `c`, way 1 two life.
    Phyrexian(usize),
}

impl Flex {
    /// The hybrid of two colors in printed order: the color whose successor in `W, U, B, R, G` the other is,
    /// one or two steps on, comes first (`{W/U}`, `{W/B}`, `{G/U}`, `{R/W}`).
    pub fn hybrid(x: usize, y: usize) -> Flex {
        if (y + 5 - x) % 5 <= 2 { Flex::Hybrid(x, y) } else { Flex::Hybrid(y, x) }
    }

    /// Adds way `way` of the symbol to `owed` and `life`.
    fn apply(self, way: u8, owed: &mut Owed, life: &mut u32) {
        match (self, way) {
            (Flex::Hybrid(a, _) | Flex::Two(a) | Flex::Phyrexian(a), 0) => owed.colored[a] += 1,
            (Flex::Hybrid(_, b), _) => owed.colored[b] += 1,
            (Flex::Two(_), _) => owed.generic += 2,
            (Flex::Phyrexian(_), _) => *life += 2,
        }
    }
}

/// Whether some way of each of `rest` completes `owed` and `life` into a payment `sources` make and `have`
/// life covers.
fn completes(owed: Owed, life: u32, rest: &[Flex], sources: &[PaySource], have: i64) -> bool {
    match rest.split_first() {
        None => i64::from(life) <= have && can_pay(&owed, sources),
        Some((&f, more)) => (0..2).any(|w| {
            let (mut o, mut l) = (owed, life);
            f.apply(w, &mut o, &mut l);
            completes(o, l, more, sources, have)
        }),
    }
}

/// gaussian's split of a cost's flex symbols (`gx-core` `cast/flex.rs`): each symbol in order takes its first
/// way that some completion of the cast pays, a Phyrexian symbol's life way only while `have` covers the life
/// locked so far plus 2 (CR 118.3, 119.4). The owed mana and the life, or `None` when no split pays.
pub fn flex_split(base: &Owed, pips: &[Flex], sources: &[PaySource], have: i64) -> Option<(Owed, u32)> {
    flex_split_ways(base, pips, sources, have).map(|(o, l, _)| (o, l))
}

/// `flex_split` with the way each symbol took (0 its first way, 1 its second), in the order of `pips`.
pub fn flex_split_ways(base: &Owed, pips: &[Flex], sources: &[PaySource], have: i64) -> Option<(Owed, u32, Vec<u8>)> {
    let (mut owed, mut life) = (*base, 0u32);
    let mut ways = Vec::new();
    for (i, &f) in pips.iter().enumerate() {
        let way = (0..2).find(|&w| {
            let (mut o, mut l) = (owed, life);
            f.apply(w, &mut o, &mut l);
            completes(o, l, &pips[i + 1..], sources, have)
        })?;
        f.apply(way, &mut owed, &mut life);
        ways.push(way);
    }
    Some((owed, life, ways))
}

/// The first ref the units past the first of a multi-mana tap take (above every card and token ref): in a list of
/// sources such a unit follows the first unit of its permanent.
pub const EXTRA_REF: u16 = 0xE000;

/// The permanent each source is a unit of.
pub fn permanents(sources: &[PaySource]) -> Vec<u16> {
    let mut last = REF_NONE;
    sources.iter().map(|s| { if s.source < EXTRA_REF { last = s.source; } last }).collect()
}

/// Keep-mask over `sources` for a payment whose cost itself taps `tapped` (if any), given `taps_self[i]` for
/// whether `sources[i]` taps its own permanent (a `{T}` mana ability or a convoke/improvise tap; CR 602.2b, 601.2g-h):
/// drops any tapping source on `tapped` (and its `EXTRA_REF` units), while keeping mana abilities of `tapped` that do
/// not tap it (e.g. removing counters or sacrificing another permanent).
pub fn sources_without_own_tap(sources: &[PaySource], taps_self: &[bool], tapped: Option<u16>) -> Vec<bool> {
    let Some(own) = tapped else { return vec![true; sources.len()] };
    let perms = permanents(sources);
    let mut drop_extra = false;
    sources
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let taps = taps_self.get(i).copied().unwrap_or(true);
            if s.source < EXTRA_REF {
                drop_extra = perms[i] == own && taps;
                !drop_extra
            } else {
                !(drop_extra || (perms[i] == own && taps))
            }
        })
        .collect()
}

/// Keep-mask over `sources` for a payment whose cost itself sacrifices `sacrificed` (if any), given `self_sac[i]` for
/// whether `sources[i]` comes from a mana ability that sacrifices its own permanent (CR 601.2g-h, 602.2b):
/// - drops any self-sacrificing source on `sacrificed` (and its `EXTRA_REF` units): a permanent cannot be sacrificed
///   both for mana and for the cost itself, while a non-sacrificing mana ability of that permanent stays (grain rule 2);
/// - keeps at most one self-sacrificing multi-mana chain per permanent (duplicate base entries collapse in `group_sources`).
pub fn sources_without_double_sacrifice(sources: &[PaySource], self_sac: &[bool], sacrificed: Option<u16>) -> Vec<bool> {
    let perms = permanents(sources);
    let mut seen_sac: Vec<u16> = Vec::new();
    let mut drop_extra = false;
    sources
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let sac = self_sac.get(i).copied().unwrap_or(false);
            if s.source < EXTRA_REF {
                if sac && sacrificed.is_some_and(|r| perms[i] == r) {
                    drop_extra = true;
                    return false;
                }
                drop_extra = sac && seen_sac.contains(&perms[i]);
                if sac && !drop_extra {
                    seen_sac.push(perms[i]);
                }
                true
            } else {
                !(drop_extra || (sac && sacrificed.is_some_and(|r| perms[i] == r)))
            }
        })
        .collect()
}

/// A mana ability that costs mana (CR 605.1a: `{1}, {T}: Add {R}{W}`): what it costs, and what each mana it makes
/// can pay.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CostedSource {
    pub source: u16,
    pub creature: bool,
    pub cost: Owed,
    pub yields: Vec<u8>,
    /// Whether it taps or sacrifices its permanent, which then makes no other mana.
    pub taps: bool,
    /// How often it can be activated in one payment.
    pub cap: u8,
}

/// One activation of a payment: the source, the symbol its mana is meant for, and whether it is by an ability that
/// costs mana (a land may have a plain one too, and taps once).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct ManaTap {
    pub source: u16,
    pub sym: Option<usize>,
    pub costed: bool,
}

/// One ability of the source of a planned tap ([`way_to_tap`]).
#[derive(Clone, Copy, Debug)]
pub struct TapWay {
    /// It sacrifices a permanent, and the plan needs no source that does.
    pub sacrifices: bool,
    /// Its mana may pay for this, or a costed source's own cost (CR 106.6): the plan counts no other.
    pub pays: bool,
    /// It makes the symbol the tap is for.
    pub makes: bool,
    pub adds: usize,
}

/// Which of the abilities `ways` a planned tap activates: one that sacrifices nothing, whose mana pays, that makes the
/// symbol, that adds the most (the plan counts on all its units), the first.
pub fn way_to_tap(ways: &[TapWay]) -> Option<usize> {
    (0..ways.len()).min_by_key(|&i| (ways[i].sacrifices, !ways[i].pays, !ways[i].makes, std::cmp::Reverse(ways[i].adds)))
}

/// The most costed activations of one payment (gaussian's bound), and the states a search visits.
const MAX_COSTED: usize = 4;
const COSTED_BUDGET: u32 = 2000;

/// Floating mana as sources of a plan.
pub fn floating(units: impl IntoIterator<Item = u8>) -> Vec<PaySource> {
    units.into_iter().map(|u| PaySource { source: POOL_REF, produces: u & !FOR_COSTS, opt: false, creature: false }).collect()
}

/// Whether `base` and `flex` have a payable plan from `sources`, with `filters` where those alone do not pay, and
/// `have` life (for Phyrexian symbols, CR 107.4f). A [`FOR_COSTS`] source pays only for a filter.
pub fn has_payable_plan(base: &Owed, flex: &[Flex], sources: &[PaySource], filters: &[CostedSource], have: i64) -> bool {
    let plan = |s: &[PaySource]| {
        if flex.is_empty() { plan_payment(base, s) } else { flex_split(base, flex, s, have).and_then(|r| plan_payment(&r.0, s)) }
    };
    let own: Vec<PaySource> = sources.iter().filter(|s| s.produces & FOR_COSTS == 0).copied().collect();
    plan(&own).is_some() || costed_plan(filters, sources, &plan).is_some()
}

/// What one source's activation cost taps or sacrifices, for enforcing grain rule 2 ("a permanent is tapped or
/// sacrificed at most once"; CR 118.3, 601.2g-h, 602.2b, 701.21a).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TapCost {
    pub perm: u16,
    pub taps_self: bool,
    pub group: usize,
    /// `(refs, count, each)`: eligible permanents the cost may tap or sacrifice (ascending), how many one
    /// activation uses, and how many units in `sources` one activation yields.
    pub others: Option<(Vec<u16>, usize, usize)>,
}

/// Permanents reserved by the cost being paid itself for sacrifice (CR 601.2g-h, 602.2b, 701.21a):
/// `self_ref` when the cost sacrifices its own permanent; `others` for each `(candidates, count)` sacrifice
/// of other permanents required by the cost.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SacReserve {
    pub self_ref: Option<u16>,
    pub others: Vec<(Vec<u16>, usize)>,
}

const TAP_ONCE_TRIES: u32 = 256;

/// Finds a payment plan over `sources` that taps each permanent at most once (grain rule 2; CR 118.3,
/// 601.2g-h, 602.2b), returning steps indexed into `sources`. `taps` is parallel to `sources`.
pub fn tap_once_plan(sources: &[PaySource], taps: &[TapCost], plan: Plan) -> Option<Vec<(usize, Option<usize>)>> {
    plan_with_resources(sources, taps, &[], &SacReserve::default(), plan)
}

/// Finds a payment plan over `sources` that taps each permanent at most once (`taps`) and sacrifices each permanent
/// at most once across all mana sources (`sacs`) and the cost being paid (`sac_reserve`), returning steps indexed
/// into `sources` (CR 118.3, 601.2g-h, 602.2b, 701.21a).
pub fn plan_with_resources(
    sources: &[PaySource],
    taps: &[TapCost],
    sacs: &[TapCost],
    sac_reserve: &SacReserve,
    plan: Plan,
) -> Option<Vec<(usize, Option<usize>)>> {
    let need_tap = taps.iter().any(|t| t.others.is_some());
    let need_sac = sacs.iter().any(|s| s.others.is_some()) || sac_reserve.self_ref.is_some() || !sac_reserve.others.is_empty();
    if !need_tap && !need_sac {
        return plan(sources);
    }
    let mut active = vec![true; sources.len()];
    resource_once_search(sources, taps, sacs, sac_reserve, plan, &mut active, &mut { TAP_ONCE_TRIES })
}

fn resource_once_search(
    sources: &[PaySource],
    taps: &[TapCost],
    sacs: &[TapCost],
    sac_reserve: &SacReserve,
    plan: Plan,
    active: &mut [bool],
    tries: &mut u32,
) -> Option<Vec<(usize, Option<usize>)>> {
    let (sub, map): (Vec<PaySource>, Vec<usize>) = sources.iter().enumerate().filter(|&(i, _)| active[i]).map(|(i, &s)| (s, i)).unzip();
    let steps: Vec<(usize, Option<usize>)> = plan(&sub)?.into_iter().map(|(i, sym)| (map[i], sym)).collect();
    let mut drops = if taps.is_empty() { Vec::new() } else { resource_once_clash(sources.len(), taps, None, &[], active, &steps) };
    if drops.is_empty() && !sacs.is_empty() {
        drops = resource_once_clash(sources.len(), sacs, sac_reserve.self_ref, &sac_reserve.others, active, &steps);
    }
    if drops.is_empty() {
        return Some(steps);
    }
    for set in drops {
        if *tries == 0 {
            return None;
        }
        *tries -= 1;
        for &j in &set { active[j] = false; }
        let found = resource_once_search(sources, taps, sacs, sac_reserve, plan, active, tries);
        for &j in &set { active[j] = true; }
        if found.is_some() {
            return found;
        }
    }
    None
}

/// Exact bipartite matching: whether each slot in `demands` can take a distinct permanent not in `taken`.
fn can_assign_distinct(demands: &[&[u16]], taken: &[u16]) -> bool {
    let mut cands: Vec<u16> = Vec::new();
    for &refs in demands {
        for &r in refs {
            if !taken.contains(&r) && !cands.contains(&r) {
                cands.push(r);
            }
        }
    }
    if cands.len() < demands.len() {
        return false;
    }
    fn augment(d: usize, demands: &[&[u16]], cands: &[u16], owner: &mut [Option<usize>], seen: &mut [bool]) -> bool {
        for (ci, &r) in cands.iter().enumerate() {
            if !seen[ci] && demands[d].contains(&r) {
                seen[ci] = true;
                if owner[ci].is_none_or(|prev| augment(prev, demands, cands, owner, seen)) {
                    owner[ci] = Some(d);
                    return true;
                }
            }
        }
        false
    }
    let mut owner = vec![None; cands.len()];
    for d in 0..demands.len() {
        let mut seen = vec![false; cands.len()];
        if !augment(d, demands, &cands, &mut owner, &mut seen) {
            return false;
        }
    }
    true
}

/// Returns drop sets that resolve a single-resource clash (tap-twice or sacrifice-twice) in `steps`, or empty when
/// every permanent is used at most once across all chosen sources and `reserve_self` / `reserve_others`.
fn resource_once_clash(
    len: usize,
    res: &[TapCost],
    reserve_self: Option<u16>,
    reserve_others: &[(Vec<u16>, usize)],
    active: &[bool],
    steps: &[(usize, Option<usize>)],
) -> Vec<Vec<usize>> {
    let mut gone: Vec<u16> = reserve_self.into_iter().collect();
    let mut groups: Vec<(u16, usize, usize, usize)> = Vec::new();
    for &(i, _) in steps {
        let r = &res[i];
        if r.taps_self && r.perm != POOL_REF {
            if reserve_self == Some(r.perm) {
                let set: Vec<usize> = (0..len).filter(|&j| active[j] && res[j].perm == r.perm && res[j].taps_self).collect();
                if !set.is_empty() {
                    return vec![set];
                }
            }
            if !gone.contains(&r.perm) {
                gone.push(r.perm);
            }
        }
        if r.others.is_some() {
            match groups.iter_mut().find(|g| g.0 == r.perm && g.1 == r.group) {
                Some(g) => g.2 += 1,
                None => groups.push((r.perm, r.group, 1, i)),
            }
        }
    }
    groups.sort_unstable_by_key(|&(p, g, _, _)| (p, g));
    let mut demands: Vec<&[u16]> = Vec::new();
    for &(_, _, used, sample) in &groups {
        let Some((refs, count, each)) = &res[sample].others else { continue };
        let need = used.div_ceil((*each).max(1)) * (*count).max(1);
        for _ in 0..need {
            demands.push(refs.as_slice());
        }
    }
    for (refs, count) in reserve_others {
        for _ in 0..*count {
            demands.push(refs.as_slice());
        }
    }
    if demands.is_empty() || can_assign_distinct(&demands, &gone) {
        return Vec::new();
    }
    let mut wanted: Vec<u16> = Vec::new();
    for &refs in &demands {
        for &r in refs {
            if !wanted.contains(&r) {
                wanted.push(r);
            }
        }
    }
    let mut drops: Vec<Vec<usize>> = Vec::new();
    for &(perm, group, _, sample) in &groups {
        let avail: Vec<usize> = (0..len).filter(|&i| active[i] && res[i].perm == perm && res[i].group == group).collect();
        if let Some((_, _, each)) = &res[sample].others && !avail.is_empty() {
            let drop_n = ((avail.len() - 1) % (*each).max(1)) + 1;
            let set = avail[avail.len() - drop_n..].to_vec();
            if !drops.contains(&set) { drops.push(set); }
        }
    }
    for &(i, _) in steps {
        let r = &res[i];
        if r.taps_self && r.perm != POOL_REF && wanted.contains(&r.perm) {
            let set: Vec<usize> = (0..len).filter(|&j| active[j] && res[j].perm == r.perm && res[j].taps_self).collect();
            if !set.is_empty() && !drops.contains(&set) { drops.push(set); }
        }
    }
    drops
}

/// Keeps non-conflicting sources and caps overlapping tapper/sacrificer groups against their pools for `costed_plan`.
fn cap_resource_sources(sources: &[PaySource], taps: &[TapCost], sacs: &[TapCost], sac_reserve: &SacReserve) -> Vec<PaySource> {
    let cap_one = |res: &[TapCost], mut busy: Vec<u16>, reserve_others: &[(Vec<u16>, usize)]| -> Vec<bool> {
        let mut keep: Vec<bool> = res.iter().map(|t| t.others.is_none()).collect();
        for (refs, count) in reserve_others {
            let mut left = *count;
            for &r in refs {
                if left > 0 && !busy.contains(&r) {
                    busy.push(r);
                    left -= 1;
                }
            }
        }
        for (i, t) in res.iter().enumerate() {
            if t.taps_self && t.perm != POOL_REF && busy.contains(&t.perm) {
                keep[i] = false;
            }
        }
        let mut seen: Vec<(u16, usize)> = Vec::new();
        for t in res {
            let Some((refs, count, each)) = &t.others else { continue };
            let key = (t.perm, t.group);
            if seen.contains(&key) { continue; }
            seen.push(key);
            let idxs: Vec<usize> = (0..sources.len()).filter(|&j| res[j].perm == t.perm && res[j].group == t.group).collect();
            let (count, each) = ((*count).max(1), (*each).max(1));
            let free: Vec<u16> = refs.iter().copied().filter(|r| !busy.contains(r)).collect();
            let acts = (free.len() / count).min(idxs.len() / each);
            busy.extend(&free[..acts * count]);
            if acts > 0 && t.taps_self && !busy.contains(&t.perm) { busy.push(t.perm); }
            for &j in &idxs[..acts * each] { keep[j] = true; }
        }
        keep
    };
    let kt = if taps.is_empty() { vec![true; sources.len()] } else { cap_one(taps, Vec::new(), &[]) };
    let ks = if sacs.is_empty() { vec![true; sources.len()] } else { cap_one(sacs, sac_reserve.self_ref.into_iter().collect(), &sac_reserve.others) };
    sources.iter().enumerate().filter(|&(i, _)| kt[i] && ks[i]).map(|(_, &s)| s).collect()
}

/// Like [`has_payable_plan`], enforcing grain rule 2 ("a permanent is tapped once") against `taps`.
pub fn has_payable_plan_tapping(base: &Owed, flex: &[Flex], sources: &[PaySource], taps: &[TapCost], filters: &[CostedSource], have: i64) -> bool {
    has_payable_plan_with_resources(base, flex, sources, taps, &[], &SacReserve::default(), filters, have)
}

/// Like [`has_payable_plan`], enforcing both tap-once (`taps`) and sacrifice-once (`sacs`, `sac_reserve`) constraints.
pub fn has_payable_plan_with_resources(
    base: &Owed,
    flex: &[Flex],
    sources: &[PaySource],
    taps: &[TapCost],
    sacs: &[TapCost],
    sac_reserve: &SacReserve,
    filters: &[CostedSource],
    have: i64,
) -> bool {
    let need_tap = taps.iter().any(|t| t.others.is_some());
    let need_sac = sacs.iter().any(|s| s.others.is_some()) || sac_reserve.self_ref.is_some() || !sac_reserve.others.is_empty();
    if !need_tap && !need_sac {
        return has_payable_plan(base, flex, sources, filters, have);
    }
    let plan = |s: &[PaySource]| {
        if flex.is_empty() { plan_payment(base, s) } else { flex_split(base, flex, s, have).and_then(|r| plan_payment(&r.0, s)) }
    };
    let mut own_srcs = Vec::new();
    let mut own_taps = Vec::new();
    let mut own_sacs = Vec::new();
    for (i, &s) in sources.iter().enumerate() {
        if s.produces & FOR_COSTS == 0 {
            own_srcs.push(s);
            if let Some(t) = taps.get(i) { own_taps.push(t.clone()); }
            if let Some(sc) = sacs.get(i) { own_sacs.push(sc.clone()); }
        }
    }
    plan_with_resources(&own_srcs, &own_taps, &own_sacs, sac_reserve, &plan).is_some()
        || (!filters.is_empty() && costed_plan(filters, &cap_resource_sources(sources, taps, sacs, sac_reserve), &plan).is_some())
}

/// The sources that may pay an unless cost as something resolves (CR 118.12, 601.2h), as a mask over `sources`. What
/// the engine owes there is already net of the floating mana it will spend on the payment, so a bare pool entry (one no
/// option names) would count that mana twice: never a payer. A mana ability that costs mana (`costed`) pays only through
/// `costed_plan`, which pays its cost first, as in a cast's payment, never as a free tap; and mana that cannot pay a
/// cost that is no cast's and no activation's (`pays` false, CR 106.6) is none.
pub fn unless_payers(sources: &[PaySource], costed: &[bool], pays: &[bool]) -> Vec<bool> {
    sources.iter().zip(costed).zip(pays).map(|((s, &costed), &pays)| s.opt && !costed && pays).collect()
}

/// The steps of a payment, as `plan_payment` gives them, for what the caller owes.
pub type Plan<'a> = &'a dyn Fn(&[PaySource]) -> Option<Vec<(usize, Option<usize>)>>;

/// A payment in the making: the mana floating with the activation that made it, the permanents left, how often each
/// costed ability is left, and the activations so far.
#[derive(Clone)]
struct Paying {
    pool: Vec<(u8, usize)>,
    rest: Vec<(u16, PaySource)>,
    caps: Vec<u8>,
    taps: Vec<ManaTap>,
    creatures: usize,
    costed: usize,
}

impl Paying {
    /// Taps permanent `r` for all the units one of its abilities makes: the abilities it lists are alternatives, so
    /// unit `i` can be any they have for it.
    fn tap(&mut self, r: u16) {
        let at = self.taps.len();
        let (mut units, mut i) = (Vec::<u8>::new(), 0);
        for (_, s) in self.rest.iter().filter(|s| s.0 == r) {
            i = if s.source < EXTRA_REF { 0 } else { i + 1 };
            match units.get_mut(i) {
                Some(u) => *u |= s.produces,
                None => units.push(s.produces),
            }
        }
        self.pool.extend(units.into_iter().map(|u| (u, at)));
        self.creatures += usize::from(self.rest.iter().any(|s| s.0 == r && s.1.creature));
        self.rest.retain(|s| s.0 != r);
        self.taps.push(ManaTap { source: r, sym: None, costed: false });
    }

    /// The payments with `c` activated from floating mana: one per kind of mana a lone `{1}` can take.
    /// Records the color symbol `sym` needed by `c.cost` onto each spent source's tap so any-color sources
    /// (such as Treasures) produce the required color instead of defaulting to `{W}` (CR 605.1a, 601.2g).
    fn activate(&self, c: &CostedSource) -> Vec<Paying> {
        let Some(steps) = plan_payment(&c.cost, &floating(self.pool.iter().map(|u| u.0))) else { return Vec::new() };
        let spent: Vec<Vec<(usize, Option<usize>)>> = if steps.len() == 1 {
            let mut kinds: Vec<u8> = Vec::new();
            (0..self.pool.len())
                .filter_map(|i| {
                    let one = plan_payment(&c.cost, &floating([self.pool[i].0]))?;
                    if kinds.contains(&self.pool[i].0) {
                        return None;
                    }
                    kinds.push(self.pool[i].0);
                    Some(vec![(i, one[0].1)])
                })
                .collect()
        } else {
            vec![steps]
        };
        let made = |gone: Vec<(usize, Option<usize>)>| {
            let mut next = self.clone();
            for &(idx, sym) in &gone {
                if sym.is_some() && let Some(t) = next.taps.get_mut(self.pool[idx].1) {
                    t.sym = sym;
                }
            }
            next.pool = self.pool.iter().enumerate().filter(|(i, _)| !gone.iter().any(|&(g, _)| g == *i)).map(|(_, u)| *u).collect();
            next.creatures += usize::from(c.creature && self.taps.iter().all(|t| t.source != c.source));
            next.pool.extend(c.yields.iter().map(|&y| (y, self.taps.len())));
            next.taps.push(ManaTap { source: c.source, sym: None, costed: true });
            next.costed += 1;
            next
        };
        spent.into_iter().map(made).collect()
    }

    /// The payments with the fewest more permanents tapped that can pay `cost`, and with more of them where that spares a
    /// creature; like permanents count as one.
    fn funded(&self, cost: &Owed) -> Vec<Paying> {
        let total = usize::try_from(owed_needs(cost).1).unwrap_or(0);
        let mut kinds: Vec<(bool, Vec<u8>, usize)> = Vec::new();
        let mut cands: Vec<u16> = Vec::new();
        for &(r, s) in &self.rest {
            if cands.contains(&r) {
                continue;
            }
            let makes: Vec<u8> = self.rest.iter().filter(|o| o.0 == r).map(|o| o.1.produces).collect();
            match kinds.iter_mut().find(|k| k.0 == s.creature && k.1 == makes) {
                Some(k) if k.2 >= total => continue,
                Some(k) => k.2 += 1,
                None => kinds.push((s.creature, makes, 1)),
            }
            cands.push(r);
        }
        let kept = self.pool.len();
        let pays = |p: &Paying, from: usize| plan_payment(cost, &floating(p.pool[from..].iter().map(|u| u.0))).is_some();
        // What floats already pays: the new taps must pay it alone.
        let from = if pays(self, 0) { kept } else { 0 };
        let mut level: Vec<(usize, Paying)> = vec![(0, self.clone())];
        let mut found: Vec<Paying> = Vec::new();
        for _ in 0..total {
            level = level.iter().flat_map(|(from, p)| (*from..cands.len()).map(|i| { let mut n = p.clone(); n.tap(cands[i]); (i + 1, n) })).collect();
            let (able, short): (Vec<_>, Vec<_>) = level.into_iter().partition(|(_, p)| pays(p, from));
            found.extend(able.into_iter().map(|(_, p)| p));
            // More permanents rank first only where they are fewer creatures.
            let fewest = found.iter().map(|p| p.creatures).min().unwrap_or(usize::MAX);
            level = short.into_iter().filter(|(_, p)| p.creatures < fewest).collect();
            if fewest == self.creatures || level.is_empty() {
                break;
            }
        }
        found
    }
}

struct CostedSearch<'a> {
    costed: &'a [CostedSource],
    plan: Plan<'a>,
    budget: u32,
    /// The first payment found will do.
    any: bool,
    best: Option<(usize, usize, Vec<u16>, Vec<ManaTap>)>,
}

impl CostedSearch<'_> {
    fn run(&mut self, at: &Paying) {
        if self.budget == 0 || (self.any && self.best.is_some()) || self.best.as_ref().is_some_and(|b| (at.creatures, at.taps.len()) >= (b.0, b.1)) {
            return;
        }
        self.budget -= 1;
        if (at.costed > 0 && self.finish(at)) || at.costed >= MAX_COSTED {
            return;
        }
        for (i, c) in self.costed.iter().enumerate().filter(|&(i, _)| at.caps[i] > 0) {
            let mut base = at.clone();
            base.caps[i] -= 1;
            if c.taps {
                base.rest.retain(|s| s.0 != c.source);
                for (cap, _) in base.caps.iter_mut().zip(self.costed).filter(|(_, o)| o.source == c.source && o.taps) {
                    *cap = 0;
                }
            }
            // Its cost from what floats, or from permanents tapped for it, so that a colour already made is kept.
            let mut next: Vec<Paying> = base.funded(&c.cost).iter().flat_map(|p| p.activate(c)).collect();
            next.extend(base.activate(c));
            for n in next {
                // A permanent tapped for mana has no ability left that taps it.
                let mut n = n;
                for (cap, o) in n.caps.iter_mut().zip(self.costed) {
                    if o.taps && n.taps.iter().any(|t| !t.costed && t.source == o.source) {
                        *cap = 0;
                    }
                }
                self.run(&n);
            }
        }
    }

    /// Pays the rest from what floats and the permanents left, [`FOR_COSTS`] mana apart; `false` when they do not pay.
    fn finish(&mut self, at: &Paying) -> bool {
        let mut at = at.clone();
        at.pool.retain(|u| u.0 & FOR_COSTS == 0);
        at.rest.retain(|s| s.1.produces & FOR_COSTS == 0);
        let made = at.pool.len();
        let mut srcs = floating(at.pool.iter().map(|u| u.0));
        srcs.extend(at.rest.iter().map(|s| s.1));
        let Some(steps) = (self.plan)(&srcs) else { return false };
        let (mut taps, mut tail, mut creatures) = (at.taps.clone(), Vec::<ManaTap>::new(), at.creatures);
        for (i, sym) in steps {
            if i < made {
                if sym.is_some() && let Some(t) = taps.get_mut(at.pool[i].1) {
                    t.sym = sym;
                }
                continue;
            }
            let (source, s) = at.rest[i - made];
            if tail.iter().all(|t| t.source != source) {
                creatures += usize::from(s.creature);
                tail.push(ManaTap { source, sym, costed: false });
            }
        }
        tail.sort_unstable();
        taps.extend(tail);
        let mut refs: Vec<u16> = taps.iter().map(|t| t.source).collect();
        refs.sort_unstable();
        if self.best.as_ref().is_none_or(|b| (creatures, taps.len(), &refs) < (b.0, b.1, &b.2)) {
            self.best = Some((creatures, taps.len(), refs, taps));
        }
        true
    }
}

/// The activations, in an order that can be made, of the payment with one or more `costed` sources that `canon.rs`
/// grain rule 2 ranks first: fewest creatures, fewest sources (those that pay a costed source's cost with it), then
/// ascending refs, as gaussian's `try_plan_costed`. Asked only when `plain` alone does not pay. A costed source comes
/// once floating mana pays its cost; each activation has the symbol its mana is meant for.
pub fn costed_plan(costed: &[CostedSource], plain: &[PaySource], plan: Plan) -> Option<Vec<ManaTap>> {
    if costed.is_empty() {
        return None;
    }
    let (mut pool, mut rest) = (Vec::new(), Vec::new());
    for (r, s) in permanents(plain).into_iter().zip(plain) {
        if s.source == POOL_REF { pool.push((s.produces, usize::MAX)) } else { rest.push((r, *s)) }
    }
    rest.sort_by_key(|s| s.0);
    let run = |costed: &[CostedSource], any: bool| {
        let caps = costed.iter().map(|c| c.cap).collect();
        let mut search = CostedSearch { costed, plan, budget: COSTED_BUDGET, any, best: None };
        search.run(&Paying { pool: pool.clone(), rest: rest.clone(), caps, taps: Vec::new(), creatures: 0, costed: 0 });
        (search.budget, search.best.map(|b| b.3))
    };
    match run(costed, false) {
        // Too many ways to try them all: any payment, those that make the most first.
        (0, None) => {
            let mut most = costed.to_vec();
            most.sort_by_key(|c| i64::from(owed_needs(&c.cost).1) - c.yields.len() as i64);
            run(&most, true).1
        }
        (_, found) => found,
    }
}

/// The floating mana (`pool`, `W, U, B, R, G, C`) that is no source of a payment among `srcs`, as sources that pay only a
/// costed source's own cost ([`FOR_COSTS`]).
pub fn idle_floats(pool: &[u32; 6], srcs: &[PaySource]) -> Vec<PaySource> {
    let listed = |b: u8| srcs.iter().filter(|s| s.source == POOL_REF && s.produces == b).count();
    let idle = (0..6).map(|i| 1u8 << i).zip(pool).flat_map(|(b, &n)| std::iter::repeat_n(b, (n as usize).saturating_sub(listed(b))));
    idle.map(|b| PaySource { source: POOL_REF, produces: b | FOR_COSTS, opt: false, creature: false }).collect()
}

/// Which floating mana (an index into `pool`, `W, U, B, R, G, C`) pays a costed source's own cost: the first of
/// `can` that leaves `plan` payable with what is still to come (`later`), else the first.
pub fn spend_on_costed(pool: &[u32; 6], can: &[usize], later: &[PaySource], plan: Plan) -> Option<usize> {
    let keeps = |&m: &usize| {
        let mut left = *pool;
        left[m] = left[m].saturating_sub(1);
        let mut srcs = floating((0..6).flat_map(|i| std::iter::repeat_n(1u8 << i, left[i] as usize)));
        srcs.extend(later);
        plan(&srcs).is_some()
    };
    can.iter().copied().find(keeps).or(can.first().copied())
}

/// Poses a madness may-cast (`YES` / `NO`, CR 702.35a-b, 601.2f-h) only when `payable` is true: when the madness
/// cost has no payable plan, returns `false` without posing a decision or incrementing `elided`, matching
/// gaussian's `check_may` gate (CR 608.2g).
pub fn decide_madness_may(sess: &mut Session, seat: u8, purpose: u64, payable: bool, at: &At) -> bool {
    if !payable {
        return false;
    }
    let recs = [OptRec::new(act::YES), OptRec::new(act::NO)];
    let i = sess.decide(seat, kind::CHOOSE, purpose, &recs, at).unwrap_or(0);
    recs[i].kind == act::YES
}

/// A "you may" whose subject is one known object it would move (put onto the battlefield, cast; CR 608.2d, 601.2):
/// gaussian's contract poses a choice over objects as one `CHOOSE` pick list, so this poses `[PICK(subject), DONE]`
/// (purpose 0, never `YES` / `NO`), `DONE` meaning no. `true` on the pick.
pub fn decide_may_object(sess: &mut Session, seat: u8, subject: (u16, Option<u8>), at: &At) -> bool {
    decide_optional_pick(sess, seat, 0, &[subject], at).is_some()
}

/// The permanents an entering object may still copy (CR 707.5, 614.12): those of `which`, each with the card it is now,
/// whose card it has not become already in this entry. Copying that card again changes nothing, so gaussian does not
/// offer it (CR 733.2).
pub fn not_copied_yet<K: Copy + Eq, C: Copy + Eq>(entering: K, which: &[(K, C)], copied: &[(K, C)]) -> Vec<(K, C)> {
    which.iter().copied().filter(|&(_, card)| !copied.contains(&(entering, card))).collect()
}

/// One object already chosen in a collapsed optional or unless pick list, waiting to answer partner B's
/// follow-up `ChooseCards` request without posing a second decision (CR 608.2d, 118.12).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PendingPick<K> {
    pub seat: u8,
    pub source: K,
    pub card: K,
}

impl<K: Copy + Eq> PendingPick<K> {
    /// Consumes the remembered card when the follow-up request matches `seat` and `source`.
    pub fn take_for(slot: &mut Option<Self>, seat: u8, source: K) -> Option<K> {
        if slot.is_some_and(|p| p.seat == seat && p.source == source) {
            slot.take().map(|p| p.card)
        } else {
            None
        }
    }
}

/// Poses an optional or unless single-object choice (CR 608.2d, 118.12, 701.21a, 701.9a) as one `CHOOSE`
/// pick list (`PICK` per candidate, plus `DONE` to decline) and returns the index in `candidates` of the
/// picked object, or `None` when declined or when there are no candidates.
///
/// With zero candidates, returns `None` without posing a decision or incrementing `elided`, matching
/// gaussian's `Choose` frame (`gx-core::control::choose::run` delivers an empty set when no candidate is
/// left). With one or more candidates, `DONE` sits beside the picks so even a lone candidate poses a
/// two-option `CHOOSE` (`PICK`, `DONE`) rather than eliding.
pub fn decide_optional_pick(
    sess: &mut Session,
    seat: u8,
    purpose: u64,
    candidates: &[(u16, Option<u8>)],
    at: &At,
) -> Option<usize> {
    if candidates.is_empty() {
        return None;
    }
    let mut recs: Vec<OptRec> = candidates
        .iter()
        .map(|&(source, owner)| OptRec { kind: act::PICK, source, owner, ..OptRec::default() })
        .collect();
    recs.push(OptRec::new(act::DONE));
    let i = sess.decide(seat, kind::CHOOSE, purpose, &recs, at)?;
    (i < candidates.len()).then_some(i)
}

/// One object another player than the resolving item's controller may give up (CR 608.2d, 701.21a), as the contract
/// poses it: `YES` / `NO`, then, on yes, which one, a `PICK` per candidate without `DONE` (none asked for a lone
/// one: `elided`). The index in `candidates`, `None` when declined; no decision without a candidate.
pub fn decide_anothers_pick(sess: &mut Session, seat: u8, candidates: &[(u16, Option<u8>)], at: &At) -> Option<usize> {
    if candidates.is_empty() {
        return None;
    }
    let ask = [OptRec::new(act::YES), OptRec::new(act::NO)];
    if sess.decide(seat, kind::CHOOSE, 0, &ask, at)? != 0 {
        return None;
    }
    if candidates.len() == 1 {
        sess.elided += 1;
        return Some(0);
    }
    let recs: Vec<OptRec> =
        candidates.iter().map(|&(source, owner)| OptRec { kind: act::PICK, source, owner, ..OptRec::default() }).collect();
    sess.decide(seat, kind::CHOOSE, 0, &recs, at)
}

/// A prototyped spell's `x` in `CAST` (CR 718.3): its second face, as gaussian's adapter writes it.
pub const PROTOTYPED: u16 = 65;

/// Poses a choice of `lo` to `hi` of `cards` (ref and owner) as one `PICK` per card, `DONE` beside the rest once
/// the fewest are chosen; a pick that must take every card left is none (grain rule 3). The indexes chosen, in order.
pub fn pick_some(sess: &mut Session, seat: u8, purpose: u64, cards: &[(u16, Option<u8>)], lo: usize, hi: usize, at: &At) -> Vec<usize> {
    let mut chosen: Vec<usize> = Vec::new();
    while chosen.len() < hi.min(cards.len()) {
        let left: Vec<usize> = (0..cards.len()).filter(|i| !chosen.contains(i)).collect();
        if chosen.len() + left.len() <= lo {
            chosen.extend(left);
            break;
        }
        let mut recs: Vec<OptRec> = left.iter().map(|&i| OptRec { kind: act::PICK, source: cards[i].0, owner: cards[i].1, ..OptRec::default() }).collect();
        if chosen.len() >= lo {
            recs.push(OptRec::new(act::DONE));
        }
        match sess.decide(seat, kind::CHOOSE, purpose, &recs, at) {
            Some(i) if i < left.len() => chosen.push(left[i]),
            _ => break,
        }
    }
    chosen
}

/// Poses the order in which `cards` (ref and owner) are put on one end of a library (CR 401.4): one `PICK` per
/// card, the first put first, so that the last ends outermost; the last card is no decision. The indexes in order.
pub fn put_in_order(sess: &mut Session, seat: u8, cards: &[(u16, Option<u8>)], at: &At) -> Vec<usize> {
    let mut left: Vec<usize> = (0..cards.len()).collect();
    let mut put = Vec::with_capacity(cards.len());
    while left.len() > 1 {
        let recs: Vec<OptRec> = left.iter().map(|&i| OptRec { kind: act::PICK, source: cards[i].0, owner: cards[i].1, ..OptRec::default() }).collect();
        let i = sess.decide(seat, kind::CHOOSE, 0, &recs, at).unwrap_or(0);
        put.push(left.remove(i));
    }
    put.extend(left);
    put
}

/// Poses a cost that removes `total` counters from among permanents (CR 601.2h, 602.2b, 118.3) as the contract's
/// pick list: one `PICK` per permanent still holding a counter (a permanent once, however many kinds it holds),
/// one pick per counter removed; a pick with one permanent left is elided (grain rule 3). `pools` are each
/// pool's permanent (ref and owner) and counters held. Per pool, how many counters are removed.
pub fn pick_counter_pools(sess: &mut Session, seat: u8, purpose: u64, pools: &[((u16, Option<u8>), u32)], total: u32, at: &At) -> Vec<u32> {
    let mut left: Vec<u32> = pools.iter().map(|p| p.1).collect();
    let mut taken = vec![0u32; pools.len()];
    for _ in 0..total {
        // The first pool of each permanent that still holds a counter stands for it.
        let mut open: Vec<usize> = Vec::new();
        for i in 0..pools.len() {
            if left[i] > 0 && !open.iter().any(|&j| pools[j].0.0 == pools[i].0.0) {
                open.push(i);
            }
        }
        let recs: Vec<OptRec> = open.iter().map(|&i| OptRec { kind: act::PICK, source: pools[i].0.0, owner: pools[i].0.1, ..OptRec::default() }).collect();
        let Some(&first) = open.first() else { break };
        let at_i = sess.decide(seat, kind::CHOOSE, purpose, &recs, at).unwrap_or(0);
        let i = open.get(at_i).copied().unwrap_or(first);
        left[i] -= 1;
        taken[i] += 1;
    }
    taken
}

/// The contract's creature-type list (`tools/xengine/parity/golden/creature_types.tsv`, `|`-separated here; the
/// engine-neutral test checks the two agree): a chosen creature type's `MODE` is its place in it.
pub const CREATURE_TYPES: &str = "Advisor|Aenar|Aetherborn|Alien|Ally|Andorian|Android|Angel|Antelope|Ape|Archer|Archon|Armadillo|Army|\
    Artificer|Assassin|Assembly-Worker|Astartes|Atog|Aurochs|Avatar|Azra|Badger|Bajoran|Balloon|Barbarian|\
    Bard|Basilisk|Bat|Bear|Beast|Beaver|Beeble|Beholder|Berserker|Betazoid|Bird|Bison|Blinkmoth|Boar|Bolian|\
    Borg|Brikar|Bringer|Brushwagg|C'tan|Caitian|Camarid|Camel|Capybara|Cardassian|Caribou|Carrier|Cat|\
    Centaur|Child|Chimera|Citizen|Cleric|Clown|Cockatrice|Construct|Coward|Coyote|Crab|Crocodile|Custodes|\
    Cyberman|Cyclops|Dalek|Dauthi|Demigod|Demon|Denobulan|Deserter|Detective|Devil|Dinosaur|Djinn|Doctor|\
    Dog|Dragon|Drake|Dreadnought|Drix|Drone|Druid|Dryad|Dwarf|Echidna|Edosian|Efreet|Egg|El-Aurian|Elder|\
    Eldrazi|Elemental|Elephant|Elf|Elk|Employee|Eternal|Excalbian|Eye|Faerie|Ferengi|Ferret|Fish|Flagbearer|\
    Fox|Fractal|Frog|Fungus|Gamer|Gamma|Gargoyle|Germ|Giant|Giraffe|Gith|Glimmer|Gnoll|Gnome|Goat|Goblin|\
    God|Golem|Gorgon|Gorn|Graveborn|Gremlin|Griffin|Guest|Hag|Halfling|Hamster|Harpy|Hedgehog|Hellion|Hero|\
    Hippo|Hippogriff|Hirogen|Homarid|Homunculus|Horror|Horse|Human|Hydra|Hyena|Illusion|Illyrian|Imp|\
    Incarnation|Inhuman|Inkling|Inquisitor|Insect|Jackal|Jellyfish|Jem'Hadar|Juggernaut|Kangaroo|Kavu|\
    Kelpien|Kirin|Kithkin|Klingon|Knight|Kobold|Kor|Kraken|Kree|Kwejian|Lamia|Lammasu|Lanthanite|Leech|\
    Lemur|Leviathan|Lhurgoyf|Licid|Lizard|Llama|Lobster|Manticore|Masticore|Medusan|Melkotian|Mercenary|\
    Merfolk|Metathran|Minion|Minotaur|Mite|Mole|Monger|Mongoose|Monk|Monkey|Moogle|Moonfolk|Mount|Mouse|\
    Mutant|Myr|Mystic|Na'kuhl|Nautilus|Necron|Nephilim|Nightmare|Nightstalker|Ninja|Noble|Noggle|Nomad|\
    Nymph|Ocampa|Octopus|Officer|Ogre|Ooze|Orb|Orc|Orgg|Orion|Otter|Ouphe|Ox|Oyster|Pangolin|Peasant|\
    Pegasus|Pentavite|Performer|Pest|Phelddagrif|Phoenix|Phyrexian|Pilot|Pincher|Pirate|Plant|Platypus|\
    Porcupine|Possum|Praetor|Primarch|Prism|Processor|Q|Qu|Rabbit|Raccoon|Ranger|Rat|Rebel|Reflection|Rhino|\
    Rigger|Robot|Rogue|Romulan|Sable|Salamander|Samurai|Sand|Saproling|Satyr|Scarecrow|Scientist|Scion|\
    Scorpion|Scout|Sculpture|Seal|Serf|Serpent|Servo|Shade|Shaman|Shapeshifter|Shark|Sheep|Shi'ar|Siren|\
    Skeleton|Skrull|Skunk|Slith|Sliver|Sloth|Slug|Snail|Snake|Soldier|Soltari|Sorcerer|Spawn|Specter|\
    Spellshaper|Sphinx|Spider|Spike|Spirit|Splinter|Sponge|Spy|Squid|Squirrel|Starfish|Surrakar|Survivor|\
    Symbiote|Synth|Talaxian|Talosian|Tamarian|Tellarite|Tentacle|Tetravite|Thalakos|Tholian|Thopter|Thrull|\
    Tiefling|Time Lord|Tosk|Toy|Treefolk|Tribble|Trill|Trilobite|Triskelavite|Troll|Turtle|Tyranid|Unicorn|\
    Utrom|Vampire|Varmint|Vau-N'Akat|Vedalken|Villain|Volver|Vorta|Vulcan|Wall|Walrus|Warlock|Warrior|\
    Weasel|Weird|Werewolf|Whale|Wizard|Wolf|Wolverine|Wombat|Worm|Wraith|Wurm|Xindi|Yeti|Zombie|Zubera";

/// A creature type's place in `CREATURE_TYPES`, its name compared by letters and digits only, case ignored
/// (`AssemblyWorker` is `Assembly-Worker`); `None` off the list.
pub fn creature_type_rank(name: &str) -> Option<u16> {
    let key = |s: &str| s.chars().filter(char::is_ascii_alphanumeric).map(|c| c.to_ascii_lowercase()).collect::<String>();
    let want = key(name);
    CREATURE_TYPES.split('|').position(|n| key(n) == want).map(|i| i as u16)
}

// ---------------------------------------------------------------------------------------------
// Policies, decisions, trace.

/// The two canonical policies of `--policy`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PolicyName {
    Fixed,
    Random,
}

impl PolicyName {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "canon-fixed" => Some(Self::Fixed),
            "canon-random" => Some(Self::Random),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Fixed => "canon-fixed",
            Self::Random => "canon-random",
        }
    }

    fn make(self) -> Box<dyn CanonPolicy> {
        match self {
            Self::Fixed => Box::new(CanonFixed::new()),
            Self::Random => Box::new(CanonRandom::new()),
        }
    }
}

/// Where the game stands at a decision (`canon::step` byte; `STEP_OTHER` for a step the policy never reads).
#[derive(Clone, Copy, Debug)]
pub struct At {
    pub turn: u16,
    pub step: u8,
    pub active: u8,
    pub stack_empty: bool,
}

/// `At::step` of a step the engine's glue does not map.
pub const STEP_OTHER: u8 = 0xFF;

/// One permanent's `C` entry from an engine's characteristics after its layers: power and toughness only for a
/// creature (CR 208.3; 0 otherwise, as gaussian writes them), clamped to `i16`; `colours` keeps the W U B R G bits.
pub fn perm_chars(obj_ref: u16, types: u8, colours: u8, power: Option<i32>, toughness: Option<i32>) -> PermChars {
    let size = |v: Option<i32>| if types & crate::canon::view_types::CREATURE != 0 { v.unwrap_or(0).clamp(-32768, 32767) as i16 } else { 0 };
    PermChars { obj_ref, power: size(power), toughness: size(toughness), types, colours: colours & 0x1F }
}

/// The trace header line.
pub fn header_line(engine: &str, commit: &str, policy: PolicyName, start: &str, seats: u8) -> String {
    let mut s = String::new();
    let h = Header {
        engine,
        commit,
        policy: policy.as_str(),
        view: ViewMode::Masked,
        start,
        seats,
        ..Header::default()
    };
    let _ = h.write(&mut s);
    s.push('\n');
    s
}

/// One game's decisions: the policy per seat, `k`, the elided count and the trace lines.
pub struct Session {
    policies: Vec<Box<dyn CanonPolicy>>,
    pub game: u32,
    pub seed: u64,
    /// Canonical decisions so far (the next decision's `k`).
    pub k: u32,
    pub elided: u32,
    pub native: u32,
    /// Seats still in the game, one bit each.
    pub live: u8,
    pub commanders: [u8; MAX_SEATS],
    pub verbose: bool,
    /// `XENGINE_TRACE_CHARS=1`: [`Self::chars`] writes a `C` record (and, verbose, an `F` one) at each sync point.
    pub trace_chars: bool,
    pub lines: String,
    roll: u64,
}

impl Session {
    pub fn new(policy: PolicyName, game: u32, seed: u64, seats: u8, verbose: bool) -> Self {
        let mut policies: Vec<Box<dyn CanonPolicy>> = (0..seats).map(|_| policy.make()).collect();
        for (s, p) in policies.iter_mut().enumerate() {
            p.reset(seed, s as u8);
        }
        Session {
            policies,
            game,
            seed,
            k: 0,
            elided: 0,
            native: 0,
            live: ((1u16 << seats) - 1) as u8,
            commanders: [0; MAX_SEATS],
            verbose,
            trace_chars: false,
            lines: String::new(),
            roll: ROLLING_INIT,
        }
    }

    /// A side line (an `R` record): in the trace, outside the rolling digest.
    pub fn side(&mut self, line: &str) {
        self.push(line, false);
    }

    fn push(&mut self, line: &str, digest: bool) {
        if digest {
            self.roll = rolling(self.roll, line.as_bytes());
        }
        self.lines.push_str(line);
        self.lines.push('\n');
    }

    /// The `C` record of a sync point at the current `k` (and, verbose, its `F` bytes): each battlefield permanent's
    /// layer results, sorted by ref (gaussian's `trace` `chars`, #5174). Side data, never in the rolling digest; nothing
    /// unless [`Self::trace_chars`]. gaussian's sync points are the game's start and each priority decision posed.
    pub fn chars(&mut self, entries: &mut [PermChars]) {
        if !self.trace_chars {
            return;
        }
        entries.sort_unstable_by_key(|e| e.obj_ref);
        let mut line = String::new();
        let _ = CharsRec { game: self.game, k: self.k, chars_hash: chars_hash(entries) }.write(&mut line);
        self.push(&line, false);
        if self.verbose {
            let mut bytes = vec![0u8; chars_byte_len(entries.len())];
            let n = chars_bytes(entries, &mut bytes);
            let mut f = String::new();
            let _ = CharsBytesRec { game: self.game, k: self.k, bytes: &bytes[..n] }.write(&mut f);
            self.push(&f, false);
        }
    }

    /// The verbose `P` record of a sync point at the current `k`: the state projection in `canon.rs`'s layout, from the
    /// caller's lists (`graveyard`, `exile` and `command` sorted ascending, `battlefield` ascending by ref, the stack
    /// top first). Side data, never in the rolling digest, and no `S`: nothing unless [`Self::verbose`] (gaussian's
    /// `emit_sync` writes the same `P` after its `S`; `parity.py` reads both as side data).
    pub fn projection(&mut self, p: &Projection) {
        if !self.verbose {
            return;
        }
        let mut bytes = vec![0u8; p.byte_len()];
        let n = p.bytes(&mut bytes);
        let mut line = String::new();
        let _ = ProjectionBytesRec { game: self.game, k: self.k, bytes: &bytes[..n] }.write(&mut line);
        self.push(&line, false);
    }

    /// The verbose `Y` record of a sync point at the current `k` (#6039): each seat's mana pool, one field per seat in
    /// seat order, in the `M` record's `pool` encoding (`pool_field`). Side data, never in the rolling digest; nothing
    /// unless [`Self::verbose`] (gaussian's `emit_pools` writes the same `Y` after its `P`).
    pub fn pools(&mut self, pools: &str) {
        if !self.verbose {
            return;
        }
        let mut line = String::new();
        let _ = PoolRec { game: self.game, k: self.k, pools }.write(&mut line);
        self.push(&line, false);
    }

    /// The verbose `L` record of a sync point at the current `k` (#6122): each seat's `hand;library` refs, one field per
    /// seat in seat order. Side data, never in the rolling digest; nothing unless [`Self::verbose`] (gaussian's
    /// `emit_zones` writes the same `L` after its `Y`).
    pub fn zones(&mut self, zones: &str) {
        if !self.verbose {
            return;
        }
        let mut line = String::new();
        let _ = ZonesRec { game: self.game, k: self.k, zones }.write(&mut line);
        self.push(&line, false);
    }

    /// Poses one decision over `recs`; the index of the chosen record, `None` when there is none.
    /// One option is elided (counted, no `k`, no line).
    pub fn decide(&mut self, seat: u8, dec_kind: u8, purpose: u64, recs: &[OptRec], at: &At) -> Option<usize> {
        if recs.is_empty() {
            return None;
        }
        if elides(recs.len()) {
            self.elided += 1;
            return Some(0);
        }
        let c = canonicalize(recs);
        let cx = CanonCtx {
            seed: self.seed,
            seat,
            k: self.k,
            turn: at.turn,
            step: at.step,
            active: at.active,
            stack_empty: at.stack_empty,
            live: self.live,
            commanders: self.commanders,
        };
        let policy = &mut self.policies[usize::from(seat)];
        let chosen = usize::from(policy.pick(&c.codes, dec_kind, purpose, &cx)).min(c.codes.len() - 1);
        let rec = DecisionRec {
            game: self.game,
            k: self.k,
            seat,
            kind: dec_kind,
            purpose,
            n: c.codes.len() as u16,
            options_hash: options_hash(&c.codes),
            chosen: chosen as u16,
            action: c.codes[chosen],
        };
        let mut line = String::new();
        let _ = rec.write(&mut line);
        self.push(&line, true);
        if self.verbose {
            let mut o = String::new();
            let _ = OptionsRec { game: self.game, k: self.k, options: &c.codes }.write(&mut o);
            self.push(&o, false);
        }
        self.k += 1;
        Some(c.origin[chosen])
    }

    /// An `X` line at the current `k`.
    pub fn exception(&mut self, class: ExceptionClass, detail: &str) {
        let mut line = String::new();
        let _ = ExceptionRec { game: self.game, k: self.k, class, detail }.write(&mut line);
        self.push(&line, false);
    }

    /// Writes the `E` line; the game's trace text and its rolling digest.
    pub fn finish(mut self, winner: i8, turns: u32) -> (String, u64) {
        let mut line = String::new();
        let end = EndRec {
            game: self.game,
            winner,
            turns,
            canonical_decisions: self.k,
            native_decisions: self.native,
            elided: self.elided,
        };
        let _ = end.write(&mut line);
        self.push(&line, true);
        (self.lines, self.roll)
    }
}

/// Folds a game's rolling digest into the run's `trace_hash`.
pub fn fold_hash(acc: u64, game_digest: u64) -> u64 {
    fnv1a64_update(acc, &game_digest.to_le_bytes())
}

/// Start of a run's `trace_hash`.
pub const HASH_INIT: u64 = ROLLING_INIT;

/// Decision kind of an act the glue poses (for `Session::decide`).
pub fn decision_kind(asking: u8) -> u8 {
    match asking {
        act::KEEP | act::MULLIGAN => kind::MULLIGAN,
        act::ATTACK | act::NO_ATTACK => kind::ATTACK,
        act::BLOCK | act::NO_BLOCK => kind::BLOCK,
        act::TARGET | act::MODE | act::NUMBER | act::YES | act::NO | act::PICK | act::DONE => kind::CHOOSE,
        act::ORDER => kind::ORDER,
        act::TOP | act::BOTTOM | act::GRAVEYARD | act::NEXT_ON_TOP => kind::ARRANGE,
        _ => kind::PRIORITY,
    }
}

/// `D` lines hold the codes in lowercase hex; a helper for tests and for reading a trace back.
pub fn hex16(v: u64) -> String {
    let mut s = String::new();
    let _ = write!(s, "{v:016x}");
    s
}

/// The line (from 0) of a card's text that prints triggered ability `ability`, whose own text may name the keyword it
/// comes from or the card for "this creature": the line that holds it, else the line of its keyword ("Evoke", "Squad
/// {2}"), else the "when" line that shares the most words with it.
pub fn printed_line(card: &str, ability: &str) -> usize {
    let words = |s: &str| s.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_ascii_lowercase).collect::<Vec<_>>();
    let said = words(ability);
    let lines: Vec<&str> = card.lines().collect();
    if let Some(at) = lines.iter().position(|l| l.contains(ability)) {
        return at;
    }
    let is_trigger = |w: &str| matches!(w, "when" | "whenever" | "at");
    let keyword = |l: &&str| words(l).first().is_some_and(|w| w.len() > 4 && !is_trigger(w) && !matches!(w.as_str(), "other" | "creatures") && said.contains(w));
    let shared = |l: &str| words(l).iter().filter(|w| said.contains(w)).count();
    lines.iter().position(|l| keyword(l) && !words(l).iter().any(|w| is_trigger(w) && !l.contains('('))).unwrap_or_else(|| {
        let triggers = lines.iter().enumerate().filter(|(_, l)| words(l).iter().any(|w| is_trigger(w)));
        triggers.max_by_key(|&(i, l)| (shared(l), std::cmp::Reverse(i))).map_or(0, |(i, _)| i)
    })
}

/// An instance's event key (`canon.rs` grain rule 6): the seat its event names plus one (0 for none) above the ref of
/// the object it names (0 for none), as gaussian's adapter keys it, so keys sort seat first.
pub const fn event_key(seat_plus_one: u8, obj_ref: u16) -> u32 {
    ((seat_plus_one as u32) << 16) | obj_ref as u32
}

/// What became of a trigger that was to be put on the stack ([`placed_slots`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Placed {
    /// It is there, at this place among the placed ones.
    At(usize),
    /// It was removed, as every trigger of its ability was.
    Removed,
    /// Some triggers of its ability are there and some are not, and which ones cannot be told.
    Unclear,
}

/// Where in `got`, the triggers put on the stack in order, each trigger of `want` is. One is removed for want of a legal
/// target or of a mode still to choose (CR 603.3c, 603.3d). `None` when `got` does not begin with `want` without the
/// removed ones; what follows is another player's (CR 603.3b).
pub fn placed_slots<T: Copy + Eq>(want: &[T], got: &[T]) -> Option<Vec<Placed>> {
    let count = |of: &[T], t: T| of.iter().filter(|&&x| x == t).count();
    let mut next = 0;
    let mut slots = Vec::with_capacity(want.len());
    for &t in want {
        let here = got.get(next) == Some(&t);
        slots.push(match count(got, t) {
            0 => Placed::Removed,
            n if n != count(want, t) => Placed::Unclear,
            _ if here => Placed::At(next),
            _ => return None,
        });
        next += usize::from(here);
    }
    Some(slots)
}

/// Whether the events of one ability's triggers are told apart by trying each as the first of the order: `tries` has
/// the event each try showed, and whether the first trigger was asked for its modes. A trigger that asks is there
/// itself: with modes left the first one always has one (CR 603.3c). Without that question a try may show another trigger
/// in place of one that was removed, and then two tries show the same event.
pub fn events_told_apart<T: PartialEq>(tries: &[(T, bool)]) -> bool {
    tries.iter().all(|t| t.1) || (0..tries.len()).all(|i| tries[..i].iter().all(|t| t.0 != tries[i].0))
}

/// The order of `n` triggers with trigger `i` first, the others as they are.
pub fn order_from(n: usize, i: usize) -> Vec<u32> {
    let (n, i) = (n as u32, i as u32);
    std::iter::once(i).chain((0..n).filter(|&j| j != i)).collect()
}

/// The order trigger `0..places.len()` are numbered in before `order_occurrences` counts them (`canon.rs` grain rule 6,
/// CR 603.3b, 603.2): by place among the source's triggers, then by event key (`subjects`, [`event_key`]), then by
/// event order, which is the index. One source's instances of one printed ability so get the same index gaussian
/// gives them, whichever way the engine lists them.
pub fn order_by_event_ref(places: &[usize], subjects: &[u32]) -> Vec<u32> {
    let mut left: Vec<u32> = (0..places.len() as u32).collect();
    left.sort_by_key(|&i| (places[i as usize], subjects.get(i as usize).copied().unwrap_or(0), i));
    left
}

/// Each still-unplaced trigger's occurrence among the same source's triggers in `left` (CR 603.3b), counted
/// from 0 in `left` order: `refs[i]` is trigger `i`'s source ref, `left` the indexes not yet placed. gaussian
/// renumbers from 0 at every `ORDER` decision, so this is recomputed after each placement.
pub fn order_occurrences(refs: &[u16], left: &[u32]) -> Vec<u16> {
    left.iter()
        .enumerate()
        .map(|(k, &i)| left[..k].iter().filter(|&&j| refs[j as usize] == refs[i as usize]).count() as u16)
        .collect()
}

/// Whether some legal declaration that keeps the blocks `chosen` obeys `most` requirements (CR 509.1c): the open pairs
/// that obey one more, or give a menace attacker its next blocker, are tried in turn. `None` after `tries` of them.
pub fn blocks_reach<T: Copy + Eq>(
    allowed: &[(T, T)],
    chosen: &[(T, T)],
    limits: &[(T, u32, u32)],
    capacities: &[(T, u32)],
    obeyed: &dyn Fn(&[(T, T)]) -> u32,
    most: u32,
    tries: &mut u32,
) -> Option<bool> {
    let least = |a: T| limits.iter().find(|l| l.0 == a).map_or(1, |l| l.1);
    let owed = chosen.iter().any(|c| (chosen.iter().filter(|d| d.1 == c.1).count() as u32) < least(c.1));
    let now = obeyed(chosen);
    if now >= most && !owed {
        return Some(true);
    }
    for pair in filter_block_pairs(allowed, chosen, limits, capacities) {
        *tries = tries.checked_sub(1)?;
        let with = [chosen, &[pair]].concat();
        if (owed || least(pair.1) > 1 || obeyed(&with) > now) && blocks_reach(allowed, &with, limits, capacities, obeyed, most, tries)? {
            return Some(true);
        }
    }
    Some(false)
}

/// Open `(blocker, attacker)` pairs for the next incremental `BLOCK` pick (CR 509.1b, 702.111b): drops blockers at
/// their capacity (default 1 when absent from `capacities`), already-chosen pairs, attackers at their maximum,
/// unblocked attackers whose remaining available blockers cannot reach their minimum (menace), and any attacker
/// other than one already blocked below its minimum (owed menace).
pub fn filter_block_pairs<T: Copy + Eq>(
    allowed: &[(T, T)],
    chosen: &[(T, T)],
    limits: &[(T, u32, u32)],
    capacities: &[(T, u32)],
) -> Vec<(T, T)> {
    let lim = |a: T| limits.iter().find(|l| l.0 == a).map_or((1, u32::MAX), |l| (l.1, l.2));
    let cap = |b: T| capacities.iter().find(|c| c.0 == b).map_or(1, |c| c.1);
    let used = |b: T| chosen.iter().filter(|c| c.0 == b).count() as u32;
    let on = |a: T| chosen.iter().filter(|c| c.1 == a).count() as u32;
    let owed = chosen.iter().map(|c| c.1).find(|&a| on(a) < lim(a).0);
    let avail = |a: T| allowed.iter().filter(|&&(b, aa)| aa == a && used(b) < cap(b) && !chosen.contains(&(b, a))).count() as u32;
    allowed
        .iter()
        .copied()
        .filter(|&(b, a)| {
            used(b) < cap(b)
                && !chosen.contains(&(b, a))
                && on(a) < lim(a).1
                && !owed.is_some_and(|o| o != a)
                && on(a) + avail(a) >= lim(a).0
        })
        .collect()
}

/// Every candidate in `all` when a card pick must take all of them (grain rule 3): `complete(all)` holds and
/// omitting any single candidate leaves the selection incomplete. Returns `None` when any proper subset already
/// completes the pick (such as a weighted goal where one card suffices alone), or when `all` itself is incomplete.
pub fn forced_pick_all<T: Copy + Eq>(all: &[T], mut complete: impl FnMut(&[T]) -> Option<bool>) -> Option<Vec<T>> {
    if !complete(all)? {
        return None;
    }
    for i in 0..all.len() {
        let without: Vec<T> = all.iter().enumerate().filter(|&(j, _)| j != i).map(|(_, &c)| c).collect();
        if complete(&without)? {
            return None;
        }
    }
    Some(all.to_vec())
}

/// Canonical `MODE` ordinals for a single-colour choice (CR 105.1, 608.2d): a two-colour choice
/// ("add {R} or {G}") maps to `0, 1` (`ChooseOne`), while five-colour or restricted-from-five colour choices
/// keep W U B R G ordinals `0..=4`.
pub fn color_choice_modes(wubrg_indices: &[u16]) -> Vec<u16> {
    if wubrg_indices.len() == 2 {
        vec![0, 1]
    } else {
        wubrg_indices.to_vec()
    }
}

/// Canonical purpose act for a modal `ChooseModes` ask when not paying a priority cast: a spell cast during
/// resolution (CR 608.2g, 700.2a) uses `CAST`, while a modal triggered ability (CR 603.3c) uses `ORDER`.
pub fn modal_purpose_act(in_stack: bool, is_spell_type: bool) -> u8 {
    if in_stack || is_spell_type { act::CAST } else { act::ORDER }
}

/// Cost verbs that begin the second alternative of an either-or resolution cost (`CostPart::OneOf`),
/// distinguishing "sacrifice an artifact or discard a card" from a single-object compound type filter
/// ("sacrifice an artifact or creature").
const OR_COST_VERBS: &[&str] = &[
    "pay ",
    "sacrifice ",
    "discard ",
    "tap ",
    "exile ",
    "return ",
    "remove ",
    "reveal ",
    "mill ",
    "put ",
    "lose ",
    "behold ",
];

/// Whether card text holds an optional two-way resolution cost ("you may X or Y. If you do, ...", CR 118.12,
/// 608.2d) that gaussian poses as sequential optional `PAY_COST` asks rather than a multi-mode pick or a
/// single-object pick list.
pub fn is_optional_or_cost(text: &str) -> bool {
    let lo = text.to_ascii_lowercase();
    let Some(start) = lo.find("you may ") else {
        return false;
    };
    let rest = &lo[start + 8..];
    let Some(end) = rest.find(". if you do").or_else(|| rest.find(". when you do")) else {
        return false;
    };
    let clause = &rest[..end];
    let two_costs = clause
        .split(" or ")
        .skip(1)
        .any(|alt| OR_COST_VERBS.iter().any(|v| alt.starts_with(v)));
    two_costs
        && !clause.contains("unless")
        && !clause.contains("choose")
        && !clause.contains("add {")
        && !clause.contains("draw ")
}

/// Canonical option records for one sequential ask of an optional either-or resolution cost
/// (`is_optional_or_cost`, CR 118.12, 608.2d): a resolving spell's "you may pay" uses `spell-pay-as-mode`
/// (`MODE x=0` pays, `MODE x=1` declines; `docs/hld/26-policies.md`, `decisions.tsv`), while an ability's
/// keeps `YES` / `NO` (`trigger-cost-pay`).
pub fn optional_or_cost_recs(is_spell: bool) -> [OptRec; 2] {
    if is_spell {
        [
            OptRec { mode: 0, ..OptRec::new(act::MODE) },
            OptRec { mode: 1, ..OptRec::new(act::MODE) },
        ]
    } else {
        [OptRec::new(act::YES), OptRec::new(act::NO)]
    }
}

/// Where the way `verb` ("sacrifice", "discard") of an unless payment is printed in the lower-case rules text, to list
/// the ways in printed order. A way with no such verb (mana, life) comes last.
pub fn unless_way_at(text: &str, verb: Option<&str>) -> usize {
    let from = text.rfind("unless").unwrap_or(0);
    verb.and_then(|v| text[from..].find(v)).map_or(usize::MAX, |i| from + i)
}

/// One way a permanent could pay: the units one option of it makes (indices into the sources).
#[derive(Clone, Debug, Default)]
pub struct PayWay {
    pub units: Vec<usize>,
    /// The life it takes from its controller.
    pub pain: u32,
    /// Whether it taps its own permanent.
    pub taps: bool,
    /// The refs its cost taps one after another, how many each activation takes, and how many units each makes.
    pub tapping: Option<(Vec<u16>, usize, usize)>,
    /// Whether it sacrifices a permanent, and its place among the abilities: the printed ones, then the granted ones.
    pub order: (bool, u32),
}

/// A permanent that could pay, with its ways as the rule takes them ([`in_order`]).
#[derive(Clone, Debug, Default)]
pub struct PayPermanent {
    pub source: u16,
    pub creature: bool,
    /// Already activated for this payment: it counts no second time.
    pub used: bool,
    pub ways: Vec<PayWay>,
}

/// Puts the ways of each permanent in the order `canon.rs` grain rule 2 takes them where the life is the same: one that
/// sacrifices nothing, then the first printed. Partner B may list them in another order.
pub fn in_order(perms: &mut [PayPermanent]) {
    for p in perms {
        p.ways.sort_by_key(|w| w.order);
    }
}

/// [`best_units`] where a permanent is tapped and then sacrificed only if no set that uses each permanent one way pays
/// (`canon.rs`, grain rule 2). `tapped`: those the payment has tapped already, whose sacrifice is that second way.
/// `both` says that an earlier step of this payment found no such set, and is set when this one finds none: later steps
/// see less to pay and fewer permanents, and would take a further land where the plan uses one both ways.
pub fn best_units_once(mut perms: Vec<PayPermanent>, tapped: &[u16], both: &mut bool, pays: &dyn Fn(&[usize]) -> bool) -> Option<Vec<usize>> {
    if !*both {
        let fresh: Vec<PayPermanent> = perms.iter().filter(|p| !tapped.contains(&p.source)).cloned().collect();
        if let Some(units) = best_units(&fresh, pays) {
            return Some(units);
        }
    }
    let two_ways = tapped_then_sacrificed(&mut perms);
    if !two_ways && tapped.is_empty() && !*both {
        return None;
    }
    let units = best_units(&perms, pays)?;
    *both = true;
    Some(units)
}

/// Adds to each permanent with a way that taps it and a way that sacrifices it without a tap the two together, the tap
/// first (CR 601.2g, 605.1a). `false`: no permanent has the two.
pub fn tapped_then_sacrificed(perms: &mut [PayPermanent]) -> bool {
    let mut any = false;
    for p in perms {
        let tap = p.ways.iter().find(|w| w.taps && !w.order.0 && w.tapping.is_none());
        let gone = p.ways.iter().find(|w| !w.taps && w.order.0 && w.tapping.is_none());
        if let (Some(t), Some(g)) = (tap, gone) {
            let units = t.units.iter().chain(&g.units).copied().collect();
            let both = PayWay { units, pain: t.pain + g.pain, taps: true, tapping: None, order: (true, u32::MAX) };
            p.ways.push(both);
            any = true;
        }
    }
    any
}

/// Most ways tried for one set of permanents.
const MAX_WAYS: usize = 64;

/// The units of the set that pays by `canon.rs` grain rule 2: the permanents smallest by (creatures, permanents,
/// ascending refs), each with one way, the ways of the least life and then the first in order. A creature that taps for
/// its own mana is not there for another's cost to tap (CR 602.2b, 118.3). `pays` says whether some units pay.
pub fn best_units(perms: &[PayPermanent], pays: &dyn Fn(&[usize]) -> bool) -> Option<Vec<usize>> {
    let n = perms.len();
    if n == 0 {
        return None;
    }
    if n > 14 {
        return by_size(perms, pays);
    }
    let mut best: Option<((usize, usize, Vec<u16>), Vec<usize>)> = None;
    for m in 0u32..(1 << n) {
        let set: Vec<&PayPermanent> = (0..n).filter(|&i| m & (1 << i) != 0).map(|i| &perms[i]).collect();
        let fresh = || set.iter().filter(|p| !p.used);
        let rank = (fresh().filter(|p| p.creature).count(), fresh().count(), fresh().map(|p| p.source).collect());
        if best.as_ref().is_some_and(|b| b.0 <= rank) {
            continue;
        }
        if let Some(units) = best_ways(&set, pays) {
            best = Some((rank, units));
        }
    }
    best.map(|b| b.1)
}

/// Most sets [`by_size`] tries.
const MAX_SETS: usize = 1 << 15;

/// [`best_units`] for more permanents than every set of can be tried: by creatures, then by size, the smallest first,
/// until some set of one size pays. Those already activated are in every set. `None` past [`MAX_SETS`] sets.
fn by_size(perms: &[PayPermanent], pays: &dyn Fn(&[usize]) -> bool) -> Option<Vec<usize>> {
    let of = |used: bool, creature: bool| (0..perms.len()).filter(move |&i| perms[i].used == used && (used || perms[i].creature == creature)).collect::<Vec<usize>>();
    let (used, plain, creatures) = (of(true, false), of(false, false), of(false, true));
    let mut tried = 0;
    for c in 0..=creatures.len() {
        for k in 0..=plain.len() {
            let mut best: Option<(Vec<usize>, Vec<usize>)> = None;
            let mut some = first_of(c);
            loop {
                let mut others = first_of(k);
                loop {
                    tried += 1;
                    if tried > MAX_SETS {
                        return None;
                    }
                    let mut fresh: Vec<usize> = some.iter().map(|&i| creatures[i]).chain(others.iter().map(|&i| plain[i])).collect();
                    fresh.sort_unstable_by_key(|&i| perms[i].source);
                    if best.as_ref().is_none_or(|b| fresh < b.0) {
                        let mut set: Vec<&PayPermanent> = fresh.iter().chain(&used).map(|&i| &perms[i]).collect();
                        set.sort_unstable_by_key(|p| p.source);
                        if let Some(units) = best_ways(&set, pays) {
                            best = Some((fresh, units));
                        }
                    }
                    if !next_of(&mut others, plain.len()) {
                        break;
                    }
                }
                if !next_of(&mut some, creatures.len()) {
                    break;
                }
            }
            if let Some((_, units)) = best {
                return Some(units);
            }
        }
    }
    None
}

/// The first choice of `k` places, and the next one after `at` among `n` places, in ascending order.
fn first_of(k: usize) -> Vec<usize> {
    (0..k).collect()
}

fn next_of(at: &mut [usize], n: usize) -> bool {
    let k = at.len();
    let Some(i) = (0..k).rev().find(|&i| at[i] < n - k + i) else { return false };
    at[i] += 1;
    for j in i + 1..k {
        at[j] = at[j - 1] + 1;
    }
    true
}

/// The units of `set` by the ways that pay with the least life, then the first in order.
fn best_ways(set: &[&PayPermanent], pays: &dyn Fn(&[usize]) -> bool) -> Option<Vec<usize>> {
    let total = set.iter().map(|p| p.ways.len()).product::<usize>().min(MAX_WAYS);
    let mut found: Option<(u32, Vec<usize>)> = None;
    for combo in 0..total {
        let (mut left, mut ways) = (combo, Vec::new());
        for p in set.iter().rev() {
            ways.push(&p.ways[left % p.ways.len()]);
            left /= p.ways.len();
        }
        ways.reverse();
        let pain = ways.iter().map(|w| w.pain).sum();
        if found.as_ref().is_some_and(|f| f.0 <= pain) {
            continue;
        }
        let units = set_units(set, &ways);
        if pays(&units) {
            found = Some((pain, units));
        }
    }
    found.map(|f| f.1)
}

/// The units the permanents `set` make together, each by its way.
fn set_units(set: &[&PayPermanent], ways: &[&PayWay]) -> Vec<usize> {
    let mut busy: Vec<u16> = set.iter().zip(ways).filter(|(_, w)| w.taps).map(|(p, _)| p.source).collect();
    let mut out = Vec::new();
    for w in ways {
        let Some((others, count, each)) = &w.tapping else {
            out.extend(&w.units);
            continue;
        };
        let free: Vec<u16> = others.iter().copied().filter(|r| !busy.contains(r)).collect();
        let times = (free.len() / (*count).max(1)).min(w.units.len() / (*each).max(1));
        busy.extend(&free[..times * count]);
        out.extend(&w.units[..times * each]);
    }
    out
}

/// The pick list of a cost paid with power (crew, CR 702.122a, 601.2h) after the creatures in `chosen` (places in
/// `powers`): which creature may be picked next, and whether the picks reach `minimum` (`DONE` is listed then).
/// Only a creature of positive power is listed (CR 107.1b: a creature of power 0 or less adds nothing, so gaussian's
/// own list leaves it out, grain rule 3), and a creature already picked is not listed again. With none left the
/// list ends without a decision, `DONE` being implied once `complete`.
pub fn power_picks(powers: &[i32], chosen: &[usize], minimum: i32) -> (Vec<bool>, bool) {
    let total: i32 = chosen.iter().filter_map(|&i| powers.get(i)).sum();
    let addable = powers.iter().enumerate().map(|(i, &p)| p > 0 && !chosen.contains(&i)).collect();
    (addable, total >= minimum)
}

/// The creatures still to tap for a cost paid with power (crew, CR 702.122a), by place in `left` (the power each would
/// add, 0 for one that does not help), when every one that helps is needed for the `owed` power; `None` where some choice
/// is left, or nothing is owed or left.
pub fn needed_power(left: &[i32], owed: i32) -> Option<Vec<usize>> {
    let helps: Vec<usize> = (0..left.len()).filter(|&i| left[i] > 0).collect();
    let least = helps.iter().map(|&i| left[i]).min()?;
    (owed > 0 && left.iter().sum::<i32>() - least < owed).then_some(helps)
}

/// One combatant's combat damage division (CR 510.1c, 510.1d, 702.19b, 702.22j, 702.22k), engine-neutral: the
/// damage source's canonical ref, the damage to divide, each recipient creature's `(ref, owner, lethal)`, and the
/// optional defender `ASSIGN` record (for a trampler whose excess may go to the defender once every blocker holds
/// its lethal damage).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CombatDivision {
    pub source: u16,
    pub damage: u32,
    pub creatures: Vec<(u16, Option<u8>, u32)>,
    pub defender: Option<OptRec>,
}

/// The `V` side record of an `AssignCombatDamage` request (verbose only; CR 510.1c, 702.19b, 702.22j):
/// `V\t<game>\t<k>\t<seat>\t<div1> <div2> ...`, where each division is
/// `<source_ref>:<damage>:<may_def>:<c1>/<lethal1>,<c2>/<lethal2>`.
pub fn combat_division_line(game: u32, k: u32, seat: u8, divisions: &[CombatDivision]) -> String {
    let mut parts = Vec::with_capacity(divisions.len());
    for d in divisions {
        let cs: Vec<String> = d.creatures.iter().map(|&(r, _, l)| format!("{r}/{l}")).collect();
        parts.push(format!("{}:{}:{}:{}", d.source, d.damage, u8::from(d.defender.is_some()), cs.join(",")));
    }
    format!("V\t{game}\t{k}\t{seat}\t{}", parts.join(" "))
}

/// Poses combat damage divisions for `seat` (CR 510.1c, 510.1d, 702.19b, 702.22j, 702.22k) as the contract's
/// `DIVISION`: one `ASSIGN` decision per point, source by source in ascending canonical ref, options the recipient
/// creatures (`b` = ref, `flags` = owner) in ascending ref with no lethal floor; a trampler's defender is offered
/// once every blocker holds its lethal damage from the earlier points. Returns `(division index, per-creature
/// shares, defender share)` in the order posed.
pub fn divide_combat_damage(
    sess: &mut Session,
    seat: u8,
    divisions: &[CombatDivision],
    at: &At,
) -> Vec<(usize, Vec<u32>, u32)> {
    let mut order: Vec<(u16, usize)> = divisions.iter().enumerate().map(|(i, d)| (d.source, i)).collect();
    order.sort_unstable();
    let mut out = Vec::with_capacity(divisions.len());
    for (_, di) in order {
        let d = &divisions[di];
        let recs: Vec<OptRec> = d
            .creatures
            .iter()
            .map(|&(target, owner, _)| OptRec { kind: act::ASSIGN, target, owner, ..OptRec::default() })
            .collect();
        let mut got = vec![0u32; d.creatures.len() + 1];
        for _ in 0..d.damage {
            let lethal_held = d.creatures.iter().enumerate().all(|(i, &(_, _, l))| got[i] >= l);
            let mut offered = recs.clone();
            if lethal_held && let Some(w) = d.defender {
                offered.push(w);
            }
            // Nothing to divide among (no live creature, no defender): the engine's own amounts stand.
            let Some(i) = sess.decide(seat, kind::DIVISION, 0, &offered, at) else { break };
            got[i] += 1;
        }
        let def_share = got.pop().unwrap_or(0);
        out.push((di, got, def_share));
    }
    out
}

/// What `canon_glue::alike` reads of one replacement ability (the engine's `ReplacementDef`), so the test of "one printed
/// ability several times over" is one function the tests can reach.
#[derive(Clone, Copy, Debug, Default)]
pub struct ReplShape<'a> {
    pub hint: &'a str,
    /// The card's text.
    pub text: &'a str,
    /// A zone-change effect (CR 614.6).
    pub zone_change: bool,
    pub optional: bool,
    pub then: bool,
    pub afterward: bool,
    pub damage: bool,
    pub plus: bool,
}

/// Whether the ability spends nothing of its source and asks nothing, as gaussian's `replace::alike::stateless` forms
/// (CR 616.1; `canon.rs` "Replacement order" (b)): plain, or adding tokens to the creation (`plus`, ADD), or an exile that
/// also makes tokens (`then`, EXILE_RIDER; the engine's `then` is a function, so its hint, which names what it does, tells
/// a token rider from another one, or where the hint leaves the token out, the card's text does, [`exile_makes_token`]).
/// "You may", damage and any other rider stay options.
pub fn repl_stateless(s: &ReplShape) -> bool {
    let h = s.hint;
    let makes_tokens = s.zone_change && h.contains("exile") && (h.contains("create") && h.contains("token") || exile_makes_token(s.text));
    !s.optional && !s.damage && !s.afterward && match (s.then, s.plus) {
        (false, false) => true,
        (false, true) => true,
        (true, false) => makes_tokens,
        (true, true) => false,
    }
}

/// Whether the one replacement in `text` exiles, and what follows is that tokens are created and nothing else.
pub fn exile_makes_token(text: &str) -> bool {
    let text = text.to_ascii_lowercase();
    let mut lines = text.lines().filter(|l| l.contains("instead"));
    let Some((line, None)) = lines.next().map(|l| (l, lines.next())) else { return false };
    let Some((_, then)) = line.split_once("exile it instead. when you do, create ") else { return false };
    then.strip_suffix("token.").or_else(|| then.strip_suffix("tokens.")).is_some_and(|t| !t.contains(['.', ',', ';']) && !t.contains(" and ") && !t.contains(" then "))
}

/// Whether the shield or prevention with the debug text `kind` guards an object, or a player other than `me`: it is
/// none of the effects a choice about damage to player `me` is between.
pub fn guards_another(kind: &str, me: u8) -> bool {
    kind.contains("to: Object(") || kind.contains("to: Player(") && !kind.contains(&format!("to: Player(PlayerId({me}))"))
}

/// Whether `text` has a conditional top-card take ("look at / reveal the top card of your library.
/// If it's ..., you may ... into your hand / onto the battlefield"; CR 608.2c-d, 701.20e):
/// `Some(has_followup_may)` where `true` means a second "you may" follows in the same ability.
pub fn looks_top_to_take(text: &str) -> Option<bool> {
    text.lines().find_map(|l| {
        let l = l.to_ascii_lowercase();
        let (_, rest) = l.split_once("look at the top card of your library").or_else(|| l.split_once("reveal the top card of your library"))?;
        let (_, cond) = rest.split_once("if it's ")?;
        let (head, may) = cond.split_once("you may ")?;
        if head.contains('.') {
            return None;
        }
        let first = may.split_once('.').map_or(may, |(s, _)| s);
        (first.contains("into your hand") || first.contains("onto the battlefield")).then(|| may.contains("you may "))
    })
}

/// What a permanent's own text says about how it enters (CR 614.1c, 614.1d), where that is all it says about it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OwnEntry {
    /// "Enters with X counters", the X of its cost (CR 107.3m).
    XCounters,
    /// "Enters tapped unless" and a condition that asks nothing.
    TappedUnless,
    /// "Enters with <n> <kind> counter(s) on it if <cond>" (0=+1/+1, 1=-1/-1, 2=loyalty, 3=charge).
    CountersIf(u8),
}

/// The [`OwnEntry`] of `text`; `None` for any other text, or one with a second clause about entering.
pub fn own_entry(text: &str) -> Option<OwnEntry> {
    let text = text.to_ascii_lowercase();
    let mut about = text.lines().filter(|l| {
        l.contains(" enters with ") || l.contains(" enters tapped") || l.contains(" enters as ") || l.contains("enter as ") || l.starts_with("as ") && l.contains(" enters")
    });
    let Some((line, None)) = about.next().map(|l| (l, about.next())) else { return None };
    let asks = ["you may", "you pay", "you reveal", "you discard", "you sacrifice", "you exile", "you return"];
    if let Some((_, rest)) = line.split_once(" enters with x ") {
        let end = [" counters on it.", " counters on him.", " counters on her."].iter().find_map(|e| rest.strip_suffix(e))?;
        return (!end.contains(['.', ',', '('])).then_some(OwnEntry::XCounters);
    }
    if let Some((_, rest)) = line.split_once(" enters with ") {
        let (before, cond) = rest.split_once(" counter on it if ").or_else(|| rest.split_once(" counters on it if "))?;
        if !cond.ends_with('.') || asks.iter().any(|a| cond.contains(a)) {
            return None;
        }
        let kind = ["+1/+1", "-1/-1", "loyalty", "charge"].iter().position(|k| before.ends_with(k))?;
        return Some(OwnEntry::CountersIf(kind as u8));
    }
    let (_, unless) = line.split_once(" enters tapped unless ")?;
    (unless.ends_with('.') && !asks.iter().any(|a| unless.contains(a))).then_some(OwnEntry::TappedUnless)
}

/// Whether an `OwnEntry::TappedUnless` condition is met from the controller's other battlefield permanents
/// (CR 614.1c, 616.1), for when another tapper also taps the permanent on a probe copy.
pub fn tapped_unless_met(text: &str, other_lands: usize, has_subtype: impl Fn(&str) -> bool) -> bool {
    let text = text.to_ascii_lowercase();
    let Some(unless) = text.lines().find_map(|l| l.split_once(" enters tapped unless ").and_then(|(_, u)| u.strip_suffix('.'))) else {
        return false;
    };
    match unless {
        "you control two or fewer other lands" => other_lands <= 2,
        "you control two or more other lands" => other_lands >= 2,
        _ => unless.strip_prefix("you control ").is_some_and(|rest| {
            fn word(p: &str) -> Option<&str> {
                p.strip_prefix("a ").or_else(|| p.strip_prefix("an ")).filter(|w| !w.is_empty() && w.bytes().all(|b| b.is_ascii_alphabetic()))
            }
            rest.split(" or ").all(|p| word(p).is_some())
                && rest.split(" or ").filter_map(word).any(|w| {
                    let mut b = w.as_bytes().to_vec();
                    b[0] = b[0].to_ascii_uppercase();
                    std::str::from_utf8(&b).is_ok_and(&has_subtype)
                })
        }),
    }
}

/// Follow-up `May` / `ChooseReplacement` answers owed to partner B after a `REPLACE` decision with
/// optional effects (CR 614.1, 616.1, 702.52a): `Apply` answers the chosen source's `May` with yes;
/// `Decline` (`DONE`) answers every declined source's follow-up prompts with no without posing again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PendingReplace<K> {
    Apply { seat: u8, source: K },
    Decline { seat: u8, remaining: Vec<K> },
}

impl<K: Copy + Eq> PendingReplace<K> {
    /// Consumes a follow-up `May` for `(seat, source)`: `Some(yes)` or `None` (clearing stale state).
    pub fn take_may(slot: &mut Option<Self>, seat: u8, source: K) -> Option<bool> {
        match slot.take()? {
            Self::Apply { seat: s, source: want } if s == seat && want == source => Some(true),
            Self::Decline { seat: s, mut remaining } if s == seat => {
                let pos = remaining.iter().position(|&x| x == source)?;
                remaining.remove(pos);
                if !remaining.is_empty() {
                    *slot = Some(Self::Decline { seat: s, remaining });
                }
                Some(false)
            }
            _ => None,
        }
    }

    /// Consumes a follow-up `ChooseReplacement` while declining `DONE`; clears stale state on mismatch.
    pub fn take_choose(slot: &mut Option<Self>, seat: u8, sources: &[K]) -> Option<usize> {
        if let Some(Self::Decline { seat: s, remaining }) = slot.as_ref()
            && *s == seat
            && let Some(idx) = sources.iter().position(|x| remaining.contains(x))
        {
            return Some(idx);
        }
        *slot = None;
        None
    }
}

/// The order in which objects made during play take their refs (`canon.rs` "Object ref"), as places in `made`: `(object id,
/// name)`, ids rising. Objects with ids next to each other were made by one event (anything put on the stack in between
/// takes an id of its own); they are numbered kind by kind, the kinds in the order they were first made.
pub fn creation_order(made: &[(u32, String)]) -> Vec<usize> {
    let mut order: Vec<usize> = Vec::with_capacity(made.len());
    let mut at = 0;
    while at < made.len() {
        let run = (at + 1..made.len()).take_while(|&i| made[i].0 == made[i - 1].0 + 1).count() + 1;
        let first = |i: usize| (at..i).find(|&j| made[j].1 == made[i].1).unwrap_or(i);
        let mut of: Vec<usize> = (at..at + run).collect();
        of.sort_by_key(|&i| first(i));
        order.extend(of);
        at += run;
    }
    order
}

/// What a pick of permanents to untap offers of those partner B would take: the tapped ones, since no other can be untapped
/// (CR 701.26b, 608.2d). `Err`: it must take one and none is tapped, so that one is taken unasked and nothing changes.
pub fn untap_picks(addable: &[bool], tapped: &[bool], complete: bool) -> Result<Vec<bool>, usize> {
    let open: Vec<bool> = addable.iter().zip(tapped).map(|(&a, &t)| a && t).collect();
    match addable.iter().position(|&a| a) {
        Some(first) if !complete && !open.contains(&true) => Err(first),
        _ => Ok(open),
    }
}

/// Damage of one source to one target, dealt or prevented; `shielded` where the shield asked about prevents it.
pub struct ShieldHit<S, T> {
    pub source: S,
    pub target: T,
    pub amount: u32,
    pub shielded: bool,
}

/// The damage each of `cards` deals to the target whose shield is split among them (CR 615.7), where the first of them was
/// answered: the shield prevents that one's damage there, and all of them damage it. One source can shield several
/// permanents, of several players too, so what it prevents first may be another's. `None` where no target fits, or two do.
pub fn shield_split<S: Copy + Eq, T: Copy + Eq>(hits: &[ShieldHit<S, T>], cards: &[S]) -> Option<Vec<u32>> {
    let first = *cards.first()?;
    let mut found: Option<(T, Vec<u32>)> = None;
    for h in hits.iter().filter(|h| h.shielded && h.source == first) {
        let dealt = |c: S| hits.iter().filter(|o| o.source == c && o.target == h.target).map(|o| o.amount).sum::<u32>();
        let all: Vec<u32> = cards.iter().map(|&c| dealt(c)).collect();
        if all.contains(&0) || found.as_ref().is_some_and(|f| f.0 == h.target) {
            continue;
        }
        if found.replace((h.target, all)).is_some() {
            return None;
        }
    }
    found.map(|f| f.1)
}

/// The splits partner B's order of whole sources reaches (CR 615.7) of a shield with `left`, over `(source, damage)` in
/// ascending ref: for each the order that reaches it, the sources prevented whole first and in ascending ref
/// (`canon.rs` "Replacement order"), and how much of each source's damage it prevents, by source.
pub fn shield_ways(by_ref: &[(usize, u32)], left: u32) -> Vec<(Vec<usize>, Vec<u32>)> {
    let mut ways = Vec::new();
    for set in 0u32..1 << by_ref.len() {
        let whole = |k: usize| set >> k & 1 != 0;
        let spent: u32 = (0..by_ref.len()).filter(|&k| whole(k)).map(|k| by_ref[k].1).sum();
        let part = (0..by_ref.len()).filter(|&k| !whole(k) && spent < left && by_ref[k].1 > left - spent);
        let ends = part.map(Some).chain((spent == left || whole_set(set, by_ref.len()) && spent < left).then_some(None));
        for end in ends {
            let mut order: Vec<usize> = (0..by_ref.len()).filter(|&k| whole(k)).chain(end).collect();
            let mut x = vec![0; by_ref.len()];
            for &k in &order {
                x[by_ref[k].0] = if end == Some(k) { left - spent } else { by_ref[k].1 };
            }
            order.extend((0..by_ref.len()).filter(|&k| !whole(k) && end != Some(k)));
            ways.push((order.into_iter().map(|k| by_ref[k].0).collect(), x));
        }
    }
    ways
}

fn whole_set(set: u32, n: usize) -> bool {
    set + 1 == 1 << n
}

/// A replacement option's hint without the number of equal effects that stand behind it, and that number (1 where none is
/// written). `None` where the hint speaks of identical effects but no number of two or more can be read.
pub fn identical_effects(hint: &str) -> Option<(&str, usize)> {
    let Some(head) = hint.strip_suffix(" identical effects)") else {
        return (!hint.contains("identical effects")).then_some((hint, 1));
    };
    let (base, n) = head.rsplit_once(" (")?;
    n.parse().ok().filter(|&n| n >= 2).map(|n| (base, n))
}

/// The object that names an effect of an ability there several times over (`canon.rs` "Replacement order"): of `copies`,
/// the ref of each object that has it under one controller, the lowest. `None` where the option stands for more effects
/// (`n`) than there are copies, or for two or more while another card or controller has the same ability (`others`): which
/// effects it stands for is then not known.
pub fn first_copy(copies: &[u16], n: usize, others: bool) -> Option<usize> {
    if copies.len() < n || (n > 1 && others) {
        return None;
    }
    (0..copies.len()).min_by_key(|&i| copies[i])
}

/// The first of each group of twins among `n` items, in order.
pub fn without_twins(n: usize, twins: &dyn Fn(usize, usize) -> bool) -> Vec<usize> {
    let mut kept: Vec<usize> = Vec::new();
    for i in 0..n {
        if !kept.iter().any(|&j| twins(j, i)) {
            kept.push(i);
        }
    }
    kept
}

/// Poses a `REPLACE` decision (CR 616.1, 614.1, 702.52a, 121.6): one `act::REPLACE` per candidate
/// `(source_ref, owner)` targeting `affected` (`b`), plus `act::DONE` when `all_optional` is true.
/// Returns `Some(i)` for the chosen candidate index, or `None` for `DONE`.
pub fn decide_replace(sess: &mut Session, seat: u8, sources: &[(u16, Option<u8>)], affected: u16, all_optional: bool, at: &At) -> Option<usize> {
    if sources.is_empty() {
        return None;
    }
    let mut recs: Vec<OptRec> = sources.iter().map(|&(source, owner)| OptRec { kind: act::REPLACE, source, target: affected, owner, ..OptRec::default() }).collect();
    if all_optional {
        recs.push(OptRec::new(act::DONE));
    }
    let i = sess.decide(seat, kind::REPLACE, 0, &recs, at).unwrap_or(0);
    (i < sources.len()).then_some(i)
}

/// Whether card rules text holds an optional draw replacement (CR 614.1, 121.6, 702.52a):
/// its own `dredge N` keyword (not "have dredge N") or one sentence with "would draw", "may" and "instead".
pub fn is_optional_draw_replacement(text: &str) -> bool {
    let lo = text.to_ascii_lowercase();
    let has_dredge = lo.lines().any(|l| {
        let l = l.split('(').next().unwrap_or(l);
        !l.contains("have dredge ") && l.split(',').any(|p| p.trim().strip_prefix("dredge ").and_then(|r| r.as_bytes().first()).is_some_and(u8::is_ascii_digit))
    });
    has_dredge || lo.split(['\n', '.']).any(|s| {
        let s = s.split('(').next().unwrap_or(s);
        s.contains("would draw") && s.contains("instead") && s.contains(" may ")
    })
}

/// Whether a permanent's text gives its controller a static permission to cast spells from the hand without
/// paying their mana costs (CR 118.9, 601.2b): the glue's one granted cast that has a field in the record (`CAST`,
/// `x = 1`, the card's first alternative cost). A spell that is only free once (a trigger, an effect's "you may
/// cast it without paying") is not that permission, which the verb "cast" over "spells" and "your hand" tells.
pub fn grants_free_hand_cast(text: &str) -> bool {
    let t = text.to_ascii_lowercase();
    t.contains("cast spells from your hand without paying their mana costs")
        || t.contains("cast spells from your hand without paying their mana cost")
}

/// Whether target instance `instance` (0-based, in rules-text order) of `text` is an "other target",
/// "another target" or "third target" clause (CR 115.3, 601.2c): a later instance that excludes the
/// objects or players chosen for the spell's earlier instances of "target". Parenthetical reminder text
/// and quoted granted-ability text are skipped, as are non-slot references to the word "target"
/// ("the target", "that target", "each target", "single target", "new target", "its target",
/// "same target", "spell's target", "a target").
pub fn target_excludes_earlier(text: &str, instance: usize) -> bool {
    let mut in_parens = 0usize;
    let mut in_quotes = false;
    let mut prev = String::new();
    let mut word = String::new();
    let mut seen = 0usize;
    let flush = |word: &mut String, prev: &mut String, seen: &mut usize| -> Option<bool> {
        if word.is_empty() {
            return None;
        }
        let hit = if word == "target" {
            let non_slot = matches!(
                prev.as_str(),
                "the" | "that" | "each" | "single" | "new" | "its" | "same" | "spell's" | "a"
            );
            if non_slot {
                None
            } else {
                let idx = *seen;
                *seen += 1;
                (idx == instance).then_some(idx > 0 && matches!(prev.as_str(), "other" | "another" | "third"))
            }
        } else {
            None
        };
        std::mem::swap(prev, word);
        word.clear();
        hit
    };
    for ch in text.chars() {
        if ch == '(' && !in_quotes {
            if let Some(hit) = flush(&mut word, &mut prev, &mut seen) {
                return hit;
            }
            in_parens += 1;
            continue;
        }
        if ch == ')' && !in_quotes && in_parens > 0 {
            in_parens -= 1;
            continue;
        }
        if ch == '"' && in_parens == 0 {
            if let Some(hit) = flush(&mut word, &mut prev, &mut seen) {
                return hit;
            }
            in_quotes = !in_quotes;
            continue;
        }
        if in_parens > 0 || in_quotes {
            continue;
        }
        if ch.is_ascii_alphanumeric() || ch == '\'' || ch == '\u{2019}' {
            word.push(if ch == '\u{2019}' { '\'' } else { ch.to_ascii_lowercase() });
        } else {
            if let Some(hit) = flush(&mut word, &mut prev, &mut seen) {
                return hit;
            }
            if matches!(ch, '.' | '\n' | ';' | ':' | ',' | '•' | '—') {
                prev.clear();
            }
        }
    }
    flush(&mut word, &mut prev, &mut seen).unwrap_or(false)
}

/// Which target candidates (by canonical ref, `None` for unencodable targets kept for F4) survive a
/// spell cast's targeting filters: drops the spell itself when `self_ref` is given (CR 115.5) and, when
/// `exclude_prior` is true, drops every target already chosen for an earlier instance of the same spell
/// (CR 115.3, 601.2c).
pub fn filter_cast_targets(cand_refs: &[Option<u16>], self_ref: Option<u16>, prior_refs: &[u16], exclude_prior: bool) -> Vec<bool> {
    let self_ref = self_ref.filter(|&r| r != REF_NONE);
    cand_refs
        .iter()
        .map(|&r| match r {
            Some(r) if Some(r) == self_ref => false,
            Some(r) if exclude_prior && prior_refs.contains(&r) => false,
            _ => true,
        })
        .collect()
}
