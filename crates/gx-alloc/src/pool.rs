//! `gx-alloc::pool`: the four memory pools: store slabs, search-node slabs, bump
//! arenas, rings.
//!
//! Design: [14-speed-alloc.md](../../../docs/hld/14-speed-alloc.md), "LLD / Data"
//! (the pool table) and "Algorithms" (store slab fork, encoder batch, log export
//! ring); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).
//!
//! Each pool is built with the signed-off [`ScopeId`] it allocates in, and opens
//! that scope around every allocation and free it makes, so a pool allocates
//! only inside its scope. Each pool owns one arena: with the `jemalloc` feature
//! an explicit jemalloc arena (`arenas.create`), destroyed with the pool, whose
//! bytes [`StoreSlab::arena_bytes`] and the others read through `mallctl`;
//! over `System`, the bytes the pool has reserved.

use crate::check::{self, Scope, ScopeId};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Condvar, Mutex, PoisonError};

/// The pool kinds, as the sign-off file's `pool` field names them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// One block of store + `derived` per live fork.
    StoreSlab,
    /// Search-tree nodes in chunks of [`NODES_PER_CHUNK`].
    NodeSlab,
    /// One encoder batch: base, cursor, end.
    BumpArena,
    /// Fixed records, power-of-two capacity, for log export.
    Ring,
}

impl Kind {
    /// Every kind, in the design's order.
    pub const ALL: [Kind; 4] = [Kind::StoreSlab, Kind::NodeSlab, Kind::BumpArena, Kind::Ring];

    /// The name the sign-off file uses.
    pub const fn name(self) -> &'static str {
        match self {
            Kind::StoreSlab => "store-slab",
            Kind::NodeSlab => "node-slab",
            Kind::BumpArena => "bump-arena",
            Kind::Ring => "ring",
        }
    }
}

/// A pool's scope and arena.
struct Home {
    scope: ScopeId,
    arena: u32,
    reserved: AtomicU64,
}

/// Inside a pool: its scope is open and its arena selected on this thread.
struct Inside {
    _scope: Scope,
    prev_arena: u32,
}

impl Drop for Inside {
    fn drop(&mut self) {
        check::set_arena(self.prev_arena);
    }
}

impl Home {
    fn new(scope: ScopeId) -> Home {
        #[cfg(feature = "jemalloc")]
        let arena = crate::je::arena_create();
        #[cfg(not(feature = "jemalloc"))]
        let arena = check::NO_ARENA;
        Home {
            scope,
            arena,
            reserved: AtomicU64::new(0),
        }
    }

    fn enter(&self) -> Inside {
        let scope = Scope::enter(self.scope);
        let prev_arena = check::set_arena(self.arena);
        Inside {
            _scope: scope,
            prev_arena,
        }
    }

    fn reserve(&self, n: usize) {
        self.reserved.fetch_add(n as u64, Ordering::Relaxed);
    }

    fn release(&self, n: usize) {
        self.reserved.fetch_sub(n as u64, Ordering::Relaxed);
    }

    /// Bytes in the pool's arena: jemalloc's count, or the bytes reserved.
    fn bytes(&self) -> u64 {
        #[cfg(feature = "jemalloc")]
        {
            crate::je::arena_allocated(self.arena)
        }
        #[cfg(not(feature = "jemalloc"))]
        {
            self.reserved.load(Ordering::Relaxed)
        }
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        // The owning pool freed every block, inside its scope, before this runs.
        #[cfg(feature = "jemalloc")]
        crate::je::arena_destroy(self.arena);
    }
}

// ---------------------------------------------------------------- store slab

/// Store-slab block alignment and page size.
pub const PAGE: usize = 4096;

#[repr(C, align(4096))]
#[derive(Clone, Copy)]
struct Page([u8; PAGE]);

#[allow(unsafe_code)]
fn page_bytes(p: &[Page]) -> &[u8] {
    // SAFETY: `Page` is `repr(C)` over `[u8; PAGE]` with size and alignment
    // PAGE, so it has no padding and `p.len()` pages are `p.len() * PAGE`
    // initialised, contiguous bytes, borrowed for as long as `p`.
    unsafe { core::slice::from_raw_parts(p.as_ptr().cast::<u8>(), p.len() * PAGE) }
}

#[allow(unsafe_code)]
fn page_bytes_mut(p: &mut [Page]) -> &mut [u8] {
    // SAFETY: as for `page_bytes`; the unique borrow of `p` makes the byte
    // slice unique for its lifetime.
    unsafe { core::slice::from_raw_parts_mut(p.as_mut_ptr().cast::<u8>(), p.len() * PAGE) }
}

