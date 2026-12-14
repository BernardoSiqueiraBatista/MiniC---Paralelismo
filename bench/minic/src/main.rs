//! Wall-clock benchmarks of MiniC actor programs.
//!
//! # Overview
//!
//! Each benchmark takes a fixture from `tests/fixtures/`, rewrites the
//! constants declared at the top of its `main` (number of processes, amount
//! of work), and runs it in-process through the regular pipeline
//! (parse, type-check, interpret). Only `interpret` is timed.
//!
//! The final `print` of each fixture is replaced by an in-language check of
//! the expected result, so every timed run is also a correctness check: a
//! wrong total makes the program fail with a runtime error and aborts the
//! benchmark.
//!
//! Benchmarks:
//!
//! * `scaling` — CPU-bound (`actor_cpu_bound.minic`). Fixed work per process;
//!   `N` processes in parallel versus one process doing the same total work.
//! * `fanin` — message-heavy (`actor_fanin.minic`). `P` producers flood one
//!   consumer.
//! * `pingpong` — message-heavy (`actor_pingpong_pairs.minic`). `K`
//!   independent pairs exchange request/reply messages.
//!
//! Raw samples and Markdown summaries are written to `bench/results/`. With
//! the `lock-stats` feature the output files get a `_lockstats` suffix and
//! include contention counters for the runtime's global mutex.
//!
//! Always run in release mode:
//!
//! ```text
//! cargo run --release --manifest-path bench/minic/Cargo.toml -- all
//! cargo run --release --manifest-path bench/minic/Cargo.toml --features lock-stats -- all
//! ```

use std::fmt::Write as _;
use std::fs;
use std::path::PathBuf;
use std::thread;
use std::time::Instant;

use mini_c::interpreter::interpret;
use mini_c::ir::ast::CheckedProgram;
use mini_c::parser::program;
use mini_c::semantic::type_check;

const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/fixtures");
const RESULTS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../results");

/// Contention counters of one run (all zero without the `lock-stats` feature).
#[derive(Clone, Copy, Default)]
struct Lock {
    acquisitions: u64,
    contended: u64,
    wait_nanos: u64,
}

#[cfg(feature = "lock-stats")]
fn lock_reset() {
    mini_c::interpreter::lock_stats::reset();
}

#[cfg(not(feature = "lock-stats"))]
fn lock_reset() {}

#[cfg(feature = "lock-stats")]
fn lock_read() -> Lock {
    let s = mini_c::interpreter::lock_stats::snapshot();
    Lock {
        acquisitions: s.acquisitions,
        contended: s.contended,
        wait_nanos: s.wait_nanos,
    }
}

#[cfg(not(feature = "lock-stats"))]
fn lock_read() -> Lock {
    Lock::default()
}

/// One timed execution.
#[derive(Clone, Copy)]
struct Sample {
    seconds: f64,
    lock: Lock,
}

struct Options {
    reps: usize,
    iters: i64,
    fanin_count: i64,
    pingpong_rounds: i64,
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut which = String::from("all");
    let mut opts = Options {
        reps: 5,
        iters: 1_000_000,
        fanin_count: 100_000,
        pingpong_rounds: 20_000,
    };
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        let mut value = |name: &str| -> i64 {
            it.next()
                .and_then(|v| v.parse().ok())
                .unwrap_or_else(|| panic!("{} expects an integer", name))
        };
        match arg.as_str() {
            "--reps" => opts.reps = value("--reps") as usize,
            "--iters" => opts.iters = value("--iters"),
            "--fanin-count" => opts.fanin_count = value("--fanin-count"),
            "--pingpong-rounds" => opts.pingpong_rounds = value("--pingpong-rounds"),
            "scaling" | "fanin" | "pingpong" | "all" => which = arg.clone(),
            other => panic!("unknown argument '{}'", other),
        }
    }

    if cfg!(debug_assertions) {
        eprintln!("warning: debug build; benchmark numbers are only meaningful with --release");
    }
    fs::create_dir_all(RESULTS).expect("create results directory");

    let cores = thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1);
    eprintln!(
        "logical cores: {}, repetitions: {}, lock-stats: {}",
        cores,
        opts.reps,
        cfg!(feature = "lock-stats")
    );

    if which == "scaling" || which == "all" {
        bench_scaling(&opts, cores);
    }
    if which == "fanin" || which == "pingpong" || which == "all" {
        bench_messaging(&opts, &which);
    }
}

