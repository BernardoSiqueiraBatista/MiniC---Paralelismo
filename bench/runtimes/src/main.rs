//! Actor runtime spike: `std::thread` x `spawned` x Tokio.
//!
//! # Overview
//!
//! Runs the same actor workloads (see [`workload`]) on four runtimes:
//!
//! 1. `std::thread` with a single global lock — the design of the MiniC
//!    runtime (`src/interpreter/runtime.rs`).
//! 2. `std::thread` with one lock per mailbox — the alternative design.
//! 3. `spawned` (LambdaClass) in `threads` mode.
//! 4. Tokio multi-thread, one task per actor.
//!
//! This measures the **runtimes**, in plain Rust. It does not run MiniC
//! programs: the tree-walking interpreter costs far more per operation than
//! any of these runtimes, so MiniC-level numbers (see `bench/minic`) would
//! hide the differences this spike is meant to expose.
//!
//! Raw samples and Markdown summaries go to `bench/results/`. Always run in
//! release mode:
//!
//! ```text
//! cargo run --release --manifest-path bench/runtimes/Cargo.toml -- all
//! ```

mod rt_spawned;
mod rt_std;
mod rt_tokio;
mod workload;

use std::fmt::Write as _;
use std::fs;
use std::path::PathBuf;
use std::thread;
use std::time::Instant;

use workload::Runtime;

const RESULTS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../results");

struct Options {
    reps: usize,
    cpu_iters: u64,
    pingpong_rounds: u64,
    fanin_count: u64,
    spawn_counts: Vec<usize>,
    cores: usize,
}

/// Accumulates raw CSV rows and Markdown table rows per workload.
#[derive(Default)]
struct Report {
    spawn_csv: String,
    spawn_md: String,
    pingpong_csv: String,
    pingpong_md: String,
    fanin_csv: String,
    fanin_md: String,
    cpu_csv: String,
    cpu_md: String,
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let cores = thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1);
    let mut which = String::from("all");
    let mut opts = Options {
        reps: 5,
        cpu_iters: 300_000_000,
        pingpong_rounds: 100_000,
        fanin_count: 500_000,
        spawn_counts: vec![100, 1_000, 10_000],
        cores,
    };
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        let mut value = |name: &str| -> u64 {
            it.next()
                .and_then(|v| v.parse().ok())
                .unwrap_or_else(|| panic!("{} expects an integer", name))
        };
        match arg.as_str() {
            "--reps" => opts.reps = value("--reps") as usize,
            "--cpu-iters" => opts.cpu_iters = value("--cpu-iters"),
            "--pingpong-rounds" => opts.pingpong_rounds = value("--pingpong-rounds"),
            "--fanin-count" => opts.fanin_count = value("--fanin-count"),
            "--max-spawn" => {
                let max = value("--max-spawn") as usize;
                opts.spawn_counts.retain(|&k| k <= max);
            }
            "spawn" | "pingpong" | "fanin" | "cpu" | "all" => which = arg.clone(),
            other => panic!("unknown argument '{}'", other),
        }
    }
    if cfg!(debug_assertions) {
        eprintln!("warning: debug build; benchmark numbers are only meaningful with --release");
    }
    fs::create_dir_all(RESULTS).expect("create results directory");
    eprintln!("logical cores: {}, repetitions: {}", cores, opts.reps);

    // One call of the CPU job: gives the expected result and its native cost.
    let start = Instant::now();
    let cpu_expected = workload::cpu_work(opts.cpu_iters);
    eprintln!(
        "one cpu_work({}) call on the driver thread: {:.3}s",
        opts.cpu_iters,
        start.elapsed().as_secs_f64()
    );

    let mut report = Report::default();
    run_all(
        &rt_std::GlobalLockRt::new(),
        &which,
        &opts,
        cpu_expected,
        &mut report,
    );
    run_all(
        &rt_std::MailboxLockRt::new(),
        &which,
        &opts,
        cpu_expected,
        &mut report,
    );
    run_all(
        &rt_spawned::SpawnedRt::new(),
        &which,
        &opts,
        cpu_expected,
        &mut report,
    );
    run_all(
        &rt_tokio::TokioRt::new(),
        &which,
        &opts,
        cpu_expected,
        &mut report,
    );

    let selected = |name: &str| which == name || which == "all";
    if selected("spawn") {
        write_result(
            "runtimes_spawn",
            "runtime,actors,rep,spawn_seconds,total_seconds\n",
            &report.spawn_csv,
            "# Runtime spike: actor creation cost\n\nCreate `actors` idle actors (`spawn`), then send each a stop message and join them all (`total`). OS-thread runtimes use an 8 MiB stack per actor, like the MiniC runtime.\n\n| runtime | actors | spawn median (ms) | min | max | spawn per actor (us) | total median (ms) |\n|---|---|---|---|---|---|---|\n",
            &report.spawn_md,
        );
    }
    if selected("pingpong") {
        write_result(
            "runtimes_pingpong",
            "runtime,pairs,messages,rep,seconds\n",
            &report.pingpong_csv,
            &format!("# Runtime spike: ping-pong throughput\n\n`pairs` independent pairs, {} request/reply rounds each (2 messages per round). Time includes creating and joining the actors.\n\n| runtime | pairs | messages | median (s) | min | max | messages/s |\n|---|---|---|---|---|---|---|\n", opts.pingpong_rounds),
            &report.pingpong_md,
        );
    }
    if selected("fanin") {
        write_result(
            "runtimes_fanin",
            "runtime,producers,messages,rep,seconds\n",
            &report.fanin_csv,
            &format!("# Runtime spike: fan-in throughput\n\n`producers` actors each send {} items to one consumer. Time includes creating and joining the actors.\n\n| runtime | producers | messages | median (s) | min | max | messages/s |\n|---|---|---|---|---|---|---|\n", opts.fanin_count),
            &report.fanin_md,
        );
    }
    if selected("cpu") {
        write_result(
            "runtimes_cpu",
            "runtime,mode,workers,rounds,iters,rep,seconds\n",
            &report.cpu_csv,
            &format!("# Runtime spike: CPU-bound scaling\n\nEach job is `cpu_work({})` (that many dependent multiply-add steps, no memory allocation). parallel: `N` actors, one job each. sequential: one actor running `N` jobs. speedup = sequential median / parallel median; efficiency = speedup / N. {} logical cores.\n\n| runtime | N | parallel median (s) | min | max | sequential median (s) | speedup | efficiency |\n|---|---|---|---|---|---|---|---|\n", opts.cpu_iters, opts.cores),
            &report.cpu_md,
        );
    }
}

