//! Integration tests for the concurrent actor interpreter (milestone 2).

use std::path::Path;

use mini_c::{interpreter::interpret, parser::program, semantic::type_check};
use nom::combinator::all_consuming;

fn run(src: &str) -> Result<(), String> {
    let (_, unchecked) =
        all_consuming(program)(src.trim()).map_err(|e| format!("parse error: {:?}", e))?;
    let checked = type_check(&unchecked).map_err(|e| format!("type error: {}", e.message))?;
    interpret(&checked).map_err(|e| format!("runtime error: {}", e.message))
}

fn run_fixture(name: &str) -> Result<(), String> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name);
    let src = std::fs::read_to_string(&path).expect("fixture file should exist");
    run(&src)
}

#[test]
fn test_run_fixture_actor_counter() {
    let res = run_fixture("actor_counter.minic");
    assert!(res.is_ok(), "{:?}", res.err());
}

#[test]
fn test_run_fixture_actor_pingpong() {
    let res = run_fixture("actor_pingpong.minic");
    assert!(res.is_ok(), "{:?}", res.err());
}

#[test]
fn test_selective_receive_preserves_unmatched_messages() {
    // Send `second(10)` BEFORE `first(20)`.
    // The first `receive` only accepts `first`, so `second(10)` must stay in
    // the mailbox and be consumed by the subsequent `receive`.
    let src = r#"
        void assert_true(bool ok) {
            if !ok {
                int[] fail = [0];
                int boom = fail[99];
            }
        }

        void main() {
            send self ! second(10);
            send self ! first(20);

            int a = 0;
            int b = 0;
            receive {
                first(int x) => { a = x; }
            }
            receive {
                second(int y) => { b = y; }
            }
            assert_true(a == 20 and b == 10);
        }
    "#;
    let res = run(src);
    assert!(res.is_ok(), "{:?}", res.err());
}

#[test]
fn test_unmatched_message_does_not_break_later_wakeup() {
    // Worker blocks waiting ONLY for `go(int)`. Main first sends `later(5)`
    // (which does not match `go`), then sends `go(37)`. Worker must wake on
    // `go(37)` and still find `later(5)` in its mailbox afterward.
    let src = r#"
        process worker(pid reply_to) {
            int total = 0;
            receive {
                go(int a) => { total = total + a; }
            }
            receive {
                later(int b) => { total = total + b; }
            }
            send reply_to ! result(total);
        }

        void main() {
            pid w = spawn worker(self);
            send w ! later(5);
            send w ! go(37);
            receive {
                result(int sum) => {
                    if sum != 42 {
                        int[] fail = [0];
                        int boom = fail[99];
                    }
                }
            }
        }
    "#;
    let res = run(src);
    assert!(res.is_ok(), "{:?}", res.err());
}

#[test]
fn test_idle_server_terminates_silently_after_main_finishes() {
    // Counter never receives `stop()`; once `main` exits and quiescence is
    // reached, the idle server must shut down cleanly without error.
    let src = r#"
        process server(int init_val) {
            int state = init_val;
            while true {
                receive {
                    add(int k) => { state = state + k; }
                    query(pid from) => { send from ! reply(state); }
                }
            }
        }

        void main() {
            pid s = spawn server(10);
            send s ! add(32);
            send s ! query(self);
            receive {
                reply(int v) => {
                    if v != 42 {
                        int[] fail = [0];
                        int boom = fail[99];
                    }
                }
            }
        }
    "#;
    let res = run(src);
    assert!(res.is_ok(), "{:?}", res.err());
}

#[test]
fn test_deadlock_in_main_detected() {
    let src = r#"
        void main() {
            receive {
                never_sent(int x) => { }
            }
        }
    "#;
    let err = run(src).unwrap_err();
    assert!(err.contains("deadlock"), "{}", err);
}

#[test]
fn test_mutual_deadlock_between_main_and_worker_detected() {
    let src = r#"
        process worker(pid parent) {
            receive {
                start() => { send parent ! finished(); }
            }
        }

        void main() {
            pid w = spawn worker(self);
            receive {
                finished() => { }
            }
        }
    "#;
    let err = run(src).unwrap_err();
    assert!(err.contains("deadlock"), "{}", err);
}

