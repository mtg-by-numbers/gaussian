// The benches at one layout, included by `transition.rs` after `world.rs`.
// Each builds its setup unarmed, then runs `n` measured iterations armed.

use std::hint::black_box;

/// `transition`: every seat passes (keeps, discards entry 0): one `apply`,
/// which steps to the next decision, per unit. A game that ends restarts
/// from its first decision (one copy, counted).
pub fn transition(n: u64) -> Result<Run, Error> {
    let (mut w, first) = World::started()?;
    let mut snap = World::blank(0, 0)?;
    snap.copy_from(&w);
    let mut d = first;
    armed(|| {
        let mut work = 0u64;
        for _ in 0..n {
            match w.apply::<NoJournal>(&d, 0).map_err(Error::of("apply"))? {
                Outcome::Decision(next) => d = next,
                _ => {
                    w.copy_from(&snap);
                    d = first;
                    work += 1;
                }
            }
        }
        Ok(work)
    })
}

/// One cast with a target, every seat passes, it resolves.
fn cast_cycle(w: &mut World, d: &Decision) -> Result<(), Error> {
    let t = w.answer::<NoJournal>(d, 1)?;
    if t.kind != DecisionKind::Choose {
        return Err(Error::at("cast: target", t.kind));
    }
    let mut p = w.answer::<NoJournal>(&t, 0)?;
    for _ in 0..4 * N {
        if w.stack_len() == 0 {
            return Ok(());
        }
        p = w.answer::<NoJournal>(&p, 0)?;
    }
    Err(Error::at("cast: resolve", w.stack_len()))
}

/// `cast_resolve`: restore the position, cast, target, pass around,
/// resolve. Each unit includes one restore copy (the `fork` bench).
pub fn cast_resolve(n: u64) -> Result<Run, Error> {
    let (mut w, d) = World::at_cast()?;
    let mut snap = World::blank(0, 0)?;
    snap.copy_from(&w);
    armed(|| {
        let mut work = 0u64;
        for _ in 0..n {
            w.copy_from(&snap);
            cast_cycle(&mut w, &d)?;
            work += 1;
        }
        Ok(work)
    })
}

/// Watchers and vanilla creatures per seat in the wipe (01 "Bookkeeping
/// worst cases": 10 permanents per seat, up to 40 triggers per seat).
const WATCHERS: usize = 4;
const PER_SEAT: usize = 10;

/// `trigger_wipe`: one watcher and nine vanilla creatures per seat (the
/// widest board the LKI rows hold today: 9 x N triggers).
pub fn trigger_wipe(n: u64) -> Result<Run, Error> {
    wipe(n, 1)
}

/// `trigger_wipe4`: the sizing case, four watchers per seat (36 x N
/// triggers) over 40 shared LKI rows (D17).
pub fn trigger_wipe4(n: u64) -> Result<Run, Error> {
    wipe(n, WATCHERS)
}

/// Restore the board, destroy all 10 x N creatures in one batch, then
/// place every trigger through `TriggerOrder` decisions (APNAP, each seat
/// answering entry 0).
fn wipe(n: u64, watchers: usize) -> Result<Run, Error> {
    let mut w = World::blank(N as u8, 1)?;
    let mut wipe = [Event::ZERO; PER_SEAT * N];
    let mut at = wipe.iter_mut();
    for seat in 0..N as u8 {
        for k in 0..PER_SEAT {
            let card = if k < watchers {
                tstub::OWN_DEATH_WATCH
            } else {
                tstub::VANILLA
            };
            let o = w.create(seat, card)?;
            let to = pack_dest(zone::graveyard(usize::from(seat)), Pos::Top);
            if let Some(e) = at.next() {
                *e = Event::zone_move(0, o.to_u32(), to, Cause::Destroy);
            }
        }
    }
    let mut snap = World::blank(0, 0)?;
    snap.copy_from(&w);
    armed(|| {
        let mut work = 0u64;
        for _ in 0..n {
            w.copy_from(&snap);
            w.act::<NoJournal>(&wipe)?;
            work += place(&mut w)?;
        }
        Ok(work)
    })
}

/// Runs the trigger hook and answers every `TriggerOrder` with entry 0.
fn place(w: &mut World) -> Result<u64, Error> {
    let mut asked = 0;
    w.with::<NoJournal, _>(gx_core::control::trigger::hook)
        .map_err(Error::of("trigger hook"))?;
    let mut o = w.step::<NoJournal>();
    while let Ok(Outcome::Decision(d)) = o {
        o = w.apply::<NoJournal>(&d, 0);
        asked += 1;
    }
    match o {
        Err(StepError::NoGame) => Ok(asked),
        other => Err(Error::at("place", other)),
    }
}

