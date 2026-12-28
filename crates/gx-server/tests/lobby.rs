//! Phase 1 of the production service (18), each item over a real socket:
//! a table created over the wire, decks checked against the format row, a
//! concession recorded and replayed, an append-only record per game, a game
//! resumed by replay in a new server, and the host's bounds (games, answers,
//! ids per answer, a table's wait). Skips, saying so, without the card
//! release.

gx_alloc::install!();

use std::io::{BufRead, BufReader, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use gx_bench::real::{Real, RealBook};
use gx_server::bot::Policy;
use gx_server::host::{Caps, Closed, Host};
use gx_server::net::{self, Shared};
use gx_server::record;
use gx_server::session::{N, Session};
use gx_server::wire::{self, Value};

type P = &'static RealBook;

fn real() -> Option<&'static Real> {
    let r = gx_server::real::program().unwrap_or_else(|e| panic!("{e}"));
    if r.is_none() {
        println!("lobby: SKIP: {}", gx_front::ogram::ABSENT);
    }
    r
}

fn dir(name: &str) -> PathBuf {
    let base = option_env!("CARGO_TARGET_TMPDIR").map_or_else(std::env::temp_dir, PathBuf::from);
    let d = base.join(format!("gx-lobby-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap_or_else(|e| panic!("{e}"));
    d
}

fn server(r: &'static Real, records: &Path, caps: Caps) -> (SocketAddr, Arc<Shared<P>>) {
    let mut lobby = gx_server::real::lobby(r, Some(records.to_path_buf()), false);
    lobby.seed = Box::new(|| Ok(42));
    let shared = Shared::new(Host::with_lobby(lobby, caps));
    let listener = TcpListener::bind("127.0.0.1:0").unwrap_or_else(|e| panic!("{e}"));
    let addr = listener.local_addr().unwrap_or_else(|e| panic!("{e}"));
    let s = Arc::clone(&shared);
    std::thread::spawn(move || net::serve(listener, s));
    (addr, shared)
}

struct Conn {
    w: TcpStream,
    r: BufReader<TcpStream>,
}

impl Conn {
    fn open(addr: SocketAddr) -> Self {
        let w = TcpStream::connect(addr).unwrap_or_else(|e| panic!("{e}"));
        let _ = w.set_read_timeout(Some(Duration::from_secs(20)));
        let r = BufReader::new(w.try_clone().unwrap_or_else(|e| panic!("{e}")));
        Self { w, r }
    }

    fn send(&mut self, line: &str) {
        writeln!(self.w, "{line}").unwrap_or_else(|e| panic!("{e}"));
    }

    fn line(&mut self) -> Option<Value> {
        let mut s = String::new();
        match self.r.read_line(&mut s) {
            Ok(0) | Err(_) => None,
            Ok(_) => Some(wire::read(s.trim_end()).unwrap_or_else(|e| panic!("{e}: {s}"))),
        }
    }

    /// Reads until a line of type `t`; the line as sent.
    fn until_raw(&mut self, t: &str) -> String {
        loop {
            let mut s = String::new();
            match self.r.read_line(&mut s) {
                Ok(0) | Err(_) => panic!("closed before {t}"),
                Ok(_) => {}
            }
            let v = wire::read(s.trim_end()).unwrap_or_else(|e| panic!("{e}: {s}"));
            if wire::kind(&v) == t {
                return s.trim_end().to_string();
            }
        }
    }

    /// Reads until a line of type `t`.
    fn until(&mut self, t: &str) -> Value {
        loop {
            let v = self.line().unwrap_or_else(|| panic!("closed before {t}"));
            if wire::kind(&v) == t {
                return v;
            }
        }
    }
}

fn create(addr: SocketAddr, format: u8, seats: &[&str]) -> Result<(String, Vec<String>), String> {
    let mut c = Conn::open(addr);
    let kinds: Vec<String> = seats.iter().map(|s| format!("{s:?}")).collect();
    c.send(&format!(
        "{{\"t\":\"create\",\"v\":2,\"format\":{format},\"seats\":[{}]}}",
        kinds.join(",")
    ));
    let v = c.line().ok_or("closed")?;
    if wire::kind(&v) != "created" {
        return Err(v.get("reason").and_then(Value::str).unwrap_or("?").into());
    }
    let game = v.get("game").and_then(Value::str).unwrap_or("").to_string();
    let tokens = v
        .get("tokens")
        .and_then(Value::arr)
        .unwrap_or_default()
        .iter()
        .map(|t| t.str().unwrap_or("").to_string())
        .collect();
    Ok((game, tokens))
}

/// A `deck` line of `cards` (ids), as `[name, count]` lines.
fn deck_line(r: &Real, cards: &[u16], commanders: &[u16]) -> String {
    let mut counts: Vec<(u16, u32)> = Vec::new();
    for &c in cards {
        match counts.iter_mut().find(|x| x.0 == c) {
            Some(x) => x.1 += 1,
            None => counts.push((c, 1)),
        }
    }
    let name = |c: u16| format!("{:?}", r.names[usize::from(c) - 1]);
    let main: Vec<String> = counts
        .iter()
        .map(|&(c, n)| format!("[{},{n}]", name(c)))
        .collect();
    let cmd: Vec<String> = commanders.iter().map(|&c| name(c)).collect();
    format!(
        "{{\"t\":\"deck\",\"v\":2,\"main\":[{}],\"commanders\":[{}]}}",
        main.join(","),
        cmd.join(",")
    )
}

fn join(addr: SocketAddr, game: &str, seat: u8, token: &str) -> Conn {
    let mut c = Conn::open(addr);
    c.send(&wire::hello(game, seat, token));
    let w = c.line().unwrap_or_else(|| panic!("no welcome"));
    assert_eq!(wire::kind(&w), "welcome", "{w:?}");
    c
}

fn reason(v: &Value) -> String {
    v.get("reason")
        .and_then(Value::str)
        .unwrap_or("")
        .to_string()
}

/// Plays a seat with the fixed policy until the `over` line, conceding at
/// its decision number `concede_at` when given. Returns the `over` line.
fn play(c: &mut Conn, concede_at: Option<usize>) -> Value {
    let mut bot = Policy::fixed();
    let mut n = 0;
    loop {
        let v = c.line().unwrap_or_else(|| panic!("closed before over"));
        match wire::kind(&v) {
            "decision" if concede_at == Some(n) => {
                c.send(&wire::bare("concede"));
                n += 1;
            }
            "decision" => {
                let ask = wire::read_ask(&v).unwrap_or_else(|e| panic!("{e}"));
                c.send(&wire::answer(&bot.choose(&ask)));
                n += 1;
            }
            "refused" if !reason(&v).starts_with("stale") => panic!("refused: {v:?}"),
            "over" => return v,
            _ => {}
        }
    }
}

/// The export over the wire replays to the hash the record's last entry
/// carries: the game is its setup plus answers.
fn export_replays(r: &'static Real, c: &mut Conn, rec: &Path) {
    c.send(&wire::bare("export"));
    let line = c.until_raw("replay");
    let s = Session::replay(&r.book, r.names.clone(), &line).unwrap_or_else(|e| panic!("{e}"));
    let l = record::load(rec).unwrap_or_else(|e| panic!("{e}"));
    assert!(l.over.is_some(), "the record ends with the result");
    assert_eq!(l.rows.last().map(|x| x.chain), Some(s.chain()));
    assert_eq!(l.rows.len(), s.entries().len());
}

/// 18 phase 1: a table is created over the wire; a person's deck is
/// refused for an unknown card, for its size (CR 100.2a), and in Commander
/// without a commander (CR 903.3); a checked deck is taken; when both
/// people's decks are in, the game starts, is played to the end, and its
/// export replays to its record's hash. A bot seat cannot be joined.
#[test]
fn a_table_created_over_the_wire_checks_decks_and_plays() {
    let Some(r) = real() else { return };
    let d = dir("table");
    let (addr, shared) = server(r, &d, Caps::DEFAULT);

    let (cg, ct) =
        create(addr, 0, &["human", "fixed", "fixed", "fixed"]).unwrap_or_else(|e| panic!("{e}"));
    let mut c = join(addr, &cg, 0, &ct[0]);
    c.until("table");
    c.send(&deck_line(r, &r.decks[0], &[]));
    let v = c.until("refused");
    assert!(reason(&v).contains("CommanderCount(0)"), "{v:?}");

    let (game, tokens) =
        create(addr, 2, &["human", "human", "fixed", "random"]).unwrap_or_else(|e| panic!("{e}"));
    assert!(tokens[0].len() == 32 && tokens[1].len() == 32 && tokens[2].is_empty());
    let mut bad = Conn::open(addr);
    bad.send(&wire::hello(&game, 2, ""));
    assert_eq!(reason(&bad.until("refused")), "bad token");

    let mut a = join(addr, &game, 0, &tokens[0]);
    let t = a.until("table");
    assert_eq!(wire::int(&t, "format"), Some(2));
    a.send(r#"{"t":"deck","v":2,"main":[["No Such Card",60]]}"#);
    assert!(reason(&a.until("refused")).contains("unknown card"));
    a.send(&deck_line(r, &r.decks[0][..59], &[]));
    assert!(reason(&a.until("refused")).contains("Size(59)"));
    a.send(&wire::answer(&gx_server::session::Answer {
        tag: 0,
        ids: vec![0],
    }));
    assert!(reason(&a.until("refused")).contains("waiting for decks"));
    a.send(&deck_line(r, &r.decks[0], &[]));
    let t = a.until("table");
    assert!(
        t.get("seats")
            .and_then(Value::arr)
            .is_some_and(|s| s[0].get("deck") == Some(&Value::Bool(true)))
    );

    let mut b = join(addr, &game, 1, &tokens[1]);
    b.until("table");
    b.send(&deck_line(r, &r.decks[1], &[]));
    let pa = std::thread::spawn(move || {
        let o = play(&mut a, None);
        (a, o)
    });
    let ob = play(&mut b, None);
    let (mut a, oa) = pa.join().unwrap_or_else(|_| panic!("seat 0"));
    // The number of the message is each seat's own; the result is the same.
    for k in ["t", "v", "winners", "life", "turns", "halt"] {
        assert_eq!(oa.get(k), ob.get(k), "{k}");
    }
    assert!(wire::int(&oa, "winners").is_some_and(|w| w != 0));
    export_replays(r, &mut a, &record::path(&d, &game));
    a.send(&wire::bare("bye"));
    b.send(&wire::bare("bye"));
    drop((a, b));
    wait(&shared, |h| h.key(&game).is_none());
    let _ = std::fs::remove_dir_all(&d);
}

/// Waits (on the host's change signal, at most 400 waits of 50 ms) until
/// `f` holds.
fn wait(shared: &Arc<Shared<P>>, f: impl Fn(&Host<P>) -> bool) {
    // Bounded by waits that time out (50 ms each, 400 of them), not by
    // a clock: every handled line also wakes this wait.
    let mut h = shared.lock();
    let mut idle = 0;
    while !f(&h) {
        assert!(idle < 400, "timed out");
        let (g, t) = shared
            .changed
            .wait_timeout(h, Duration::from_millis(50))
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        h = g;
        idle += usize::from(t.timed_out());
    }
}

/// CR 104.3a, 800.4a over the wire: a person concedes at their third
/// decision; the bots play on to the end; the person still gets the result;
/// the record holds the leave at its place and the export replays to its
/// hash.
#[test]
fn a_concession_over_the_wire_is_recorded_and_replays() {
    let Some(r) = real() else { return };
    let d = dir("concede");
    let (addr, _shared) = server(r, &d, Caps::DEFAULT);
    let (game, tokens) =
        create(addr, 2, &["human", "fixed", "fixed", "fixed"]).unwrap_or_else(|e| panic!("{e}"));
    let mut a = join(addr, &game, 0, &tokens[0]);
    a.send(&deck_line(r, &r.decks[0], &[]));
    let over = play(&mut a, Some(2));
    assert_eq!(
        wire::int(&over, "winners").map(|w| w & 1),
        Some(0),
        "seat 0 left"
    );
    a.send(&wire::bare("concede"));
    assert_eq!(reason(&a.until("refused")), "the game is over");
    let l = record::load(&record::path(&d, &game)).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        l.rows
            .iter()
            .filter(|x| x.entry == record::Entry::Leave(0))
            .count(),
        1
    );
    export_replays(r, &mut a, &record::path(&d, &game));
    let _ = std::fs::remove_dir_all(&d);
}

/// 18 "Crash recovery" over the wire: a person plays 30 decisions and
/// drops at their own decision; a new server over the same record directory
/// resumes the game by replay at the person's next `hello` (same token):
/// the same event hash and the same posed decision. The record lists it as
/// unfinished.
#[test]
fn a_game_resumes_by_replay_in_a_new_server() {
    let Some(r) = real() else { return };
    let d = dir("resume");
    let (addr, first) = server(r, &d, Caps::DEFAULT);
    let (game, tokens) =
        create(addr, 2, &["human", "fixed", "fixed", "random"]).unwrap_or_else(|e| panic!("{e}"));
    let mut a = join(addr, &game, 0, &tokens[0]);
    a.send(&deck_line(r, &r.decks[0], &[]));
    let mut bot = Policy::fixed();
    let mut last = None;
    for _ in 0..30 {
        let v = a.until("decision");
        let ask = wire::read_ask(&v).unwrap_or_else(|e| panic!("{e}"));
        a.send(&wire::answer(&bot.choose(&ask)));
    }
    while last.is_none() {
        let v = a.until("decision");
        let k = first.lock().key(&game).unwrap_or_else(|| panic!("held"));
        let posed = first.lock().games[&k]
            .session
            .as_ref()
            .filter(|s| s.posed().is_some_and(|p| p.decision.answerer == 0))
            .and_then(|s| s.tag());
        if posed == wire::int(&v, "tag").and_then(|t| u32::try_from(t).ok()) {
            last = Some(v);
        } else {
            let ask = wire::read_ask(&v).unwrap_or_else(|e| panic!("{e}"));
            a.send(&wire::answer(&bot.choose(&ask)));
        }
    }
    a.send(&wire::bare("bye"));
    drop(a);
    let k = first.lock().key(&game).unwrap_or_else(|| panic!("held"));
    wait(&first, |h| !h.games[&k].joined[0]);
    let chain = first.lock().games[&k].session.as_ref().map(|s| s.chain());
    assert_eq!(
        record::unfinished(&d).unwrap_or_default(),
        vec![game.clone()]
    );

    let (addr2, second) = server(r, &d, Caps::DEFAULT);
    let mut b = join(addr2, &game, 0, &tokens[0]);
    b.until("view");
    let v = b.until("decision");
    let last = last.unwrap_or_else(|| panic!("a decision"));
    assert_eq!(wire::int(&v, "tag"), wire::int(&last, "tag"));
    assert_eq!(v.get("options"), last.get("options"));
    let k2 = second
        .lock()
        .key(&game)
        .unwrap_or_else(|| panic!("resumed"));
    assert_eq!(
        second.lock().games[&k2].session.as_ref().map(|s| s.chain()),
        chain
    );
    b.send(&wire::bare("concede"));
    let over = play(&mut b, None);
    assert!(wire::int(&over, "winners").is_some());
    let l = record::load(&record::path(&d, &game)).unwrap_or_else(|e| panic!("{e}"));
    assert!(
        l.over.is_some()
            && l.rows.contains(&record::Row {
                entry: record::Entry::Leave(0),
                chain: l
                    .rows
                    .iter()
                    .find(|x| x.entry == record::Entry::Leave(0))
                    .map_or(0, |x| x.chain),
            })
    );
    let _ = std::fs::remove_dir_all(&d);
}

/// Every bound is hit (18 phase 1): a third table past a cap of two is
/// refused; an answer past the game's answer cap is refused; more ids than
/// the decision lists are refused; a table older than its wait is freed.
#[test]
fn the_hosts_bounds_hold() {
    let Some(r) = real() else { return };
    let d = dir("caps");
    let caps = Caps {
        games: 2,
        answers: 6,
        table: 256,
    };
    let (addr, shared) = server(r, &d, caps);
    let (game, tokens) =
        create(addr, 2, &["human", "fixed", "fixed", "fixed"]).unwrap_or_else(|e| panic!("{e}"));
    create(addr, 2, &["human", "human", "human", "human"]).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        create(addr, 2, &["human", "fixed", "fixed", "fixed"])
            .err()
            .as_deref(),
        Some("server full: games")
    );
    let mut a = join(addr, &game, 0, &tokens[0]);
    a.send(&deck_line(r, &r.decks[0], &[]));
    let v = a.until("decision");
    let ask = wire::read_ask(&v).unwrap_or_else(|e| panic!("{e}"));
    let mut many = Policy::fixed().choose(&ask);
    many.ids = vec![0; ask.options.len() + 1];
    a.send(&wire::answer(&many));
    let e = a.until("refused");
    assert!(reason(&e).contains("the decision lists"), "{e:?}");
    a.send(&wire::answer(&Policy::fixed().choose(&ask)));
    // The bots and the person answer until the game's cap; then any answer
    // is refused and the game holds where it is.
    let k = shared.lock().key(&game).unwrap_or_else(|| panic!("held"));
    let recorded = |sh: &Arc<Shared<P>>| {
        sh.lock().games[&k]
            .session
            .as_ref()
            .map_or(0, |s| s.recorded())
    };
    let _ = a.w.set_read_timeout(Some(Duration::from_millis(300)));
    let mut bot = Policy::fixed();
    let mut n = 0;
    let refused = loop {
        n += 1;
        assert!(n < 200, "timed out");
        match a.line() {
            Some(v) if wire::kind(&v) == "decision" => {
                let ask = wire::read_ask(&v).unwrap_or_else(|e| panic!("{e}"));
                a.send(&wire::answer(&bot.choose(&ask)));
            }
            Some(v) if wire::kind(&v) == "refused" => break reason(&v),
            Some(_) => {}
            None if recorded(&shared) == 6 => {
                a.send(&wire::answer(&gx_server::session::Answer {
                    tag: 0,
                    ids: vec![0],
                }));
            }
            None => {}
        }
    };
    assert_eq!(refused, "the game reached its answer limit");
    assert_eq!(
        shared.lock().games[&k]
            .session
            .as_ref()
            .map(|s| s.recorded()),
        Some(6)
    );

    // A table waits through `Caps::table` later creates that made a table
    // (refused ones do not count): with a wait of none, the next create
    // frees the four-person table, which never got its decks, and is taken.
    shared.lock().caps.table = 0;
    create(addr, 2, &["human", "fixed", "fixed", "fixed"]).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(shared.lock().games.len(), 2, "the old table was freed");
    let _ = std::fs::remove_dir_all(&d);
}

/// Creates a table of `seats` with automatic payment on, through the host
/// (no socket): its game id and tokens.
fn host_create(host: &mut Host<P>, seats: &[&str]) -> (String, Vec<String>) {
    let kinds: Vec<String> = seats.iter().map(|s| format!("{s:?}")).collect();
    let line = format!(
        "{{\"t\":\"create\",\"v\":2,\"format\":2,\"seats\":[{}],\"autopay\":true}}",
        kinds.join(",")
    );
    let made = host.create(&line).unwrap_or_else(|e| panic!("{e}"));
    let v = wire::read(&made).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(wire::kind(&v), "created", "{v:?}");
    let game = v.get("game").and_then(Value::str).unwrap_or("").to_string();
    let tokens = v
        .get("tokens")
        .and_then(Value::arr)
        .unwrap_or_default()
        .iter()
        .map(|t| t.str().unwrap_or("").to_string())
        .collect();
    (game, tokens)
}

/// 18, "the host frees what is done" (#1584): a finished game with no person
/// seated is freed, and a `native-<name>` seat is a bot, not a person
/// (CR 800.4a: the human seat concedes, then its connection drops). The
/// three bot seats stay joined to the end, as the server's bot threads do,
/// so a game that counted a native bot would never be freed and
/// `Caps::games` would fill. A joined seat is no reason to hold it either
/// once every line it was queued has been taken (`Host::reap`).
#[test]
fn a_finished_game_with_a_native_bot_and_no_person_is_reaped() {
    let Some(r) = real() else { return };
    let lobby = gx_server::real::lobby(r, None, false);
    let mut host: Host<P> = Host::with_lobby(lobby, Caps::DEFAULT);
    let (game, tokens) = host_create(&mut host, &["human", "native-fixed", "fixed", "random"]);
    let (k, seat) = host
        .hello(&wire::hello(&game, 0, &tokens[0]))
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(seat, 0);
    // The person's deck starts the table and queues the three bot seats.
    host.handle(k, 0, &deck_line(r, &r.decks[0], &[]));
    let bots = host.take_bots();
    assert_eq!(bots.len(), 3, "three bot seats");
    // Joining a bot seat, as `net::spawn_bot` does, and keeping its policy
    // to step it on this thread.
    let mut native = None;
    let mut pols: [Option<Policy>; N] = Default::default();
    for (kb, seat, p) in bots {
        assert_eq!(kb, k);
        host.join_bot(k, seat);
        match p {
            Policy::Native(b) => native = Some(b),
            p => pols[usize::from(seat)] = Some(p),
        }
    }
    let mut native = native.expect("seat 1 is native-fixed");
    let mut human = Policy::fixed();
    // The human seat concedes at its first decision and its connection
    // drops; the bot seats play the game to its end and hold theirs.
    let mut conceded = false;
    let mut n = 0;
    while !host.games[&k].over() {
        n += 1;
        assert!(n < 100_000, "no end in {n} steps");
        let _ = host.native_step(k, 1, &mut native);
        for seat in [0u8, 2, 3] {
            let pol = if seat == 0 {
                &mut human
            } else {
                pols[usize::from(seat)].as_mut().expect("a wire bot")
            };
            for line in host.take(k, seat) {
                let v = wire::read(&line).unwrap_or_else(|e| panic!("{e}"));
                if wire::kind(&v) != "decision" {
                    continue;
                }
                if seat == 0 && !conceded {
                    conceded = true;
                    host.handle(k, 0, &wire::bare("concede"));
                    host.leave(k, 0);
                    break;
                }
                let ask = wire::read_ask(&v).unwrap_or_else(|e| panic!("{e}"));
                host.handle(k, seat, &wire::answer(&pol.choose(&ask)));
            }
        }
    }
    assert!(conceded, "the human seat conceded");
    assert!(!host.games[&k].joined[0], "the human seat left");
    // Every seat takes the `over` the last transition queued, as its writer
    // does: a line nobody has taken holds the game (`Host::reap`).
    for seat in 0..N as u8 {
        let _ = host.take(k, seat);
    }
    assert_eq!(host.reap(), 1, "the finished game is still held");
    assert!(!host.has(k), "the finished game is gone");
}

/// 17, "Failure modes": a finished game is not freed while a seat still has
/// lines nobody has taken, so a seat is never refused with "game closed"
/// for a line it was about to be sent. The flake this fixes: four seats on
/// sockets, the first to receive its `over` says `bye` and leaves, and the
/// host freed the game under the other three.
#[test]
fn a_finished_game_holds_until_every_seat_has_its_lines() {
    let Some(r) = real() else { return };
    let lobby = gx_server::real::lobby(r, None, false);
    let mut host: Host<P> = Host::with_lobby(lobby, Caps::DEFAULT);
    let (game, _tokens) = host_create(&mut host, &["fixed", "fixed", "fixed", "fixed"]);
    let k = host.key(&game).unwrap_or_else(|| panic!("held"));
    // The seats the server would start threads for, stepped here.
    let mut bots: [Option<Policy>; N] = Default::default();
    for (kb, seat, p) in host.take_bots() {
        assert_eq!(kb, k);
        host.join_bot(k, seat);
        bots[usize::from(seat)] = Some(p);
    }
    // Played to the end: the loop stops at the answer that ends the game, so
    // every seat's last `update` and `over` are still queued.
    let mut n = 0;
    'game: while !host.games[&k].over() {
        n += 1;
        assert!(n < 100_000, "no end in {n} steps");
        for seat in 0..N as u8 {
            let pol = bots[usize::from(seat)]
                .as_mut()
                .unwrap_or_else(|| panic!("seat {seat} is a bot"));
            for line in host.take(k, seat) {
                let v = wire::read(&line).unwrap_or_else(|e| panic!("{e}"));
                if wire::kind(&v) != "decision" {
                    continue;
                }
                let ask = wire::read_ask(&v).unwrap_or_else(|e| panic!("{e}"));
                host.handle(k, seat, &wire::answer(&pol.choose(&ask)));
                if host.games[&k].over() {
                    break 'game;
                }
            }
        }
    }
    assert!(
        (0..N).all(|s| host.waiting(k, s as u8) > 0),
        "the game ended with every seat's `over` still queued"
    );
    // The seat that read its result first leaves; the others have not been
    // sent theirs, so the game's place is theirs to finish with.
    host.leave(k, 0);
    assert!(
        host.has(k),
        "a seat leaving does not free a game the rest are owed"
    );
    assert_eq!(
        host.reap(),
        0,
        "nor does a reap: a line is still to deliver"
    );
    for seat in 0..N as u8 {
        let _ = host.take(k, seat);
    }
    host.leave(k, 1);
    assert!(
        !host.has(k),
        "freed once every seat has been sent its lines"
    );
    assert_eq!(
        host.closed(k),
        Some(&Closed::Over),
        "the host kept why it went, for a seat that asks after it"
    );
    assert!(
        host.why_closed(k).contains("reaped"),
        "the reason a seat is told: {}",
        host.why_closed(k)
    );
}
