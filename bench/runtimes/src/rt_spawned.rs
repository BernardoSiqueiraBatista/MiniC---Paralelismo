//! `spawned` (LambdaClass) in `threads` mode: one OS thread per actor.
//!
//! # Overview
//!
//! Uses the manual API of `spawned-concurrency` 0.9 (`Message`, `Actor`,
//! `Handler<M>`), without the `#[protocol]` / `#[actor]` macros: a single
//! actor type [`Shell`] wraps a boxed benchmark behavior and forwards every
//! message to it. Messages are fire-and-forget (`ActorRef::send`); an actor
//! stops itself with `Context::stop`.
//!
//! The crate is built with `default-features = false, features = ["threads"]`,
//! so no async runtime is pulled in for this mode.

use std::sync::Mutex;

use spawned_concurrency::message::Message;
use spawned_concurrency::threads::{
    Actor, ActorRef, ActorStart, Context, Handler, PendingReply, StartOptions,
};

use crate::workload::{Addr, Behavior, Msg, Runtime};

const STACK_SIZE: usize = 8 * 1024 * 1024;

pub struct Shell {
    behavior: Box<dyn Behavior<SpawnedAddr>>,
}

#[derive(Clone)]
pub struct SpawnedAddr(ActorRef<Shell>);

impl Message for Msg<SpawnedAddr> {
    type Result = ();
}

impl Actor for Shell {}

impl Handler<Msg<SpawnedAddr>> for Shell {
    fn handle(&mut self, msg: Msg<SpawnedAddr>, _reply: PendingReply<'_, ()>, ctx: &Context<Self>) {
        let me = SpawnedAddr(ctx.actor_ref());
        if !self.behavior.handle(msg, &me) {
            ctx.stop();
        }
    }
}

impl Addr for SpawnedAddr {
    fn send(&self, msg: Msg<Self>) {
        // Sending to an actor that already stopped is not an error here.
        let _ = self.0.send(msg);
    }
}

pub struct SpawnedRt {
    actors: Mutex<Vec<ActorRef<Shell>>>,
}

impl SpawnedRt {
    pub fn new() -> Self {
        Self {
            actors: Mutex::new(Vec::new()),
        }
    }
}

impl Runtime for SpawnedRt {
    type Addr = SpawnedAddr;

    fn name(&self) -> &'static str {
        "spawned 0.9.2 (threads)"
    }

    fn spawn(&self, behavior: Box<dyn Behavior<SpawnedAddr>>) -> SpawnedAddr {
        let actor = Shell { behavior }
            .with_options(StartOptions::new().stack_size(STACK_SIZE))
            .spawn()
            .expect("failed to spawn spawned actor");
        self.actors.lock().unwrap().push(actor.clone());
        SpawnedAddr(actor)
    }

    fn join_all(&self) {
        let actors = std::mem::take(&mut *self.actors.lock().unwrap());
        for a in actors {
            a.join();
        }
    }
}
