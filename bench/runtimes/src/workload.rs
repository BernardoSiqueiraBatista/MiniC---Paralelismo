//! Runtime-independent actor workloads.
//!
//! # Overview
//!
//! Every runtime under comparison implements the small [`Runtime`] trait
//! (spawn an actor, send it a message, wait for all actors). Actors are
//! written once as [`Behavior`] state machines that react to one [`Msg`] at a
//! time, so each workload runs the *same* logic on every runtime and only the
//! scheduling and mailbox machinery differs.
//!
//! Workloads:
//!
//! * [`spawn_cost`] — create `k` idle actors, then stop and join them.
//! * [`pingpong`] — independent pairs exchanging request/reply messages.
//! * [`fanin`] — many producers flooding one consumer.
//! * [`cpu`] — actors doing a fixed amount of CPU work each.
//!
//! Results are reported to the driver thread over a `std::sync::mpsc`
//! channel, which behaves the same regardless of the runtime in use.

use std::sync::mpsc;
use std::time::{Duration, Instant};

/// Messages understood by the benchmark actors. `A` is the runtime's address
/// type, so messages can carry the address of another actor.
pub enum Msg<A> {
    Start,
    Stop,
    Ball { from: A },
    Back,
    Item(u64),
    Finished,
    Work { iters: u64, rounds: u64 },
    Result(u64),
}

/// Address of an actor: the only way to reach it is to send it a message.
pub trait Addr: Clone + Send + 'static {
    fn send(&self, msg: Msg<Self>);
}

/// An actor's logic: handle one message, return `false` to stop.
pub trait Behavior<A: Addr>: Send + 'static {
    fn handle(&mut self, msg: Msg<A>, me: &A) -> bool;
}

/// What a runtime must provide to run the workloads.
pub trait Runtime {
    type Addr: Addr;
    fn name(&self) -> &'static str;
    fn spawn(&self, behavior: Box<dyn Behavior<Self::Addr>>) -> Self::Addr;
    /// Block until every actor spawned so far has stopped.
    fn join_all(&self);
}

/// Fixed amount of CPU work: `iters` steps of a linear congruential
/// generator. Each step depends on the previous one, so the compiler can
/// neither vectorize the loop nor replace it by a closed form.
pub fn cpu_work(iters: u64) -> u64 {
    let mut acc = 0u64;
    let mut i = 0u64;
    while i < iters {
        acc = acc
            .wrapping_mul(6364136223846793005)
            .wrapping_add(std::hint::black_box(i));
        i += 1;
    }
    acc
}

// --- Behaviors ---

struct Idle;

impl<A: Addr> Behavior<A> for Idle {
    fn handle(&mut self, msg: Msg<A>, _me: &A) -> bool {
        !matches!(msg, Msg::Stop)
    }
}

struct Ponger;

impl<A: Addr> Behavior<A> for Ponger {
    fn handle(&mut self, msg: Msg<A>, _me: &A) -> bool {
        match msg {
            Msg::Ball { from } => {
                from.send(Msg::Back);
                true
            }
            _ => false,
        }
    }
}

struct Pinger<A> {
    partner: A,
    rounds_left: u64,
    done: mpsc::Sender<u64>,
}

impl<A: Addr> Behavior<A> for Pinger<A> {
    fn handle(&mut self, msg: Msg<A>, me: &A) -> bool {
        if matches!(msg, Msg::Back) {
            self.rounds_left -= 1;
        }
        if self.rounds_left == 0 {
            self.partner.send(Msg::Stop);
            let _ = self.done.send(1);
            return false;
        }
        self.partner.send(Msg::Ball { from: me.clone() });
        true
    }
}

struct Producer<A> {
    sink: A,
    count: u64,
}

impl<A: Addr> Behavior<A> for Producer<A> {
    fn handle(&mut self, _msg: Msg<A>, _me: &A) -> bool {
        for _ in 0..self.count {
            self.sink.send(Msg::Item(1));
        }
        self.sink.send(Msg::Finished);
        false
    }
}

struct Consumer {
    open: u64,
    total: u64,
    done: mpsc::Sender<u64>,
}

