# MiniC message-heavy workloads

5 repetitions per configuration. `fanin`: each of `groups` producers sends 100000 items to `main` (`tests/fixtures/actor_fanin.minic`). `pingpong`: each of `groups` pairs exchanges 20000 request/reply rounds (`tests/fixtures/actor_pingpong_pairs.minic`). `processes` includes `main`.

Lock columns come from the repetition with the median wall time. `total lock wait` sums, over all threads, the time spent blocked acquiring the runtime's global `Mutex<State>`; `wait / wall` divides it by the wall time of the run (it can exceed 100% because several threads wait at once).

| workload | groups | processes | messages | median (s) | min | max | messages/s | lock acquisitions | contended | contended % | total lock wait (s) | wait / wall |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| fanin | 1 | 2 | 100001 | 0.338 | 0.329 | 0.404 | 295457 | 200007 | 2808 | 1.40% | 0.0026 | 0.78% |
| fanin | 2 | 3 | 200002 | 0.665 | 0.646 | 0.831 | 300854 | 400011 | 17111 | 4.28% | 0.0109 | 1.64% |
| fanin | 4 | 5 | 400004 | 1.452 | 1.333 | 1.557 | 275462 | 800019 | 117122 | 14.64% | 0.0786 | 5.41% |
| fanin | 8 | 9 | 800008 | 2.948 | 2.794 | 3.136 | 271335 | 1600035 | 496750 | 31.05% | 1.6277 | 55.21% |
| fanin | 16 | 17 | 1600016 | 5.627 | 5.547 | 6.270 | 284326 | 3200067 | 1007202 | 31.47% | 8.9815 | 159.60% |
| pingpong | 1 | 3 | 40002 | 0.474 | 0.465 | 0.489 | 84312 | 80011 | 330 | 0.41% | 0.0004 | 0.08% |
| pingpong | 2 | 5 | 80004 | 0.537 | 0.521 | 0.558 | 149073 | 160019 | 12738 | 7.96% | 0.0044 | 0.83% |
| pingpong | 4 | 9 | 160008 | 0.649 | 0.629 | 0.665 | 246614 | 320035 | 77720 | 24.28% | 0.0372 | 5.74% |
| pingpong | 8 | 17 | 320016 | 1.018 | 1.002 | 1.054 | 314345 | 640067 | 345617 | 54.00% | 1.0764 | 105.73% |
| pingpong | 16 | 33 | 640032 | 1.767 | 1.745 | 1.798 | 362245 | 1280131 | 819266 | 64.00% | 6.7015 | 379.29% |
