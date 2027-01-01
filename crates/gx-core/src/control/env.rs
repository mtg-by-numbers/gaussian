//! `gx-core::control::env`: the caller's environment for one game (W3-1)
//! and the one `FramePush` writer.
//!
//! Design: [04-control-stack.md](../../../../docs/hld/04-control-stack.md) "Algorithms"; D2, D5, D7.

use gx_state::event::emit::{NO_BODY, frame, frame_bytes};
use gx_state::event::{EmitStore, Event, EventKind as K, emit};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::d10_combat::{FlowArc, FlowNode};
use gx_view::derive::{Program, PullCx, ReplBuf, WorkParts};

use super::{FrameKind, MAX_FLAGS, StepError};

/// The caller's working environment for one game (D2, D5, W3-1): the
/// chance source every random result is drawn from, the program and the
/// whole `Scratch` split into its regions. One `Env` is passed by `&mut` to
/// [`step`] and [`apply`]; every frame handler reaches it through
/// [`Ctx::env`]. Nothing in it outlives the caller's buffers.
pub struct Env<'a, C> {
    /// Random results (03 "Randomness"): `Rng` reads the store's own
    /// generator, `Tape` and `Search` supply them.
    pub chance: &'a mut C,
    /// The legal list (04 "Data").
    pub legal: &'a mut [u32],
    /// The legal list's tag.
    pub legal_tag: &'a mut [u8; 16],
    /// Payload staging: shuffle orders, multi-object lists (03).
    pub staging: &'a mut [u16],
    /// Batch phase 1 staged rows (03): exec's `Work`.
    pub staged: &'a mut [Event],
    /// Loop-check ranks (04).
    pub ranks: &'a mut [u32],
    /// Combat solver flow nodes (10, `Scratch`).
    pub nodes: &'a mut [FlowNode],
    /// Combat solver flow arcs (10, `Scratch`).
    pub arcs: &'a mut [FlowArc],
    /// The program and the derive walk regions: views are pulled through it.
    pub derive: PullCx<'a>,
    /// Capacity stalls this environment met (04 "Failure modes", W3-9).
    pub stalls: u32,
    /// Mana sources the potential counted by their first ability only (05
    /// "Mana potential"): past `mana::FLEX` distinct flex buckets (or 255 in
    /// one bucket), past `mana::MULTI` distinct multi buckets (or 255 in one
    /// bucket), past `mana::ALTS` distinct keys on a multi-unit source, or a
    /// multi-ability source whose alternatives are not single unbranched
    /// constant `ADD_MANA` words. Reported, never a stall: the first ability's
    /// mana is truly available, so no listed cast is unpayable, but a payable
    /// one may go unlisted.
    pub mana_approx: u32,
    /// The card the ability is of whose targets are looked for before it is on the stack
    /// (`gx_prog::filter::FilterCx::origin`; CR 607.5), 0 for none.
    pub asker: u32,
    /// A potential walk met a mana ability whose cost includes mana (CR
    /// 605.1a): the walk then reads the coupled sources
    /// (`activate::potential::coupled`). Scratch, set and read within a walk:
    /// `!lowest` and `highest + 1` of the slots it was noted for (zero: none),
    /// so `fill` reads only the slots between.
    pub coupled_seen: [u16; 2],
    /// A ready test read an activation condition of an ability (CR 602.5b;
    /// `activate::costs::requires`). Scratch, sticky: a walk that fills a
    /// listing's potential clears and restores it (`activate::try_potential_met`,
    /// `cast::list_help::cells_only`); the priority listing reads it after its
    /// casts and clears it, and `cast::castable` reads it, so a cast
    /// from the graveyard or a hand is walked again with its card on the stack
    /// only when some condition was read (`cast::list_help::hold`, CR 601.2a).
    pub cond_read: bool,
    /// A walk read something the move of a card being cast changes whatever the
    /// board reads: a condition's count of a hand or of exile (the zones a cast
    /// card leaves, `activate::costs::requires`), a graveyard total, or a mana
    /// amount or branch counted from the game (`activate::potential::branch`).
    /// Scratch, sticky like [`cond_read`](Self::cond_read): a walk that fills a
    /// listing's potential takes it, notes its own as `Met::always` and restores
    /// it, so a hand cast is walked again with its card on the stack whenever a
    /// condition was read (`cast::list_help::hold`, CR 601.2a).
    pub cond_always: bool,
    /// The characteristics those conditions and the cost legs' ready tests read
    /// (D12 `chars_reads`; `activate::costs::payable_without`), taken
    /// and noted like [`cond_always`](Self::cond_always) as `Met::fields`: a
    /// characteristic the move of a card from a hand cannot change
    /// (`gx_view::chars::hand_stack_writes`) keeps the condition's answer.
    pub cond_fields: gx_state::event::chars_field::FieldMask,
    /// A cast restriction read a step-dependent combat window or "when attacked
    /// this step" check (`cast::turn_bound::allows`, CR 506.8, 508.1). Scratch,
    /// cleared and read per priority listing so `cast_cand` marks its memo
    /// step-exact.
    pub step_read: bool,
    /// Cached `(seat, stamp, sorcery_flag)` for the active `priority::enumerate`
    /// pass (`stamp == 0` outside a pass or after any store mutation).
    pub(in crate::control) listing_memo: (u8, u32, u8),
    /// What the questions to the payment judge of one listing share (`question::listing`).
    pub(in crate::control) judge: super::question::listing::Listing,
    /// While set, a mana ability's forage leg counts nothing (CR 701.61a;
    /// `activate::potential::legs::yard`): a delve or convoke cast is tested
    /// again as if no forage leg were there (`cast::convoke::forage`).
    pub forage_off: bool,
    /// Scratch, sticky: a forage leg of a walk took graveyard cards; the delve
    /// and convoke test clears it and reads it (`cast::convoke::forage`).
    pub forage_took: bool,
    /// How mana may be spent on the one card that an effect lets be cast as it resolves, while that cast is asked about
    /// (CR 608.2g, 609.4b); `cast::origin::top_permit::any_type` reads it for every price. Once it is a spell its frame
    /// says it.
    pub(in crate::control) spend_for: super::cast::Spend,
    /// Scratch, sticky: a ready test or a walk left out a mana ability that the payment itself
    /// could make usable, or that a walk does not count: a cost that takes more graveyard cards
    /// than there are (CR 404.2, 601.2g), or mana beside something no walk pairs with it. A walk
    /// that fills a listing's potential takes it, notes its own as `Met::left_out`, restores it.
    pub left_out: super::activate::Left,
    /// How many objects the last count of a cast's help met, convoke, improvise or delve
    /// (`convoke::units_slow`); `u32::MAX` when none was made. Whoever reads it takes it.
    pub helpers: u32,
    /// What a potential walk's hand legs make mana for, while a listing asks
    /// about a cast or an activation that has not begun
    /// (`activate::potential::legs::held`, CR 601.2a, 601.2h); else the frame
    /// stack says.
    pub(in crate::control) hand_for: super::activate::HandFor,
    /// A card that is cast for the cost of a permission or of an effect rather than its mana cost, and the place of
    /// that cost, while the cast is asked about or begun (`cast::origin::ruled`; CR 118.9, 608.2g).
    pub(in crate::control) cost_for: Option<(u16, super::cast::RecAt)>,
    /// The part that is no mana of the alternative cost that a card is asked about for, while the question names no other
    /// way than its own (`cast::twice::placed`; CR 118.9, 601.2h).
    pub(in crate::control) leg_for: Option<(u16, gx_prog::spell::Leg)>,
    /// A card that is not a spell yet, and the word of optional costs (`cast_flags`) that it is asked about with
    /// (`cast::required_cost::as_paid`; CR 601.2b, 601.2f).
    pub(in crate::control) option_for: Option<(u16, u16)>,
    /// The hand cards kept while [`hand_for`](Self::hand_for) is `Kept`.
    pub(in crate::control) hand_kept: Option<super::activate::held::Held>,
    /// The packed search has the rules code make a step whose picks its plan names
    /// (`question::packed::steps`): the lists of its costs and of the colours of its mana leave
    /// nothing out, so no payment is looked for inside the one that is.
    pub(in crate::control) planned: bool,
    /// Scratch: whether the parts of a cost that an instruction makes can be paid is asked, before that payment
    /// has a frame (`activate::cost_only`), so what they take is caused by what resolves (CR 608.2c).
    pub(in crate::control) made_cost: bool,
    /// `Program::has_restricted_mana`, read once when the environment is
    /// built so a listing test reads a bool, not a dyn call per card.
    pub restricted_mana: bool,
    /// Whether restricted mana may pay for one copy of a card and not for another
    /// (`Program::mana_tells_copies_apart`, or an effect that reaches cards in some zones, CR 611.3a): a
    /// listing then asks about each copy (`cast::castable`).
    pub mana_by_copy: bool,
    /// `Program::has_hand_stack_reads`, read once with it: a cast's listing puts a
    /// card on the stack to judge its targets (CR 601.2c) only when this is true.
    pub reads_hand_stack: bool,
    /// `Program::has_target_totals`, read once with it: the target-total caps
    /// (CR 601.2c) are looked up only when this is true.
    pub target_totals: bool,
    /// `Program::has_flex_pips`, read once with it: a listing and the cast
    /// frame test a bool, so an ordinary program pays no dyn call per card.
    pub flex_pips: bool,
    /// `Program::has_casting` or `has_mode_costs`, read once with it: cast listings and
    /// the payment window test a bool instead of a dyn call per card or window.
    pub has_casting: bool,
    /// `Program::has_cost_mods`, read once with it: tap-pay grant checks test a
    /// bool instead of a dyn call when no face modifies spell costs.
    pub has_cost_mods: bool,
    /// `Program::has_mode_costs`, read once with it (CR 700.2h).
    pub has_mode_costs: bool,
    /// `Program::has_unless_rules`, read once with it: combat's attack and
    /// block tests read a bool instead of a dyn call per candidate
    /// (CR 508.1c, 509.1b).
    pub has_unless_rules: bool,
    /// `Program::has_any_player_abilities`, read once with it: the activation
    /// listing and admission test a bool, and only a program with an ability
    /// any player may activate walks the other seats (CR 602.2).
    pub any_player: bool,
    /// `Program::has_madness`, read once with it: the cast frame reads a madness
    /// cost's `{X}` and designates its alternative cost (CR 702.35b) only when
    /// this is true, so a program with no madness card pays nothing per cast.
    pub has_madness: bool,
    /// `Program::has_run_words`, read once with it: the cast frame and resolution
    /// look for an "X target" run word (CR 601.2c, 608.2b) only when this is true,
    /// so a program with none pays no `run_word` read per cast or target decision.
    pub run_words: bool,
}

