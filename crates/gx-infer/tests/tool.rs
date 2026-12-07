//! The `gxnet` command (`gx_infer::tool`, 22 "Net tools"): `inspect`, `kit`
//! and `uniform` over a `Uniform` net with its `GOLD` section, and each
//! refusal printed by its Rust name.

gx_alloc::install!();

use gx_encode::Registry;
use gx_encode::rows::ROWS_1;
use gx_infer::file::{Archs, Spec, write};
use gx_infer::kit::gold;
use gx_infer::model::{Model, ModelInfo, Shape, Uniform};
use gx_infer::tool::{inspect, kit, run, uniform};

fn net() -> Vec<u8> {
    uniform(4, "rows/1", &Registry::builtin()).expect("writes")
}

fn info() -> ModelInfo {
    Uniform::new(4, &ROWS_1).info().clone()
}

fn file(i: &ModelInfo, layers: &[(u8, u32, u32, &[u8])]) -> Vec<u8> {
    write(&Spec {
        info: i,
        layers,
        extra: &[],
    })
}

fn both(b: &[u8]) -> (Result<String, String>, Result<String, String>) {
    let (reg, archs) = (Registry::builtin(), Archs::builtin());
    (inspect(b, &reg, &archs), kit(b, &reg, &archs))
}

#[test]
fn inspect_prints_the_sections_the_header_and_the_load() {
    let b = net();
    let out = inspect(&b, &Registry::builtin(), &Archs::builtin()).expect("loads");
    for want in [
        "gxnet/2 minor 0, exact, ",
        "section NAME ",
        "section HEAD ",
        "section GOLD 18 bytes\n",
        "arch uniform/1 front 0, encoder rows/1 ",
        "vocab none",
        "head value: Seat 4 cells, Pot, Shares",
        "head policy: Option 1024 cells, Logit, None",
        "load: ok, 1028 output cells",
    ] {
        assert!(out.contains(want), "{want:?} not in\n{out}");
    }
    let g = gold(&Uniform::new(4, &ROWS_1), &ROWS_1).expect("evaluates");
    assert!(out.contains(&format!("gold {:#018x} {:#018x}", g[0], g[1])));
}

#[test]
fn kit_passes_a_uniform_net_and_prints_the_fixed_observations() {
    let (_, k) = both(&net());
    let out = k.expect("passes");
    let g = gold(&Uniform::new(4, &ROWS_1), &ROWS_1).expect("evaluates");
    assert!(out.starts_with("kit: passed, 2 observations"), "{out}");
    assert!(out.contains("gold matched"), "{out}");
    assert!(out.contains("fixed 0: rows [1, 4, 256], n 512, "), "{out}");
    assert!(out.contains("fixed 1: rows [1, 2, 128], n 256, "), "{out}");
    assert!(out.contains(&format!("outputs {:#018x}\n", g[0])), "{out}");
    assert!(out.contains(&format!("outputs {:#018x}\n", g[1])), "{out}");
    // A file without GOLD still passes, and says so.
    let plain = Uniform::file(4, &ROWS_1);
    assert!(both(&plain).1.expect("passes").contains("gold absent"));
}

#[test]
fn each_refusal_prints_its_rust_name() {
    let refusal = |b: &[u8]| both(b).0.expect_err("refused");
    let mut b = net();
    b[0] = b'x';
    assert!(refusal(&b).ends_with("refused: Format(Magic)"));
    let mut b = net();
    b[6] = b'1';
    assert!(refusal(&b).ends_with("refused: Format(Major(1))"));
    let mut b = net();
    *b.last_mut().expect("bytes") ^= 1;
    assert!(refusal(&b).starts_with("refused: Digest { want: "));
    assert!(refusal(&b[..10]).ends_with("refused: Format(Short)"));
    let b = net();
    let out = inspect(&b, &Registry::new(), &Archs::builtin()).expect_err("refused");
    assert!(out.ends_with("refused: Encoder(Unknown)"), "{out}");
    let out = inspect(&b, &Registry::builtin(), &Archs::default()).expect_err("refused");
    assert!(
        out.ends_with("load: refused: Arch(\"uniform\", 1)"),
        "{out}"
    );
    let out = kit(&b, &Registry::builtin(), &Archs::default()).expect_err("refused");
    assert_eq!(out, "refused: Arch(\"uniform\", 1)");

    let mut i = info();
    i.heads[0].shape = Shape::Fixed;
    assert!(refusal(&file(&i, &[])).ends_with("load: refused: Head(\"value\")"));
    let out = refusal(&file(&info(), &[(1, 2, 3, &[7; 6])]));
    assert!(out.contains("layer kind 1 k 2 n 3 at "), "{out}");
    assert!(out.ends_with("load: refused: Shape(\"a uniform model has no layers\")"));

    let mut i = info();
    i.gold = Some([1, 2]);
    let out = both(&file(&i, &[])).1.expect_err("fails");
    assert!(
        out.starts_with("kit: failed Gold at observation 0: "),
        "{out}"
    );
}

#[test]
fn the_command_writes_a_uniform_net_and_reads_it_back() {
    let dir = std::env::var_os("TEST_TMPDIR").map_or_else(std::env::temp_dir, Into::into);
    let path = dir.join(format!("gxnet-tool-{}.gxnet", std::process::id()));
    let p = path.to_str().expect("utf-8").to_owned();
    let (reg, archs) = (Registry::builtin(), Archs::builtin());
    let argv = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    let out = run(&argv(&["uniform", "3", &p]), &reg, &archs).expect("writes");
    assert!(out.starts_with(&format!("wrote {p}, ")), "{out}");
    let out = run(&argv(&["inspect", &p]), &reg, &archs).expect("reads");
    assert!(out.contains("head value: Seat 3 cells"), "{out}");
    assert!(run(&argv(&["kit", &p]), &reg, &archs).is_ok());
    std::fs::remove_file(&path).expect("removes");
    let usage = run(&argv(&["nope"]), &reg, &archs).expect_err("usage");
    assert!(usage.starts_with("usage: gxnet "));
    let out = run(&argv(&["uniform", "4", &p, "rows/9"]), &reg, &archs).expect_err("refused");
    assert_eq!(out, "refused: Encoder(Unknown)");
}
