# 6 — The Interpreter

The interpreter is the final stage of the pipeline. It takes the checked AST
produced by the type checker and executes it, producing output and side
effects.

---

## A Worked Example: Evaluating `2 + 3 * 4`

After parsing and type checking, `2 + 3 * 4` becomes this tree:

```
Add
├── Literal(2)
└── Mul
    ├── Literal(3)
    └── Literal(4)
```

The interpreter evaluates this tree by calling `eval_expr` recursively:

```
eval_expr(Add)
  ├── eval_expr(Literal(2))  →  Value::Int(2)
  └── eval_expr(Mul)
        ├── eval_expr(Literal(3))  →  Value::Int(3)
        └── eval_expr(Literal(4))  →  Value::Int(4)
        →  Int(3) * Int(4)  =  Value::Int(12)
  →  Int(2) + Int(12)  =  Value::Int(14)
```

Final result: `Value::Int(14)`.

This "walk the tree and compute a value at each node" approach is called a
**tree-walking interpreter**. It is the simplest kind of interpreter to build
and understand.

---

## Runtime Values: The `Value` Enum

At runtime, every MiniC value is represented by a variant of the `Value`
enum. In Rust, an `enum` can have *variants* that each carry different data —
think of it as a labelled box where the label tells you what type of value is
inside:

```rust
enum Value {
    Int(i64),           // an integer, e.g. Value::Int(42)
    Float(f64),         // a float,   e.g. Value::Float(3.14)
    Bool(bool),         // a boolean, e.g. Value::Bool(true)
    Str(String),        // a string,  e.g. Value::Str("hi".to_string())
    Array(Vec<Value>),  // a list,    e.g. Value::Array(vec![Int(1), Int(2)])
    Void,               // no value (returned by void functions)
    Fn(FnValue),        // a callable function
}
```

When the interpreter evaluates `42`, it returns `Value::Int(42)`. When it
evaluates `[1, 2, 3]`, it returns `Value::Array(vec![Int(1), Int(2), Int(3)])`.

### Functions as values: `FnValue`

Functions are stored in the environment alongside variables. There are two
kinds:

```rust
enum FnValue {
    UserDefined(CheckedFunDecl),  // a MiniC function — stores its AST
    Native(NativeFn),             // a Rust function — stores a function pointer
}
```

A **function pointer** (`NativeFn`) is a Rust variable that holds the address
of a specific function, rather than a data value. When the interpreter calls
`sqrt`, it looks up `"sqrt"` in the environment, gets back a
`Value::Fn(FnValue::Native(sqrt_fn))`, and calls `sqrt_fn` directly.

Both user-defined and native functions go through the same lookup path — the
interpreter does not need to know in advance which kind it is dealing with.

---

## Executing Statements

While expressions produce values, statements perform actions. The statement
executor `exec_stmt` handles each statement form:

| Statement | What happens |
|-----------|-------------|
| `int x = expr` | Evaluates `expr`, stores the result in the environment as `"x"` |
| `x = expr` | Evaluates `expr`, updates the existing binding for `"x"` |
| `{ stmt* }` | Executes each statement in order (with block scoping) |
| `if cond { s1 } else { s2 }` | Evaluates `cond`; executes `s1` or `s2` |
| `while cond { body }` | Repeatedly evaluates `cond` and executes `body` |
| `return expr` | Evaluates `expr` and signals an early return |
| `f(args)` | Evaluates arguments, calls `f`, discards the return value |

### How `return` propagates

Statements do not normally produce values, but `return` must pass its value
back through potentially many nested calls. The executor uses
`Result<Option<Value>, RuntimeError>` as its return type:

- `Ok(None)` — statement completed normally, keep going.
- `Ok(Some(v))` — a `return v` was hit; stop executing this block and pass
  `v` upward.
- `Err(e)` — a runtime error occurred.

Every block and loop checks for `Some(v)` and short-circuits immediately when
it sees one.

---

## Scoping

### Function calls: snapshot and restore

When a function is called, the interpreter needs to give it a clean scope:
parameter names must be bound, and the callee's local variables must not
interfere with the caller's variables.

The mechanism is simple: before the call, take a full clone of the
environment (`snapshot`). Bind the parameters. Run the body. After the call,
replace the environment with the saved clone (`restore`). Everything the
callee added disappears.

This also handles recursion correctly — each recursive call gets its own
parameter bindings because each call takes a fresh snapshot.