impl<'a, C: ChanceSource> Env<'a, C> {
    /// An environment over `chance`, `prog` and the caller's `Scratch`.
    pub fn new<X: CoreScratch + ?Sized>(
        chance: &'a mut C,
        prog: &'a dyn Program,
        scratch: &'a mut X,
    ) -> Self {
        scratch.env(chance, prog)
    }
}

/// Live play's chance source: drawn from the store's own generator
/// (03 "Randomness"), so a live run and its fold agree and replay verifies.
/// It holds no state: it reports no generator of its own, so `exec` draws
/// through an `Rng` over the store header's generator (or the open batch's
/// advance of it) and commits the state after. Its own methods are never
/// reached: a draw with no store to read is refused.
#[derive(Clone, Copy, Debug, Default)]
pub struct StoreRng;

impl ChanceSource for StoreRng {
    const FLAG: gx_state::event::SourceFlag = gx_state::event::SourceFlag::Rng;
    fn chance(
        &mut self,
        _purpose: gx_state::event::Purpose,
        _bound: u32,
    ) -> Result<u32, gx_state::rng::ChanceError> {
        Err(gx_state::rng::ChanceError::BadResult { draw: 0 })
    }
    fn shuffle(&mut self, _order: &mut [u16]) -> Result<(), gx_state::rng::ChanceError> {
        Err(gx_state::rng::ChanceError::BadResult { draw: 0 })
    }
}

