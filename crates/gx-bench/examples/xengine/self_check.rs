//! Self-checks and SHA-256 helper for `xengine`:
//! - Verifies `CanonFixed`, `CanonRandom`, `options_hash`, and `Projection`
//!   against `tools/xengine/parity/golden/`.
//! - Plays synthetic 4-seat Commander stand-in games to verify byte-equal
//!   traces on repeated seeds for both `canon-fixed` and `canon-random`.
//! - Verifies `--view=masked` and `--view=clairvoyant` both finish on the same
//!   seed with distinct mode fields, and that `--view=clairvoyant` is refused
//!   in parity mode.

use std::path::{Path, PathBuf};

use gx_bench::transition::n4::{Dv, St};
use gx_compile::layout::types;
use gx_oracle::canon::{
    CanonCtx, CanonFixed, CanonPolicy, CanonRandom, MAX_SEATS, StartGame, fnv1a64, options_hash,
};
use gx_oracle::trace::{Record, parse_hex_bytes_into, parse_hex64, parse_line, parse_options_into};
use gx_policy::ViewMode;
use gx_prog::format::FormatId;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Ability, Spell, Target, Timing};
use gx_state::event::mana;
use gx_state::scratch::n4::Scratch;
use gx_view::ce::part::{Face, Program};

use crate::canon_adapter::{CanonKind, CanonRunCfg, play_canon};
use crate::canon_state::SeatDeck;
use crate::{NativeRunCfg, PolicyChoice, play_native_game, validate_args};