fn run_all<R: Runtime>(rt: &R, which: &str, opts: &Options, cpu_expected: u64, out: &mut Report) {
    let name = rt.name();
    let selected = |w: &str| which == w || which == "all";
    eprintln!("== {} ==", name);

    // Warm-up (not recorded): first use of a runtime pays one-off costs.
    workload::pingpong(rt, 1, 1_000);

    if selected("spawn") {
        for &k in &opts.spawn_counts {
            let mut spawn = Vec::new();
            let mut total = Vec::new();
            for rep in 0..opts.reps {
                let (s, t) = workload::spawn_cost(rt, k);
                writeln!(
                    out.spawn_csv,
                    "{},{},{},{:.6},{:.6}",
                    name,
                    k,
                    rep,
                    s.as_secs_f64(),
                    t.as_secs_f64()
                )
                .unwrap();
                spawn.push(s.as_secs_f64());
                total.push(t.as_secs_f64());
            }
            let (sm, smin, smax) = summary(&mut spawn);
            let (tm, _, _) = summary(&mut total);
            writeln!(
                out.spawn_md,
                "| {} | {} | {:.2} | {:.2} | {:.2} | {:.1} | {:.2} |",
                name,
                k,
                sm * 1e3,
                smin * 1e3,
                smax * 1e3,
                sm * 1e6 / k as f64,
                tm * 1e3
            )
            .unwrap();
            eprintln!("spawn k={}: {:.2} ms", k, sm * 1e3);
        }
    }

    let groups = [1usize, 2, 4, 8, 16];
    if selected("pingpong") {
        for &pairs in &groups {
            let messages = pairs as u64 * 2 * opts.pingpong_rounds;
            let mut secs = Vec::new();
            for rep in 0..opts.reps {
                let t = workload::pingpong(rt, pairs, opts.pingpong_rounds).as_secs_f64();
                writeln!(
                    out.pingpong_csv,
                    "{},{},{},{},{:.6}",
                    name, pairs, messages, rep, t
                )
                .unwrap();
                secs.push(t);
            }
            let (m, min, max) = summary(&mut secs);
            writeln!(
                out.pingpong_md,
                "| {} | {} | {} | {:.3} | {:.3} | {:.3} | {:.0} |",
                name,
                pairs,
                messages,
                m,
                min,
                max,
                messages as f64 / m
            )
            .unwrap();
            eprintln!("pingpong pairs={}: {:.0} msg/s", pairs, messages as f64 / m);
        }
    }
    if selected("fanin") {
        for &producers in &groups {
            let messages = producers as u64 * opts.fanin_count;
            let mut secs = Vec::new();
            for rep in 0..opts.reps {
                let t = workload::fanin(rt, producers, opts.fanin_count).as_secs_f64();
                writeln!(
                    out.fanin_csv,
                    "{},{},{},{},{:.6}",
                    name, producers, messages, rep, t
                )
                .unwrap();
                secs.push(t);
            }
            let (m, min, max) = summary(&mut secs);
            writeln!(
                out.fanin_md,
                "| {} | {} | {} | {:.3} | {:.3} | {:.3} | {:.0} |",
                name,
                producers,
                messages,
                m,
                min,
                max,
                messages as f64 / m
            )
            .unwrap();
            eprintln!(
                "fanin producers={}: {:.0} msg/s",
                producers,
                messages as f64 / m
            );
        }
    }
    if selected("cpu") {
        let mut counts = vec![1usize, 2, 4, 8];
        let mut n = 16;
        while n < opts.cores {
            counts.push(n);
            n *= 2;
        }
        if opts.cores > 8 {
            counts.push(opts.cores);
        }
        for &n in &counts {
            let mut par = Vec::new();
            let mut seq = Vec::new();
            for rep in 0..opts.reps {
                // Interleave the two modes so slow drifts affect both equally.
                let p = workload::cpu(rt, n, 1, opts.cpu_iters, cpu_expected).as_secs_f64();
                let s = workload::cpu(rt, 1, n as u64, opts.cpu_iters, cpu_expected).as_secs_f64();
                writeln!(
                    out.cpu_csv,
                    "{},parallel,{},1,{},{},{:.6}",
                    name, n, opts.cpu_iters, rep, p
                )
                .unwrap();
                writeln!(
                    out.cpu_csv,
                    "{},sequential,1,{},{},{},{:.6}",
                    name, n, opts.cpu_iters, rep, s
                )
                .unwrap();
                par.push(p);
                seq.push(s);
            }
            let (pm, pmin, pmax) = summary(&mut par);
            let (sm, _, _) = summary(&mut seq);
            writeln!(
                out.cpu_md,
                "| {} | {} | {:.3} | {:.3} | {:.3} | {:.3} | {:.2}x | {:.0}% |",
                name,
                n,
                pm,
                pmin,
                pmax,
                sm,
                sm / pm,
                100.0 * sm / pm / n as f64
            )
            .unwrap();
            eprintln!(
                "cpu N={}: parallel {:.3}s, sequential {:.3}s, speedup {:.2}x",
                n,
                pm,
                sm,
                sm / pm
            );
        }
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

fn write_result(name: &str, csv_header: &str, csv_rows: &str, md_header: &str, md_rows: &str) {
    let csv = PathBuf::from(RESULTS).join(format!("{}.csv", name));
    let md = PathBuf::from(RESULTS).join(format!("{}.md", name));
    fs::write(&csv, format!("{}{}", csv_header, csv_rows)).expect("write csv");
    fs::write(&md, format!("{}{}", md_header, md_rows)).expect("write markdown");
    eprintln!("wrote {} and {}", csv.display(), md.display());
    println!("{}{}", md_header, md_rows);
}
