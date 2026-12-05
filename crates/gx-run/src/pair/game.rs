//! One four-seat Commander game between four [`Arm`]s, and the decks every
//! game plays.
//!
//! The shape is `gx-policy`'s `tests/game/harness.rs`: `start`, the legal
//! list of a posed decision, `apply`, the turn. What this adds is the
//! harness's own bookkeeping: the decision count, whether the game ended or
//! hit the cap, the winners and the left mask, and the decision at which each
//! seat's `left` bit first appeared (the place's leave order).
//!
//! A stall — an `apply` error or a `Halt` — is returned as a reason, never as
//! a score.

use std::path::{Path, PathBuf};

use gx_bench::real::Missing;
use gx_bench::real::RealBook;
use gx_bench::real_cmdr::link::{self, List, Pool};
use gx_bench::real_cmdr::names::{self, Line, Resolved, Section};
use gx_bench::real_cmdr::standins::{Stock, stand_in};
use gx_bench::real_cmdr::{self};
use gx_core::control::game::{Options, Setup};
use gx_core::control::{Ctx, Decision, Env, Outcome, StoreRng, apply, commander, step};
use gx_core::legal;
use gx_encode::facts::CardFacts;
use gx_policy::Ctx as PolCtx;
use gx_policy::seed::decision_seed;
use gx_prog::format::{FORMATS, FormatId};
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::d13_multiplayer::SeatHeader;
use gx_state::store::n4;

use crate::pair::arm::{Arm, Pos};

/// The store the four-seat layout is built for.
pub type St = n4::Store;
/// Its `derived` buffer.
pub type Dv = n4::Derived;
/// Seats of the four-seat layout.
pub const N: usize = n4::N;
/// The format row every game plays.
const FORMAT: u8 = FormatId::Commander as u8;
/// Where the header keeps the seats that left (CR 800.4a).
const LEFT: usize = core::mem::offset_of!(SeatHeader, left);
/// Where it keeps `GameOver`'s winners (CR 104.2).
const WINNERS: usize = core::mem::offset_of!(SeatHeader, winners);

/// Where a run's four deck lists came from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    /// `gx-bench`'s fixed Commander decks, the ones the benches play.
    Fixed,
    /// Four `.ids.tsv` files under a directory, by file stem.
    Lists(Vec<String>),
}

/// The four decks a run plays and the program they are linked into.
pub struct Tables {
    /// The program: only the four decks' cards, ids dense from 1.
    pub book: RealBook,
    /// Each deck's library, commander not included.
    pub decks: [Vec<u16>; N],
    /// Each deck's commander.
    pub commanders: [u16; N],
    /// Where the lists came from, for the output header.
    pub source: Source,
    /// The printed card facts of every card of `book`, built once per run
    /// (SRCH-WALK1) and borrowed by every seat of every game.
    pub facts: CardFacts,
}

/// The facts table of `book`, one allocation pair for the run.
fn facts_of(book: &RealBook) -> CardFacts {
    let cards = u16::try_from(book.len()).unwrap_or(u16::MAX);
    CardFacts::build(book, cards)
}

/// What a played game left behind, in the form the scoring reads it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Played {
    /// Decisions answered and applied.
    pub decisions: u64,
    /// The game reached its end (CR 104.1) rather than the cap.
    pub over: bool,
    /// The game was still posing decisions at the cap.
    pub capped: bool,
    /// `GameOver`'s winners mask; 0 on a draw (CR 104.4a).
    pub winners: u8,
    /// The seats that left (CR 800.4a).
    pub left: u8,
    /// The decision count after the apply that first showed each seat's
    /// `left` bit; `None` for a seat still in the game.
    pub left_at: [Option<u64>; N],
}

fn missing(m: &Missing) -> String {
    match m {
        Missing::Absent => format!(
            "the pinned card release is absent: {}",
            gx_front::ogram::ABSENT
        ),
        Missing::Broken(e) => format!("the pinned card release cannot be read: {e}"),
    }
}

/// The four Commander decks `gx-bench`'s benches play.
pub fn fixed() -> Result<Tables, String> {
    let c = real_cmdr::load_fixed().map_err(|m| missing(&m))?;
    Ok(Tables {
        facts: facts_of(&c.book),
        book: c.book,
        decks: c.decks,
        commanders: c.commanders,
        source: Source::Fixed,
    })
}

