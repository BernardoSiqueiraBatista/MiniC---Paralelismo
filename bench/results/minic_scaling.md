# MiniC CPU-bound scaling

Fixture `tests/fixtures/actor_cpu_bound.minic`, 1000000 loop iterations per call of `work`, 5 repetitions per configuration, 22 logical cores.

* parallel: `N` workers, each calling `work` once.
* sequential: one worker calling `work` `N` times (same total work).
* speedup vs sequential = sequential median / parallel median.
* speedup vs N=1 = N x (parallel median at N=1) / (parallel median at N).
* efficiency = speedup vs sequential / N.

| N | parallel median (s) | min | max | sequential median (s) | min | max | speedup vs sequential | speedup vs N=1 | efficiency |
|---|---|---|---|---|---|---|---|---|---|
| 1 | 1.562 | 1.257 | 1.607 | 1.564 | 1.264 | 1.621 | 1.00x | 1.00x | 100% |
| 2 | 1.631 | 1.375 | 1.874 | 2.670 | 2.553 | 3.049 | 1.64x | 1.91x | 82% |
| 4 | 1.583 | 1.550 | 2.192 | 5.669 | 5.145 | 6.004 | 3.58x | 3.95x | 90% |
| 8 | 2.239 | 1.911 | 2.389 | 11.054 | 10.560 | 12.309 | 4.94x | 5.58x | 62% |
| 16 | 3.218 | 2.927 | 3.319 | 21.501 | 20.344 | 22.880 | 6.68x | 7.76x | 42% |
| 22 | 3.703 | 3.662 | 3.770 | 29.470 | 27.706 | 33.700 | 7.96x | 9.28x | 36% |
