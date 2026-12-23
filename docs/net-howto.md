# Using, training and plugging in a net

This page walks through four tasks on `main`: seating an existing `.gxn` net in search, training a built-in CPU net with `gx-train`, exporting weights from PyTorch into `gxnet/2`, and plugging in a custom architecture either in Rust (`gx_infer::Model` and `Arch`) or over an external process (`gx_infer::batch::UdsBatchClient` or `gx-spellbench`). For writing a heuristic `Policy` or custom `SeatEncoder`, see [Writing a bot](bot-howto.md); for the search knobs, leaf mixer and open experiments, see [Search bot and nets](search-bot.md).

<!-- main-table -->

| Goal | Interface on `main` | Conformance bar |
|---|---|---|
| Seat an existing `.gxn` net in search | `pair`, `play`, `gx-server` (`net=PATH;signals=...;prior=net`) | `gx-train gxnet inspect` and `gxnet kit` |
| Train a built-in CPU net (`mlp/1`, `mlp/2`, `mlp/3`, `attn/1`) | `pair --train-record DIR` + `gx-train fit` | exact `i8` `GOLD` digests; paired `pair` run on fresh seeds |
| Train in PyTorch/JAX and ship on CPU | write a `gxnet/2` file for `mlp/1`, `mlp/2`, `mlp/3` or `attn/1` | `gx-train gxnet kit NET` + `eval-corpus --check-scalar` |
| Implement a custom CPU architecture in Rust | `gx_infer::Model` + `gx_infer::Arch` in `Archs` | `gx_infer::kit::check` (0 alloc, batch parity, exact bits) |
| Run an external GPU/Python model (e.g. GNN, PPO) | `gx_infer::batch::UdsBatchClient` or `gx-spellbench` NDJSON | [RL interface spec](hld/28-rl-interface-spec.md) (`§1`–`§11`) |

## 1. Use an existing `.gxn` net

Every CPU net is one self-contained `gxnet/2` file (`.gxn`) holding its encoder name and schema hash, architecture version, integer weights and optional `GOLD` digests. Inspect a file and run the model conformance kit before seating it:

```sh
# Fetch card data once if you have not already
bash tools/cards/fetch.sh

# Inspect header, encoder hash, heads and layer table; verify exactness and GOLD digests
cargo run --release -p gx-train --bin gx-train -- gxnet inspect path/to/net.gxn
cargo run --release -p gx-train --bin gx-train -- gxnet kit path/to/net.gxn
```

`gxnet kit` checks every rule a search leaf relies on: zero allocations during `eval`, exact bit identity across `eval` and `eval_batch`, zero-read outside row counts, and matching `GOLD` digests. To seat the net in `pair`, pass its path inside the search arm's `[k=v;...]` settings:

```sh
cargo build --release -p gx-run --bin pair

# 4-seat Commander: blend net:value (weight 32) with the hand leaf and use the net policy as a soft prior
target/release/pair \
  --candidate 'search-tree-50[leaf=mix;net=path/to/net.gxn;signals=life,hand,permanents,stats,commander,stack,mana,net:value;weights=1,2,3,1,-2,0,3,32;prior=net;prior_temp=2;prior_mix=0.15]' \
  --field 'search-tree-50' \
  --seeds 1..100 --commit "$(git rev-parse --short HEAD)"

# 2-seat game using pure net value (normalise=direct skips softmax rounding and requires net:value only)
target/release/pair \
  --candidate 'search-tree-100[leaf=mix;normalise=direct;net=path/to/net2.gxn;signals=net:value;weights=1;prior=net;prior_temp=2;prior_mix=0.15]' \
  --field 'search-tree-100' \
  --game-seats 2 --seeds 1..100 --commit "$(git rev-parse --short HEAD)"
```

