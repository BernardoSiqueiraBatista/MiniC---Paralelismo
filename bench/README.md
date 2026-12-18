# Benchmarks

Two standalone crates. Neither is a dependency of the `mini_c` crate, and
`cargo build` / `cargo test` at the repository root do not build them.

| Directory | What it measures |
|-----------|------------------|
| `minic/` | MiniC actor programs executed by the interpreter: CPU-bound scaling and message throughput, optionally with contention counters for the runtime's global mutex |
| `runtimes/` | The same actor workloads written in plain Rust on four runtimes: `std::thread` with a global lock (the MiniC design), `std::thread` with one lock per mailbox, `spawned` (threads mode) and Tokio |
| `results/` | Raw samples (`.csv`) and summary tables (`.md`) of the last recorded run, plus `machine.md` describing where it ran |

The analysis of the recorded results and the resulting design decision are in
[`docs/10-runtime-benchmarks.md`](../docs/10-runtime-benchmarks.md).

## Running

Always use `--release`. Close other programs first; each configuration is
repeated 5 times and the tables report median, minimum and maximum.

```bash
# MiniC programs (about 8 minutes)
cargo run --release --manifest-path bench/minic/Cargo.toml -- all

# Same, with lock contention counters (writes *_lockstats files)
cargo run --release --manifest-path bench/minic/Cargo.toml --features lock-stats -- all

# Runtime comparison in plain Rust
cargo run --release --manifest-path bench/runtimes/Cargo.toml -- all
```

On Windows with the GNU toolchain (`x86_64-pc-windows-gnu`), `bench/runtimes`
must be built for the `gnullvm` target, from inside its directory so that
`bench/runtimes/.cargo/config.toml` is picked up (the reason is explained in
that file):

```bash
rustup target add x86_64-pc-windows-gnullvm
rustup component add rust-mingw-x86_64-pc-windows-gnullvm
cd bench/runtimes
cargo run --release --target x86_64-pc-windows-gnullvm -- all
```

Each driver accepts a single workload instead of `all` (`scaling`, `fanin`,
`pingpong` for `minic`; `spawn`, `pingpong`, `fanin`, `cpu` for `runtimes`)
and `--reps N`. Results overwrite the files in `bench/results/`.

## Notes

- The MiniC benchmarks reuse the fixtures in `tests/fixtures/`
  (`actor_cpu_bound.minic`, `actor_fanin.minic`,
  `actor_pingpong_pairs.minic`), replacing the constants at the top of
  `main`. The final `print` is replaced by a check of the expected result,
  so a wrong answer aborts the benchmark.
- `lock-stats` is a Cargo feature of `mini_c` that is off by default. It adds
  counters around the runtime's `Mutex<State>` and does not change behaviour.
- `runtimes/` measures the runtimes themselves. It does not run MiniC
  programs, so its absolute numbers are not comparable with `minic/`.