/// A `Scratch` the control stack works in (D2): both seat-count layouts.
pub trait CoreScratch {
    /// Splits the buffer into an [`Env`]'s regions.
    fn env<'a, C>(&'a mut self, chance: &'a mut C, prog: &'a dyn Program) -> Env<'a, C>;
    /// The legal list and its tag, read only ([`crate::legal::posed`]).
    fn legal_list(&self) -> (&[u32], &[u8; 16]);
}

macro_rules! core_scratch {
    ($m:ident) => {
        impl CoreScratch for gx_state::scratch::$m::Scratch {
            // Always inlined: as a call it costs 51 instructions each time, 150 a decision of a whole game.
            #[inline(always)]
            fn env<'a, C>(&'a mut self, chance: &'a mut C, prog: &'a dyn Program) -> Env<'a, C> {
                let restricted = prog.has_restricted_mana();
                Env {
                    chance,
                    legal: &mut self.legal,
                    legal_tag: &mut self.legal_tag,
                    staging: &mut self.staging,
                    staged: &mut self.staged,
                    ranks: &mut self.ranks,
                    nodes: &mut self.nodes,
                    arcs: &mut self.arcs,
                    derive: PullCx {
                        prog,
                        work: WorkParts {
                            walk: &mut self.walk,
                            started: &mut self.walk_started,
                            walk_made: &mut self.walk_made,
                            sets: self.walk_members.as_flattened_mut(),
                            grants: &mut self.grants,
                            repl: Some(ReplBuf {
                                ev: &mut self.repl_ev,
                                applied: &mut self.repl_applied,
                            }),
                        },
                    },
                    stalls: 0,
                    mana_approx: 0,
                    asker: 0,
                    coupled_seen: [0; 2],
                    cond_read: false,
                    cond_always: false,
                    cond_fields: 0,
                    step_read: false,
                    listing_memo: (0, 0, 0),
                    judge: $crate::control::question::listing::Listing::new(),
                    forage_off: false,
                    forage_took: false,
                    spend_for: $crate::control::cast::Spend::No,
                    left_out: $crate::control::activate::Left::NONE,
                    helpers: u32::MAX,
                    hand_for: $crate::control::activate::HandFor::Frame,
                    cost_for: None,
                    leg_for: None,
                    option_for: None,
                    hand_kept: None,
                    planned: false,
                    made_cost: false,
                    restricted_mana: restricted,
                    mana_by_copy: restricted
                        && (prog.mana_tells_copies_apart()
                            || prog.side_flags() & gx_prog::side::flag(gx_prog::side::ZONE_SCOPE)
                                != 0)
                        // Engine point: one copy answers for the others.
                        && !gx_state::mutant::on("mana-answer-of-another-copy"),
                    reads_hand_stack: prog.has_hand_stack_reads(),
                    target_totals: prog.has_target_totals(),
                    // Engine point: the side-list is read as absent (CR 107.4e broken).
                    flex_pips: prog.has_flex_pips()
                        && !gx_state::mutant::on("real-flex-pips-unread"),
                    has_casting: prog.has_casting() || prog.has_mode_costs(),
                    has_cost_mods: prog.has_cost_mods(),
                    has_mode_costs: prog.has_mode_costs(),
                    has_unless_rules: prog.has_unless_rules(),
                    any_player: prog.has_any_player_abilities(),
                    has_madness: prog.has_madness(),
                    run_words: prog.has_run_words(),
                }
            }
            fn legal_list(&self) -> (&[u32], &[u8; 16]) {
                (&self.legal, &self.legal_tag)
            }
        }
    };
}
core_scratch!(n2);
core_scratch!(n4);
core_scratch!(n8);