// --- CPU-bound scaling ---

fn bench_scaling(opts: &Options, cores: usize) {
    let template = read_fixture("actor_cpu_bound.minic");
    let mut counts = vec![1, 2, 4, 8];
    let mut n = 16;
    while n < cores {
        counts.push(n);
        n *= 2;
    }
    if cores > 8 {
        counts.push(cores);
    }

    // sum of i*i for i in 0..iters, with the interpreter's wrapping arithmetic.
    let per_call = (0..opts.iters).fold(0i64, |acc, i| acc.wrapping_add(i.wrapping_mul(i)));
    let build = |workers: usize, rounds: usize| {
        let expected = per_call.wrapping_mul((workers * rounds) as i64);
        let src = subst(
            &template,
            "int workers = 4;",
            &format!("int workers = {};", workers),
        );
        let src = subst(
            &src,
            "int rounds = 1;",
            &format!("int rounds = {};", rounds),
        );
        let src = subst(
            &src,
            "int iters = 20000;",
            &format!("int iters = {};", opts.iters),
        );
        let src = subst(&src, "print(total);", &check("total", expected));
        compile(&src)
    };

    // Warm-up run (not recorded).
    time_run(&build(1, 1));

    let mut raw = String::from("mode,workers,rounds,iters,rep,seconds");
    raw.push_str(lock_header());
    raw.push('\n');
    let mut table = String::new();
    writeln!(
        table,
        "| N | parallel median (s) | min | max | sequential median (s) | min | max | speedup vs sequential | speedup vs N=1 | efficiency |"
    )
    .unwrap();
    writeln!(table, "|---|---|---|---|---|---|---|---|---|---|").unwrap();

    let mut par_one = 0.0;
    for &n in &counts {
        let par_prog = build(n, 1);
        let seq_prog = build(1, n);
        let mut par = Vec::new();
        let mut seq = Vec::new();
        for rep in 0..opts.reps {
            // Interleave the two modes so slow drifts (thermal, background
            // load) affect both equally.
            let p = time_run(&par_prog);
            let s = time_run(&seq_prog);
            writeln!(
                raw,
                "parallel,{},1,{},{},{:.6}{}",
                n,
                opts.iters,
                rep,
                p.seconds,
                lock_row(&p)
            )
            .unwrap();
            writeln!(
                raw,
                "sequential,1,{},{},{},{:.6}{}",
                n,
                opts.iters,
                rep,
                s.seconds,
                lock_row(&s)
            )
            .unwrap();
            par.push(p.seconds);
            seq.push(s.seconds);
        }
        let (pm, pmin, pmax) = summary(&mut par);
        let (sm, smin, smax) = summary(&mut seq);
        if n == 1 {
            par_one = pm;
        }
        let speedup_seq = sm / pm;
        let speedup_one = n as f64 * par_one / pm;
        writeln!(
            table,
            "| {} | {:.3} | {:.3} | {:.3} | {:.3} | {:.3} | {:.3} | {:.2}x | {:.2}x | {:.0}% |",
            n,
            pm,
            pmin,
            pmax,
            sm,
            smin,
            smax,
            speedup_seq,
            speedup_one,
            100.0 * speedup_seq / n as f64
        )
        .unwrap();
        eprintln!(
            "scaling N={}: parallel {:.3}s, sequential {:.3}s, speedup {:.2}x",
            n, pm, sm, speedup_seq
        );
    }

    let mut md = String::new();
    writeln!(md, "# MiniC CPU-bound scaling\n").unwrap();
    writeln!(
        md,
        "Fixture `tests/fixtures/actor_cpu_bound.minic`, {} loop iterations per call of `work`, {} repetitions per configuration, {} logical cores.\n",
        opts.iters, opts.reps, cores
    )
    .unwrap();
    writeln!(
        md,
        "* parallel: `N` workers, each calling `work` once.\n* sequential: one worker calling `work` `N` times (same total work).\n* speedup vs sequential = sequential median / parallel median.\n* speedup vs N=1 = N x (parallel median at N=1) / (parallel median at N).\n* efficiency = speedup vs sequential / N.\n"
    )
    .unwrap();
    md.push_str(&table);
    write_result("minic_scaling", &raw, &md);
}

