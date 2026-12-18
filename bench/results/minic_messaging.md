# MiniC message-heavy workloads

5 repetitions per configuration. `fanin`: each of `groups` producers sends 100000 items to `main` (`tests/fixtures/actor_fanin.minic`). `pingpong`: each of `groups` pairs exchanges 20000 request/reply rounds (`tests/fixtures/actor_pingpong_pairs.minic`). `processes` includes `main`.

| workload | groups | processes | messages | median (s) | min | max | messages/s |
|---|---|---|---|---|---|---|---|
| fanin | 1 | 2 | 100001 | 0.339 | 0.335 | 0.362 | 295171 |
| fanin | 2 | 3 | 200002 | 0.672 | 0.646 | 0.733 | 297487 |
| fanin | 4 | 5 | 400004 | 1.435 | 1.357 | 1.486 | 278804 |
| fanin | 8 | 9 | 800008 | 2.636 | 2.573 | 2.843 | 303543 |
| fanin | 16 | 17 | 1600016 | 5.502 | 5.364 | 5.592 | 290782 |
| pingpong | 1 | 3 | 40002 | 0.490 | 0.482 | 0.510 | 81624 |
| pingpong | 2 | 5 | 80004 | 0.567 | 0.550 | 0.587 | 141215 |
| pingpong | 4 | 9 | 160008 | 0.658 | 0.634 | 0.686 | 243274 |
| pingpong | 8 | 17 | 320016 | 1.003 | 0.999 | 1.085 | 319119 |
| pingpong | 16 | 33 | 640032 | 1.671 | 1.633 | 1.761 | 382964 |
