//! `gx_log::trace`: the lines a [`Recorder`] writes for rows, a staged body, a rollback
//! and a posed decision, whole (03 "Undo marks"; D17); a write that fails, a line
//! longer than the recorder's buffer, and a recorder a panic drops.

gx_alloc::install!();

use gx_log::log::FullRing;
use gx_log::trace::{Head, Posed, Recorder};
use gx_state::event::emit::{NO_BODY, frame_bytes, frame_set, open_mark_logged, set_decision};
use gx_state::event::{Event, EventKind as K, emit, rollback};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark, StagedLog};
use gx_state::store::n4;
use std::path::PathBuf;

type St = n4::Store;

/// The `Full` log of these tests, as a harness's is: a ring, and a recorder told of every
/// row, staged payload and rollback.
struct Log {
    inner: FullRing,
    rec: Recorder,
}

impl FullLog for Log {
    fn staged(&mut self) -> Option<&mut dyn StagedLog> {
        Some(self)
    }
    fn append(&mut self, ev: &Event) {
        self.inner.append(ev);
        self.rec.row(ev);
    }
    fn mark(&self) -> FullMark {
        self.inner.mark()
    }
    fn check(&self, mark: FullMark) -> Result<(), FullLogError> {
        self.inner.check(mark)
    }
    fn restore(&mut self, mark: FullMark) -> Result<(), FullLogError> {
        let before = self.inner.mark().ring_tail;
        self.inner.restore(mark)?;
        self.rec.rollback(before - mark.ring_tail);
        Ok(())
    }
}

impl StagedLog for Log {
    fn stage(&mut self, _ev: &Event, words: &[u16]) {
        self.rec.staged(words);
    }
}

const HEAD: Head<'static> = Head {
    harness: "test",
    id: "a \"quoted\" id",
    seats: 4,
    point: "",
};

/// A file of this test run's own, removed when the test ends, pass or fail.
struct Temp(PathBuf);

