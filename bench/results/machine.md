# Machine and toolchain of the recorded run

All files in this directory were produced on 2026-12-13 on a single machine.

| Item | Value |
|------|-------|
| Operating system | Microsoft Windows 11 Enterprise, version 10.0.26200, 64-bit |
| CPU | Intel Core Ultra 7 165H (laptop) |
| Cores | 16 physical, 22 logical (`std::thread::available_parallelism()` = 22) |
| Core layout | Hybrid. According to Intel's specification of this model: 6 performance cores with two hardware threads each, 8 efficient cores and 2 low-power efficient cores |
| RAM | 63.4 GB |
| Power | Plugged in, Windows "Balanced" power plan |
| rustc | 1.100.1 (20ddd0171 2026-11-25) |
| cargo | 1.100.1 (3acc79c0c 2026-11-05) |
| Toolchain | `stable-x86_64-pc-windows-gnu` |
| `bench/minic` target | `x86_64-pc-windows-gnu`, `--release` |
| `bench/runtimes` target | `x86_64-pc-windows-gnullvm`, `--release` (see `bench/runtimes/.cargo/config.toml`) |
| Base commit | `60006a8` (`feature/actor-tail-recursion`) |

## Things to keep in mind when reading the numbers

- **The cores are not equal.** Only 6 of the 16 physical cores are
  performance cores. Running more than 6 CPU-bound threads necessarily uses
  slower efficient cores or the second hardware thread of a performance core,
  so a speedup of 22x on 22 logical cores is not attainable on this machine
  for any program. The plain-Rust CPU benchmark (`runtimes_cpu.md`) shows the
  ceiling the hardware allows.
- **It is a laptop.** Clock frequency changes with temperature and with the
  number of active cores, and the operating system chooses which kind of core
  a thread runs on. This is visible as run-to-run variation in single-threaded
  times (compare the minimum and maximum columns), which is why every
  configuration is repeated 5 times and the median is reported.
- **Other software was running** (the usual background services of a
  corporate Windows installation). Nothing else was started on purpose during
  the runs, and benchmarks were run one at a time.

## Files

| File | Produced by |
|------|-------------|
| `minic_scaling.{csv,md}` | `bench/minic`, `scaling` |
| `minic_messaging.{csv,md}` | `bench/minic`, `fanin` and `pingpong` |
| `minic_scaling_lockstats.{csv,md}`, `minic_messaging_lockstats.{csv,md}` | same, built with `--features lock-stats` |
| `runtimes_spawn.{csv,md}`, `runtimes_pingpong.{csv,md}`, `runtimes_fanin.{csv,md}`, `runtimes_cpu.{csv,md}` | `bench/runtimes` |

`.csv` files hold one row per repetition; `.md` files hold the summary tables.
