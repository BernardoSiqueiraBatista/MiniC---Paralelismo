# 1 — The MiniC Language

This document describes MiniC from a **user** perspective: what you can write,
what the rules are, and what a complete program looks like. No knowledge of
the implementation is needed here.

---

## Types

MiniC has seven types:

| Type | Description | Example values |
|------|-------------|----------------|
| `int` | 64-bit integer | `0`, `42`, `-7` |
| `float` | 64-bit floating-point number | `3.14`, `-0.5`, `1.0` |
| `bool` | Boolean | `true`, `false` |
| `str` | Text string | `"hello"`, `"world"` |
| `pid` | Process identifier (actor address) | `self`, `spawn counter(0)` |
| `void` | No value; used only as a function return type | — |
| `T[]` | Array of elements of type `T` | `[1, 2, 3]`, `[true, false]` |

Arrays can be nested: `int[][]` is a 2D array of integers.

---

## Program Structure

A MiniC program is a list of **function declarations**. There are no top-level
statements. Execution always starts at `main`.

```c
void main() {
  print("hello, world")
}
```

Every function has a return type, a name, a (possibly empty) parameter list,
and a body — which is a single statement (often a block `{ … }`).

```c
int add(int x, int y) {
  return x + y
}
```

---

## Variables

Variables must be **declared and initialised** in one step using a type
annotation:

```c
int x = 42
float pi = 3.14159
bool flag = true
str name = "Alice"
int[] nums = [1, 2, 3]
```

There are no uninitialised variables in MiniC.

---

## Statements

### Variable declaration

```c
int count = 0
```

### Assignment

```c
count = count + 1
```

Array elements can be assigned by index:

```c
nums[0] = 99
matrix[i][j] = 0
```

### Block

A block groups multiple statements between `{` and `}`, separated by `;`:

```c
{
  int x = 1;
  int y = 2;
  print(x + y);
}
```

### If / else

```c
if x > 0 {
  print("positive");
} else {
  print("non-positive");
}
```

The `else` branch is optional. Both branches must be blocks.

### While loop

```c
while i < 10 {
  print(i);
  i = i + 1;
}
```

### Function call (as a statement)

```c
print(result);
```

### Return

```c
return x + 1;
```

Void functions can use `return` with no value, or simply let control reach
the end of the body.

---

## Expressions

### Arithmetic

| Operator | Meaning | Example |
|----------|---------|---------|
| `+` | Addition | `x + 1` |
| `-` | Subtraction / unary minus | `x - y`, `-x` |
| `*` | Multiplication | `x * 2` |
| `/` | Division | `x / 4` |

If one operand is `float` and the other is `int`, the result is `float`.

### Comparison

| Operator | Meaning |
|----------|---------|
| `==` | Equal |
| `!=` | Not equal |
| `<` | Less than |
| `<=` | Less than or equal |
| `>` | Greater than |
| `>=` | Greater than or equal |

Comparison always produces a `bool`.

### Boolean

| Operator | Meaning | Example |
|----------|---------|---------|
| `and` | Logical and (short-circuit) | `x > 0 and x < 10` |
| `or` | Logical or (short-circuit) | `x < 0 or x > 100` |
| `!` | Logical not | `!flag` |

### Operator Precedence

From highest (evaluated first) to lowest (evaluated last):

| Priority | Operators |
|----------|-----------|
| 1 (highest) | function call, array index `[]`, parentheses `()` |
| 2 | unary minus `-`, logical not `!` |
| 3 | `*`, `/` |
| 4 | `+`, `-` |
| 5 | `==`, `!=`, `<`, `<=`, `>`, `>=` |
| 6 | `and` |
| 7 (lowest) | `or` |

Use parentheses to override precedence: `(a + b) * c`.

All binary operators at the same level are **left-associative**:
`1 - 2 - 3` means `(1 - 2) - 3`.

### Array literals and indexing

```c
int[] arr = [10, 20, 30]
int x = arr[0]          -- x is 10
arr[1] = 99
```

---

## Built-in Functions

MiniC provides a small standard library:

| Function | Signature | Description |
|----------|-----------|-------------|
| `print(x)` | `(any) → void` | Print a value to stdout |
| `readInt()` | `() → int` | Read an integer from stdin |
| `readFloat()` | `() → float` | Read a float from stdin |
| `readString()` | `() → str` | Read a line of text from stdin |
| `sqrt(x)` | `(float) → float` | Square root |
| `pow(base, exp)` | `(float, float) → float` | Exponentiation |