impl<A: Addr> Behavior<A> for Consumer {
    fn handle(&mut self, msg: Msg<A>, _me: &A) -> bool {
        match msg {
            Msg::Item(v) => self.total += v,
            Msg::Finished => self.open -= 1,
            _ => {}
        }
        if self.open == 0 {
            let _ = self.done.send(self.total);
            return false;
        }
        true
    }
}

struct Worker<A> {
    collector: A,
}

impl<A: Addr> Behavior<A> for Worker<A> {
    fn handle(&mut self, msg: Msg<A>, _me: &A) -> bool {
        if let Msg::Work { iters, rounds } = msg {
            let mut sum = 0u64;
            for _ in 0..rounds {
                sum = sum.wrapping_add(cpu_work(iters));
            }
            self.collector.send(Msg::Result(sum));
        }
        false
    }
}

struct Collector {
    pending: u64,
    total: u64,
    done: mpsc::Sender<u64>,
}

impl<A: Addr> Behavior<A> for Collector {
    fn handle(&mut self, msg: Msg<A>, _me: &A) -> bool {
        if let Msg::Result(v) = msg {
            self.total = self.total.wrapping_add(v);
            self.pending -= 1;
        }
        if self.pending == 0 {
            let _ = self.done.send(self.total);
            return false;
        }
        true
    }
}

// --- Workloads ---

/// Create `k` idle actors, then stop and join them.
/// Returns `(time to spawn all, total time including stop and join)`.
pub fn spawn_cost<R: Runtime>(rt: &R, k: usize) -> (Duration, Duration) {
    let start = Instant::now();
    let actors: Vec<R::Addr> = (0..k).map(|_| rt.spawn(Box::new(Idle))).collect();
    let spawned = start.elapsed();
    for a in &actors {
        a.send(Msg::Stop);
    }
    rt.join_all();
    (spawned, start.elapsed())
}

/// `pairs` independent pinger/ponger pairs, `rounds` request/reply exchanges
/// each (`2 * rounds` messages per pair).
pub fn pingpong<R: Runtime>(rt: &R, pairs: usize, rounds: u64) -> Duration {
    let (done, finished) = mpsc::channel();
    let start = Instant::now();
    for _ in 0..pairs {
        let ponger = rt.spawn(Box::new(Ponger));
        let pinger = rt.spawn(Box::new(Pinger {
            partner: ponger,
            rounds_left: rounds,
            done: done.clone(),
        }));
        pinger.send(Msg::Start);
    }
    let completed: u64 = (0..pairs).map(|_| finished.recv().unwrap()).sum();
    rt.join_all();
    let elapsed = start.elapsed();
    assert_eq!(completed, pairs as u64);
    elapsed
}

/// `producers` actors each send `count` items to a single consumer.
pub fn fanin<R: Runtime>(rt: &R, producers: usize, count: u64) -> Duration {
    let (done, finished) = mpsc::channel();
    let start = Instant::now();
    let consumer = rt.spawn(Box::new(Consumer {
        open: producers as u64,
        total: 0,
        done,
    }));
    for _ in 0..producers {
        let producer = rt.spawn(Box::new(Producer {
            sink: consumer.clone(),
            count,
        }));
        producer.send(Msg::Start);
    }
    let total = finished.recv().unwrap();
    rt.join_all();
    let elapsed = start.elapsed();
    assert_eq!(total, producers as u64 * count);
    elapsed
}

/// `workers` actors each run `cpu_work(iters)` `rounds` times and report to
/// a collector. `expected` is the value of one `cpu_work(iters)` call.
pub fn cpu<R: Runtime>(rt: &R, workers: usize, rounds: u64, iters: u64, expected: u64) -> Duration {
    let (done, finished) = mpsc::channel();
    let start = Instant::now();
    let collector = rt.spawn(Box::new(Collector {
        pending: workers as u64,
        total: 0,
        done,
    }));
    for _ in 0..workers {
        let worker = rt.spawn(Box::new(Worker {
            collector: collector.clone(),
        }));
        worker.send(Msg::Work { iters, rounds });
    }
    let total = finished.recv().unwrap();
    rt.join_all();
    let elapsed = start.elapsed();
    assert_eq!(total, expected.wrapping_mul(workers as u64 * rounds));
    elapsed
}