/// Pure-Rust SHA-256 hex digest (FIPS 180-4) for the trace header's `start=`
/// field, with no extra crate dependency.
pub fn sha256_hex(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut msg = data.to_vec();
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());
    for chunk in msg.as_chunks::<64>().0 {
        let mut w = [0u32; 64];
        for (i, slot) in w.iter_mut().enumerate().take(16) {
            let j = i * 4;
            *slot = u32::from_be_bytes([chunk[j], chunk[j + 1], chunk[j + 2], chunk[j + 3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        for (dst, add) in h.iter_mut().zip([a, b, c, d, e, f, g, hh]) {
            *dst = dst.wrapping_add(add);
        }
    }
    let mut out = String::with_capacity(64);
    for word in h {
        use std::fmt::Write as _;
        let _ = write!(out, "{word:08x}");
    }
    out
}

/// The golden rows (`tools/xengine/parity/golden/*.tsv`): beside the source tree under Cargo
/// (`cargo test --bin xengine`), and in this test's runfiles under Bazel, where the data
/// (`//:parity_golden`) sits under the main workspace's name in `TEST_SRCDIR`.
fn golden_dir() -> Result<PathBuf, String> {
    const REL: &str = "tools/xengine/parity/golden";
    let mut candidates = vec![
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../")
            .join(REL),
    ];
    let runfiles = gx_front::ogram::env_dir(std::env::var_os("TEST_SRCDIR"))
        .or_else(|| gx_front::ogram::env_dir(std::env::var_os("RUNFILES_DIR")));
    if let Some(dir) = runfiles {
        let workspace = std::env::var("TEST_WORKSPACE").unwrap_or_else(|_| "gaussian".into());
        candidates.push(dir.join(&workspace).join(REL));
        candidates.push(dir.join(REL));
    }
    candidates.push(PathBuf::from(REL));
    for p in candidates {
        if p.join("policy.tsv").is_file() {
            return Ok(p);
        }
    }
    Err(format!("could not locate {REL}/"))
}

fn check_policy_golden(dir: &Path) -> Result<usize, String> {
    let path = dir.join("policy.tsv");
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut fixed = CanonFixed::new();
    let mut rand = CanonRandom::new();
    let mut rows = 0usize;
    for line in text
        .lines()
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
    {
        let cols: Vec<&str> = line.split('\t').collect();
        if cols.len() != 15 {
            return Err(format!("policy.tsv row {rows}: expected 15 columns"));
        }
        let mut commanders = [0u8; MAX_SEATS];
        for (i, tok) in cols[10].split(',').enumerate() {
            commanders[i] = tok.parse().map_err(|_| format!("bad cmd at row {rows}"))?;
        }
        let cx = CanonCtx {
            seed: parse_hex64(cols[2]).map_err(|e| format!("row {rows} seed: {e}"))?,
            seat: cols[3].parse().map_err(|_| format!("row {rows} seat"))?,
            k: cols[4].parse().map_err(|_| format!("row {rows} k"))?,
            turn: cols[5].parse().map_err(|_| format!("row {rows} turn"))?,
            step: cols[6].parse().map_err(|_| format!("row {rows} step"))?,
            active: cols[7].parse().map_err(|_| format!("row {rows} active"))?,
            stack_empty: cols[8] == "1",
            live: cols[9].parse().map_err(|_| format!("row {rows} live"))?,
            commanders,
        };
        let dec_kind: u8 = cols[11].parse().map_err(|_| format!("row {rows} kind"))?;
        let purpose = parse_hex64(cols[12]).map_err(|e| format!("row {rows} purpose: {e}"))?;
        let mut opts = [0u64; 32];
        let n = parse_options_into(cols[13], &mut opts)
            .map_err(|e| format!("row {rows} options: {e}"))?;
        let expected: u16 = cols[14]
            .parse()
            .map_err(|_| format!("row {rows} expected"))?;
        let reset = cols[1] == "1";
        let got = match cols[0] {
            "fixed" => {
                if reset {
                    fixed.reset(cx.seed, cx.seat);
                }
                fixed.pick(&opts[..n], dec_kind, purpose, &cx)
            }
            "random" => {
                if reset {
                    rand.reset(cx.seed, cx.seat);
                }
                rand.pick(&opts[..n], dec_kind, purpose, &cx)
            }
            other => return Err(format!("unknown policy {other}")),
        };
        if got != expected {
            return Err(format!(
                "policy.tsv row {rows}: got {got}, expected {expected}"
            ));
        }
        rows += 1;
    }
    Ok(rows)
}

fn check_options_and_proj_golden(dir: &Path) -> Result<(usize, usize), String> {
    let opt_text = std::fs::read_to_string(dir.join("options.tsv"))
        .map_err(|e| format!("options.tsv: {e}"))?;
    let mut opt_rows = 0usize;
    for line in opt_text
        .lines()
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
    {
        let cols: Vec<&str> = line.split('\t').collect();
        if cols.len() != 2 {
            return Err(format!("options.tsv row {opt_rows}: bad columns"));
        }
        let mut opts = [0u64; 32];
        let n = parse_options_into(cols[0], &mut opts)
            .map_err(|e| format!("options.tsv row {opt_rows}: {e}"))?;
        let want = parse_hex64(cols[1]).map_err(|e| format!("options.tsv row {opt_rows}: {e}"))?;
        if options_hash(&opts[..n]) != want {
            return Err(format!("options.tsv row {opt_rows}: hash mismatch"));
        }
        opt_rows += 1;
    }
    let proj_text = std::fs::read_to_string(dir.join("projection.tsv"))
        .map_err(|e| format!("projection.tsv: {e}"))?;
    let mut proj_rows = 0usize;
    for line in proj_text
        .lines()
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
    {
        let cols: Vec<&str> = line.split('\t').collect();
        if cols.len() != 3 {
            return Err(format!("projection.tsv row {proj_rows}: bad columns"));
        }
        let mut buf = [0u8; 4096];
        let n = parse_hex_bytes_into(cols[1], &mut buf)
            .map_err(|e| format!("projection.tsv row {proj_rows}: {e}"))?;
        let want =
            parse_hex64(cols[2]).map_err(|e| format!("projection.tsv row {proj_rows}: {e}"))?;
        if fnv1a64(&buf[..n]) != want {
            return Err(format!("projection.tsv row {proj_rows}: hash mismatch"));
        }
        proj_rows += 1;
    }
    Ok((opt_rows, proj_rows))
}

/// Stand-in 4-card program for offline self-checks (zero card names).
/// 1 = stand-in land ({T}: add {W})
/// 2 = stand-in 2/2 creature ({1}{W})
/// 3 = stand-in 3/3 legendary creature commander ({2}{W})
/// 4 = stand-in 2-damage sorcery ({1}{W}, target player or creature)
pub(crate) struct StandInBook {
    ret_ops: Vec<Op>,
    mana_ops: Vec<Op>,
    mana_consts: Vec<u32>,
    burn_ops: Vec<Op>,
    burn_consts: Vec<u32>,
    burn_targets: Vec<Target>,
}

impl StandInBook {
    pub(crate) fn new() -> Self {
        let mut ret_ops = vec![Op::ZERO; 2];
        let rn = gx_prog::op::assemble("RET", &mut ret_ops).expect("assemble ret");
        ret_ops.truncate(rn);

        let mut mana_ops = vec![Op::ZERO; 4];
        let mn = gx_prog::op::assemble("ADD_MANA ctx.controller, k0\nRET", &mut mana_ops)
            .expect("assemble mana");
        mana_ops.truncate(mn);
        let mana_consts = vec![mana::word(mana::key(0, 0, mana::GENERIC), 1)];

        let mut burn_ops = vec![Op::ZERO; 4];
        let bn = gx_prog::op::assemble("DEAL_DAMAGE ctx.self, r0, #2\nRET", &mut burn_ops)
            .expect("assemble burn");
        burn_ops.truncate(bn);
        let burn_consts = vec![2];
        let burn_targets = vec![Target::plain(1 << 2, types::CREATURE, true)];
        Self {
            ret_ops,
            mana_ops,
            mana_consts,
            burn_ops,
            burn_consts,
            burn_targets,
        }
    }
}

impl Program for StandInBook {
    fn face(&self, card: u16, _face: u8) -> Face {
        match card {
            1 => Face {
                types: types::LAND,
                name: 1,
                ..Face::default()
            },
            2 => Face {
                types: types::CREATURE,
                colours: 1,
                power: 2,
                toughness: 2,
                name: 2,
                mana_value: 2,
                ..Face::default()
            },
            3 => Face {
                types: types::CREATURE,
                supertypes: 1,
                colours: 1,
                power: 3,
                toughness: 3,
                name: 3,
                mana_value: 3,
                ..Face::default()
            },
            4 => Face {
                types: types::SORCERY,
                colours: 1,
                name: 4,
                mana_value: 2,
                ..Face::default()
            },
            _ => Face::default(),
        }
    }

    fn spell(&self, card: u16, _face: u8) -> Option<Spell<'_>> {
        match card {
            2 => Some(Spell {
                cost: [1, 0, 0, 0, 0, 0, 0, 1],
                timing: Timing::Sorcery,
                ops: &self.ret_ops,
                routine: 2,
                ..Spell::EMPTY
            }),
            3 => Some(Spell {
                cost: [1, 0, 0, 0, 0, 0, 0, 2],
                timing: Timing::Sorcery,
                ops: &self.ret_ops,
                routine: 3,
                ..Spell::EMPTY
            }),
            4 => Some(Spell {
                cost: [1, 0, 0, 0, 0, 0, 0, 1],
                targets: &self.burn_targets,
                timing: Timing::Sorcery,
                ops: &self.burn_ops,
                consts: &self.burn_consts,
                regs: 1,
                routine: 4,
                ..Spell::EMPTY
            }),
            _ => None,
        }
    }

    fn spell_by_routine(&self, routine: u16) -> Option<Spell<'_>> {
        self.spell(routine, 0)
    }

    fn ability(&self, card: u16, _face: u8, i: u8) -> Option<Ability<'_>> {
        if card == 1 && i == 0 {
            Some(Ability {
                tap: true,
                mana: true,
                effect: Spell {
                    ops: &self.mana_ops,
                    consts: &self.mana_consts,
                    routine: 0x4008,
                    ..Spell::EMPTY
                },
                ..Ability::default()
            })
        } else {
            None
        }
    }

    fn ability_by_routine(&self, routine: u16) -> Option<Ability<'_>> {
        if routine == 0x4008 {
            self.ability(1, 0, 0)
        } else {
            None
        }
    }

    fn identity(&self, card: u16) -> u8 {
        if card == 3 { 1 } else { 0 }
    }
}