#[test]
fn test_child_runtime_error_returns_failure_exit() {
    // Child crashes with division by zero while main finishes normally.
    // Overall execution must return Err (so CLI exits with status 1).
    let src = r#"
        process crasher(int zero) {
            int x = 10 / zero;
        }

        void main() {
            pid c = spawn crasher(0);
        }
    "#;
    let err = run(src).unwrap_err();
    assert!(err.contains("terminated with errors"), "{}", err);
}

#[test]
fn test_child_crash_unblocks_waiting_main_via_quiescence() {
    // Child crashes before sending a reply to main; main must not hang forever.
    let src = r#"
        process broken(pid from) {
            int[] a = [1];
            int bad = a[10];
            send from ! ok(bad);
        }

        void main() {
            pid b = spawn broken(self);
            receive {
                ok(int v) => { }
            }
        }
    "#;
    let err = run(src).unwrap_err();
    assert!(err.contains("deadlock"), "{}", err);
}

#[test]
fn test_send_to_terminated_process_is_discarded() {
    let src = r#"
        process short_lived(pid parent) {
            send parent ! done_init();
        }

        void main() {
            pid p = spawn short_lived(self);
            receive {
                done_init() => { }
            }
            send p ! ignored_after_exit(123);
        }
    "#;
    // Need at least one receiver for `ignored_after_exit` so static protocol check passes.
    let src_typed = format!(
        "{}\nprocess dummy() {{ receive {{ ignored_after_exit(int x) => {{ }} }} }}",
        src
    );
    let res = run(&src_typed);
    assert!(res.is_ok(), "{:?}", res.err());
}

#[test]
fn test_memory_isolation_arrays_copied_on_spawn_and_send() {
    let src = r#"
        process mutator(int[] spawned_arr, pid reply_to) {
            spawned_arr[0] = 777;
            receive {
                payload(int[] msg_arr) => {
                    msg_arr[1] = 888;
                    send reply_to ! ack(spawned_arr[0], msg_arr[1]);
                }
            }
        }

        void main() {
            int[] a = [1, 2, 3];
            pid m = spawn mutator(a, self);
            send m ! payload(a);
            receive {
                ack(int child0, int child1) => {
                    if child0 != 777 or child1 != 888 {
                        int[] f = [0];
                        int b = f[99];
                    }
                }
            }
            if a[0] != 1 or a[1] != 2 or a[2] != 3 {
                int[] f = [0];
                int b = f[99];
            }
        }
    "#;
    let res = run(src);
    assert!(res.is_ok(), "{:?}", res.err());
}

#[test]
fn test_self_inside_helper_function_and_pid_equality() {
    let src = r#"
        pid who_am_i() {
            return self;
        }

        process echo_pid(pid parent) {
            send parent ! my_pid(who_am_i());
        }

        void main() {
            pid main_id = who_am_i();
            if main_id != self {
                int[] f = [0];
                int b = f[99];
            }
            pid child = spawn echo_pid(self);
            receive {
                my_pid(pid reported) => {
                    if reported != child or reported == self {
                        int[] f = [0];
                        int b = f[99];
                    }
                }
            }
        }
    "#;
    let res = run(src);
    assert!(res.is_ok(), "{:?}", res.err());
}

#[test]
fn test_parallel_workers_sum_of_squares() {
    // Spawn 50 concurrent workers computing i*i in parallel and sending back to main.
    // Expected sum_{i=1}^{50} i^2 = 50 * 51 * 101 / 6 = 42925.
    let src = r#"
        process sq_worker(pid collector, int x) {
            send collector ! partial(x * x);
        }

        void main() {
            int n = 50;
            int i = 1;
            while i <= n {
                pid w = spawn sq_worker(self, i);
                i = i + 1;
            }

            int received = 0;
            int sum = 0;
            while received < n {
                receive {
                    partial(int val) => { sum = sum + val; }
                }
                received = received + 1;
            }

            if sum != 42925 {
                int[] f = [0];
                int b = f[99];
            }
        }
    "#;
    let res = run(src);
    assert!(res.is_ok(), "{:?}", res.err());
}