/// `replace_choice`: a draw meets a draw-two and a draw-to-life
/// replacement; the drawing seat chooses the life gain (CR 616.1).
pub fn replace_choice(n: u64) -> Result<Run, Error> {
    let mut w = World::blank(N as u8, 0)?;
    w.with::<NoJournal, _>(|cx| cx.push(FrameKind::Melee, 0, &[]))
        .map_err(Error::of("base frame"))?;
    for _ in 0..9 {
        w.create_in(0, 7, zone::library(0))?;
    }
    w.create(0, rstub::DRAW_TWO)?;
    w.create(0, rstub::DRAW_TO_LIFE)?;
    armed(|| {
        let mut work = 0u64;
        for _ in 0..n {
            work += draw_choosing_life(&mut w)?;
        }
        Ok(work)
    })
}

fn draw_choosing_life(w: &mut World) -> Result<u64, Error> {
    let mut a = w.act::<NoJournal>(&[Event::draw(0, 0, 0)])?;
    for c in 0..8 {
        if !matches!(a, Acted::Suspended { .. }) {
            return Ok(c);
        }
        let f = w
            .with::<NoJournal, _>(|cx| cx.top())
            .ok_or_else(|| Error::at("replace", "no frame"))?;
        let mut m = rframe::choices(&mut *w.g, f);
        let mut last = None;
        while let Some(i) = repl_index::first(&m) {
            repl_index::remove(&mut m, i);
            last = Some(i);
        }
        let e = last.ok_or_else(|| Error::at("replace", "no choice"))?;
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &w.book, &mut *w.x);
        a = rframe::answer::<NoJournal, (), St, StoreRng>(
            &mut w.g,
            &mut w.d,
            &mut (),
            &mut env,
            e as u16,
        )
        .map_err(Error::of("answer"))?;
    }
    Err(Error::at("replace", "too many choices"))
}

/// Bytes a fork copies: the store and `derived` (14 "Read-sets": never `Scratch`).
pub const FORK_BYTES: u64 = (core::mem::size_of::<St>() + core::mem::size_of::<Dv>()) as u64;

/// (seats, store, `derived`, `Scratch`) bytes of this layout: a fork copies
/// the first two (14 "Read-sets and write-sets").
pub const SIZES: (usize, usize, usize, usize) = (
    N,
    core::mem::size_of::<St>(),
    core::mem::size_of::<Dv>(),
    core::mem::size_of::<Scratch>(),
);

/// A game some 400 transitions in.
fn midgame() -> Result<(World, Decision), Error> {
    let (mut w, mut d) = World::started()?;
    for _ in 0..400 {
        d = w.answer::<NoJournal>(&d, 0)?;
    }
    Ok((w, d))
}

/// `fork`: fork the game state (store, `derived`) into a second buffer,
/// copying live bytes only (`gx_state::fork`, 14 "Store slab fork").
pub fn fork(n: u64) -> Result<Run, Error> {
    let (w, _) = midgame()?;
    let mut f = World::blank(0, 0)?;
    armed(|| {
        let work = 0u64;
        for _ in 0..n {
            f.fork_from(black_box(&w));
            black_box(&mut f);
        }
        Ok(work)
    })
    .map(|r| Run {
        bytes: FORK_BYTES,
        ..r
    })
}

/// The legal list's length at `d` (one enumeration).
fn enumerate(w: &mut World, d: &Decision) -> Result<u32, Error> {
    w.with::<NoJournal, _>(|cx| {
        let f = cx.frame(d.frame)?;
        Some(gx_core::legal::fill(cx, f, d.kind))
    })
    .ok_or_else(|| Error::at("legal", "no posing frame"))
}

/// `search_mark`: at a main-phase priority with casts listed, enumerate,
/// then per action: open an undo mark, `apply` to the next decision, roll
/// back. Per action tried.
pub fn search_mark(n: u64) -> Result<Run, Error> {
    let (mut w, mut d) = World::at_cast()?;
    let mut keeps = [Event::ZERO; 4];
    armed(|| {
        let mut work = 0u64;
        let mut tried = 0;
        while tried < n {
            let count = enumerate(&mut w, &d)?;
            for i in 0..count.min(u32::from(d.count)) {
                if tried == n {
                    break;
                }
                let h = open_mark::<Undo, (), St>(&mut *w.g, &()).map_err(Error::of("mark"))?;
                w.apply::<Undo>(&d, i as u16)
                    .map_err(Error::of("probe apply"))?;
                rollback::<Undo, (), St>(&mut w.g, &mut w.d, &mut (), h, &mut keeps, &[])
                    .map_err(Error::of("rollback"))?;
                // Rollback re-bumps the generations it restores, so the
                // decision's tag is stale: `step` re-poses it.
                let o = w.step::<Undo>().map_err(Error::of("re-pose"))?;
                d = decision(o, "re-pose")?;
                tried += 1;
                work += 1;
            }
        }
        Ok(work)
    })
}

