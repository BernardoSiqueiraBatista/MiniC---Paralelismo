# Runtime spike: fan-in throughput

`producers` actors each send 500000 items to one consumer. Time includes creating and joining the actors.

| runtime | producers | messages | median (s) | min | max | messages/s |
|---|---|---|---|---|---|---|
| std::thread (global lock) | 1 | 500000 | 0.102 | 0.091 | 0.108 | 4894475 |
| std::thread (global lock) | 2 | 1000000 | 0.209 | 0.199 | 0.224 | 4781447 |
| std::thread (global lock) | 4 | 2000000 | 0.409 | 0.397 | 0.435 | 4892455 |
| std::thread (global lock) | 8 | 4000000 | 0.727 | 0.694 | 0.764 | 5501118 |
| std::thread (global lock) | 16 | 8000000 | 1.370 | 1.324 | 1.433 | 5837791 |
| std::thread (lock per mailbox) | 1 | 500000 | 0.094 | 0.081 | 0.106 | 5309907 |
| std::thread (lock per mailbox) | 2 | 1000000 | 0.242 | 0.222 | 0.281 | 4135174 |
| std::thread (lock per mailbox) | 4 | 2000000 | 0.568 | 0.554 | 0.660 | 3522060 |
| std::thread (lock per mailbox) | 8 | 4000000 | 1.243 | 1.205 | 1.249 | 3217845 |
| std::thread (lock per mailbox) | 16 | 8000000 | 2.361 | 2.253 | 2.447 | 3389018 |
| spawned 0.9.2 (threads) | 1 | 500000 | 0.086 | 0.041 | 0.120 | 5815597 |
| spawned 0.9.2 (threads) | 2 | 1000000 | 0.145 | 0.125 | 0.180 | 6881346 |
| spawned 0.9.2 (threads) | 4 | 2000000 | 0.260 | 0.241 | 0.267 | 7704644 |
| spawned 0.9.2 (threads) | 8 | 4000000 | 0.526 | 0.511 | 0.539 | 7606745 |
| spawned 0.9.2 (threads) | 16 | 8000000 | 1.105 | 1.066 | 1.213 | 7242429 |
| tokio (multi-thread) | 1 | 500000 | 0.023 | 0.023 | 0.025 | 21371449 |
| tokio (multi-thread) | 2 | 1000000 | 0.078 | 0.065 | 0.106 | 12838437 |
| tokio (multi-thread) | 4 | 2000000 | 0.255 | 0.250 | 0.267 | 7828723 |
| tokio (multi-thread) | 8 | 4000000 | 0.540 | 0.532 | 0.544 | 7404548 |
| tokio (multi-thread) | 16 | 8000000 | 1.182 | 1.142 | 1.254 | 6769982 |