// --- Tail-recursive processes (Erlang-style server loop) ---

#[test]
fn test_run_fixture_actor_counter_recursive() {
    let res = run_fixture("actor_counter_recursive.minic");
    assert!(res.is_ok(), "{:?}", res.err());
}

#[test]
fn test_recursive_process_keeps_pid_and_mailbox() {
    // The process restarts but keeps its pid (`self`) and its mailbox: the
    // three `ping`s are all sent before it restarts the first time.
    let src = r#"
        process echo(int round, pid parent) {
            receive {
                ping() => {
                    send parent ! pong(self, round);
                    echo(round + 1, parent);
                }
                stop() => { }
            }
        }
        void main() {
            pid e = spawn echo(0, self);
            send e ! ping();
            send e ! ping();
            send e ! ping();
            int got = 0;
            while got < 3 {
                receive {
                    pong(pid from, int round) => {
                        if from != e or round != got {
                            int[] f = [0];
                            int b = f[99];
                        }
                        got = got + 1;
                    }
                }
            }
            send e ! stop();
        }
    "#;
    let res = run(src);
    assert!(res.is_ok(), "{:?}", res.err());
}

#[test]
fn test_recursive_process_does_not_grow_stack() {
    // 200_000 restarts would overflow the stack if each self-call nested a
    // Rust call; the runtime restarts the body in a loop instead.
    let src = r#"
        process countdown(int n, pid parent) {
            if n == 0 {
                send parent ! finished();
            } else {
                countdown(n - 1, parent);
            }
        }
        void main() {
            pid c = spawn countdown(200000, self);
            receive { finished() => { print("ok"); } }
        }
    "#;
    let res = run(src);
    assert!(res.is_ok(), "{:?}", res.err());
}

#[test]
fn test_idle_recursive_server_shuts_down_when_main_ends() {
    let src = r#"
        process server(int n) {
            receive {
                inc() => { server(n + 1); }
            }
        }
        void main() {
            pid s = spawn server(0);
            send s ! inc();
        }
    "#;
    let res = run(src);
    assert!(res.is_ok(), "{:?}", res.err());
}

// --- Parallel execution and message-heavy fixtures ---

#[test]
fn test_run_fixture_actor_cpu_bound() {
    let res = run_fixture("actor_cpu_bound.minic");
    assert!(res.is_ok(), "{:?}", res.err());
}

#[test]
fn test_run_fixture_actor_fanin() {
    let res = run_fixture("actor_fanin.minic");
    assert!(res.is_ok(), "{:?}", res.err());
}

#[test]
fn test_run_fixture_actor_pingpong_pairs() {
    let res = run_fixture("actor_pingpong_pairs.minic");
    assert!(res.is_ok(), "{:?}", res.err());
}

/// The CPU-bound fixture with its `workers`, `rounds` and `iters` constants
/// replaced. `workers * rounds` calls of `work(iters)` happen in total.
fn cpu_bound_source(workers: usize, rounds: usize, iters: usize) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/actor_cpu_bound.minic");
    let src = std::fs::read_to_string(&path).expect("fixture file should exist");
    let replace = |src: String, from: &str, to: String| {
        assert!(src.contains(from), "fixture must contain `{}`", from);
        src.replace(from, &to)
    };
    let src = replace(
        src,
        "int workers = 4;",
        format!("int workers = {};", workers),
    );
    let src = replace(src, "int rounds = 1;", format!("int rounds = {};", rounds));
    replace(src, "int iters = 20000;", format!("int iters = {};", iters))
}

