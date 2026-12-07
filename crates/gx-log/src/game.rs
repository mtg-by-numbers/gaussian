//! `gxgame/1`: the decision record of a run of games, one file per run.
//!
//! Design: [03-events-journal.md](../../../docs/hld/03-events-journal.md) (logs
//! and replays) and the module map row `gx-log` in
//! [00-overview](../../../docs/hld/00-overview.md#module-map); the nets design
//! page (chunk N0) takes it over as the training data's first part.
//!
//! Not [`crate::replay`]'s record, which replays events: this one replays
//! decisions. A game is its seed and one choice index per decision; driving
//! the engine with those indices at the same commit and card release plays
//! the same game, and a state hash at each turn boundary says where a replay
//! that does not first parted from the record.
//!
//! ```text
//! file   = "gxgame" major:u16 minor:u16 header frame*
//! header = len:var commit:str cards:str source:str seats:u8 deck:u64*seats
//!          arm:str*seats cap:var
//! frame  = len:var game check:u64           check: FNV-1a 64 over `game`
//! game   = seed:var rotation:u8 end:u8 winners:u8 left:u8 place2:u8*seats
//!          turn:var stall:str choices:var choice:var* marks:var mark* hash:u64
//! mark   = at:var turn:var hash:u64         at: decisions since the last mark
//! var    = unsigned LEB128;  str = len:var UTF-8;  integers little-endian
//! ```
//!
//! Identity (commit, card release digest, deck digests, the listed arms'
//! labels) is in the header, never per game; seat `s` of a game in rotation
//! `r` is listed arm `(s + seats - r) % seats`. Each game is one frame, so a
//! run killed mid-write loses only its last game: [`read`] stops at a torn
//! tail and says how many bytes it dropped. No compression in the format: the
//! external `zstd` tool compresses a file at rest.

/// The file's first bytes.
pub const MAGIC: [u8; 6] = *b"gxgame";
/// The major version: a reader refuses any other.
pub const MAJOR: u16 = 1;
/// The minor version: additions a version-1 reader may skip.
pub const MINOR: u16 = 0;

/// A run's identity: what a replay must match.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Header {
    /// The commit the run measured.
    pub commit: String,
    /// The card release's digest.
    pub cards: String,
    /// Where the decks came from (`fixed`, or the list stems).
    pub source: String,
    /// One digest per deck, in seat order of rotation 0.
    pub decks: Vec<u64>,
    /// Each listed arm's resolved settings label.
    pub arms: Vec<String>,
    /// Decisions after which a game counts as capped.
    pub cap: u64,
}

/// How a game ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum End {
    /// The game reached its end.
    Over = 0,
    /// Still posing decisions at the cap.
    Capped = 1,
    /// An apply error, a halt or an empty legal list.
    Stalled = 2,
}

/// A turn boundary: the state hash at the first decision of a turn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mark {
    /// Decisions applied before it.
    pub at: u64,
    /// The turn number.
    pub turn: u32,
    /// The state hash.
    pub hash: u64,
}

/// One game.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Game {
    /// The game seed.
    pub seed: u64,
    /// The rotation: where the listed arms sat.
    pub rotation: u8,
    /// How it ended.
    pub end: End,
    /// The winners mask.
    pub winners: u8,
    /// The seats that left.
    pub left: u8,
    /// Each seat's place, doubled (tied places are halves); 0 when stalled.
    pub place2: Vec<u8>,
    /// The turn number at the end.
    pub turn: u32,
    /// A stall's reason; empty otherwise.
    pub stall: String,
    /// One choice index per decision, in order.
    pub choices: Vec<u16>,
    /// The turn boundaries, in order.
    pub marks: Vec<Mark>,
    /// The state hash at the end.
    pub hash: u64,
}

/// Why a file is refused, by name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refused {
    /// Not a `gxgame` file.
    Format,
    /// A major version this reader does not know.
    Major(u16),
    /// The header does not parse.
    Header,
    /// Frame `n` (from 0) is complete but does not parse or check.
    Frame(usize),
    /// Recorded at another commit.
    Commit {
        /// The record's.
        record: String,
        /// This build's.
        ours: String,
    },
    /// Recorded over another card release.
    Cards {
        /// The record's.
        record: String,
        /// This build's.
        ours: String,
    },
    /// Deck `seat` differs.
    Deck {
        /// The deck's seat in rotation 0.
        seat: usize,
    },
}

/// A file read: the header, every complete game, and the bytes of a torn
/// last frame (0 when the file ends on a frame).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Read {
    /// The run's identity.
    pub header: Header,
    /// The complete games.
    pub games: Vec<Game>,
    /// Bytes dropped at the end: a frame cut off by a killed run.
    pub torn: usize,
}

