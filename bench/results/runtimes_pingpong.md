# Runtime spike: ping-pong throughput

`pairs` independent pairs, 100000 request/reply rounds each (2 messages per round). Time includes creating and joining the actors.

| runtime | pairs | messages | median (s) | min | max | messages/s |
|---|---|---|---|---|---|---|
| std::thread (global lock) | 1 | 200000 | 0.161 | 0.147 | 0.186 | 1238662 |
| std::thread (global lock) | 2 | 400000 | 0.202 | 0.197 | 0.216 | 1984002 |
| std::thread (global lock) | 4 | 800000 | 0.582 | 0.570 | 0.612 | 1375120 |
| std::thread (global lock) | 8 | 1600000 | 2.090 | 2.061 | 2.136 | 765411 |
| std::thread (global lock) | 16 | 3200000 | 4.304 | 4.276 | 4.396 | 743443 |
| std::thread (lock per mailbox) | 1 | 200000 | 0.108 | 0.101 | 0.228 | 1846934 |
| std::thread (lock per mailbox) | 2 | 400000 | 0.066 | 0.061 | 0.078 | 6097245 |
| std::thread (lock per mailbox) | 4 | 800000 | 0.081 | 0.073 | 0.102 | 9865873 |
| std::thread (lock per mailbox) | 8 | 1600000 | 0.128 | 0.096 | 0.128 | 12495461 |
| std::thread (lock per mailbox) | 16 | 3200000 | 0.177 | 0.151 | 0.204 | 18039959 |
| spawned 0.9.2 (threads) | 1 | 200000 | 0.189 | 0.182 | 0.216 | 1060437 |
| spawned 0.9.2 (threads) | 2 | 400000 | 0.137 | 0.132 | 0.154 | 2915575 |
| spawned 0.9.2 (threads) | 4 | 800000 | 0.162 | 0.136 | 0.164 | 4934269 |
| spawned 0.9.2 (threads) | 8 | 1600000 | 0.205 | 0.175 | 0.222 | 7816660 |
| spawned 0.9.2 (threads) | 16 | 3200000 | 0.279 | 0.259 | 0.300 | 11460756 |
| tokio (multi-thread) | 1 | 200000 | 0.031 | 0.030 | 0.032 | 6423185 |
| tokio (multi-thread) | 2 | 400000 | 0.029 | 0.029 | 0.031 | 13713753 |
| tokio (multi-thread) | 4 | 800000 | 0.031 | 0.031 | 0.032 | 25464083 |
| tokio (multi-thread) | 8 | 1600000 | 0.036 | 0.035 | 0.037 | 44177782 |
| tokio (multi-thread) | 16 | 3200000 | 0.055 | 0.053 | 0.055 | 58194833 |