pub(crate) fn standin_decks() -> (Vec<u16>, Vec<u16>, Vec<u16>) {
    let cmd = vec![3u16];
    let mut main = Vec::with_capacity(59);
    main.extend(std::iter::repeat_n(1, 28));
    main.extend(std::iter::repeat_n(2, 24));
    main.extend(std::iter::repeat_n(4, 7));
    let mut expanded = Vec::with_capacity(60);
    expanded.extend_from_slice(&cmd);
    expanded.extend_from_slice(&main);
    (cmd, main, expanded)
}

fn check_canon_determinism(
    book: &StandInBook,
    policy: CanonKind,
) -> Result<(u32, u32, u32), String> {
    let (cmd, main, expanded) = standin_decks();
    let names = ["s0.txt", "s1.txt", "s2.txt", "s3.txt"];
    let seats: Vec<SeatDeck<'_>> = names
        .iter()
        .map(|&name| SeatDeck {
            file_name: name,
            main: &main,
            commanders: &cmd,
            expanded: &expanded,
        })
        .collect();
    let cfg = CanonRunCfg {
        game_idx: 0,
        seed: 42,
        policy,
        life: 40,
        format: FormatId::Commander as u8,
        record_trace: true,
        pay_trace: false,
        pay_follow: None,
        ls: None,
        lslog: false,
        verbose: true,
        max_turns: crate::MAX_TURNS,
        max_decisions: crate::MAX_DECISIONS,
        seats: &seats,
        facts: None,
    };
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut x = Box::new(Scratch::ZERO);
    let r1 = play_canon(&mut g, &mut d, &mut x, book, &cfg, None)?;
    let r2 = play_canon(&mut g, &mut d, &mut x, book, &cfg, None)?;
    if r1.trace_lines != r2.trace_lines {
        return Err(format!("{}: traces differ on repeated seed", policy.name()));
    }
    if r1.rolling != r2.rolling {
        return Err(format!(
            "{}: rolling hashes differ on repeated seed",
            policy.name()
        ));
    }
    if r1.start_line != r2.start_line {
        return Err(format!(
            "{}: start lines differ on repeated seed",
            policy.name()
        ));
    }
    if r1.stalled || r2.stalled {
        return Err(format!("{}: self-check game stalled", policy.name()));
    }
    if r1.canon == 0 || r1.native == 0 {
        return Err(format!("{}: expected nonzero decisions", policy.name()));
    }
    StartGame::parse(&r1.start_line)
        .map_err(|e| format!("{}: start line failed to parse: {e}", policy.name()))?;
    let mut b_hashes = std::collections::BTreeMap::new();
    let mut u_count = 0usize;
    let mut d_count = 0usize;
    let mut u_buf = [0u8; 8192];
    for (no, line) in r1.trace_lines.lines().enumerate() {
        let rec = parse_line(line).map_err(|e| {
            format!(
                "{}: trace line {} failed to parse: {e}",
                policy.name(),
                no + 1
            )
        })?;
        match rec {
            Record::Decision(_) => d_count += 1,
            Record::BotView(b) => {
                b_hashes.insert((b.game, b.k), b.view_hash);
            }
            Record::ViewRaw { game, k, raw } => {
                let n = parse_hex_bytes_into(raw, &mut u_buf)
                    .map_err(|e| format!("{}: bad U hex at k={k}: {e}", policy.name()))?;
                let got = fnv1a64(&u_buf[..n]);
                let want = b_hashes.get(&(game, k)).copied();
                if want != Some(got) {
                    return Err(format!(
                        "{}: U hash {got:016x} != B hash {want:?} at k={k}",
                        policy.name()
                    ));
                }
                u_count += 1;
            }
            _ => {}
        }
    }
    if policy == CanonKind::Heuristic && (b_hashes.len() != d_count || u_count != d_count) {
        return Err(format!(
            "{}: expected B/U per D ({d_count}), got B={} U={u_count}",
            policy.name(),
            b_hashes.len()
        ));
    }
    Ok((r1.canon, r1.native, r1.elided))
}