/// 64-bit FNV-1a, the frame check.
pub fn fnv64(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, b| {
        (h ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3)
    })
}

pub(crate) fn var(out: &mut Vec<u8>, mut v: u64) {
    while v >= 0x80 {
        out.push((v as u8) | 0x80);
        v >>= 7;
    }
    out.push(v as u8);
}

pub(crate) fn text(out: &mut Vec<u8>, s: &str) {
    var(out, s.len() as u64);
    out.extend_from_slice(s.as_bytes());
}

/// Appends `body` with its length in front (and its check behind).
pub(crate) fn framed(out: &mut Vec<u8>, body: &[u8], check: bool) {
    var(out, body.len() as u64);
    out.extend_from_slice(body);
    if check {
        out.extend_from_slice(&fnv64(body).to_le_bytes());
    }
}

/// The file's opening bytes: magic, version and header.
pub fn header(h: &Header, out: &mut Vec<u8>) {
    out.extend_from_slice(&MAGIC);
    out.extend_from_slice(&MAJOR.to_le_bytes());
    out.extend_from_slice(&MINOR.to_le_bytes());
    let mut b = Vec::new();
    text(&mut b, &h.commit);
    text(&mut b, &h.cards);
    text(&mut b, &h.source);
    b.push(h.arms.len() as u8);
    for d in &h.decks {
        b.extend_from_slice(&d.to_le_bytes());
    }
    for a in &h.arms {
        text(&mut b, a);
    }
    var(&mut b, h.cap);
    framed(out, &b, false);
}

/// One game's frame.
pub fn frame(g: &Game, out: &mut Vec<u8>) {
    let mut b = Vec::with_capacity(g.choices.len() + 12 * g.marks.len() + 64);
    var(&mut b, g.seed);
    b.extend_from_slice(&[g.rotation, g.end as u8, g.winners, g.left]);
    b.extend_from_slice(&g.place2);
    var(&mut b, u64::from(g.turn));
    text(&mut b, &g.stall);
    var(&mut b, g.choices.len() as u64);
    for c in &g.choices {
        var(&mut b, u64::from(*c));
    }
    var(&mut b, g.marks.len() as u64);
    let mut last = 0;
    for m in &g.marks {
        var(&mut b, m.at - last);
        var(&mut b, u64::from(m.turn));
        b.extend_from_slice(&m.hash.to_le_bytes());
        last = m.at;
    }
    b.extend_from_slice(&g.hash.to_le_bytes());
    framed(out, &b, true);
}

/// A cursor over bytes; `None` is "ran out or malformed".
pub(crate) struct Cur<'a> {
    pub(crate) b: &'a [u8],
    pub(crate) at: usize,
}

impl<'a> Cur<'a> {
    pub(crate) fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let s = self.b.get(self.at..self.at.checked_add(n)?)?;
        self.at += n;
        Some(s)
    }
    pub(crate) fn u8(&mut self) -> Option<u8> {
        self.take(1).map(|s| s[0])
    }
    pub(crate) fn u64(&mut self) -> Option<u64> {
        Some(u64::from_le_bytes(self.take(8)?.try_into().ok()?))
    }
    pub(crate) fn var(&mut self) -> Option<u64> {
        let mut v = 0u64;
        for shift in (0..64).step_by(7) {
            let b = self.u8()?;
            v |= u64::from(b & 0x7f) << shift;
            if b < 0x80 {
                return Some(v);
            }
        }
        None
    }
    pub(crate) fn small<T: TryFrom<u64>>(&mut self) -> Option<T> {
        T::try_from(self.var()?).ok()
    }
    pub(crate) fn text(&mut self) -> Option<String> {
        let n = self.small()?;
        String::from_utf8(self.take(n)?.to_vec()).ok()
    }
    pub(crate) fn done(&self) -> bool {
        self.at == self.b.len()
    }
}

fn parse_header(b: &[u8], minor: u16) -> Option<Header> {
    let mut c = Cur { b, at: 0 };
    let (commit, cards, source) = (c.text()?, c.text()?, c.text()?);
    let seats = usize::from(c.u8()?);
    let decks = (0..seats).map(|_| c.u64()).collect::<Option<_>>()?;
    let arms = (0..seats).map(|_| c.text()).collect::<Option<_>>()?;
    let cap = c.var()?;
    (c.done() || minor > MINOR).then_some(Header {
        commit,
        cards,
        source,
        decks,
        arms,
        cap,
    })
}

