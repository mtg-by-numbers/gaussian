//! `gx-server::posed`: the one adapter between a session and the engine's
//! posed-decision interface.
//!
//! A [`Decision`] carries its kind, `topic` and count; its legal list is
//! read from the session's `Scratch` through `legal::posed` (filled once by
//! `step`), and listed again only on a tag miss. Every other module reads
//! a [`Posed`]; codes are decoded with `gx_core::legal::operand`.
//!
//! Each option's stable id is its engine action code (04, "the legal list":
//! class in bits 24 to 31, operand below), so an id names the same action
//! however the list is ordered; the index `apply` takes is found from it.
//!
//! Design: [17-wire-protocol.md](../../../docs/hld/17-wire-protocol.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use gx_core::control::combat::split;
use gx_core::control::{Ctx, Decision, DecisionKind, Env, StoreRng, Topic};
use gx_core::legal::{self, Sink};
use gx_state::journal::NoJournal;
use gx_view::ce::part::Program;

use crate::session::{Dv, Scratch, St};

/// A posed decision and its legal list, listed once.
#[derive(Clone, Debug)]
pub struct Posed {
    /// The engine's decision.
    pub decision: Decision,
    /// Its legal action codes in canonical order: index `i` is `apply`'s `i`.
    pub codes: Vec<u32>,
    /// Which choice a `Choose` decision is (the decision's `topic`).
    pub topic: Topic,
    /// The commander slot when the decision is a commander's move offer: the
    /// 903.9a state-based offer (`StateBased`, listing exactly stay and go)
    /// or the 903.9b replacement (`Replacement`, whose listed entry is the
    /// commander entry). `None` for every other decision.
    pub commander: Option<u16>,
}

impl Posed {
    /// The `apply` index of option id `id`, if listed.
    pub fn index_of(&self, id: u32) -> Option<u16> {
        self.codes
            .iter()
            .position(|&c| c == id)
            .and_then(|i| u16::try_from(i).ok())
    }

    /// `ids` of an answer from seat `seat`: a declaration is a set (CR
    /// 508.1, 509.1), so its ids are put in the order the engine takes
    /// them; the first id not listed is the error. An attack declaration
    /// sorts into option-list order (each id applied moves the cursor past
    /// the options before it). A block declaration sorts by attacker row,
    /// then blocker slot: block options carry no cursor, and while a menace
    /// attacker is owed its second blocker every other row is unlisted
    /// (CR 702.111b, 509.1b), so one attacker's blockers must be adjacent.
    /// Any other decision keeps the order given.
    pub fn declaration_order(&self, seat: u8, ids: &[u32]) -> Result<Vec<u32>, u32> {
        let dec = self.decision;
        let blocks = dec.kind == DecisionKind::DeclareBlockers;
        let attacks = dec.kind == DecisionKind::DeclareAttackers;
        if !(attacks || blocks) || dec.answerer != seat {
            return Ok(ids.to_vec());
        }
        let mut keyed = Vec::with_capacity(ids.len());
        for &id in ids {
            let at = self.index_of(id).ok_or(id)?;
            let key = if !blocks {
                (0, 0, at)
            } else if legal::class_of(id) == legal::class::BLOCK {
                let (slot, row) = split(legal::arg_of(id));
                (row, u32::from(slot), at)
            } else {
                (u32::MAX, 0, at)
            };
            keyed.push((key, id));
        }
        keyed.sort_by_key(|&(k, _)| k);
        Ok(keyed.into_iter().map(|(_, id)| id).collect())
    }
}

/// Decision `dec`'s legal actions: the list `step` left in the session's
/// `Scratch` when its tag still names `dec` (`legal::posed`, no second
/// listing), else one enumeration over the posing frame, as the bench driver
/// does.
pub fn pose(g: &mut St, d: &mut Dv, x: &mut Scratch, prog: &dyn Program, dec: Decision) -> Posed {
    let codes = match legal::posed(x, g, &dec) {
        Some(list) => list.to_vec(),
        None => enumerate(g, d, x, prog, dec),
    };
    let commander = commander_offer(g, d, x, prog, dec, &codes);
    Posed {
        decision: dec,
        codes,
        topic: dec.topic,
        commander,
    }
}

/// The commander a 903.9a or 903.9b offer is about (CR 903.9a, 903.9b),
/// read without engine changes: for `StateBased`, the frame's open return
/// (`commander::open_return`) when the list is exactly stay and go (the
/// legend rule lists slots instead); for `Replacement`, the first listed
/// entry when `repl_index::commander::owner_decides` names it a commander
/// entry. Cost: one frame read or one index entry read, only for those two
/// topics; nothing for any other decision.
fn commander_offer(
    g: &mut St,
    d: &mut Dv,
    x: &mut Scratch,
    prog: &dyn Program,
    dec: Decision,
    codes: &[u32],
) -> Option<u16> {
    use gx_core::legal::{arg_of, class, class_of, code};
    match dec.topic {
        Topic::StateBased => {
            let pair = [code(class::CHOOSE, 0), code(class::CHOOSE, 1)];
            if codes != pair {
                return None;
            }
            let mut src = StoreRng;
            let mut env = Env::new(&mut src, prog, x);
            let mut log = ();
            let mut cx = Ctx::<NoJournal, (), St, StoreRng>::new(g, d, &mut log, &mut env);
            let f = cx.frame(dec.frame)?;
            gx_core::control::commander::open_return(&mut cx, f).map(|(_, slot)| slot)
        }
        Topic::Replacement => {
            let first = codes.iter().find(|&&c| class_of(c) == class::CHOOSE)?;
            let i = (arg_of(*first) & 0x7fff) as usize;
            let idx = gx_view::repl_index::read(&*d).ok()?;
            let e = idx.entry(i);
            if !gx_view::repl_index::commander::owner_decides(&e) {
                return None;
            }
            let slot = gx_state::store::ObjRef::from_u32(e.source).slot;
            Some(slot)
        }
        _ => None,
    }
}

fn enumerate(
    g: &mut St,
    d: &mut Dv,
    x: &mut Scratch,
    prog: &dyn Program,
    dec: Decision,
) -> Vec<u32> {
    let mut buf = vec![0u32; usize::from(dec.count)];
    let mut src = StoreRng;
    let mut env = Env::new(&mut src, prog, x);
    let mut log = ();
    let mut cx = Ctx::<NoJournal, (), St, StoreRng>::new(g, d, &mut log, &mut env);
    // Only what the frame lists, never padding up to `count` (F34).
    let mut n = 0;
    if let Some(f) = cx.frame(dec.frame) {
        let mut sink = Sink::all(&mut buf);
        legal::enumerate(&mut cx, f, dec.kind, &mut sink);
        n = sink.count() as usize;
    }
    buf.truncate(n);
    buf
}