/// A frame push: kind, bytes (header included), stage and header flags.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Push {
    /// Its kind.
    pub kind: FrameKind,
    /// Bytes, header included (padded to 8).
    pub size: usize,
    /// Its first stage.
    pub pc: u16,
    /// Header flags, at most [`MAX_FLAGS`].
    pub flags: u8,
}

/// Pushes frame `p` with `body` packed into `words` (the caller's staging,
/// D2): the one `FramePush` writer, for [`Ctx::push_sized`] and callers with
/// no [`Env`] (`replace::suspend` from `act`). Flags above [`MAX_FLAGS`], a
/// body past the frame or past `words`, or a size past the header's 12 bits
/// are refused before anything is written (Neon-218 F1, F9).
pub fn push_frame<J: Journal, L: FullLog + ?Sized, G: EmitStore>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    words: &mut [u16],
    p: Push,
    body: &[u8],
) -> Result<u16, StepError> {
    let used = g.regions().control.used;
    let size = p
        .size
        .max(frame::HEADER)
        .checked_next_multiple_of(8)
        .filter(|&z| z / 8 <= 0xfff)
        .ok_or(StepError::BadFrame(used))?;
    let n = size - frame::HEADER;
    if body.len() > n || p.flags > MAX_FLAGS {
        return Err(StepError::BadFrame(used));
    }
    let ev = Event::new(K::FramePush, 0)
        .with_b(p.pc as u32)
        .with_c(frame_bytes(p.kind as u8, size, p.flags));
    if body.is_empty() {
        gx_state::event::emit_control::<J, L, G>(g, d, log, &ev.with_a(NO_BODY), &[])?;
    } else {
        let ev = ev.with_a(0);
        match words.get_mut(..n / 2) {
            Some(w) => {
                pack(w, body);
                gx_state::event::emit_control::<J, L, G>(g, d, log, &ev, w)?;
            }
            None => push_big::<J, L, G>(g, d, log, &ev, body, n / 2)?,
        }
    }
    Ok(g.regions().control.top)
}