fn parse_game(b: &[u8], seats: usize, minor: u16) -> Option<Game> {
    let mut c = Cur { b, at: 0 };
    let seed = c.var()?;
    let [rotation, end, winners, left] = c.take(4)?.try_into().ok()?;
    let end = [End::Over, End::Capped, End::Stalled]
        .get(usize::from(end))
        .copied()?;
    let place2 = c.take(seats)?.to_vec();
    let (turn, stall) = (c.small()?, c.text()?);
    let n: usize = c.small()?;
    let choices = (0..n).map(|_| c.small()).collect::<Option<Vec<u16>>>()?;
    let n: usize = c.small()?;
    let mut marks = Vec::with_capacity(n.min(b.len()));
    let mut at = 0u64;
    for _ in 0..n {
        at = at.checked_add(c.var()?)?;
        let (turn, hash) = (c.small()?, c.u64()?);
        marks.push(Mark { at, turn, hash });
    }
    let hash = c.u64()?;
    (c.done() || minor > MINOR).then_some(Game {
        seed,
        rotation,
        end,
        winners,
        left,
        place2,
        turn,
        stall,
        choices,
        marks,
        hash,
    })
}

/// Reads a whole file. A frame the file ends inside is a torn tail, not a
/// refusal; a complete frame that fails its check or does not parse is.
pub fn read(bytes: &[u8]) -> Result<Read, Refused> {
    let mut c = Cur { b: bytes, at: 0 };
    if c.take(MAGIC.len()) != Some(&MAGIC[..]) {
        return Err(Refused::Format);
    }
    let major = c.take(2).map(|s| u16::from_le_bytes([s[0], s[1]]));
    match major {
        Some(MAJOR) => {}
        Some(m) => return Err(Refused::Major(m)),
        None => return Err(Refused::Format),
    }
    let minor = c
        .take(2)
        .map(|s| u16::from_le_bytes([s[0], s[1]]))
        .ok_or(Refused::Format)?;
    let hn: usize = c.small().ok_or(Refused::Header)?;
    let header = c
        .take(hn)
        .and_then(|b| parse_header(b, minor))
        .ok_or(Refused::Header)?;
    let mut games = Vec::new();
    while !c.done() {
        let start = c.at;
        let body = c.small().and_then(|n: usize| c.take(n));
        let (Some(body), Some(check)) = (body, c.u64()) else {
            return Ok(Read {
                header,
                games,
                torn: bytes.len() - start,
            });
        };
        let n = games.len();
        if fnv64(body) != check {
            return Err(Refused::Frame(n));
        }
        games.push(parse_game(body, header.arms.len(), minor).ok_or(Refused::Frame(n))?);
    }
    Ok(Read {
        header,
        games,
        torn: 0,
    })
}

impl Header {
    /// Refuses a replay at another commit, card release or deck, by name.
    pub fn check(&self, commit: &str, cards: &str, decks: &[u64]) -> Result<(), Refused> {
        if self.commit != commit {
            return Err(Refused::Commit {
                record: self.commit.clone(),
                ours: commit.to_owned(),
            });
        }
        if self.cards != cards {
            return Err(Refused::Cards {
                record: self.cards.clone(),
                ours: cards.to_owned(),
            });
        }
        match (0..self.decks.len().max(decks.len())).find(|&s| self.decks.get(s) != decks.get(s)) {
            Some(seat) => Err(Refused::Deck { seat }),
            None => Ok(()),
        }
    }
}

/// What the `gxgame` command prints of a file (`examples/gxgame.rs`): its
/// identity, its games by end, decisions, turn hashes and bytes a game, and
/// a torn tail; or the refusal, by name.
pub fn inspect(bytes: &[u8]) -> Result<String, Refused> {
    let r = read(bytes)?;
    let h = &r.header;
    let minor = bytes
        .get(8..10)
        .map_or(0, |m| u16::from_le_bytes([m[0], m[1]]));
    let mut out = format!(
        "gxgame/{MAJOR}.{minor}, commit {}, cards {}, source {}, cap {}\n",
        h.commit, h.cards, h.source, h.cap
    );
    for (s, (arm, deck)) in h.arms.iter().zip(&h.decks).enumerate() {
        out += &format!("seat {s}: arm {arm}, deck {deck:#018x}\n");
    }
    let ends = |e: End| r.games.iter().filter(|g| g.end == e).count();
    let decisions: usize = r.games.iter().map(|g| g.choices.len()).sum();
    let marks: usize = r.games.iter().map(|g| g.marks.len()).sum();
    out += &format!(
        "{} games (over {}, capped {}, stalled {}), {decisions} decisions, {marks} turn hashes\n",
        r.games.len(),
        ends(End::Over),
        ends(End::Capped),
        ends(End::Stalled)
    );
    let mut head = Vec::new();
    header(h, &mut head);
    let body = bytes.len() - head.len() - r.torn;
    let each = body.checked_div(r.games.len()).unwrap_or(0);
    out += &format!(
        "{} bytes: header {}, games {body} ({each} a game), torn tail {}",
        bytes.len(),
        head.len(),
        r.torn
    );
    Ok(out)
}