All search keys work identically in `pair`, `play` run files (`[seat.search]` and `[seat.eval]`) and `gx-server`. See [runs/README.md](../runs/README.md#search-settings) for every key and range.

## 2. Record games and train a built-in CPU net

Training a built-in net is a three-step loop: record zstd-compressed `gxtrain/1` trajectories with `pair --train-record`, fit an exact integer net with `gx-train fit`, and evaluate it against a baseline on unseen seeds.

### Step 2a. Record a `.gxtrain.zst` corpus

`pair --train-record DIR` writes one streaming `.gxtrain.zst` file per run under `DIR`. Pick `--train-encoder rows/4` when you want hashed card-key tables (`mlp/2` with `--card-rows`), or `rows/2` for `attn/1`. `attn/1` reads `rows/3` with compiled `CardFacts`, but `rows/3` is not in the encoder registry, so `--train-encoder rows/3` is refused; `gx-train` makes those rows itself from a `rows/2` corpus:

```sh
# 4-seat self-play recording with rows/4 (stable card keys) from all seats
target/release/pair \
  --seats 'search-tree-50[temp=1;noise=0.25],search-tree-50,search-tree-50,search-tree-50' \
  --seeds 1..200 --commit "$(git rev-parse --short HEAD)" \
  --train-record target/train/gen1 \
  --train-encoder rows/4 \
  --train-all-seats
```

### Step 2b. Fit `mlp/1`, `mlp/2`, `mlp/3` or `attn/1` with `gx-train`

`gx-train fit` streams `.gxtrain` and `.gxtrain.zst` files directly (no dense cache needed by default), trains in float for `--float-epochs` then switches to quantization-aware integer training, and exports `<out>.gxn` plus its float checkpoint (`.gxtw` for `mlp`, `.gxm3` for `mlp3`) for warm restarts via `--init`. Results are bit-reproducible at any `--threads` count and SIMD level (`GX_SIMD`).

```sh
cargo build --release -p gx-train --bin gx-train

# mlp/2 (64/128) with rows/4 hashed card tables and TD(lambda=0.7, K=8) value targets
target/release/gx-train fit \
  --arch mlp \
  --width 64,128 \
  --card-rows 4096,4096 \
  --value td:0.7:8 \
  --epochs 8 --float-epochs 4 --batch 256 --lr 0.001 --lr-decay cosine \
  --checks 2 \
  --corpus target/train/gen1 \
  --out target/nets/cmdr_mlp2.gxn

# attn/1 (latent-attention Perceiver; the corpus is recorded with --train-encoder rows/2)
target/release/gx-train fit \
  --arch attn \
  --cards fixed \
  --value td:0.7:8 \
  --epochs 4 --batch 256 --lr 0.001 \
  --corpus target/train/gen1_r2 \
  --out target/nets/cmdr_attn1.gxn
```

<details>
<summary>Full numbers: key `gx-train fit` flags on `main`, 14 rows</summary>

| Flag | Default | Purpose |
|---|---|---|
| `--arch mlp\|mlp3\|attn` | `mlp` | Selects `mlp/1` (`mlp/2` with `--width` or `--card-rows`), `mlp/3`, or `attn/1` |
| `--corpus DIR` / `FILE.gxtrain[.zst]` | required | Repeatable input directories or files; streamed compressed by default |
| `--eval-corpus DIR` / `--eval FILE` | `--holdout 0.1` | Explicit out-of-sample evaluation corpus |
| `--width EMB,HID` | `32,64` | Object embedding and hidden trunk widths (`mlp/2` when non-default) |
| `--card-rows N[,M]` | `0` | Hashed card-key table rows for objects (`N`) and options (`M`, default `N/4`); needs `rows/4` |
| `--value T` | `outcome` | Value target: `outcome`, `root`, `mix:W`, or `td[:LAMBDA[:K]]` (`td` defaults to `0.7:8`) |
| `--policy T` | `visits` | Policy target: `visits`, `completed-q[:[V:]S]`, or `none` |
| `--init FILE` | random (`--seed 1`) | Warm-start `mlp` (`.gxtw`/`.gxn`) or `mlp3` (`.gxm3`) from a saved checkpoint |
| `--checks N` | `0` | Held-out checks per epoch; exports the best checkpoint instead of the last step |
| `--cards fixed` | off | Populates `rows/3` `CardFacts` from the fixed decks using `GX_ORACLE_DIR` |
| `--cards-dir DIR` | off | Compiles every deck file in `DIR` into keyed `CardFacts` using `GX_ORACLE_DIR` |
| `--cardlib PATH` | off | `mlp3` only: attaches a frozen 64-lane `GXCL` v1 card library (front end 6 or 7, object width 136) |
| `--cardlib-drop F` | `0.0` | Probability, per training sample, of dropping the card-library lanes of its objects, `0.0` to `1.0` |
| `--threads N` | host CPUs (cap 16) | Parallel step threads; bit-identical weights for every `N` |

</details>

### Step 2c. Screen offline, then confirm in paired play

Use `gx-train score` to compare several candidate nets on the same held-out corpus before spending CPU on paired games:

```sh
target/release/gx-train score \
  --out target/nets/scores.tsv \
  --net target/nets/cmdr_mlp2.gxn \
  --net target/nets/cmdr_attn1.gxn \
  --corpus target/train/eval_holdout
```

Offline loss is a screen only. Confirm winners with `pair` on a fresh seed range and verify bit-identical evaluation with `gx-train gxnet kit`.

## 3. Bring Your Own Network (BYON)

There are three ways to plug your own model into gaussian, depending on whether you want to reuse a built-in CPU inference kernel, ship a new CPU architecture in Rust, or run an arbitrary GPU model in Python.

### Track 1: Train in PyTorch or JAX, export to `gxnet/2`

If your architecture matches an existing `gx-infer` graph (`mlp/1`, `mlp/2`, `mlp/3` or `attn/1`), you can train on GPU in PyTorch or JAX with fake-quantized `i8` weights and `u7` activations, then emit a standard `gxnet/2` binary file. No Rust changes are needed. `mlp/3` (`crates/gx-infer/src/mlp3.rs`) adds 1-hop `EdgesV3` pooling, trunk integer LayerNorm, routed `Priority`/`Target`/`Binary` policy heads, and optional `rows/4` hashed card tables.

1. **Read the corpus directly or via Rust:** `.gxtrain.zst` files use the `gxtrain/1` binary format (`crates/gx-log/src/train.rs`).
2. **Match the integer wire spec:** Write the 24-byte `gxnet/2\0` header (numeric class `1` for exact `i8`, 64-byte-aligned payload start, FNV-1a 64 digest over bytes `24..`), the six required critical sections (`NAME`, `ENC `, `VOC `, `ARCH`, `HEAD`, `LAYR`), and the optional `GOLD` section (`crates/gx-infer/src/file.rs`).
3. **Verify zero-diff CPU parity:** Run `gx-train gxnet kit` and `eval-corpus --check-scalar` to prove that SIMD and scalar paths match your exporter bit for bit:

```sh
target/release/gx-train gxnet inspect my_pytorch_export.gxn
target/release/gx-train gxnet kit my_pytorch_export.gxn
target/release/gx-train gxnet eval-corpus my_pytorch_export.gxn target/train/eval.gxtrain.zst 256 target/out.tsv --check-scalar
```

### Track 2: Implement your own CPU `Model` and `Arch` in Rust

To add a brand-new CPU architecture (a new pooling layer, attention block or head layout), implement two traits in `gx-infer`: `Model` (`crates/gx-infer/src/model.rs`) and `Arch` (`crates/gx-infer/src/file.rs`). Because `Archs` is a value like `gx_encode::Registry`, you can build and test your architecture either inside `gx-infer` or in an external crate against a pinned commit.

```rust
use gx_encode::{Registry, Schema};
use gx_infer::file::{Arch, Archs, LoadError, Loaded, NetFile, load};
use gx_infer::kit::{self, Cfg};
use gx_infer::{EvalError, Heads, Model, ModelInfo, Obs, Out, Scratch};

struct MyNet {
    info: ModelInfo,
    // quantized weights live here, read-only across seats and threads
}

impl Model for MyNet {
    fn info(&self) -> &ModelInfo {
        &self.info
    }

    fn eval(
        &self,
        obs: &Obs<'_>,
        heads: Heads,
        scratch: &mut Scratch,
        out: &mut Out<'_>,
    ) -> Result<(), EvalError> {
        // Fixed-point integer arithmetic only; use `scratch` instead of allocating.
        let _ = (obs, heads, scratch, out);
        Ok(())
    }
}

struct MyArch;

impl Arch for MyArch {
    fn name(&self) -> &'static str {
        "mynet"
    }
    fn major(&self) -> u16 {
        1
    }
    fn build(&self, net: NetFile<'_>, _schema: &Schema) -> Result<Loaded, LoadError> {
        let mut info = net.info;
        info.scratch = 1024; // i32 scratch cells one `eval` needs
        Ok(Box::new(MyNet { info }))
    }
}

fn load_and_check(bytes: &[u8]) {
    let encoders = Registry::builtin();
    let mut archs = Archs::for_level(gx_simd::Level::detect());
    archs.register(Box::new(MyArch)).expect("free arch name");

    let model = load(bytes, &encoders, &archs, None, true).expect("valid gxnet/2");
    kit::check(model.as_ref(), &encoders, &Cfg::default()).expect("passes model kit");
}
```

The model kit (`gx_infer::kit::check`) enforces the same rules built-in nets keep:

- **Zero allocation** inside `eval` and `eval_batch` (checked under `gx_alloc::install!()`).
- **Batch parity:** row `i` of `eval_batch` must equal `eval` on observation `i` alone, bit for bit, in any order.
- **Bounds discipline:** never read cells past a block's active row count or options past `n`.
- **Exactness:** when `ModelInfo::exact` is `true` (required by search), integer outputs match across machines and SIMD levels, and `GOLD` digests match `gx_infer::kit::gold`.

### Track 3: Run an external GPU or Python model (GNN, Transformer, PPO)

When your model needs a GPU, PyTorch/JAX graph operations (such as an entity GNN), or online PPO updates that do not fit an exact integer CPU kernel, connect it over one of the two external-process seams already on `main` (specified in [RL interface spec](hld/28-rl-interface-spec.md)):

| Seam | Crate / binary | Best for |
|---|---|---|
| Binary UDS batching (`§7`) | `gx_infer::batch::UdsBatchClient` + `frame::{write_frame, read_frame}` | High-throughput GPU-batched policy/value inference across many concurrent games or `gx_search::batched` leaf-batched IS-MCTS |
| SpellBench v2 NDJSON (`§4`) | `gx-spellbench` (`crates/gx-server/src/bin/gx-spellbench.rs`) | Language-agnostic 2-seat agent evaluation over stdin/stdout JSON (`hello`, `validate_deck`, `reset`, `step`, `concede`) |

For high-throughput GPU inference (`§7`), multiple Rust game workers submit `BatchRequest` tensors to `UdsBatchClient`, which coalesces requests up to `BatcherConfig`'s batch size or timeout, sends one binary frame over a Unix domain socket to your Python/PyTorch server, and fans the `BatchReply` policy logits and seat values back to each worker.

For cross-engine or quick Python prototyping (`§4`), spawn `gx-spellbench` directly:

```sh
cargo run --release -p gx-server --bin gx-spellbench
```

Then exchange one JSON line per command (`hello`, `reset`, `step`). To deploy a GPU-trained teacher back onto CPU search without a Python server in the loop, distill its trajectories into a `gxnet/2` student via Track 1 or Section 2.

## Where it lives

<details>
<summary>Full numbers: net, trainer and RL interface source files, 8 rows</summary>

| Component | Path |
|---|---|
| `Model`, `Obs`, `Out`, `Scratch` contract | `crates/gx-infer/src/model.rs` |
| `gxnet/2` loader, `Arch`, `Archs` | `crates/gx-infer/src/file.rs` |
| Built-in CPU architectures | `crates/gx-infer/src/mlp/`, `crates/gx-infer/src/mlp3/`, `crates/gx-infer/src/attn/` |
| Model conformance kit and `gxnet` CLI | `crates/gx-infer/src/kit.rs`, `crates/gx-infer/src/tool.rs` |
| Binary UDS GPU batcher | `crates/gx-infer/src/batch/{frame.rs,uds.rs}` |
| CPU trainer (`gx-train`) | `crates/gx-train/src/bin/gx-train.rs`, `crates/gx-train/src/fit.rs` |
| Training trajectory recorder and format | `crates/gx-run/src/pair/train.rs`, `crates/gx-log/src/train.rs` |
| SpellBench v2 NDJSON server | `crates/gx-server/src/spellbench/`, `crates/gx-server/src/bin/gx-spellbench.rs` |

</details>
