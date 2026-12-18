# Runtime spike: actor creation cost

Create `actors` idle actors (`spawn`), then send each a stop message and join them all (`total`). OS-thread runtimes use an 8 MiB stack per actor, like the MiniC runtime.

| runtime | actors | spawn median (ms) | min | max | spawn per actor (us) | total median (ms) |
|---|---|---|---|---|---|---|
| std::thread (global lock) | 100 | 15.05 | 14.94 | 15.46 | 150.5 | 16.98 |
| std::thread (global lock) | 1000 | 158.61 | 152.35 | 160.23 | 158.6 | 176.40 |
| std::thread (global lock) | 10000 | 1590.20 | 1563.45 | 1643.50 | 159.0 | 1789.46 |
| std::thread (lock per mailbox) | 100 | 15.09 | 14.70 | 15.61 | 150.9 | 17.05 |
| std::thread (lock per mailbox) | 1000 | 154.00 | 152.93 | 157.22 | 154.0 | 170.91 |
| std::thread (lock per mailbox) | 10000 | 1513.51 | 1478.63 | 1566.55 | 151.4 | 1679.37 |
| spawned 0.9.2 (threads) | 100 | 16.53 | 15.80 | 17.35 | 165.3 | 17.37 |
| spawned 0.9.2 (threads) | 1000 | 164.04 | 157.99 | 189.03 | 164.0 | 174.75 |
| spawned 0.9.2 (threads) | 10000 | 1581.49 | 1559.71 | 1686.57 | 158.1 | 1770.94 |
| tokio (multi-thread) | 100 | 0.03 | 0.03 | 0.08 | 0.3 | 0.07 |
| tokio (multi-thread) | 1000 | 0.34 | 0.29 | 0.61 | 0.3 | 0.67 |
| tokio (multi-thread) | 10000 | 6.49 | 3.39 | 7.21 | 0.6 | 8.55 |