/// The four `.ids.tsv` deck lists under `dir`, sorted by file name and linked
/// into one program the way `gx-bench`'s M1 verdict links them.
///
/// With `standins`, a card that does not compile is replaced by a stand-in
/// from the pool before the link, as the `play` runner's `standins = true`
/// does (`gx_bench::real_cmdr::standins`); a card with no stand-in is still a
/// refusal. Without it the lists link as written or not at all.
pub fn lists(dir: &Path, standins: bool) -> Result<Tables, String> {
    let mut found: Vec<(String, PathBuf)> = Vec::new();
    let entries = std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    for entry in entries {
        let path = entry.map_err(|e| format!("{}: {e}", dir.display()))?.path();
        let Some(name) = path.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        let Some(stem) = name.strip_suffix(".ids.tsv") else {
            continue;
        };
        found.push((stem.to_owned(), path));
    }
    found.sort();
    if found.len() != N {
        return Err(format!(
            "{}: {N} `.ids.tsv` deck lists are needed, found {}",
            dir.display(),
            found.len()
        ));
    }
    let pool = Pool::load().map_err(|m| missing(&m))?;
    let stock = if standins {
        Some(Stock::load(&pool).map_err(|m| missing(&m))?)
    } else {
        None
    };
    let mut deck_lists = Vec::with_capacity(N);
    for (stem, path) in &found {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        deck_lists.push(match &stock {
            None => list_from_tsv(&text),
            Some(stock) => {
                let stood = stand_in(&resolved(&text), &pool, stock);
                if !stood.complete() {
                    return Err(format!(
                        "deck {stem}: {} card(s) have no stand-in",
                        stood.failures.len()
                    ));
                }
                names::list_of(&stood.lines)
            }
        });
    }
    let linked = link::link(&pool, &deck_lists).map_err(|r| refused(&r))?;
    if linked.decks.len() != N {
        return Err(format!("{} decks linked, {N} needed", linked.decks.len()));
    }
    let format = &FORMATS[FormatId::Commander as usize];
    for (k, _) in found.iter().enumerate() {
        let c: &[u16] = linked.commanders.get(k).map_or(&[], Vec::as_slice);
        if c.len() != 1 {
            return Err(format!(
                "deck {k}: one commander is needed, found {}",
                c.len()
            ));
        }
        if let Err(e) = linked.check(k, format) {
            return Err(format!("deck {k}: {e:?}"));
        }
    }
    let decks: [Vec<u16>; N] = core::array::from_fn(|k| linked.decks[k].clone());
    let commanders: [u16; N] = core::array::from_fn(|k| linked.commanders[k][0]);
    Ok(Tables {
        facts: facts_of(&linked.book),
        book: linked.book,
        decks,
        commanders,
        source: Source::Lists(found.into_iter().map(|(stem, _)| stem).collect()),
    })
}

/// A `.ids.tsv` file's lines as resolved lines, the form a stand-in pass
/// reads: every line already carries its Oracle id.
fn resolved(text: &str) -> Vec<Resolved> {
    names::ids_tsv(text)
        .into_iter()
        .enumerate()
        .map(|(row, (count, id, section))| Resolved {
            line: Line {
                count,
                name: String::new(),
                section,
                at: row as u32 + 1,
            },
            oracle: Some(id),
            by_name: false,
            disagree: false,
            nearest: Vec::new(),
        })
        .collect()
}

/// A deck list from a `.ids.tsv` file: `count`, Oracle id, `commander` or not.
fn list_from_tsv(text: &str) -> List {
    let mut list = List::default();
    for (count, id, section) in names::ids_tsv(text) {
        match section {
            Section::Commander => {
                let copies = count.min(link::MAX_DECK + 1) as usize;
                list.commanders.extend(core::iter::repeat_n(id, copies));
            }
            Section::Main => list.main.push((id, count)),
        }
    }
    list
}

/// The link refusal: how many cards, how many reasons, the eight that block
/// the most. Never a card name.
fn refused(r: &link::Refused) -> String {
    let mut reasons: Vec<(&String, &usize)> = r.by_reason.iter().collect();
    reasons.sort_by(|a, b| b.1.cmp(a.1).then_with(|| a.0.cmp(b.0)));
    let top: Vec<String> = reasons
        .iter()
        .take(8)
        .map(|(k, n)| format!("{k}={n}"))
        .collect();
    format!(
        "link refused: {} cards blocked by {} reasons; most: {}",
        r.cards.len(),
        r.by_reason.len(),
        top.join(" ")
    )
}

/// The legal list of `dec`: the `Scratch`'s posed list when it still holds
/// it, else a fresh listing.
fn list_codes(
    x: &mut Scratch,
    g: &mut St,
    d: &mut Dv,
    program: &dyn gx_view::ce::part::Program,
    dec: &Decision,
) -> Vec<u32> {
    if let Some(codes) = legal::posed(&*x, &*g, dec) {
        return codes.to_vec();
    }
    let mut src = StoreRng;
    let mut env = Env::new(&mut src, program, &mut *x);
    let mut log = ();
    let mut cx = Ctx::<NoJournal, (), St, StoreRng>::new(&mut *g, &mut *d, &mut log, &mut env);
    let Some(f) = cx.frame(dec.frame) else {
        return Vec::new();
    };
    let mut out = vec![0u32; usize::from(dec.count)];
    let mut sink = legal::Sink::all(&mut out);
    legal::enumerate(&mut cx, f, dec.kind, &mut sink);
    out
}

