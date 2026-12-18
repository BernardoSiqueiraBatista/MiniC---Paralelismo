# MiniC CPU-bound scaling

Fixture `tests/fixtures/actor_cpu_bound.minic`, 1000000 loop iterations per call of `work`, 5 repetitions per configuration, 22 logical cores.

* parallel: `N` workers, each calling `work` once.
* sequential: one worker calling `work` `N` times (same total work).
* speedup vs sequential = sequential median / parallel median.
* speedup vs N=1 = N x (parallel median at N=1) / (parallel median at N).
* efficiency = speedup vs sequential / N.

| N | parallel median (s) | min | max | sequential median (s) | min | max | speedup vs sequential | speedup vs N=1 | efficiency |
|---|---|---|---|---|---|---|---|---|---|
| 1 | 1.297 | 1.286 | 1.529 | 1.300 | 1.286 | 1.311 | 1.00x | 1.00x | 100% |
| 2 | 1.832 | 1.400 | 1.876 | 3.090 | 2.545 | 3.126 | 1.69x | 1.42x | 84% |
| 4 | 1.911 | 1.822 | 2.096 | 5.095 | 5.051 | 5.225 | 2.67x | 2.72x | 67% |
| 8 | 2.213 | 2.060 | 2.377 | 10.128 | 10.015 | 10.370 | 4.58x | 4.69x | 57% |
| 16 | 3.145 | 2.896 | 3.159 | 21.039 | 20.862 | 24.397 | 6.69x | 6.60x | 42% |
| 22 | 3.807 | 3.448 | 3.947 | 30.124 | 28.254 | 32.950 | 7.91x | 7.50x | 36% |
