//! Wire serialization test for convoke/improvise `CHOOSE` options in
//! `Topic::Mana` (#1401 item 31): emits the tapped permanent's wire object
//! reference and `"pip"`, never raw packed `(slot << 3) | pip` in `"n"`.

gx_alloc::install!();

use gx_core::control::cast::{convoke, stage};
use gx_core::control::{FrameKind, Topic, frame_size};
use gx_core::legal::{class, code};
use gx_server::json::Out;
use gx_server::session::{Dv, N, St};
use gx_server::view::{Defs, For, Numbers, write_option};
use gx_server::wire::{self, Value};
use gx_state::event::emit::frame;
use gx_state::event::{EmitStore, Event, emit};
use gx_state::journal::NoJournal;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::NoProgram;

fn put(g: &mut St, d: &mut Dv, slot: u32, z: u8, owner: u8, card: u32) {
    let ev = Event::zone_move(0, slot, pack_dest(z, Pos::Bottom), Cause::Create)
        .with_b(card | u32::from(owner) << 24);
    assert!(emit::<NoJournal, (), St>(g, d, &mut (), &ev, &[]).is_ok());
}

fn pose_cast_mana(g: &mut St) {
    let r = g.regions();
    let size = frame_size(FrameKind::Cast, r.slots.len(), 0);
    let at = 0usize;
    let f = r.frames.get_mut(at..at + size).expect("room for a frame");
    f.fill(0);
    f[frame::KIND] = FrameKind::Cast as u8;
    f[frame::SIZE..frame::SIZE + 2].copy_from_slice(&(size as u16).to_le_bytes());
    f[frame::PC..frame::PC + 2].copy_from_slice(&stage::MANA.to_le_bytes());
    f[frame::BELOW..frame::BELOW + 2].copy_from_slice(&frame::NONE_BELOW.to_le_bytes());
    r.control.depth = 1;
    r.control.top = at as u16;
    r.control.used = (at + size) as u16;
}

#[test]
fn convoke_choose_option_emits_wire_ref_and_pip_not_packed_n() {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    put(&mut g, &mut d, 37, zone::battlefield(N), 2, 142);
    pose_cast_mana(&mut g);

    let c = code(class::CHOOSE, convoke::encode(37, 4));
    let mut out = Out::new();
    let mut defs = Defs::default();
    {
        let nums = Numbers::of(&mut g);
        let mut f = For {
            g: &mut g,
            seat: 2,
            defs: &mut defs,
            nums: &nums,
        };
        write_option(&mut out, &mut f, &NoProgram, c, Topic::Mana);
    }
    let line = out.finish();
    let v = wire::read(&line).unwrap_or_else(|e| panic!("bad json {line}: {e}"));

    assert_eq!(v.get("act").and_then(Value::str), Some("choose"));
    assert_eq!(
        v.get("n"),
        None,
        "convoke option must not leak packed (slot << 3) | pip in \"n\": {line}"
    );
    assert_eq!(wire::int(&v, "pip"), Some(4), "pip mismatch: {line}");
    assert_eq!(wire::int(&v, "own"), Some(2), "owner mismatch: {line}");
    let src = v
        .get("src")
        .unwrap_or_else(|| panic!("convoke option missing \"src\" object ref: {line}"));
    assert_eq!(wire::int(src, "o"), Some(37), "slot mismatch: {line}");
    assert_eq!(wire::int(src, "card"), Some(142), "card mismatch: {line}");
    assert_eq!(wire::int(src, "own"), Some(2), "src owner mismatch: {line}");
    assert_eq!(wire::int(src, "ctl"), Some(2), "src ctl mismatch: {line}");
}
