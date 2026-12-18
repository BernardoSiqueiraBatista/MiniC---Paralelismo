# 10 — Runtime Benchmarks and Decision

The actor runtime (`src/interpreter/runtime.rs`) runs every MiniC process on
its own OS thread (`std::thread`) and keeps all runtime state behind a single
`Mutex<State>`. This document measures that design and records the decision
that follows from the numbers:

1. Do MiniC processes really run in parallel, and how well does that scale?
2. How much do processes contend for the single runtime lock?
3. Would another runtime — `spawned` (LambdaClass) or Tokio — or another
   locking scheme serve MiniC better?

**Decision in one sentence:** keep `std::thread` and the current runtime; do
not add Tokio or `spawned` as dependencies of the interpreter. The reasoning
is in [Decision](#decision).

Every number below was measured on the machine described in
[`bench/results/machine.md`](../bench/results/machine.md); raw samples are in
`bench/results/*.csv`. How to reproduce: [`bench/README.md`](../bench/README.md).

---

## Machine

| Item | Value |
|------|-------|
| CPU | Intel Core Ultra 7 165H, 16 physical cores / 22 logical (hybrid: 6 performance cores with 2 threads each, 8 efficient, 2 low-power efficient) |
| RAM | 63.4 GB |
| OS | Windows 11 Enterprise 10.0.26200, 64-bit |
| Rust | rustc 1.100.1, `--release` |

The cores are **not equal**: only 6 are performance cores. Past 6 busy
threads, extra threads land on slower cores or share a core, so no program
can reach a 22x speedup here. The plain-Rust measurements in
[section 3](#3-runtime-spike-stdthread-x-spawned-x-tokio) show the ceiling
this hardware allows.

## Methodology

- Release builds only. Each configuration is run **5 times**; tables show the
  **median**, with minimum and maximum where relevant.
- MiniC benchmarks (`bench/minic`) run the fixtures in `tests/fixtures/`
  in-process through the normal pipeline and time only `interpret`. The
  constants at the top of `main` are rewritten to scale the workload, and the
  final `print` is replaced by a check of the expected result, so each timed
  run is also a correctness check.
- For scaling, the work per process is fixed. "Parallel" is `N` workers doing
  one unit each; "sequential" is **one** worker doing the same `N` units.
  Speedup is sequential time divided by parallel time. The two modes are
  interleaved repetition by repetition so that slow drifts (temperature,
  background load) affect both.
- Lock contention is measured with the `lock-stats` Cargo feature, which is
  off by default and does not change behaviour (see
  `src/interpreter/lock_stats.rs`). It counts explicit acquisitions of
  `Mutex<State>`, how many found the lock already held, and the time spent
  blocked. Throughput numbers come from the build **without** the feature.
- The runtime spike (`bench/runtimes`) is a separate crate in plain Rust. It
  measures runtimes, not MiniC: see the warning at the start of section 3.

---

## 1. Do MiniC processes run in parallel?

Fixture `actor_cpu_bound.minic`: each worker runs a loop of 1,000,000
iterations (`acc = acc + i * i`) and sends the result to `main`.

| N | parallel (s) | min – max | sequential (s) | min – max | speedup | efficiency |
|---|---|---|---|---|---|---|
| 1 | 1.562 | 1.257 – 1.607 | 1.564 | 1.264 – 1.621 | 1.00x | 100% |
| 2 | 1.631 | 1.375 – 1.874 | 2.670 | 2.553 – 3.049 | 1.64x | 82% |
| 4 | 1.583 | 1.550 – 2.192 | 5.669 | 5.145 – 6.004 | 3.58x | 90% |
| 8 | 2.239 | 1.911 – 2.389 | 11.054 | 10.560 – 12.309 | 4.94x | 62% |
| 16 | 3.218 | 2.927 – 3.319 | 21.501 | 20.344 – 22.880 | 6.68x | 42% |
| 22 | 3.703 | 3.662 – 3.770 | 29.470 | 27.706 – 33.700 | 7.96x | 36% |

Efficiency is speedup divided by `N`. Source: `bench/results/minic_scaling.md`.

**Reading the table.** Yes, processes run in parallel: 4 workers finish in
about the time of 1 (1.583 s versus 1.562 s) while doing 4 times the work,
and 22 workers do 22 units of work in the time one worker needs for about
2.4. The same benchmark was run a second time for the lock measurements
(`minic_scaling_lockstats.md`) and gave 1.69x, 2.67x, 4.58x, 6.69x and 7.91x
for N = 2, 4, 8, 16 and 22. The N = 4 figure differs noticeably between the
two runs (3.58x versus 2.67x): single-thread times on this laptop vary by up
to about 25% between repetitions (see the min – max columns), so small-N
speedups should be read as a range, not as a precise value.

**The runtime lock plays no part here.** With `lock-stats`, the whole N = 22
run acquires the lock 91 times in total (a few per `spawn`, `send`,
`receive` and process exit) and essentially never waits. A CPU-bound process
does not touch the runtime while computing.

**Why efficiency drops after 4.** Mostly hardware: plain Rust code with no
runtime involvement reaches 3.77x, 7.23x, 9.88x and 9.70x at N = 4, 8, 16 and
22 on this machine (section 3). MiniC is close to that ceiling at N = 4
(3.58x versus 3.77x) and below it from N = 8 on (4.94x versus 7.23x at
N = 8; 7.96x versus 9.70x at N = 22). The remaining gap was not isolated by
these measurements. A plausible cause is that the tree-walking interpreter
allocates memory on every block entry (`Environment::names` clones every
bound name), so many interpreting threads stress the allocator and the memory
system in a way the allocation-free Rust loop does not; confirming that would
need a profiler.

This behaviour is also covered by an automated test,
`test_cpu_bound_workers_run_in_parallel` in `tests/interpreter_actors.rs`: it
requires 4 workers to be at least 1.5x faster than 1 worker doing the same
work (1.2x on machines with 2 or 3 cores; skipped on a single core).

---

## 2. Contention on the global `Mutex<State>`

Two message-heavy programs, measured for a growing number of processes:

- **fanin** (`actor_fanin.minic`): `groups` producers each send 100,000
  one-integer messages to `main`.
- **pingpong** (`actor_pingpong_pairs.minic`): `groups` independent pairs each
  exchange 20,000 request/reply rounds. (Measured when the fixture was
  written in tail-recursive style; it now uses a looping process with the same
  message pattern, and tail recursion was removed from the language.)

| workload | groups | processes | messages/s | lock acquisitions | found lock held | lock wait / wall time |
|---|---|---|---|---|---|---|
| fanin | 1 | 2 | 295,171 | 200,007 | 1.40% | 0.78% |
| fanin | 2 | 3 | 297,487 | 400,011 | 4.28% | 1.64% |
| fanin | 4 | 5 | 278,804 | 800,019 | 14.64% | 5.41% |
| fanin | 8 | 9 | 303,543 | 1,600,035 | 31.05% | 55.21% |
| fanin | 16 | 17 | 290,782 | 3,200,067 | 31.47% | 159.60% |
| pingpong | 1 | 3 | 81,624 | 80,011 | 0.41% | 0.08% |
| pingpong | 2 | 5 | 141,215 | 160,019 | 7.96% | 0.83% |
| pingpong | 4 | 9 | 243,274 | 320,035 | 24.28% | 5.74% |
| pingpong | 8 | 17 | 319,119 | 640,067 | 54.00% | 105.73% |
| pingpong | 16 | 33 | 382,964 | 1,280,131 | 64.00% | 379.29% |

`messages/s` comes from the uninstrumented build (`minic_messaging.md`); the
lock columns come from the `lock-stats` build
(`minic_messaging_lockstats.md`), taken from the repetition with the median
wall time. "Lock wait / wall time" adds up the time **all** threads spent
blocked on the mutex and divides by the duration of the run, so it exceeds
100% when, on average, more than one thread is waiting.

**Reading the table.**

- Up to 4 groups the lock is not a problem: threads wait for it less than 6%
  of the run.
- From 8 groups on it clearly is: at 16 ping-pong pairs, 64% of acquisitions
  find the lock taken and, on average, almost 4 threads are blocked on it at
  any moment.
- **fanin** throughput is flat (about 290,000 messages/s for any number of
  producers). That is not the lock: one consumer interprets one message at a
  time, so its speed bounds the whole program. The contention only makes the
  producers wait for a consumer that is already the bottleneck.
- **pingpong** throughput grows with the number of pairs, but far from
  proportionally: 16 pairs deliver 4.7x the throughput of 1 pair. The pairs
  share nothing in the program; the only thing they share is the runtime
  lock. This is the workload where the single lock costs real throughput.

So contention is relevant for message-heavy programs with many (8 or more)
simultaneously active processes, and irrelevant for CPU-bound programs and
for small process counts. That justified evaluating a per-mailbox lock, which
is done in the next section.

---

## 3. Runtime spike: `std::thread` x `spawned` x Tokio

> **This section compares runtimes, not MiniC.** The workloads are written in
> plain Rust (`bench/runtimes`), not in MiniC. The tree-walking interpreter
> spends several microseconds per MiniC statement, far more than any of these
> runtimes spends per message, so running MiniC programs on each runtime
> would mostly measure the interpreter and hide the differences. Absolute
> numbers here are therefore **not comparable** with sections 1 and 2; what
> matters is how the four runtimes compare with each other.

The same actor logic runs on four runtimes:

| Name | What it is |
|------|------------|
| std::thread (global lock) | One OS thread per actor; one `Mutex` over a table of all mailboxes; a `Condvar` per actor; the sender wakes the receiver after releasing the lock. An imitation of the MiniC runtime's design |
| std::thread (lock per mailbox) | One OS thread per actor; each actor has its own `Mutex<VecDeque>` + `Condvar`. The **prototype** of the alternative locking scheme |
| spawned 0.9.2 (threads) | LambdaClass's actor library in its blocking mode: one OS thread per actor, library-provided mailbox. Built without its async features |
| tokio (multi-thread) | One async task per actor on Tokio's work-stealing thread pool, unbounded `mpsc` channel as mailbox |

OS-thread runtimes use an 8 MiB stack per actor, like the MiniC runtime.

### 3.1 Cost of creating actors

Time to create `K` idle actors (median of 5):

| runtime | K = 100 | K = 1,000 | K = 10,000 | per actor at K = 10,000 |
|---|---|---|---|---|
| std::thread (global lock) | 15.05 ms | 158.61 ms | 1590.20 ms | 159.0 µs |
| std::thread (lock per mailbox) | 15.09 ms | 154.00 ms | 1513.51 ms | 151.4 µs |
| spawned 0.9.2 (threads) | 16.53 ms | 164.04 ms | 1581.49 ms | 158.1 µs |
| tokio (multi-thread) | 0.03 ms | 0.34 ms | 6.49 ms | 0.6 µs |

The three thread-per-actor runtimes cost the same, about 0.15 ms per actor:
the cost is creating an OS thread, and `spawned` in threads mode does exactly
that. A Tokio task is roughly 250 to 500 times cheaper.

### 3.2 Message throughput

Ping-pong, 100,000 rounds per pair (messages per second, median of 5):

| runtime | 1 pair | 2 | 4 | 8 | 16 pairs |
|---|---|---|---|---|---|
| std::thread (global lock) | 1,238,662 | 1,984,002 | 1,375,120 | 765,411 | 743,443 |
| std::thread (lock per mailbox) | 1,846,934 | 6,097,245 | 9,865,873 | 12,495,461 | 18,039,959 |
| spawned 0.9.2 (threads) | 1,060,437 | 2,915,575 | 4,934,269 | 7,816,660 | 11,460,756 |
| tokio (multi-thread) | 6,423,185 | 13,713,753 | 25,464,083 | 44,177,782 | 58,194,833 |

Fan-in, 500,000 items per producer (messages per second, median of 5):

| runtime | 1 producer | 2 | 4 | 8 | 16 producers |
|---|---|---|---|---|---|
| std::thread (global lock) | 4,894,475 | 4,781,447 | 4,892,455 | 5,501,118 | 5,837,791 |
| std::thread (lock per mailbox) | 5,309,907 | 4,135,174 | 3,522,060 | 3,217,845 | 3,389,018 |
| spawned 0.9.2 (threads) | 5,815,597 | 6,881,346 | 7,704,644 | 7,606,745 | 7,242,429 |
| tokio (multi-thread) | 21,371,449 | 12,838,437 | 7,828,723 | 7,404,548 | 6,769,982 |

**Reading the tables.**

- With a **global lock**, ping-pong throughput *falls* as pairs are added
  beyond 2 (1.98 million messages/s at 2 pairs, 0.74 million at 16): all
  pairs queue on the same mutex. This is the same effect section 2 shows
  inside MiniC.
- A **lock per mailbox** removes it: 18.0 million messages/s at 16 pairs,
  24 times the global-lock figure, and throughput keeps growing with the
  number of pairs.
- The lock per mailbox is **not better everywhere**. In fan-in, where all
  producers target the *same* mailbox, it is slower than the global lock
  (3.4 million versus 5.8 million messages/s at 16 producers). A likely
  reason, not isolated here: the prototype issues a wake-up on every send,
  while the global-lock design (like the MiniC runtime) only wakes a receiver
  that is actually asleep.
- `spawned` in threads mode sits between the two `std::thread` variants in
  ping-pong from 2 pairs on, and is the fastest thread-based option in
  fan-in.
- Tokio has by far the highest ping-pong throughput (5x the global lock at
  1 pair, 78x at 16), because a message between two tasks does not need an
  OS-level sleep and wake-up. In fan-in with 4 or more producers it is on par
  with `spawned`.

### 3.3 CPU-bound scaling

Each actor runs 300,000,000 dependent multiply-add steps (about 0.25 s, no
memory allocation). Speedup of `N` actors over one actor doing `N` jobs:

| runtime | N = 1 | 2 | 4 | 8 | 16 | 22 |
|---|---|---|---|---|---|---|
| std::thread (global lock) | 0.99x | 1.99x | 3.77x | 7.23x | 9.88x | 9.70x |
| std::thread (lock per mailbox) | 1.00x | 1.97x | 3.76x | 7.26x | 9.79x | 11.65x |
| spawned 0.9.2 (threads) | 1.01x | 1.94x | 3.74x | 7.10x | 9.44x | 9.83x |
| tokio (multi-thread) | 1.00x | 2.03x | 3.71x | 6.87x | 9.48x | 11.09x |

All four runtimes scale the same way: near-linear up to 8 and flattening at
around 9x to 12x, which is the hybrid CPU, not the software. For CPU-bound
work the choice of runtime makes no measurable difference. (The spread at
N = 22, from 9.70x to 11.65x, is within the run-to-run variation of this
machine with all cores busy.)

---

## Interpretation

Putting the three sets of measurements together:

1. **Parallelism is real and is limited by the hardware and the interpreter,
   not by the runtime.** MiniC reaches 3.58x with 4 processes against a
   hardware ceiling of 3.77x, and no alternative runtime scales CPU-bound work
   better than `std::thread` does (section 3.3).

2. **The interpreter dominates the cost of a message.** One ping-pong pair in
   MiniC exchanges 81,624 messages/s, about 12 µs per message. The same
   exchange on the global-lock runtime in plain Rust runs at 1,238,662
   messages/s, about 0.8 µs per message. So with little contention the
   runtime accounts for roughly 7% of the time of a MiniC message, and the
   interpreter (evaluating the `send`, matching the `receive` clause,
   restarting the process for the next message) for the rest. A faster runtime
   cannot make MiniC programs much faster while that holds.

3. **The single lock does become the limit with many active processes.** At
   16 ping-pong pairs MiniC delivers 382,964 messages/s, about half of what
   the global-lock runtime can deliver at all with 16 pairs (743,443). There
   the runtime is no longer negligible, and section 2 shows threads queueing
   on the lock.

4. **The alternatives differ in what they would cost to adopt.**

   | Option | Measured benefit | Cost for MiniC |
   |--------|------------------|----------------|
   | Lock per mailbox (still `std::thread`) | Up to 24x ping-pong throughput at the runtime level with 16 pairs; none for CPU-bound; slower in fan-in in the prototype | Rework of `runtime.rs`. Deadlock and idle-server detection rely on `waiting == alive` being checked atomically under the single lock; with one lock per mailbox that invariant has to be rebuilt with atomics and re-proved against races |
   | `spawned` (threads mode) | Same thread-creation cost and CPU scaling as `std::thread`; better throughput than the global lock, lower than the per-mailbox prototype in ping-pong | A new dependency (plus its procedural macros) for a model that does not fit: `spawned` actors are handler-based (the library calls `handle` for each message), while a MiniC process blocks in the middle of its body on a *selective* `receive` and needs runtime-wide deadlock detection. Both would still have to be written by us on top of it |
   | Tokio | Process creation about 250 to 500 times cheaper; 5x to 78x ping-pong throughput at the runtime level | A rewrite of the interpreter: `exec_stmt` / `eval_expr` are ordinary recursive functions that block the thread in `receive`. On Tokio every one of them would have to become `async` (recursive `async` functions need boxing), or each process would have to run as a blocking job, which gives back thread-per-process. CPU-bound MiniC code would also occupy Tokio worker threads without yielding |

---

## Decision

**Keep `std::thread` and the current runtime. Do not add Tokio or `spawned`
as dependencies of the interpreter.**

Justification, from the measurements:

- The goal of this milestone is correct, parallel execution of the actor
  constructs. The runtime delivers it: processes run in parallel up to what
  the hardware allows, and the automated test now guards that.
- For CPU-bound programs no alternative is faster (section 3.3).
- For message passing, the interpreter is about 93% of the cost of a message
  under low contention, so the large runtime-level advantages of Tokio and of
  a per-mailbox lock would mostly not reach MiniC programs.
- `spawned` in threads mode offers nothing that cannot be done with
  `std::thread` directly (a per-mailbox lock is faster in ping-pong), and its
  handler-based model does not match MiniC's blocking selective `receive`.
- Tokio's real advantages — cheap processes and fast hand-off between them —
  require rewriting the interpreter as `async`, which is out of proportion
  for this project and out of scope for this milestone.

Trade-offs accepted with this decision:

- **Process creation is expensive** (about 0.15 ms and an 8 MiB stack
  reservation per process). Programs with tens or hundreds of processes are
  fine; a program that spawns hundreds of thousands of short-lived processes,
  as is common in Erlang, would be slow here.
- **Message-heavy programs with many active processes are limited by the
  single lock** (section 2). On this machine that shows from about 8 active
  pairs on.

### Possible follow-up (not done)

If message throughput with many processes becomes a goal, the measurements
point to one change: give each process its own mailbox lock, keeping
`std::thread`. It is the only alternative that needs neither a new
dependency nor a new interpreter. It was **not** applied because the gain is
not uniform (clear in ping-pong, absent for CPU-bound work, negative in the
prototype's fan-in), it would land at the MiniC level only in the
many-pairs case, and it touches the deadlock-detection logic that the
existing tests rely on. `runtime.rs` was left unchanged except for the
opt-in `lock-stats` counters.

---

**What to read next →** [11-riscv.md](11-riscv.md)