#[test]
fn test_cpu_bound_workers_run_in_parallel() {
    // The same total work (4 calls of `work`) is executed twice: by one
    // worker doing 4 rounds (sequential), and by 4 workers doing 1 round each
    // (parallel). Since every process runs on its own OS thread, the parallel
    // run must be clearly faster than the sequential one.
    let cores = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1);
    if cores < 2 {
        eprintln!(
            "skipping parallelism check: only {} logical core available",
            cores
        );
        return;
    }
    // With fewer than 4 cores the 4 workers cannot all run at once, so the
    // required speedup is relaxed.
    let required = if cores >= 4 { 1.5 } else { 1.2 };

    let sequential = cpu_bound_source(1, 4, 30000);
    let parallel = cpu_bound_source(4, 1, 30000);
    let time = |src: &str| {
        let start = std::time::Instant::now();
        let res = run(src);
        assert!(res.is_ok(), "{:?}", res.err());
        start.elapsed().as_secs_f64()
    };

    // Other tests share the machine, so keep the best of up to 3 attempts.
    let mut best_seq = f64::INFINITY;
    let mut best_par = f64::INFINITY;
    for _ in 0..3 {
        best_seq = best_seq.min(time(&sequential));
        best_par = best_par.min(time(&parallel));
        if best_seq / best_par >= required {
            return;
        }
    }
    panic!(
        "expected 4 workers to be at least {}x faster than 1 worker doing the same work \
         ({} logical cores): sequential {:.3}s, parallel {:.3}s, speedup {:.2}x",
        required,
        cores,
        best_seq,
        best_par,
        best_seq / best_par
    );
}

// --- Two spawned processes talking to each other ---

#[test]
fn test_run_fixture_actor_pingpong_recursive() {
    let res = run_fixture("actor_pingpong_recursive.minic");
    assert!(res.is_ok(), "{:?}", res.err());
}

#[test]
fn test_run_fixture_actor_peers() {
    let res = run_fixture("actor_peers.minic");
    assert!(res.is_ok(), "{:?}", res.err());
}

#[test]
fn test_two_different_processes_exchange_rounds() {
    // `ping` and `pong` are different processes. Each `ping(self, round)`
    // carries the sender explicitly, and `pong` answers to that pid. Both
    // report to `main` how many rounds they took part in.
    let src = r#"
        process pong(int served, pid parent) {
            receive {
                ping(pid from, int round) => {
                    send from ! pong(self, round);
                    pong(served + 1, parent);
                }
                done() => { send parent ! served_total(served); }
            }
        }

        process ping(pid partner, int round, int rounds, pid parent) {
            if round == rounds {
                send partner ! done();
                send parent ! pinged(round);
            } else {
                send partner ! ping(self, round);
                receive {
                    pong(pid from, int n) => {
                        if from != partner or n != round {
                            int[] f = [0];
                            int b = f[99];
                        }
                        ping(partner, round + 1, rounds, parent);
                    }
                }
            }
        }

        void main() {
            pid p = spawn pong(0, self);
            pid q = spawn ping(p, 0, 5, self);
            int pinged_rounds = 0;
            int served_rounds = 0;
            receive {
                pinged(int n) => { pinged_rounds = n; }
            }
            receive {
                served_total(int n) => { served_rounds = n; }
            }
            if pinged_rounds != 5 or served_rounds != 5 {
                int[] f = [0];
                int b = f[99];
            }
        }
    "#;
    let res = run(src);
    assert!(res.is_ok(), "{:?}", res.err());
}

#[test]
fn test_two_instances_of_same_process_talk_to_each_other() {
    // `a` and `b` are two instances of the same `peer` process. `main`
    // introduces `b` to `a`; from then on each `ball(self, n)` carries the
    // sender explicitly, so the receiver always knows whom to answer.
    // The counter goes b:1, a:2, b:3, a:4, b:5, a:6, so `a` handles the
    // last ball and `b` is the one told to stop.
    let src = r#"
        process peer(int limit, pid parent) {
            receive {
                meet(pid other) => {
                    send other ! ball(self, 1);
                    peer(limit, parent);
                }
                ball(pid from, int n) => {
                    if from == self {
                        int[] f = [0];
                        int b = f[99];
                    }
                    if n < limit {
                        send from ! ball(self, n + 1);
                        peer(limit, parent);
                    } else {
                        send from ! stop();
                        send parent ! last(self, n);
                    }
                }
                stop() => { send parent ! stopped(self); }
            }
        }

        void main() {
            pid a = spawn peer(6, self);
            pid b = spawn peer(6, self);
            send a ! meet(b);
            receive {
                last(pid who, int n) => {
                    if who != a or n != 6 {
                        int[] f = [0];
                        int x = f[99];
                    }
                }
            }
            receive {
                stopped(pid who) => {
                    if who != b {
                        int[] f = [0];
                        int x = f[99];
                    }
                }
            }
        }
    "#;
    let res = run(src);
    assert!(res.is_ok(), "{:?}", res.err());
}