/// Starts `seed`'s game over `t`'s decks and steps it to its first decision.
fn start(
    t: &Tables,
    g: &mut St,
    d: &mut Dv,
    x: &mut Scratch,
    program: &dyn gx_view::ce::part::Program,
) -> Result<Decision, String> {
    let decks: [&[u16]; N] = core::array::from_fn(|i| t.decks[i].as_slice());
    let cmds: [&[u16]; N] = core::array::from_fn(|i| core::slice::from_ref(&t.commanders[i]));
    let setup = Setup {
        decks: &decks,
        life: commander::starting_life(FORMAT, N).unwrap_or(40),
        format: FORMAT,
    };
    let mut src = StoreRng;
    let mut env = Env::new(&mut src, program, &mut *x);
    let mut log = ();
    let mut cx = Ctx::<NoJournal, (), St, StoreRng>::new(&mut *g, &mut *d, &mut log, &mut env);
    commander::start_with(&mut cx, &setup, &cmds, Options { autopay: true })
        .map_err(|e| format!("start refused: {e:?}"))?;
    let mut src = StoreRng;
    let mut env = Env::new(&mut src, program, &mut *x);
    match step::<NoJournal, (), St, StoreRng>(&mut *g, &mut *d, &mut (), &mut env) {
        Ok(Outcome::Decision(dec)) => Ok(dec),
        Ok(other) => Err(format!("no first decision: {other:?}")),
        Err(e) => Err(format!("first step refused: {e:?}")),
    }
}

/// Records the `left` bit of every seat that newly showed it, at this many
/// decisions applied.
fn note_left(g: &St, decisions: u64, at: &mut [Option<u64>; N]) {
    let mask = g.header.seat_fields[LEFT];
    for (s, slot) in at.iter_mut().enumerate() {
        if mask & (1 << s) != 0 && slot.is_none() {
            *slot = Some(decisions);
        }
    }
}

/// Plays `seed`'s game to its end or to `cap` decisions, `arms` seated by
/// seat index. Each arm is reset for its own seat first.
///
/// `Err` is a stall: an `apply` error or a `Halt`, with its reason.
pub fn play(
    t: &Tables,
    seed: u64,
    arms: &mut [Box<dyn Arm + '_>; N],
    cap: u64,
) -> Result<Played, String> {
    for (s, a) in arms.iter_mut().enumerate() {
        a.reset(seed, s as u8);
    }
    let program: &dyn gx_view::ce::part::Program = &t.book;
    let mut g = Box::new(St::EMPTY);
    g.set_rng(&Xoshiro256::from_seed(seed));
    let mut d = Box::new(Dv::ZERO);
    let mut x = Box::new(Scratch::ZERO);
    let mut dec = start(t, &mut g, &mut d, &mut x, program)?;
    let mut ordinal = [0u32; N];
    let mut left_at = [None; N];
    let mut decisions = 0u64;
    let over;
    loop {
        if decisions >= cap {
            over = false;
            break;
        }
        let seat = usize::from(dec.answerer);
        let turn = g.turn_plan.turn_no;
        let codes = list_codes(&mut x, &mut g, &mut d, program, &dec);
        if codes.is_empty() {
            return Err(format!(
                "no legal answer at decision {decisions} ({} posed)",
                dec.count
            ));
        }
        let cx = PolCtx {
            seed: decision_seed(seed, dec.answerer, u64::from(ordinal[seat])),
            seat: dec.answerer,
            ordinal: ordinal[seat],
            turn,
        };
        let i = {
            let mut pos = Pos {
                g: &mut g,
                d: &mut d,
                x: &mut x,
                program,
                facts: Some(&t.facts),
            };
            arms[seat].answer(&mut pos, &dec, &codes, &cx)
        };
        ordinal[seat] = ordinal[seat].saturating_add(1);
        decisions += 1;
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, program, &mut *x);
        let o = match apply::<NoJournal, (), St, StoreRng>(
            &mut g,
            &mut d,
            &mut (),
            &mut env,
            dec.tag,
            i,
        ) {
            Ok(o) => o,
            Err(e) => return Err(format!("apply refused at decision {decisions}: {e:?}")),
        };
        note_left(&g, decisions, &mut left_at);
        match o {
            Outcome::Decision(next) => dec = next,
            Outcome::Over => {
                over = true;
                break;
            }
            Outcome::Halt(k) => {
                return Err(format!("halted at {k:?} after {decisions} decisions"));
            }
        }
    }
    Ok(Played {
        decisions,
        over,
        capped: !over,
        winners: g.header.seat_fields[WINNERS],
        left: g.header.seat_fields[LEFT],
        left_at,
    })
}