/// Packs `body` into `w` little-endian, two bytes a word; a word past the
/// body is zero and an odd last byte is its word's low byte.
fn pack(w: &mut [u16], body: &[u8]) {
    let (pairs, odd) = body.as_chunks::<2>();
    let k = pairs.len().min(w.len());
    let (head, tail) = w.split_at_mut(k);
    for (x, p) in head.iter_mut().zip(pairs) {
        *x = u16::from_le_bytes(*p);
    }
    tail.fill(0);
    if let (Some(x), [lo]) = (tail.first_mut(), odd) {
        *x = u16::from(*lo);
    }
}

/// Largest frame body in u16 words: the whole stack at eight seats.
const BIG_WORDS: usize = 6 * gx_state::store::n8::S / 2;

/// A body larger than the caller's staging (an `Sba` frame past S words):
/// the one stack buffer, kept out of every common push (Neon-218 F9).
#[inline(never)]
fn push_big<J: Journal, L: FullLog + ?Sized, G: EmitStore>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    ev: &Event,
    body: &[u8],
    words: usize,
) -> Result<(), StepError> {
    let used = g.regions().control.used;
    let mut buf = [0u16; BIG_WORDS];
    let w = buf.get_mut(..words).ok_or(StepError::BadFrame(used))?;
    pack(w, body);
    emit::<J, L, G>(g, d, log, ev, w)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::pack;

    /// `pack` writes what the byte-at-a-time packing wrote, for every body
    /// and word count up to a few words past each other.
    #[test]
    fn pack_matches_bytewise() {
        let body: [u8; 9] = [1, 2, 3, 4, 5, 6, 7, 8, 9];
        for blen in 0..=body.len() {
            for wlen in 0..7 {
                let b = &body[..blen];
                let mut want = [0xAAAAu16; 7];
                for (i, x) in want[..wlen].iter_mut().enumerate() {
                    let lo = b.get(2 * i).copied().unwrap_or(0);
                    let hi = b.get(2 * i + 1).copied().unwrap_or(0);
                    *x = u16::from_le_bytes([lo, hi]);
                }
                let mut got = [0xAAAAu16; 7];
                pack(&mut got[..wlen], b);
                assert_eq!(got, want, "body {blen} words {wlen}");
            }
        }
    }
}