// --- implicit sender and server declarations (second milestone) ---

#[test]
fn test_run_fixture_actor_counter_server() {
    let res = run_fixture("actor_counter_server.minic");
    assert!(res.is_ok(), "{:?}", res.err());
}

#[test]
fn test_run_fixture_actor_pingpong_sender() {
    let res = run_fixture("actor_pingpong_sender.minic");
    assert!(res.is_ok(), "{:?}", res.err());
}

#[test]
fn test_sender_is_the_pid_of_the_sending_process() {
    // The echo server replies to `sender`; main checks the reply carries the
    // server's pid (the server reports `self`) and that main receives it.
    let src = r#"
        process echo() {
            who() => { send sender ! me(self); }
        }
        void main() {
            pid e = spawn echo();
            send e ! who();
            receive {
                me(pid p) => {
                    if p != e {
                        int[] fail = [0];
                        int boom = fail[99];
                    }
                    if sender != e {
                        int[] fail2 = [0];
                        int boom2 = fail2[99];
                    }
                }
            }
        }
    "#;
    let res = run(src);
    assert!(res.is_ok(), "{:?}", res.err());
}

#[test]
fn test_nested_receive_restores_outer_sender() {
    // a sends `outer()` to main; while handling it, main receives `inner()`
    // from b. After the inner receive, `sender` must be a again.
    let src = r#"
        process a(pid m) { send m ! outer(); }
        process b(pid m) {
            receive { go() => { send m ! inner(); } }
        }
        void main() {
            pid pb = spawn b(self);
            pid pa = spawn a(self);
            receive {
                outer() => {
                    send pb ! go();
                    receive { inner() => { } }
                    if sender != pa {
                        int[] fail = [0];
                        int boom = fail[99];
                    }
                }
            }
        }
    "#;
    let res = run(src);
    assert!(res.is_ok(), "{:?}", res.err());
}

#[test]
fn test_server_state_persists_and_init_runs_once() {
    // `calls` is declared in the init part; if init ran again per message it
    // would be reset to 0 and the reply would be 1, not 3.
    let src = r#"
        process acc(int n) {
            int calls = 0;
            add(int k) => { n = n + k; calls = calls + 1; }
            get() => { send sender ! state(n, calls); }
            stop() => { exit; }
        }
        void main() {
            pid a = spawn acc(10);
            send a ! add(1);
            send a ! add(2);
            send a ! add(3);
            send a ! get();
            receive {
                state(int total, int calls) => {
                    if total != 16 or calls != 3 {
                        int[] fail = [0];
                        int boom = fail[99];
                    }
                }
            }
            send a ! stop();
        }
    "#;
    let res = run(src);
    assert!(res.is_ok(), "{:?}", res.err());
}

#[test]
fn test_exit_stops_the_server_loop() {
    // After `stop()`, the server has finished: the later `get()` is dropped,
    // so main waits forever and the runtime reports a deadlock.
    let src = r#"
        process s() {
            get() => { send sender ! reply(); }
            stop() => { exit; }
        }
        void main() {
            pid p = spawn s();
            send p ! stop();
            send p ! get();
            receive { reply() => { } }
        }
    "#;
    let err = run(src).unwrap_err();
    assert!(err.contains("deadlock"), "{}", err);
}

#[test]
fn test_idle_server_shuts_down_when_main_ends() {
    let src = r#"
        process s() {
            ping() => { }
        }
        void main() {
            pid p = spawn s();
            send p ! ping();
        }
    "#;
    let res = run(src);
    assert!(res.is_ok(), "{:?}", res.err());
}