/// A block taken from a [`StoreSlab`]; give it back with [`StoreSlab::give`].
#[derive(Debug, PartialEq, Eq)]
#[must_use = "a block is given back with StoreSlab::give"]
pub struct Block(u32);

impl Block {
    /// The block's index in its slab.
    pub fn index(&self) -> u32 {
        self.0
    }
}

/// Store slab: fixed blocks of store + `derived`, 4096-aligned, one per live
/// fork. A free list of u32 indexes; it grows by one chunk when empty, inside
/// its scope; the whole slab is freed with the slab (at search end).
pub struct StoreSlab {
    chunks: Vec<Box<[Page]>>,
    free: Vec<u32>,
    live: Vec<u64>,
    pages_per_block: usize,
    blocks_per_chunk: u32,
    blocks: u32,
    home: Home,
}

impl StoreSlab {
    /// A slab of `block_bytes` blocks (rounded up to whole pages), growing
    /// `blocks_per_chunk` at a time. Allocates nothing until the first take.
    pub fn new(scope: ScopeId, block_bytes: usize, blocks_per_chunk: u32) -> StoreSlab {
        assert!(block_bytes > 0 && blocks_per_chunk > 0);
        StoreSlab {
            chunks: Vec::new(),
            free: Vec::new(),
            live: Vec::new(),
            pages_per_block: block_bytes.div_ceil(PAGE),
            blocks_per_chunk,
            blocks: 0,
            home: Home::new(scope),
        }
    }

    /// Bytes per block, a whole number of pages.
    pub fn block_bytes(&self) -> usize {
        self.pages_per_block * PAGE
    }

    /// Blocks carved so far, taken or free.
    pub fn blocks(&self) -> u32 {
        self.blocks
    }

    /// Blocks on the free list.
    pub fn free_blocks(&self) -> u32 {
        self.free.len() as u32
    }

    /// Bytes in this slab's arena.
    pub fn arena_bytes(&self) -> u64 {
        self.home.bytes()
    }

    fn grow(&mut self) {
        let _in = self.home.enter();
        let pages = self.pages_per_block * self.blocks_per_chunk as usize;
        let chunk = vec![Page([0; PAGE]); pages].into_boxed_slice();
        self.chunks.push(chunk);
        let first = self.blocks;
        self.blocks = first
            .checked_add(self.blocks_per_chunk)
            .expect("gx-alloc: store slab over u32 blocks");
        // Room for every block, so give never allocates.
        self.free.reserve(self.blocks as usize - self.free.len());
        self.free.extend((first..self.blocks).rev());
        self.live.resize((self.blocks as usize).div_ceil(64), 0);
        self.home.reserve(pages * PAGE);
    }

    /// Pops a free block, growing the slab by one chunk when none is free.
    pub fn take(&mut self) -> Block {
        if self.free.is_empty() {
            self.grow();
        }
        let i = self.free.pop().expect("grown");
        self.live[i as usize / 64] |= 1 << (i % 64);
        Block(i)
    }

    /// Pushes a block back on the free list; never allocates.
    pub fn give(&mut self, b: Block) {
        let (w, bit) = (b.0 as usize / 64, 1u64 << (b.0 % 64));
        assert!(self.live[w] & bit != 0, "gx-alloc: block given back twice");
        self.live[w] &= !bit;
        self.free.push(b.0);
    }

    fn pages(&self, b: &Block) -> core::ops::Range<usize> {
        let first = (b.0 % self.blocks_per_chunk) as usize * self.pages_per_block;
        first..first + self.pages_per_block
    }

    /// The block's bytes.
    pub fn bytes(&self, b: &Block) -> &[u8] {
        let r = self.pages(b);
        page_bytes(&self.chunks[(b.0 / self.blocks_per_chunk) as usize][r])
    }

    /// The block's bytes, writable (a fork copies the store and `derived` here).
    pub fn bytes_mut(&mut self, b: &Block) -> &mut [u8] {
        let r = self.pages(b);
        let c = (b.0 / self.blocks_per_chunk) as usize;
        page_bytes_mut(&mut self.chunks[c][r])
    }
}

impl Drop for StoreSlab {
    fn drop(&mut self) {
        let _in = self.home.enter();
        drop(core::mem::take(&mut self.chunks));
        drop(core::mem::take(&mut self.free));
        drop(core::mem::take(&mut self.live));
    }
}

// ----------------------------------------------------------------- node slab

/// Nodes per node-slab chunk.
pub const NODES_PER_CHUNK: usize = 4096;

/// A node's index in its [`NodeSlab`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct NodeId(pub u32);

/// Node slab: search-tree nodes in chunks of [`NODES_PER_CHUNK`], one chunk
/// allocated per 4,096 pushes, inside its scope; freed whole by
/// [`NodeSlab::reset`] or with the slab (at search end).
pub struct NodeSlab<T> {
    chunks: Vec<Vec<T>>,
    len: u32,
    home: Home,
}

