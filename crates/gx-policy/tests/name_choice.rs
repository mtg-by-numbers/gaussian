//! `gx_policy::answer_with_names` and `answer_clairvoyant_with_names` deliver
//! stable `u32` name ids to policies answering `Choose` (`kind::NAME`)
//! decisions (#1401 item 32).

gx_alloc::install!();

use core::mem::offset_of;

use gx_core::control::choose::kind;
use gx_core::control::{Decision, DecisionKind, FrameKind, Topic};
use gx_core::legal::{class, code};
use gx_encode::{FullView, Pending, SeatView};
use gx_policy::{
    ClairvoyantPolicy, Ctx, Info, Policy, Tier, answer_clairvoyant_with_names, answer_with_names,
};
use gx_state::event::EmitStore;
use gx_state::event::emit::frame;
use gx_state::store::d04_control_stack::FrameChoose;
use gx_state::store::n4::Store;

static RECORD_INFO: Info = Info {
    name: "test/record-names",
    tier: Tier::Experimental,
    needs_autopay: false,
    needs_chars: false,
    memory_bytes: 0,
};

struct RecordMasked {
    seen: [i32; 4],
    len: usize,
}

impl Policy for RecordMasked {
    fn info(&self) -> &'static Info {
        &RECORD_INFO
    }
    fn reset(&mut self, _seed: u64, _seat: u8) {
        self.seen = [0; 4];
        self.len = 0;
    }
    fn choose(&mut self, v: &SeatView<'_>, p: &Pending<'_>, _cx: &Ctx) -> u16 {
        let opts = v.options(p).expect("answerer view");
        self.len = 0;
        for a in opts.iter() {
            if let Some(dst) = self.seen.get_mut(self.len) {
                *dst = a.value;
                self.len += 1;
            }
        }
        1
    }
}

struct RecordClairvoyant {
    seen: [i32; 4],
    len: usize,
}

impl ClairvoyantPolicy for RecordClairvoyant {
    fn info(&self) -> &'static Info {
        &RECORD_INFO
    }
    fn reset(&mut self, _seed: u64, _seat: u8) {
        self.seen = [0; 4];
        self.len = 0;
    }
    fn choose(&mut self, v: &FullView<'_>, p: &Pending<'_>, _cx: &Ctx) -> u16 {
        let opts = v.options(p).expect("answerer full view");
        self.len = 0;
        for a in opts.iter() {
            if let Some(dst) = self.seen.get_mut(self.len) {
                *dst = a.value;
                self.len += 1;
            }
        }
        2
    }
}

fn pose_name_store() -> (Box<Store>, Decision) {
    let mut g = Box::new(Store::EMPTY);
    let r = g.regions();
    let size = gx_core::control::choose::size(r.slots.len());
    let at = 0usize;
    let f = r.frames.get_mut(at..at + size).expect("room for a frame");
    f.fill(0);
    f[frame::KIND] = FrameKind::Choose as u8;
    f[frame::SIZE..frame::SIZE + 2].copy_from_slice(&(size as u16).to_le_bytes());
    f[frame::BELOW..frame::BELOW + 2].copy_from_slice(&frame::NONE_BELOW.to_le_bytes());
    f[offset_of!(FrameChoose, ckind)] = kind::NAME;
    r.control.depth = 1;
    r.control.top = at as u16;
    r.control.used = (at + size) as u16;

    let d = Decision {
        seat: 0,
        answerer: 0,
        kind: DecisionKind::Choose,
        topic: Topic::Plain,
        frame: at as u16,
        count: 3,
        tag: 0,
    };
    (g, d)
}

#[test]
fn answer_with_names_delivers_stable_name_ids_to_masked_and_clairvoyant_policies() {
    let (mut g, d) = pose_name_store();
    let names = [301u32, 709, 1068];
    let codes = [
        code(class::CHOOSE, 0),
        code(class::CHOOSE, 1),
        code(class::CHOOSE, 2),
    ];
    let cx = Ctx {
        seed: 7,
        seat: 0,
        ordinal: 0,
        turn: 1,
    };

    let mut masked = RecordMasked {
        seen: [0; 4],
        len: 0,
    };
    let armed = gx_alloc::check::arm();
    let idx = answer_with_names(&mut masked, &mut *g, None, &d, &codes, &cx, &names);
    assert_eq!(armed.disarm(), 0, "answer_with_names must not allocate");
    assert_eq!(idx, 1);
    assert_eq!(&masked.seen[..masked.len], &[301, 709, 1068]);

    let mut seer = RecordClairvoyant {
        seen: [0; 4],
        len: 0,
    };
    let armed = gx_alloc::check::arm();
    let idx = answer_clairvoyant_with_names(&mut seer, &mut *g, None, &d, &codes, &cx, &names);
    assert_eq!(
        armed.disarm(),
        0,
        "answer_clairvoyant_with_names must not allocate"
    );
    assert_eq!(idx, 2);
    assert_eq!(&seer.seen[..seer.len], &[301, 709, 1068]);
}
