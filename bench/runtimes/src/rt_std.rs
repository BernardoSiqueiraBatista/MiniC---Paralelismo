//! Two `std::thread` runtimes: one OS thread per actor, blocking mailboxes.
//!
//! # Overview
//!
//! * [`GlobalLockRt`] imitates the design of the MiniC runtime
//!   (`src/interpreter/runtime.rs`): **one** `Mutex` protects a table of every
//!   actor's mailbox, each actor sleeps on its own `Condvar`, and a sender
//!   wakes the receiver with `notify_one` after releasing the mutex.
//! * [`MailboxLockRt`] is the alternative under evaluation: every actor owns
//!   its own `Mutex<VecDeque>` + `Condvar`, so sends to different actors never
//!   touch the same lock.
//!
//! Both give each thread an 8 MiB stack, like the MiniC runtime does.

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};

use crate::workload::{Addr, Behavior, Msg, Runtime};

const STACK_SIZE: usize = 8 * 1024 * 1024;

fn spawn_thread(body: impl FnOnce() + Send + 'static) -> JoinHandle<()> {
    thread::Builder::new()
        .stack_size(STACK_SIZE)
        .spawn(body)
        .expect("failed to spawn actor thread")
}

fn join(handles: &Mutex<Vec<JoinHandle<()>>>) {
    let handles = std::mem::take(&mut *handles.lock().unwrap());
    for h in handles {
        h.join().expect("actor thread panicked");
    }
}

// --- Single global lock (MiniC-like) ---

struct Entry {
    mailbox: VecDeque<Msg<GlobalAddr>>,
    cond: Arc<Condvar>,
    waiting: bool,
    finished: bool,
}

struct GlobalState {
    procs: HashMap<u64, Entry>,
    next_pid: u64,
}

struct Global {
    state: Mutex<GlobalState>,
}

#[derive(Clone)]
pub struct GlobalAddr {
    pid: u64,
    rt: Arc<Global>,
}

impl Addr for GlobalAddr {
    fn send(&self, msg: Msg<Self>) {
        let mut guard = self.rt.state.lock().unwrap();
        let wake = match guard.procs.get_mut(&self.pid) {
            Some(entry) if !entry.finished => {
                entry.mailbox.push_back(msg);
                if entry.waiting {
                    entry.waiting = false;
                    Some(Arc::clone(&entry.cond))
                } else {
                    None
                }
            }
            _ => None,
        };
        // Release the mutex before waking the receiver, as the MiniC runtime does.
        drop(guard);
        if let Some(cond) = wake {
            cond.notify_one();
        }
    }
}

impl GlobalAddr {
    fn receive(&self) -> Msg<GlobalAddr> {
        let mut guard = self.rt.state.lock().unwrap();
        loop {
            let entry = guard.procs.get_mut(&self.pid).expect("actor must exist");
            if let Some(msg) = entry.mailbox.pop_front() {
                entry.waiting = false;
                return msg;
            }
            entry.waiting = true;
            let cond = Arc::clone(&entry.cond);
            guard = cond.wait(guard).unwrap();
        }
    }

    fn finish(&self) {
        // Drop leftover messages outside the lock: they may hold addresses.
        let leftover = {
            let mut guard = self.rt.state.lock().unwrap();
            let entry = guard.procs.get_mut(&self.pid).expect("actor must exist");
            entry.finished = true;
            std::mem::take(&mut entry.mailbox)
        };
        drop(leftover);
    }
}

pub struct GlobalLockRt {
    inner: Arc<Global>,
    handles: Mutex<Vec<JoinHandle<()>>>,
}

impl GlobalLockRt {
    pub fn new() -> Self {
        Self {
            inner: Arc::new(Global {
                state: Mutex::new(GlobalState {
                    procs: HashMap::new(),
                    next_pid: 0,
                }),
            }),
            handles: Mutex::new(Vec::new()),
        }
    }
}

impl Runtime for GlobalLockRt {
    type Addr = GlobalAddr;

    fn name(&self) -> &'static str {
        "std::thread (global lock)"
    }

    fn spawn(&self, mut behavior: Box<dyn Behavior<GlobalAddr>>) -> GlobalAddr {
        let pid = {
            let mut guard = self.inner.state.lock().unwrap();
            let pid = guard.next_pid;
            guard.next_pid += 1;
            guard.procs.insert(
                pid,
                Entry {
                    mailbox: VecDeque::new(),
                    cond: Arc::new(Condvar::new()),
                    waiting: false,
                    finished: false,
                },
            );
            pid
        };
        let addr = GlobalAddr {
            pid,
            rt: Arc::clone(&self.inner),
        };
        let me = addr.clone();
        let handle = spawn_thread(move || {
            while behavior.handle(me.receive(), &me) {}
            me.finish();
        });
        self.handles.lock().unwrap().push(handle);
        addr
    }

    fn join_all(&self) {
        join(&self.handles);
        // Forget finished actors so the table does not grow across runs.
        self.inner.state.lock().unwrap().procs.clear();
    }
}

// --- One lock per mailbox ---

struct Mailbox {
    queue: Mutex<VecDeque<Msg<MailboxAddr>>>,
    cond: Condvar,
}

#[derive(Clone)]
pub struct MailboxAddr(Arc<Mailbox>);

impl Addr for MailboxAddr {
    fn send(&self, msg: Msg<Self>) {
        self.0.queue.lock().unwrap().push_back(msg);
        self.0.cond.notify_one();
    }
}

impl MailboxAddr {
    fn receive(&self) -> Msg<MailboxAddr> {
        let mut queue = self.0.queue.lock().unwrap();
        loop {
            if let Some(msg) = queue.pop_front() {
                return msg;
            }
            queue = self.0.cond.wait(queue).unwrap();
        }
    }
}

pub struct MailboxLockRt {
    handles: Mutex<Vec<JoinHandle<()>>>,
}

impl MailboxLockRt {
    pub fn new() -> Self {
        Self {
            handles: Mutex::new(Vec::new()),
        }
    }
}

impl Runtime for MailboxLockRt {
    type Addr = MailboxAddr;

    fn name(&self) -> &'static str {
        "std::thread (lock per mailbox)"
    }

    fn spawn(&self, mut behavior: Box<dyn Behavior<MailboxAddr>>) -> MailboxAddr {
        let addr = MailboxAddr(Arc::new(Mailbox {
            queue: Mutex::new(VecDeque::new()),
            cond: Condvar::new(),
        }));
        let me = addr.clone();
        let handle = spawn_thread(move || {
            while behavior.handle(me.receive(), &me) {}
            // Drop leftover messages: they may hold addresses (reference cycles).
            let leftover = std::mem::take(&mut *me.0.queue.lock().unwrap());
            drop(leftover);
        });
        self.handles.lock().unwrap().push(handle);
        addr
    }

    fn join_all(&self) {
        join(&self.handles);
    }
}