---

## Complete Example: Factorial

Here is a complete MiniC program that computes `10!` and prints the result:

```c
int factorial(int n) {
  if n <= 1 { return 1; }
  return n * factorial(n - 1);
}

void main() {
  int result = factorial(10);
  print(result);
}
```

Expected output: `3628800`

Notice:
- `factorial` calls itself recursively — MiniC supports recursion.
- `main` is `void` and takes no parameters — this is required.
- The body of `factorial` is a single `if` statement (no braces needed for a
  single statement).
- `main` uses a block so it can have two statements.

---

## Actor Processes and Message Passing

MiniC supports concurrency via the **actor model**. Programs declare isolated
`process` definitions that share no mutable memory and communicate only by
sending and receiving tagged messages. Every process runs on its own OS thread,
so processes run in parallel.

```c
process counter(int n) {
  inc(int k) => { n = n + k; }
  get()      => { send sender ! value(n); }
  stop()     => { exit; }
}

void main() {
  pid c = spawn counter(0);
  send c ! inc(5);
  send c ! inc(2);
  send c ! get();
  receive {
    value(int v) => { print(v); }     // prints 7
  }
  send c ! stop();
}
```

| Construct | Meaning |
|-----------|---------|
| `process name(params) { ... }` | Declares a process (no return type) |
| `spawn name(args)` | Starts a new process and evaluates to its `pid` |
| `self` | The `pid` of the running process (`main` is pid 0) |
| `send target ! tag(args);` | Asynchronously appends the message `tag(args)` to `target`'s mailbox |
| `receive { tag(params) => { ... } ... }` | Waits for the oldest message whose tag matches a clause and runs that clause |
| `sender` | Inside a clause: the `pid` of the process that sent the message |
| `exit;` | Inside the clauses of a looping process: stops it |

### Sleeping and waking

A process waiting in `receive` for a message that has not arrived **sleeps**
(0% CPU) and is **woken** by the runtime only when a `send` delivers a
message with one of the tags it is waiting for. Messages with other tags stay
in the mailbox, in order, for a later `receive`. The programmer never writes
any of this: it is the runtime's job.

### Two kinds of process: the body decides

The **shape of the body** decides how a process runs. There is no extra
keyword.

**Looping process: the body is a list of clauses.** The language repeats the
`receive` for it, so there is no `while running` and no recursive call:

```c
process counter(int n) {
  inc(int k) => { n = n + k; }
  get()      => { send sender ! value(n); }
  stop()     => { exit; }
}
```

- The process waits for a message matching one of the clauses, runs it, and
  waits again, until a clause runs `exit;`.
- **State is mutable and persists between messages**: assignments to the
  parameters (and to variables declared before the clauses) keep their values.
- Statements written before the first clause run **once**, when the process
  starts: `process p(int n) { int calls = 0; inc() => { calls = calls + 1; } }`.
- `exit;` is only valid inside these clauses. `return` is a type error here:
  the loop is already provided.

**Run-once process: any other body.** The body runs once and the process ends.
This is the form for tasks, such as a worker that computes a result and sends
it back:

```c
process worker(pid parent, int iters) {
  int acc = work(iters);
  send parent ! result(acc);
}
```

A run-once process may still use `receive` (and loops) explicitly.

- A process never calls itself: `counter(n + k);` inside `counter` is a type
  error ("use spawn"). Repetition comes from the looping form.
- An idle process (waiting for a message nobody will send) is shut down
  silently when `main` ends.
- If `main` waits for a message that can never arrive, the program stops with
  a deadlock error.

### Implicit sender: `sender`

Every message carries the `pid` of the process that sent it. Inside the body
of a clause, `sender` evaluates to that `pid`, so a reply needs no `pid from`
argument:

```c
process echo() {
  ping() => { send sender ! pong(); }   // reply to whoever sent ping()
}
```

- `sender` has type `pid` and is a reserved word.
- It is only valid inside a clause body (of a `receive` or of a looping
  process); anywhere else, including a function called from a clause, it is a
  type error.
- In a nested `receive`, `sender` refers to the innermost message; after the
  inner `receive` ends it refers to the outer message again.
- To have the reply go to a third process, pass its `pid` explicitly as a
  message argument: `send c ! get(other);`.

### Reserved words

`process`, `spawn`, `send`, `receive`, `self`, `sender`, `exit` and the type
`pid` are reserved and cannot be used as names.

---

**What to read next →** [02-pipeline.md](02-pipeline.md)
