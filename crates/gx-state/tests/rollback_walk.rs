//! The undo-mark rollback reads each record header once (CR 734.1; 03 "Undo
//! marks", F38): the fused counting walk gives the same restores, keeps, kept
//! orders, mark state and errors as the four-walk reference below, which is
//! the rollback as it stood before the walks were fused.

gx_alloc::install!();

use gx_state::event::{Event, EventKind};
use gx_state::journal::{
    CURSOR_BYTES, Capacity, MarkBuffer, MarkError, MarkHandle, MarkState, UndoRec, region,
};

const LEN: usize = 16384;
const SEG: usize = 128;

type Log = Vec<(u8, u16, u16, u16, Vec<u8>)>;

fn state(top: u16) -> MarkState {
    MarkState {
        top,
        used: top,
        depth: 1,
        cflags: 0,
        decision: [top as u8; 8],
    }
}

fn pad8(n: usize) -> usize {
    (n + 7) & !7
}

/// What a rollback returns or restores: the outcome the two must share.
#[derive(Debug, PartialEq)]
struct Outcome {
    result: Result<(MarkState, usize), MarkError>,
    log: Log,
    keeps: Vec<[u8; 16]>,
    words: Vec<u16>,
}

fn hdr(r: &[u8], at: usize) -> (u8, usize, u16, u16, u16) {
    (
        r[at],
        r[at + 1] as usize,
        u16::from_le_bytes([r[at + 2], r[at + 3]]),
        u16::from_le_bytes([r[at + 4], r[at + 5]]),
        u16::from_le_bytes([r[at + 6], r[at + 7]]),
    )
}

fn size(r: &[u8], at: usize) -> Option<usize> {
    if at + 8 > r.len() {
        return None;
    }
    let (reg, len, ..) = hdr(r, at);
    let s = 8 + if reg == region::KEEP {
        16 * len
    } else {
        pad8(len)
    };
    (reg <= region::LAST && at + s <= r.len()).then_some(s)
}

fn live(b: &MarkBuffer<LEN>, i: usize, t: u16, o: u16) -> bool {
    let owner = u32::from(t) | u32::from(o) << 16;
    let open = (b.used_bytes()[4] as usize).min(4);
    (i..open).any(|j| (j as u32 | b.marks()[j].buffer_at << 8) == owner)
}

/// The rollback before the fusion: count, validate and restore, copy.
fn reference(b: &MarkBuffer<LEN>, i: usize, nk: usize, nw: usize, refuse: usize) -> Outcome {
    let r = &b.used_bytes()[CURSOR_BYTES..];
    let (start, end) = (b.marks()[i].buffer_at as usize, r.len());
    let mut o = Outcome {
        result: Err(MarkError::NoMark),
        log: vec![],
        keeps: vec![],
        words: vec![],
    };
    let (mut at, mut offs) = (start, vec![]);
    let (mut nkeep, mut nwords, mut lv) = (0, 0, false);
    while at < end {
        let Some(s) = size(r, at) else {
            o.result = Err(MarkError::Corrupt(at as u32));
            return o;
        };
        let (reg, len, t, of, _) = hdr(r, at);
        if reg == region::KEEP {
            lv = live(b, i, t, of);
            nkeep += if lv { len } else { 0 };
        }
        if reg == region::KEEP_DATA && lv {
            nwords += len / 2;
        }
        offs.push(at);
        at += s;
    }
    let short = |what, need: usize, free: usize| {
        Err(MarkError::Capacity(gx_state::journal::CapacityExceeded {
            what,
            need: need as u32,
            free: free as u32,
        }))
    };
    if nwords > nw {
        o.result = short(Capacity::KeepOut, nwords, nw);
        return o;
    }
    if nkeep > nk {
        o.result = short(Capacity::KeepOut, nkeep, nk);
        return o;
    }
    for (n, &off) in offs.iter().rev().enumerate() {
        let (reg, len, t, of, ev) = hdr(r, off);
        if !region::is_data(reg) {
            continue;
        }
        if n >= refuse {
            o.result = Err(MarkError::Target(off as u32));
            return o;
        }
        o.log
            .push((reg, t, of, ev, r[off + 8..off + 8 + len].to_vec()));
    }
    let (mut k, mut base, mut w, mut lv) = (0usize, 0usize, 0usize, false);
    for &off in &offs {
        let (reg, len, t, of, _) = hdr(r, off);
        if reg == region::KEEP {
            lv = live(b, i, t, of);
        }
        if !lv {
            continue;
        }
        if reg == region::KEEP_DATA {
            let e = base + t as usize;
            if of == 0 && e < k {
                let c = (w as u32).to_le_bytes();
                let row: &mut [u8; 16] = &mut o.keeps[e];
                *row = Event::from_bytes(row)
                    .with_c(c[0] as u32 | (c[1] as u32) << 8)
                    .to_bytes();
            }
            for p in r[off + 8..off + 8 + len].chunks(2) {
                o.words.push(u16::from_le_bytes([p[0], p[1]]));
                w += 1;
            }
        }
        if reg == region::KEEP {
            base = k;
            for row in r[off + 8..off + 8 + 16 * len].chunks(16) {
                let ev = Event::from_bytes(row.try_into().unwrap());
                let ev = if ev.event_kind() == Some(EventKind::Shuffle) {
                    ev.with_c(0)
                } else {
                    ev
                };
                o.keeps.push(ev.to_bytes());
                k += 1;
            }
        }
    }
    let m = &b.marks()[i];
    o.result = Ok((MarkState::of(m), nkeep));
    o
}

