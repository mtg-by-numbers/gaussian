//! Two-seat Pauper BO1 self-play and `--deck-pool` integration test (no real card names).

gx_alloc::install!();

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use gx_bench::real_cmdr::link::{self, List, Pool};
use gx_policy::Policies;
use gx_prog::card::Kinds;
use gx_prog::format::{FormatId, LegalityField, Status};
use gx_state::store::d13_multiplayer::SeatHeader;

const N_SEATS: usize = core::mem::offset_of!(SeatHeader, n_seats);
const FORMAT_OFF: usize = core::mem::offset_of!(SeatHeader, format);

fn link_batch(pool: &Pool, ids: &[String]) -> link::Linked {
    let main = ids.iter().map(|id| (id.clone(), 1)).collect();
    let list = List {
        main,
        commanders: Vec::new(),
    };
    link::link(pool, core::slice::from_ref(&list)).expect("link probe")
}

fn synthetic_pauper_decks(pool: &Pool) -> (String, String) {
    let ok = |id: &str| {
        pool.legality(id).get(LegalityField::Pauper) == Status::Legal && pool.reasons(id).is_empty()
    };
    let fixed = gx_bench::real_cmdr::load_fixed().expect("fixed release");
    let fids: Vec<String> = fixed.oracle_ids.into_iter().filter(|id| ok(id)).collect();
    let (land_id, land_color) = fids
        .chunks(80)
        .find_map(|chunk| {
            let l = link_batch(pool, chunk);
            chunk.iter().zip(&l.decks[0]).find_map(|(id, &c)| {
                let f = &l.facts[usize::from(c)];
                let col = f.land_types.mana();
                (f.kinds.has(Kinds::BASIC) && !col.is_empty()).then(|| (id.clone(), col))
            })
        })
        .expect("a Pauper-legal basic land");
    let (mut spells, mut seen) = (Vec::new(), BTreeSet::new());
    let mut ids = pool.lowered_ids().filter(|id| ok(id));
    while spells.len() < 18 {
        let chunk: Vec<String> = ids.by_ref().take(80).map(str::to_owned).collect();
        assert!(!chunk.is_empty(), "ran out of Pauper-legal cards");
        let l = link_batch(pool, &chunk);
        for (id, &c) in chunk.iter().zip(&l.decks[0]) {
            let f = &l.facts[usize::from(c)];
            if !f.kinds.has(Kinds::BASIC) && f.identity.within(land_color) && seen.insert(f.name) {
                spells.push(id.clone());
            }
        }
    }
    let mk = |s: &[String]| {
        s.iter().fold(format!("24\t{land_id}\tdeck\n"), |a, id| {
            format!("{a}4\t{id}\tdeck\n")
        })
    };
    (mk(&spells[..9]), mk(&spells[9..18]))
}

fn write_pool(dir: &Path, ext: &str, a: &str, b: &str) {
    std::fs::create_dir_all(dir).expect("pool dir");
    std::fs::write(dir.join(format!("deck_a.{ext}")), a).expect("deck_a");
    std::fs::write(dir.join(format!("deck_b.{ext}")), b).expect("deck_b");
}

fn run_pair(line: &str) {
    let argv: Vec<String> = line.split_whitespace().map(str::to_owned).collect();
    gx_run::pair::run(&argv, &Policies::builtin()).expect(line);
}

#[test]
fn pauper_two_seat_starts_at_20_life_and_records_gxtrain() {
    let Ok(pool) = Pool::load() else {
        assert!(std::env::var_os("GX_ORACLE_REQUIRE").is_none());
        eprintln!("pauper_pair: SKIP: {}", gx_front::ogram::ABSENT);
        return;
    };
    let (deck_a, deck_b) = synthetic_pauper_decks(&pool);
    let base = std::env::var_os("TEST_TMPDIR")
        .map(PathBuf::from)
        .unwrap_or_default();
    let root = base
        .join("target/pair-tests")
        .join(format!("pauper-pair-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let (decks_dir, train_dir) = (root.join("decks"), root.join("train"));
    write_pool(&decks_dir, "ids.tsv", &deck_a, &deck_b);

    let t = gx_run::pair::game::lists_for_format(&decks_dir, None, 2, false, FormatId::Pauper)
        .expect("Pauper lists link");
    assert_eq!((t.seats, t.format), (2, FormatId::Pauper));
    let live = gx_run::pair::game::Live::begin(&t, 1).expect("Pauper game begins");
    assert_eq!((live.seats, live.g.header.seat_fields[N_SEATS]), (2, 2));
    assert_eq!(
        live.g.header.seat_fields[FORMAT_OFF],
        FormatId::Pauper as u8
    );
    assert_eq!((live.g.seats[0].life, live.g.seats[1].life), (20, 20));
    let cmd = gx_state::zone::command(gx_run::pair::game::N);
    assert!(!live.g.slots.iter().any(|s| s.zone == cmd && s.card != 0));

    run_pair(&format!(
        "--format pauper --game-seats 2 --seats search-tree-4,search-tree-4 --deck-pool {} \
         --deck-schedule round-robin --seeds 1..2 --rotations 1 --cap 300 --train-record {} \
         --train-all-seats --commit test-pauper --out {}",
        decks_dir.display(),
        train_dir.display(),
        root.join("pauper.json").display()
    ));
    let bytes = std::fs::read(train_dir.join("pauper.gxtrain.zst")).expect("gxtrain.zst written");
    let parsed = gx_log::train::read(&bytes).expect("gxtrain/1 parses");
    assert_eq!(
        (parsed.torn, parsed.header.seats, parsed.games.len()),
        (0, 2, 2)
    );
    assert!(parsed.games.iter().map(|g| g.samples.len()).sum::<usize>() > 0);

    let tsv_dir = root.join("decks-tsv");
    write_pool(
        &tsv_dir,
        "tsv",
        &deck_a.replace("\tdeck", ""),
        &deck_b.replace("\tdeck", ""),
    );
    run_pair(&format!(
        "--format pauper --game-seats 2 --seats hbot,hbot --deck-pool {} --seeds 1..1 \
         --rotations 1 --cap 100 --commit test-pauper --out {}",
        tsv_dir.display(),
        root.join("pauper-tsv.json").display()
    ));
    let _ = std::fs::remove_dir_all(&root);
}