impl Temp {
    fn new(name: &str) -> Temp {
        let file = format!("gx-trace-{}-{name}", std::process::id());
        Temp(std::env::temp_dir().join(file))
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn push(kind: u8, size: usize, pc: u32) -> Event {
    Event::new(K::FramePush, 0)
        .with_a(NO_BODY)
        .with_b(pc)
        .with_c(frame_bytes(kind, size, 0))
}

/// A mark that is rolled back holds a frame push with a staged body, a stage write, a
/// posed decision, its answer and two pops; the file is then these lines and no other.
///
/// Kills, among the recorder's mutations: the staged words of one row carried onto the
/// next (`staged_n` not reset), a seat of 0 left out as if it were none, `rb` with the
/// rows before the cut, a line without its `ln`, and two seat-header fields swapped on
/// the `dec` line.
#[test]
fn a_rolled_back_mark_leaves_whole_lines() {
    let path = Temp::new("lines.ndjson");
    let rec = Recorder::create(&path.0, &HEAD).expect("the trace file opens");
    let mut log = Log {
        inner: FullRing::new(),
        rec,
    };
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(n4::Derived::ZERO);
    let mut go = |g: &mut St, log: &mut Log, ev: Event, body: &[u16]| {
        let armed = gx_alloc::check::arm();
        emit::<Full, Log, St>(g, &mut d, log, &ev, body).expect("emits");
        assert_eq!(armed.disarm(), 0, "a traced emit allocates nothing");
    };
    let set = |at, w, v| {
        Event::new(K::FrameSet, 0)
            .with_b(v)
            .with_c(frame_set(at, w))
    };
    let pop = Event::new(K::FramePop, 0);
    go(&mut g, &mut log, push(0, 80, 2), &[]);
    // A Priority frame with a body: its four words are staged and written.
    let body = Event::new(K::FramePush, 0).with_c(frame_bytes(3, 16, 0));
    go(&mut g, &mut log, body, &[0x0700, 0, 0, 0]);
    let to = Event::new(K::PriorityTo, 0).with_seat(0);
    go(&mut g, &mut log, to, &[]);
    let h = open_mark_logged::<Full, Log, St>(&mut g, &mut log).expect("a mark opens");
    // Inside the mark: a Cast frame at 96, its stage, a decision at it and the answer
    // (the answer rewrites bytes 4 to 7 of the frame: stage 9, the frame below at 80).
    go(&mut g, &mut log, push(4, 64, 0), &[]);
    go(&mut g, &mut log, set(96 + 4, 2, 7), &[]);
    let (a, b) = set_decision(1, 2, 1, 0, 96, 3);
    let posed = Event::new(K::SetDecision, 0).with_a(a).with_b(b);
    go(&mut g, &mut log, posed, &[]);
    let made = Event::new(K::ChoiceMade, 0)
        .with_a(0x50 << 24 | 5)
        .with_b(9 | 80 << 16)
        .with_c(96 + 4);
    go(&mut g, &mut log, made, &[]);
    // A Choose frame at 160 whose body is staged, popped again, then the Cast frame.
    let choose = Event::new(K::FramePush, 0).with_c(frame_bytes(7, 24, 0));
    go(&mut g, &mut log, choose, &[1, 2, 3, 4, 5, 6, 7, 8]);
    go(&mut g, &mut log, pop, &[]);
    go(&mut g, &mut log, pop, &[]);
    assert_eq!(log.rec.rows(), 11);
    let mut d2 = Box::new(n4::Derived::ZERO);
    rollback::<Full, Log, St>(&mut g, &mut d2, &mut log, h, &mut [], &[]).expect("rolls back");
    assert_eq!(
        (log.rec.rows(), log.inner.len()),
        (3, 3),
        "the mark's rows are gone"
    );
    emit::<Full, Log, St>(&mut g, &mut d2, &mut log, &push(8, 24, 1), &[]).expect("emits");
    // Every seat-header field differs, so one read for another shows.
    g.header.seat_fields = [4, 1, 2, 3, 5, 8, 9, 64];
    let p = Posed {
        seat: 1,
        answerer: 2,
        kind: 2,
        topic: 7,
        frame: 96,
        count: 4,
        tag: 77,
    };
    log.rec.decision(&*g, &p);
    log.rec.line("note", "play", &[("x", 6)], "a \\ b");
    log.rec.end("over");
    assert!(!log.rec.failed());
    drop(log);
    let text = std::fs::read_to_string(&path.0).expect("the file has its name once the log is dropped");
    let want = [
        r#"{"t":"trace","v":2,"harness":"test","id":"a _quoted_ id","seats":4,"commit":"unknown","point":""}"#,
        r#"{"t":"e","i":0,"k":"FramePush","a":4294967295,"b":2,"c":2560}"#,
        r#"{"t":"e","i":1,"k":"FramePush","c":515,"stn":4,"st":[1792,0,0,0]}"#,
        r#"{"t":"e","i":2,"k":"PriorityTo","s":0}"#,
        r#"{"t":"e","i":3,"k":"MarkOpen","a":1}"#,
        r#"{"t":"e","i":4,"k":"FramePush","a":4294967295,"c":2052}"#,
        r#"{"t":"e","i":5,"k":"FrameSet","b":7,"c":65636}"#,
        r#"{"t":"e","i":6,"k":"SetDecision","a":66049,"b":196704}"#,
        r#"{"t":"e","i":7,"k":"ChoiceMade","a":1342177285,"b":5242889,"c":100}"#,
        r#"{"t":"e","i":8,"k":"FramePush","c":775,"stn":8,"st":[1,2,3,4,5,6,7,8]}"#,
        r#"{"t":"e","i":9,"k":"FramePop"}"#,
        r#"{"t":"e","i":10,"k":"FramePop"}"#,
        r#"{"t":"rb","ln":1,"to":3,"drop":8}"#,
        r#"{"t":"e","i":3,"k":"FramePush","a":4294967295,"b":1,"c":776}"#,
        concat!(
            r#"{"t":"dec","ln":2,"i":4,"seat":1,"ans":2,"dk":"TriggerOrder","topic":"Replacement","at":96,"n":4,"tag":77,"#,
            r#""seats":4,"start":1,"act":2,"pri":3,"left":5,"win":8,"hfl":64,"turn":0,"cur":0,"pend":0,"stack":0,"#,
            r#""trig":[0,0,0,0],"fs":[[0,"Game",0,80,2,65535,"0000000000000000"],"#,
            r#"[80,"Priority",0,16,0,0,"0007000000000000"],[96,"TriggerOrder",0,24,1,80,"0000000000000000"]]}"#
        ),
        r#"{"t":"note","ln":3,"o":"play","x":6,"d":"a _ b"}"#,
        r#"{"t":"end","ln":4,"rows":4,"why":"over"}"#,
    ];
    let got: Vec<&str> = text.lines().collect();
    assert_eq!(got, want, "{text}");
    assert!(text.ends_with("}\n"));
}

/// A recorder whose file refuses a write says so and never gives the file its name.
/// Kills: a write's error dropped (`failed` never set), and the rename done whatever
/// happened.
#[test]
fn a_failed_write_keeps_the_temporary_name() {
    let (path, tmp) = (Temp::new("failed.ndjson"), Temp::new("failed.tmp"));
    std::fs::write(&tmp.0, b"").expect("the temporary file");
    // Opened for reading only: every write to it is refused.
    let out = std::fs::File::open(&tmp.0).expect("opens");
    let mut rec = Recorder::over(out, tmp.0.clone(), &path.0, &HEAD);
    assert!(!rec.failed(), "nothing is written before the buffer fills");
    for _ in 0..4000 {
        rec.row(&push(0, 80, 2));
    }
    assert!(rec.failed(), "the buffer went to the file and the write was refused");
    assert_eq!(rec.rows(), 4000, "the rows are still counted");
    drop(rec);
    assert!(tmp.0.exists() && !path.0.exists());
}

/// Lines pass through a fixed buffer: one longer than the buffer is written whole, and
/// rows on both sides of a full buffer are all there, in order.
/// Kills: a line cut at the end of the buffer, and bytes dropped when the buffer fills.
#[test]
fn a_line_longer_than_the_buffer_is_whole() {
    let path = Temp::new("long.ndjson");
    let mut rec = Recorder::create(&path.0, &HEAD).expect("the trace file opens");
    let long = "x".repeat(200_000);
    for _ in 0..3000 {
        rec.row(&push(0, 80, 2));
    }
    let armed = gx_alloc::check::arm();
    rec.line_fmt("ret", "err", format_args!("{long}"));
    rec.line("note", "long", &[], &long);
    assert_eq!(armed.disarm(), 0, "a long line allocates nothing");
    for _ in 0..3000 {
        rec.row(&push(0, 80, 2));
    }
    drop(rec);
    let text = std::fs::read_to_string(&path.0).expect("the trace");
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 1 + 3000 + 2 + 3000 + 1);
    assert_eq!(lines[3001], format!(r#"{{"t":"ret","ln":1,"o":"err","d":"{long}"}}"#));
    assert_eq!(lines[3002], format!(r#"{{"t":"note","ln":2,"o":"long","d":"{long}"}}"#));
    let rows = lines.iter().filter(|l| l.starts_with(r#"{"t":"e""#));
    for (i, l) in rows.enumerate() {
        assert_eq!(*l, format!(r#"{{"t":"e","i":{i},"k":"FramePush","a":4294967295,"b":2,"c":2560}}"#));
    }
    assert_eq!(lines[6003], r#"{"t":"end","ln":3,"rows":6000,"why":""}"#);
}

/// A run that panics drops its recorder on the way out: the file's last line says so,
/// whatever ending the harness had set, and the call that was open has no `ret` line.
/// Kills: the ending the harness set written for a run that never finished.
#[test]
fn a_recorder_dropped_by_a_panic_ends_panic() {
    let path = Temp::new("panic.ndjson");
    let run = std::panic::catch_unwind(|| {
        let mut rec = Recorder::create(&path.0, &HEAD).expect("the trace file opens");
        rec.end("pass");
        rec.line("call", "step", &[], "");
        rec.row(&push(0, 80, 2));
        panic!("a run that stops inside a call");
    });
    assert!(run.is_err());
    let text = std::fs::read_to_string(&path.0).expect("the trace");
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(
        lines[1..],
        [
            r#"{"t":"call","ln":1,"o":"step"}"#,
            r#"{"t":"e","i":0,"k":"FramePush","a":4294967295,"b":2,"c":2560}"#,
            r#"{"t":"end","ln":2,"rows":1,"why":"panic"}"#,
        ]
    );
}
