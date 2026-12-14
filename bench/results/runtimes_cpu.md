# Runtime spike: CPU-bound scaling

Each job is `cpu_work(300000000)` (that many dependent multiply-add steps, no memory allocation). parallel: `N` actors, one job each. sequential: one actor running `N` jobs. speedup = sequential median / parallel median; efficiency = speedup / N. 22 logical cores.

| runtime | N | parallel median (s) | min | max | sequential median (s) | speedup | efficiency |
|---|---|---|---|---|---|---|---|
| std::thread (global lock) | 1 | 0.269 | 0.267 | 0.293 | 0.267 | 0.99x | 99% |
| std::thread (global lock) | 2 | 0.268 | 0.260 | 0.273 | 0.534 | 1.99x | 100% |
| std::thread (global lock) | 4 | 0.272 | 0.267 | 0.290 | 1.024 | 3.77x | 94% |
| std::thread (global lock) | 8 | 0.281 | 0.280 | 0.288 | 2.036 | 7.23x | 90% |
| std::thread (global lock) | 16 | 0.411 | 0.397 | 0.474 | 4.060 | 9.88x | 62% |
| std::thread (global lock) | 22 | 0.571 | 0.561 | 0.662 | 5.544 | 9.70x | 44% |
| std::thread (lock per mailbox) | 1 | 0.252 | 0.251 | 0.266 | 0.252 | 1.00x | 100% |
| std::thread (lock per mailbox) | 2 | 0.255 | 0.252 | 0.260 | 0.503 | 1.97x | 99% |
| std::thread (lock per mailbox) | 4 | 0.266 | 0.263 | 0.266 | 1.001 | 3.76x | 94% |
| std::thread (lock per mailbox) | 8 | 0.279 | 0.278 | 0.286 | 2.027 | 7.26x | 91% |
| std::thread (lock per mailbox) | 16 | 0.418 | 0.384 | 0.475 | 4.095 | 9.79x | 61% |
| std::thread (lock per mailbox) | 22 | 0.484 | 0.471 | 0.533 | 5.636 | 11.65x | 53% |
| spawned 0.9.2 (threads) | 1 | 0.251 | 0.249 | 0.261 | 0.253 | 1.01x | 101% |
| spawned 0.9.2 (threads) | 2 | 0.258 | 0.251 | 0.267 | 0.499 | 1.94x | 97% |
| spawned 0.9.2 (threads) | 4 | 0.273 | 0.270 | 0.278 | 1.021 | 3.74x | 94% |
| spawned 0.9.2 (threads) | 8 | 0.285 | 0.278 | 0.296 | 2.020 | 7.10x | 89% |
| spawned 0.9.2 (threads) | 16 | 0.427 | 0.413 | 0.429 | 4.032 | 9.44x | 59% |
| spawned 0.9.2 (threads) | 22 | 0.567 | 0.479 | 0.580 | 5.574 | 9.83x | 45% |
| tokio (multi-thread) | 1 | 0.251 | 0.248 | 0.252 | 0.250 | 1.00x | 100% |
| tokio (multi-thread) | 2 | 0.251 | 0.249 | 0.270 | 0.510 | 2.03x | 101% |
| tokio (multi-thread) | 4 | 0.269 | 0.262 | 0.271 | 0.999 | 3.71x | 93% |
| tokio (multi-thread) | 8 | 0.293 | 0.282 | 0.297 | 2.014 | 6.87x | 86% |
| tokio (multi-thread) | 16 | 0.427 | 0.413 | 0.457 | 4.052 | 9.48x | 59% |
| tokio (multi-thread) | 22 | 0.511 | 0.495 | 0.556 | 5.665 | 11.09x | 50% |
