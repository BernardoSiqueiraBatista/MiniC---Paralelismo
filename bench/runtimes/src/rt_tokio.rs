//! Tokio multi-thread runtime: one async task per actor.
//!
//! # Overview
//!
//! Each actor is a task that awaits messages on an unbounded
//! `tokio::sync::mpsc` channel. Tasks are multiplexed over a pool of worker
//! threads (one per logical core by default), so an actor costs a small heap
//! allocation instead of an OS thread and a stack.
//!
//! Handlers are synchronous: a CPU-bound handler occupies its worker thread
//! until it returns, exactly as a tree-walking interpreter would if it ran
//! inside a task.

use std::sync::Mutex;

use tokio::runtime::{Builder, Runtime as TokioRuntime};
use tokio::sync::mpsc::{unbounded_channel, UnboundedSender};
use tokio::task::JoinHandle;

use crate::workload::{Addr, Behavior, Msg, Runtime};

#[derive(Clone)]
pub struct TokioAddr(UnboundedSender<Msg<TokioAddr>>);

impl Addr for TokioAddr {
    fn send(&self, msg: Msg<Self>) {
        // Sending to an actor that already stopped is not an error here.
        let _ = self.0.send(msg);
    }
}

pub struct TokioRt {
    rt: TokioRuntime,
    handles: Mutex<Vec<JoinHandle<()>>>,
}

impl TokioRt {
    pub fn new() -> Self {
        Self {
            rt: Builder::new_multi_thread()
                .build()
                .expect("failed to build tokio runtime"),
            handles: Mutex::new(Vec::new()),
        }
    }
}

impl Runtime for TokioRt {
    type Addr = TokioAddr;

    fn name(&self) -> &'static str {
        "tokio (multi-thread)"
    }

    fn spawn(&self, mut behavior: Box<dyn Behavior<TokioAddr>>) -> TokioAddr {
        let (tx, mut rx) = unbounded_channel();
        let addr = TokioAddr(tx);
        let me = addr.clone();
        let handle = self.rt.spawn(async move {
            while let Some(msg) = rx.recv().await {
                if !behavior.handle(msg, &me) {
                    break;
                }
            }
        });
        self.handles.lock().unwrap().push(handle);
        addr
    }

    fn join_all(&self) {
        let handles = std::mem::take(&mut *self.handles.lock().unwrap());
        self.rt.block_on(async {
            for h in handles {
                h.await.expect("actor task panicked");
            }
        });
    }
}