fn actual(b: &MarkBuffer<LEN>, i: usize, nk: usize, nw: usize, refuse: usize) -> Outcome {
    let mut buf = *b;
    let h = MarkHandle(i as u32 | b.marks()[i].buffer_at << 8);
    let mut log: Log = vec![];
    let mut keeps = vec![Event::ZERO; nk];
    let mut words = vec![0u16; nw];
    let mut target = |rec: &UndoRec, prior: &[u8]| {
        if log.len() >= refuse {
            return false;
        }
        log.push((
            rec.region,
            rec.target,
            rec.offset,
            rec.event,
            prior.to_vec(),
        ));
        true
    };
    let result = buf.rollback_kept(h, &mut target, &mut keeps, &mut words);
    let n = result.map_or(0, |x| x.1);
    // Live kept words: the reference counted them from the same bytes.
    let nwords = if result.is_ok() {
        reference(b, i, usize::MAX, nw, usize::MAX).words.len()
    } else {
        0
    };
    Outcome {
        result,
        log,
        keeps: keeps.iter().take(n).map(Event::to_bytes).collect(),
        words: words.iter().take(nwords).copied().collect(),
    }
}

fn data(b: &mut MarkBuffer<LEN>, t: u16, len: usize) {
    let rec = UndoRec {
        region: region::SLOT,
        len: 0,
        target: t,
        offset: t / 2,
        event: t ^ 3,
    };
    b.push(rec, &vec![t as u8; len]).unwrap();
}

fn same(b: &MarkBuffer<LEN>, i: usize, nk: usize, nw: usize, refuse: usize) {
    assert_eq!(
        actual(b, i, nk, nw, refuse),
        reference(b, i, nk, nw, refuse)
    );
}

fn shuffle() -> Event {
    Event::new(EventKind::Shuffle, 2).with_seat(1)
}

#[test]
fn no_keeps() {
    let mut b = MarkBuffer::<LEN>::ZERO;
    b.open(state(1)).unwrap();
    for t in 0..5 {
        data(&mut b, t, 4 * t as usize);
    }
    same(&b, 0, 0, 0, usize::MAX);
    same(&b, 0, 4, 4, usize::MAX);
    same(&b, 0, 0, 0, 2);
    let o = actual(&b, 0, 0, 0, usize::MAX);
    assert_eq!(o.result.unwrap().1, 0);
    assert_eq!(o.log.len(), 5);
}

#[test]
fn keeps_orders_and_nested_marks() {
    let mut b = MarkBuffer::<LEN>::ZERO;
    b.open(state(1)).unwrap();
    data(&mut b, 1, 8);
    b.open(state(2)).unwrap();
    data(&mut b, 2, 3);
    b.push_keep(2, &[shuffle(), Event::new(EventKind::Reveal, 3)])
        .unwrap();
    b.push_keep_data(0, 0, &[3, 1, 2]).unwrap();
    data(&mut b, 3, 16);
    b.open(state(3)).unwrap();
    b.push_keep(4, &[shuffle()]).unwrap();
    b.push_keep_data(0, 0, &[9, 8]).unwrap();
    data(&mut b, 4, 1);
    for i in 0..3 {
        same(&b, i, 8, 8, usize::MAX);
    }
    // Capacity stalls and a refusing target stop identically.
    same(&b, 0, 2, 8, usize::MAX);
    same(&b, 0, 8, 4, usize::MAX);
    same(&b, 1, 0, 0, usize::MAX);
    same(&b, 0, 8, 8, 1);
    assert_eq!(actual(&b, 1, 8, 8, usize::MAX).result.unwrap().1, 3);
    assert_eq!(actual(&b, 0, 8, 8, usize::MAX).words, vec![3, 1, 2, 9, 8]);
    // A closed inner mark's keeps do not come back from the outer one.
    let h = b.newest().unwrap();
    b.close(h).unwrap();
    same(&b, 0, 8, 8, usize::MAX);
    assert_eq!(actual(&b, 1, 8, 8, usize::MAX).result.unwrap().1, 2);
}

#[test]
fn more_than_seg_records() {
    for n in [SEG - 1, SEG, SEG + 1, 2 * SEG + 5, 300] {
        let mut b = MarkBuffer::<LEN>::ZERO;
        b.open(state(1)).unwrap();
        for t in 0..n {
            data(&mut b, t as u16, t % 7);
            if t == n / 2 {
                b.push_keep(1, &[shuffle()]).unwrap();
                b.push_keep_data(0, 0, &[2, 0, 1]).unwrap();
            }
        }
        same(&b, 0, 4, 4, usize::MAX);
        same(&b, 0, 4, 4, n / 3);
        same(&b, 0, 0, 4, usize::MAX);
    }
}