// --- Message-heavy workloads ---

fn bench_messaging(opts: &Options, which: &str) {
    let counts = [1usize, 2, 4, 8, 16];
    let mut raw = String::from("workload,group_count,processes,messages,rep,seconds");
    raw.push_str(lock_header());
    raw.push('\n');
    let mut table = String::new();
    write!(
        table,
        "| workload | groups | processes | messages | median (s) | min | max | messages/s |"
    )
    .unwrap();
    if cfg!(feature = "lock-stats") {
        write!(
            table,
            " lock acquisitions | contended | contended % | total lock wait (s) | wait / wall |"
        )
        .unwrap();
    }
    table.push('\n');
    table.push_str("|---|---|---|---|---|---|---|---|");
    if cfg!(feature = "lock-stats") {
        table.push_str("---|---|---|---|---|");
    }
    table.push('\n');

    let mut run_workload =
        |name: &str, groups: usize, processes: usize, messages: i64, prog: CheckedProgram| {
            let mut secs = Vec::new();
            let mut locks = Vec::new();
            for rep in 0..opts.reps {
                let s = time_run(&prog);
                writeln!(
                    raw,
                    "{},{},{},{},{},{:.6}{}",
                    name,
                    groups,
                    processes,
                    messages,
                    rep,
                    s.seconds,
                    lock_row(&s)
                )
                .unwrap();
                secs.push(s.seconds);
                locks.push(s);
            }
            let (med, min, max) = summary(&mut secs);
            write!(
                table,
                "| {} | {} | {} | {} | {:.3} | {:.3} | {:.3} | {:.0} |",
                name,
                groups,
                processes,
                messages,
                med,
                min,
                max,
                messages as f64 / med
            )
            .unwrap();
            if cfg!(feature = "lock-stats") {
                // Report the counters of the run with the median wall time.
                locks.sort_by(|a, b| a.seconds.total_cmp(&b.seconds));
                let m = locks[locks.len() / 2];
                let wait = m.lock.wait_nanos as f64 / 1e9;
                write!(
                    table,
                    " {} | {} | {:.2}% | {:.4} | {:.2}% |",
                    m.lock.acquisitions,
                    m.lock.contended,
                    100.0 * m.lock.contended as f64 / m.lock.acquisitions.max(1) as f64,
                    wait,
                    100.0 * wait / m.seconds
                )
                .unwrap();
            }
            table.push('\n');
            eprintln!(
                "{} groups={}: {:.3}s, {:.0} msg/s",
                name,
                groups,
                med,
                messages as f64 / med
            );
        };

    if which == "fanin" || which == "all" {
        let template = read_fixture("actor_fanin.minic");
        for &p in &counts {
            let expected = p as i64 * opts.fanin_count;
            let src = subst(
                &template,
                "int producers = 4;",
                &format!("int producers = {};", p),
            );
            let src = subst(
                &src,
                "int count = 1000;",
                &format!("int count = {};", opts.fanin_count),
            );
            let src = subst(&src, "print(total);", &check("total", expected));
            // Each producer sends `count` items plus one `finished`.
            let messages = p as i64 * (opts.fanin_count + 1);
            run_workload("fanin", p, p + 1, messages, compile(&src));
        }
    }
    if which == "pingpong" || which == "all" {
        let template = read_fixture("actor_pingpong_pairs.minic");
        for &k in &counts {
            let expected = k as i64 * opts.pingpong_rounds;
            let src = subst(&template, "int pairs = 4;", &format!("int pairs = {};", k));
            let src = subst(
                &src,
                "int rounds = 500;",
                &format!("int rounds = {};", opts.pingpong_rounds),
            );
            let src = subst(
                &src,
                "print(done * rounds);",
                &check("done * rounds", expected),
            );
            // Per pair: `rounds` x (ball + back), then stop and pair_done.
            let messages = k as i64 * (2 * opts.pingpong_rounds + 2);
            run_workload("pingpong", k, 2 * k + 1, messages, compile(&src));
        }
    }

    let mut md = String::new();
    writeln!(md, "# MiniC message-heavy workloads\n").unwrap();
    writeln!(
        md,
        "{} repetitions per configuration. `fanin`: each of `groups` producers sends {} items to `main` (`tests/fixtures/actor_fanin.minic`). `pingpong`: each of `groups` pairs exchanges {} request/reply rounds (`tests/fixtures/actor_pingpong_pairs.minic`). `processes` includes `main`.\n",
        opts.reps, opts.fanin_count, opts.pingpong_rounds
    )
    .unwrap();
    if cfg!(feature = "lock-stats") {
        writeln!(
            md,
            "Lock columns come from the repetition with the median wall time. `total lock wait` sums, over all threads, the time spent blocked acquiring the runtime's global `Mutex<State>`; `wait / wall` divides it by the wall time of the run (it can exceed 100% because several threads wait at once).\n"
        )
        .unwrap();
    }
    md.push_str(&table);
    let name = match which {
        "fanin" => "minic_messaging_fanin",
        "pingpong" => "minic_messaging_pingpong",
        _ => "minic_messaging",
    };
    write_result(name, &raw, &md);
}