impl<T> NodeSlab<T> {
    /// An empty slab; allocates nothing until the first push.
    pub fn new(scope: ScopeId) -> NodeSlab<T> {
        NodeSlab {
            chunks: Vec::new(),
            len: 0,
            home: Home::new(scope),
        }
    }

    /// Nodes pushed since the last reset.
    pub fn len(&self) -> u32 {
        self.len
    }

    /// True with no nodes.
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Bytes in this slab's arena.
    pub fn arena_bytes(&self) -> u64 {
        self.home.bytes()
    }

    /// Adds a node; allocates only at a chunk boundary.
    pub fn push(&mut self, v: T) -> NodeId {
        let c = self.len as usize / NODES_PER_CHUNK;
        if c == self.chunks.len() {
            let _in = self.home.enter();
            self.chunks.push(Vec::with_capacity(NODES_PER_CHUNK));
            self.home
                .reserve(NODES_PER_CHUNK * core::mem::size_of::<T>());
        }
        self.chunks[c].push(v);
        let id = NodeId(self.len);
        self.len = self
            .len
            .checked_add(1)
            .expect("gx-alloc: node slab over u32 nodes");
        id
    }

    /// The node `id`.
    pub fn get(&self, id: NodeId) -> &T {
        let i = id.0 as usize;
        &self.chunks[i / NODES_PER_CHUNK][i % NODES_PER_CHUNK]
    }

    /// The node `id`, writable.
    pub fn get_mut(&mut self, id: NodeId) -> &mut T {
        let i = id.0 as usize;
        &mut self.chunks[i / NODES_PER_CHUNK][i % NODES_PER_CHUNK]
    }

    /// Frees every chunk: the search is over.
    pub fn reset(&mut self) {
        let _in = self.home.enter();
        let n = self.chunks.len();
        drop(core::mem::take(&mut self.chunks));
        self.home
            .release(n * NODES_PER_CHUNK * core::mem::size_of::<T>());
        self.len = 0;
    }
}

impl<T> Drop for NodeSlab<T> {
    fn drop(&mut self) {
        self.reset();
    }
}

// ---------------------------------------------------------------- bump arena

/// A row bumped from a [`BumpArena`]: offset and length in the batch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Row {
    /// Offset from the arena's base.
    pub off: u32,
    /// Length in bytes.
    pub len: u32,
}

/// Bump arena: base, cursor, end; one encoder batch. The buffer is allocated
/// once, inside its scope; rows are bumped from it and never freed one at a
/// time; [`BumpArena::reset`] starts the next batch. A full arena refuses a row
/// rather than grow.
pub struct BumpArena {
    buf: Box<[u8]>,
    cursor: usize,
    home: Home,
}

impl BumpArena {
    /// An arena of `capacity` bytes, allocated now in `scope`.
    pub fn new(scope: ScopeId, capacity: usize) -> BumpArena {
        assert!(
            u32::try_from(capacity).is_ok(),
            "gx-alloc: bump arena over u32 bytes"
        );
        let home = Home::new(scope);
        let buf = {
            let _in = home.enter();
            vec![0u8; capacity].into_boxed_slice()
        };
        home.reserve(capacity);
        BumpArena {
            buf,
            cursor: 0,
            home,
        }
    }

    /// Capacity in bytes.
    pub fn capacity(&self) -> usize {
        self.buf.len()
    }

    /// Bytes bumped since the last reset, padding included.
    pub fn used(&self) -> usize {
        self.cursor
    }

    /// Bytes in this arena's arena.
    pub fn arena_bytes(&self) -> u64 {
        self.home.bytes()
    }

    /// Bumps a zeroed row of `len` bytes at an offset that is a multiple of
    /// `align` (a power of two) from the arena's start. The offset depends
    /// only on the requests, never on where the heap put the buffer, so row
    /// offsets are the same in every run (F35); rows are byte rows, read by
    /// offset, so no caller needs the address itself aligned.
    pub fn alloc(&mut self, len: usize, align: usize) -> Option<Row> {
        assert!(align.is_power_of_two());
        let off = self.cursor.next_multiple_of(align);
        let end = off.checked_add(len)?;
        if end > self.buf.len() {
            return None;
        }
        self.buf[off..end].fill(0);
        self.cursor = end;
        Some(Row {
            off: off as u32,
            len: len as u32,
        })
    }

    /// Bumps a copy of `bytes`; `None` when the arena is full.
    pub fn push(&mut self, bytes: &[u8]) -> Option<Row> {
        let r = self.alloc(bytes.len(), 1)?;
        self.row_mut(r).copy_from_slice(bytes);
        Some(r)
    }