fn check_view_modes(book: &StandInBook) -> Result<(), String> {
    let (cmd, main, expanded) = standin_decks();
    let names = ["s0.txt", "s1.txt", "s2.txt", "s3.txt"];
    let seats: Vec<SeatDeck<'_>> = names
        .iter()
        .map(|&name| SeatDeck {
            file_name: name,
            main: &main,
            commanders: &cmd,
            expanded: &expanded,
        })
        .collect();
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut x = Box::new(Scratch::ZERO);
    let masked_cfg = NativeRunCfg {
        game_idx: 0,
        seed: 42,
        life: 40,
        format: FormatId::Commander as u8,
        policy_name: "fixed",
        view: ViewMode::Masked,
        seats: &seats,
    };
    let clair_cfg = NativeRunCfg {
        view: ViewMode::Clairvoyant,
        ..masked_cfg
    };
    let masked = play_native_game(&mut g, &mut d, &mut x, book, &masked_cfg, None)?;
    let clair = play_native_game(&mut g, &mut d, &mut x, book, &clair_cfg, None)?;
    if masked.stalled || clair.stalled {
        return Err("view mode self-check game stalled".into());
    }
    let j_masked = crate::format_report_view(ViewMode::Masked);
    let j_clair = crate::format_report_view(ViewMode::Clairvoyant);
    if j_masked == j_clair || !j_masked.contains("masked") || !j_clair.contains("clairvoyant") {
        return Err("view mode report fields did not differ".into());
    }
    // Verify clairvoyant + parity mode is refused with a clear error.
    for pol in [
        PolicyChoice::Canon(CanonKind::Fixed),
        PolicyChoice::Canon(CanonKind::Random),
        PolicyChoice::Canon(CanonKind::Heuristic),
    ] {
        let mut a = crate::Args {
            seats: 4,
            policy: pol,
            view: ViewMode::Clairvoyant,
            ..crate::Args::default()
        };
        if validate_args(&a).is_ok() {
            return Err("clairvoyant + canonical policy was not refused".into());
        }
        a.policy = PolicyChoice::Native("fixed".into());
        a.trace = Some(PathBuf::from("out.trace"));
        if validate_args(&a).is_ok() {
            return Err("clairvoyant + --trace was not refused".into());
        }
        a.trace = None;
        a.start_out = Some(PathBuf::from("start.jsonl"));
        if validate_args(&a).is_ok() {
            return Err("clairvoyant + --start-out was not refused".into());
        }
    }
    Ok(())
}

/// Runs all self-checks and returns a summary line.
pub fn run_self_check() -> Result<String, String> {
    let dir = golden_dir()?;
    let p_rows = check_policy_golden(&dir)?;
    let (o_rows, pr_rows) = check_options_and_proj_golden(&dir)?;
    let book = StandInBook::new();
    let (fc, fnat, fel) = check_canon_determinism(&book, CanonKind::Fixed)?;
    let (rc, rnat, rel) = check_canon_determinism(&book, CanonKind::Random)?;
    let (hc, hnat, hel) = check_canon_determinism(&book, CanonKind::Heuristic)?;
    check_view_modes(&book)?;
    Ok(format!(
        "self-check: PASS (golden: policy={p_rows}, options={o_rows}, projection={pr_rows}; canon-fixed={fc}/{fnat}/{fel}; canon-random={rc}/{rnat}/{rel}; canon-heuristic={hc}/{hnat}/{hel}; views=masked+clairvoyant)"
    ))
}