/// `search_fork`: the same loop, each action on a fresh fork that is then
/// discarded. Per action tried.
pub fn search_fork(n: u64) -> Result<Run, Error> {
    let (mut w, d) = World::at_cast()?;
    let mut f = World::blank(0, 0)?;
    armed(|| {
        let mut work = 0u64;
        let mut tried = 0;
        while tried < n {
            let count = enumerate(&mut w, &d)?;
            for i in 0..count.min(u32::from(d.count)) {
                if tried == n {
                    break;
                }
                f.fork_from(&w);
                f.apply::<NoJournal>(&d, i as u16)
                    .map_err(Error::of("probe apply"))?;
                tried += 1;
                work += 1;
            }
        }
        Ok(work)
    })
}

/// Open a mark, emit `k` Tap/Untap events on one permanent, roll back.
fn undo_k(n: u64, k: u32) -> Result<Run, Error> {
    let mut w = World::blank(N as u8, 0)?;
    let o = w.create(0, 1)?.to_u32();
    let mut keeps = [Event::ZERO; 4];
    armed(|| {
        let work = 0u64;
        for _ in 0..n {
            let h = open_mark::<Undo, (), St>(&mut *w.g, &()).map_err(Error::of("mark"))?;
            for i in 0..k {
                let kind = if i % 2 == 0 { K::Tap } else { K::Untap };
                emit::<Undo, (), St>(
                    &mut w.g,
                    &mut w.d,
                    &mut (),
                    &Event::new(kind, 0).with_a(o),
                    &[],
                )
                .map_err(Error::of("emit"))?;
            }
            rollback::<Undo, (), St>(&mut w.g, &mut w.d, &mut (), h, &mut keeps, &[])
                .map_err(Error::of("rollback"))?;
        }
        Ok(work)
    })
}

/// `undo` at k = 1.
pub fn undo_1(n: u64) -> Result<Run, Error> {
    undo_k(n, 1)
}
/// `undo` at k = 16.
pub fn undo_16(n: u64) -> Result<Run, Error> {
    undo_k(n, 16)
}
/// `undo` at k = 256.
pub fn undo_256(n: u64) -> Result<Run, Error> {
    undo_k(n, 256)
}

/// A board of 10 creatures per seat with `chars` built.
fn board() -> Result<(World, u32), Error> {
    let mut w = World::blank(N as u8, 0)?;
    let mut first = 0;
    for seat in 0..N as u8 {
        for _ in 0..PER_SEAT {
            let o = w.create(seat, 1)?.to_u32();
            if first == 0 {
                first = o;
            }
        }
    }
    gx_view::chars::pull(&*w.g, &mut *w.d, &w.book, &mut *w.x).map_err(Error::of("pull"))?;
    Ok((w, first))
}

/// `derive_dirty1`: one Tap or Untap dirties one slot, then `chars` is pulled.
pub fn derive_dirty1(n: u64) -> Result<Run, Error> {
    let (mut w, o) = board()?;
    armed(|| {
        let work = 0u64;
        for i in 0..n {
            let kind = if i % 2 == 0 { K::Tap } else { K::Untap };
            emit::<NoJournal, (), St>(
                &mut w.g,
                &mut w.d,
                &mut (),
                &Event::new(kind, 0).with_a(o),
                &[],
            )
            .map_err(Error::of("emit"))?;
            gx_view::chars::pull(&*w.g, &mut *w.d, &w.book, &mut *w.x)
                .map_err(Error::of("pull"))?;
        }
        Ok(work)
    })
}

/// `derive_full`: `derived` zeroed, so the pull rebuilds `chars` (and `ce`) from the store.
pub fn derive_full(n: u64) -> Result<Run, Error> {
    let (mut w, _) = board()?;
    armed(|| {
        let work = 0u64;
        for _ in 0..n {
            *w.d = Dv::ZERO;
            gx_view::chars::pull(&*w.g, &mut *w.d, &w.book, &mut *w.x)
                .map_err(Error::of("pull"))?;
        }
        Ok(work)
    })
}

/// `legal`: enumerate the legal list at a main-phase priority decision.
pub fn legal(n: u64) -> Result<Run, Error> {
    let (mut w, d) = World::at_cast()?;
    armed(|| {
        let mut work = 0u64;
        for _ in 0..n {
            work = u64::from(black_box(enumerate(&mut w, &d)?));
        }
        Ok(work)
    })
}

/// `blob`: encode the store into its blob and decode it into a second store.
pub fn blob(n: u64) -> Result<Run, Error> {
    use gx_blob::StoreCodec;
    let (w, _) = midgame()?;
    let mut back = World::blank(0, 0)?;
    let mut buf = vec![0u8; <St as StoreCodec>::BYTES];
    armed(|| {
        let work = 0u64;
        for _ in 0..n {
            let len = w.g.encode(&mut buf).map_err(Error::of("encode"))?;
            back.g
                .decode(buf.get(..len).unwrap_or(&[]))
                .map_err(Error::of("decode"))?;
        }
        Ok(work)
    })
}