// --- Helpers ---

fn read_fixture(name: &str) -> String {
    let path = PathBuf::from(FIXTURES).join(name);
    fs::read_to_string(&path).unwrap_or_else(|e| panic!("cannot read {}: {}", path.display(), e))
}

/// Replace the single occurrence of `from`; panics if the fixture drifted.
fn subst(src: &str, from: &str, to: &str) -> String {
    assert_eq!(
        src.matches(from).count(),
        1,
        "fixture must contain exactly one `{}`",
        from
    );
    src.replace(from, to)
}

/// MiniC statement that fails with a runtime error unless `expr == expected`.
fn check(expr: &str, expected: i64) -> String {
    format!(
        "if {} != {} {{ int[] bad = [0]; int boom = bad[99]; }}",
        expr, expected
    )
}

fn compile(src: &str) -> CheckedProgram {
    let (rest, unchecked) = program(src.trim()).unwrap_or_else(|e| panic!("parse error: {:?}", e));
    assert!(rest.trim().is_empty(), "unparsed input: {}", rest);
    type_check(&unchecked).unwrap_or_else(|e| panic!("type error: {}", e.message))
}

fn time_run(prog: &CheckedProgram) -> Sample {
    lock_reset();
    let start = Instant::now();
    let result = interpret(prog);
    let seconds = start.elapsed().as_secs_f64();
    if let Err(e) = result {
        panic!("benchmark program failed: {}", e.message);
    }
    Sample {
        seconds,
        lock: lock_read(),
    }
}

/// Returns `(median, min, max)`.
fn summary(samples: &mut [f64]) -> (f64, f64, f64) {
    samples.sort_by(|a, b| a.total_cmp(b));
    let n = samples.len();
    let median = if n % 2 == 1 {
        samples[n / 2]
    } else {
        (samples[n / 2 - 1] + samples[n / 2]) / 2.0
    };
    (median, samples[0], samples[n - 1])
}

fn lock_header() -> &'static str {
    if cfg!(feature = "lock-stats") {
        ",lock_acquisitions,lock_contended,lock_wait_ns"
    } else {
        ""
    }
}

fn lock_row(s: &Sample) -> String {
    if cfg!(feature = "lock-stats") {
        format!(
            ",{},{},{}",
            s.lock.acquisitions, s.lock.contended, s.lock.wait_nanos
        )
    } else {
        String::new()
    }
}

fn write_result(name: &str, raw: &str, md: &str) {
    let suffix = if cfg!(feature = "lock-stats") {
        "_lockstats"
    } else {
        ""
    };
    let csv = PathBuf::from(RESULTS).join(format!("{}{}.csv", name, suffix));
    let mdp = PathBuf::from(RESULTS).join(format!("{}{}.md", name, suffix));
    fs::write(&csv, raw).expect("write csv");
    fs::write(&mdp, md).expect("write markdown");
    eprintln!("wrote {} and {}", csv.display(), mdp.display());
    println!("{}", md);
}