    /// The row's bytes.
    pub fn row(&self, r: Row) -> &[u8] {
        &self.buf[r.off as usize..(r.off + r.len) as usize]
    }

    /// The row's bytes, writable.
    pub fn row_mut(&mut self, r: Row) -> &mut [u8] {
        &mut self.buf[r.off as usize..(r.off + r.len) as usize]
    }

    /// The whole batch so far, to hand out.
    pub fn batch(&self) -> &[u8] {
        &self.buf[..self.cursor]
    }

    /// Starts the next batch; frees nothing.
    pub fn reset(&mut self) {
        self.cursor = 0;
    }
}

impl Drop for BumpArena {
    fn drop(&mut self) {
        let _in = self.home.enter();
        drop(core::mem::take(&mut self.buf));
    }
}

// ---------------------------------------------------------------------- ring

struct RingState<T> {
    buf: Box<[T]>,
    head: u64,
    tail: u64,
}

/// Ring: fixed records, power-of-two capacity, for the process; the buffer is
/// allocated once, inside its scope. The writer blocks on a full ring (never
/// drops a record) and the stall is counted; the consumer advances `tail`.
pub struct Ring<T> {
    state: Mutex<RingState<T>>,
    not_full: Condvar,
    not_empty: Condvar,
    stalls: AtomicU64,
    mask: u64,
    home: Home,
}

impl<T: Copy + Default> Ring<T> {
    /// A ring of `capacity` records (a power of two), allocated now in `scope`.
    pub fn new(scope: ScopeId, capacity: usize) -> Ring<T> {
        assert!(
            capacity.is_power_of_two(),
            "gx-alloc: ring capacity is a power of two"
        );
        let home = Home::new(scope);
        let buf = {
            let _in = home.enter();
            vec![T::default(); capacity].into_boxed_slice()
        };
        home.reserve(capacity * core::mem::size_of::<T>());
        Ring {
            state: Mutex::new(RingState {
                buf,
                head: 0,
                tail: 0,
            }),
            not_full: Condvar::new(),
            not_empty: Condvar::new(),
            stalls: AtomicU64::new(0),
            mask: capacity as u64 - 1,
            home,
        }
    }

    /// Capacity in records.
    pub fn capacity(&self) -> usize {
        self.mask as usize + 1
    }

    /// Records waiting.
    pub fn len(&self) -> usize {
        let s = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        (s.head - s.tail) as usize
    }

    /// True with no record waiting.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Times a writer found the ring full and blocked.
    pub fn stalls(&self) -> u64 {
        self.stalls.load(Ordering::Relaxed)
    }

    /// Bytes in this ring's arena.
    pub fn arena_bytes(&self) -> u64 {
        self.home.bytes()
    }

    /// Writes a record, blocking while the ring is full (a counted stall).
    pub fn push(&self, v: T) {
        let mut s = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        if s.head - s.tail > self.mask {
            self.stalls.fetch_add(1, Ordering::Relaxed);
            while s.head - s.tail > self.mask {
                s = self
                    .not_full
                    .wait(s)
                    .unwrap_or_else(PoisonError::into_inner);
            }
        }
        let i = (s.head & self.mask) as usize;
        s.buf[i] = v;
        s.head += 1;
        drop(s);
        self.not_empty.notify_one();
    }

    /// Writes a record unless the ring is full.
    pub fn try_push(&self, v: T) -> Result<(), T> {
        let mut s = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        if s.head - s.tail > self.mask {
            return Err(v);
        }
        let i = (s.head & self.mask) as usize;
        s.buf[i] = v;
        s.head += 1;
        drop(s);
        self.not_empty.notify_one();
        Ok(())
    }

    /// Reads the oldest record, if any.
    pub fn pop(&self) -> Option<T> {
        let mut s = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        if s.head == s.tail {
            return None;
        }
        let v = s.buf[(s.tail & self.mask) as usize];
        s.tail += 1;
        drop(s);
        self.not_full.notify_one();
        Some(v)
    }

    /// Reads the oldest record, blocking until one is written.
    pub fn pop_wait(&self) -> T {
        let mut s = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        while s.head == s.tail {
            s = self
                .not_empty
                .wait(s)
                .unwrap_or_else(PoisonError::into_inner);
        }
        let v = s.buf[(s.tail & self.mask) as usize];
        s.tail += 1;
        drop(s);
        self.not_full.notify_one();
        v
    }
}

impl<T> Drop for Ring<T> {
    fn drop(&mut self) {
        let _in = self.home.enter();
        let s = self.state.get_mut().unwrap_or_else(PoisonError::into_inner);
        drop(core::mem::take(&mut s.buf));
    }
}