### Blocks: names and remove_new

Blocks (`{ … }`) require a different approach. Variables declared *inside* a
block must disappear when the block ends, but assignments to variables
declared *outside* the block must persist.

For example:

```c
int x = 0
{
  int y = 5;
  x = x + y    -- this assignment to outer x must survive the block
}
-- y is no longer visible here, but x is 5
```

The interpreter handles this by recording the set of names that exist *before*
the block (`names()`), running the block, then removing any name that was
*not* in that set (`remove_new`). The assignment to `x` updates the existing
binding and is not removed.

---

## Key Design Decision: Tree-Walking

The interpreter directly recurses over the AST without compiling to bytecode
or machine code first. This is the simplest approach: the code closely mirrors
the language semantics and is easy to follow. The trade-off is performance —
a bytecode VM would run programs faster — but for a teaching language with
small programs, simplicity matters more than speed.

---

## Actor Runtime (`src/interpreter/runtime.rs`)

### Real OS threads and isolated environments

Each process runs on its own OS thread (`main` is `pid 0`; spawned processes
receive `1, 2, ...`) with its own `Environment<Value>` initialized with stdlib
and user-defined functions. Arguments passed to `spawn` and `send` are cloned
(`Value::Clone` deep-copies arrays and strings), ensuring complete memory
isolation.

### Zero busy-waiting via per-process `Condvar`

Processes never spin-wait on their mailboxes:

- Every process owns a dedicated `Arc<Condvar>` alongside its `VecDeque`
  mailbox inside `Runtime`.
- `receive` scans the mailbox from oldest to newest for a message whose tag
  matches any clause (*selective receive*). Unmatched messages remain queued.
- When no matching message is present, the process sets its status to
  `Waiting(tags)` and sleeps in the OS kernel via `cond.wait(guard)`.
- `send` appends the message to the recipient's mailbox and checks whether the
  recipient is `Waiting` on that message's tag. Only then does `send` mark the
  recipient `Running` and wake **that specific process** via `cond.notify_one()`.
  Messages to already-finished processes are silently discarded.

### Control flow: `Flow`

`exec_stmt` returns a `Flow`: `Normal`, `Return(value)` or `Exit`. Every
compound statement stops at the first non-`Normal` flow and propagates it, so
a `return` leaves a function and an `exit;` leaves a looping process from any
depth of nested blocks, `if`s, `while`s and clauses.

A run-once process (`ProcessKind::Once`) is executed by `run_process`, which
binds the arguments and runs the body a single time.

### Implicit sender

`RtMessage` carries `from: Pid`. `Statement::Send` fills it with the sending
process's `ctx.pid`, and `Runtime::receive` returns the whole message. While a
clause body runs, `exec_stmt` binds the hidden name `sender` to
`Value::Pid(from)`; `Expr::Sender` reads it. A nested `receive` saves the outer
binding and restores it when the inner clause ends.

### Looping processes: the hidden loop (`Flow::Exit`)

For a `ProcessKind::Loop`, `run_process` calls `run_loop`: it binds the
arguments, runs the init statements once, then executes the final `Receive`
in a loop **in the same environment**, so assignments to parameters and init
variables persist between messages. Executing `exit;` returns `Flow::Exit`,
which every enclosing statement propagates; `run_loop` then returns and the
process finishes normally. The environment is never reset between messages,
which is what makes the state mutable. The pid, mailbox and `Condvar` stay the
same for the whole life of the process, and the Rust stack does not grow, so a
looping process can handle an unbounded number of messages.

### Quiescence, idle servers, and deadlock detection

When every alive process is blocked in `receive` with no matching message in
its mailbox (`waiting == alive`), no process can make further progress:

- If `main` (`pid 0`) is still waiting, the runtime reports a deadlock
  `RuntimeError` (exit code `1`).
- If `main` has already finished, any remaining blocked processes are idle
  servers and are shut down silently (exit code `0`).
- If any child process terminates with a runtime error, the error is printed to
  `stderr` and `interpret` returns an error once all threads join (exit code `1`).

### Why `std::thread`, and how it performs

The choice of one OS thread per process and a single runtime lock was
measured against the alternatives (a lock per mailbox, `spawned` and Tokio).
The numbers, their interpretation and the decision to keep the current
design are in [10-runtime-benchmarks.md](10-runtime-benchmarks.md).

---

**What to read next →** [07-stdlib.md](07-stdlib.md)
