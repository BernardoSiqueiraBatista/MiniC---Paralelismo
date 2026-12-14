# 11 — RISC-V as a Target for MiniC (Research Notes)

This document is **research only**: MiniC does not generate RISC-V code, and
nothing described here is implemented. It maps each MiniC construct to the
RISC-V instructions a future back end would emit, relates them to the
three-address code (TAC) defined in `src/ir/tac.rs`, recommends a base ISA
and extensions, and sketches how the actor constructs (`spawn`, `send`,
`receive`) could be supported.

All instruction names and semantics below come from the official RISC-V
specifications listed in [Sources](#sources).

---

## Recommended Target: RV64G

RISC-V is a small *base* integer ISA plus optional *extensions*. The
recommendation for MiniC is **RV64I with the M, A, F, D, Zicsr and Zifencei
extensions**. The specification abbreviates exactly this combination as
**G** ("general-purpose"), so the target is written **RV64G** (or
`rv64imafd_zicsr_zifencei`).

| Piece | What it adds | Why MiniC needs it |
|-------|--------------|--------------------|
| RV64I | 64-bit base: integer arithmetic, loads/stores, branches, jumps, `fence`, `ecall` | Everything in the tables below that is not marked with an extension |
| M | Integer multiply and divide | `*` and `/` on `int` |
| A | Atomic instructions (`lr`/`sc` and `amo*`) | Mailboxes shared between processes running on different harts |
| F + D | Single- and double-precision floating point | MiniC `float` is a 64-bit double (`Value::Float(f64)`) |
| Zicsr | Control and status register access | Required by F and D (floating-point status register) |
| Zifencei | `fence.i` | Part of G; not needed by MiniC-generated code itself |

### Why RV64 and not RV32

| Aspect | RV32 | RV64 |
|--------|------|------|
| MiniC `int` (`Value::Int(i64)`) | Each value needs two registers; `+` becomes `add` / `sltu` / `add` / `add` (carry by hand); `*` and `/` on 64-bit values become library calls | One register, one instruction |
| MiniC `float` (64-bit) | Works with D (`fld` / `fsd`), same as RV64 | Works with D |
| Process identifiers (`u64` in the interpreter) | Two registers | One register |
| Pointers (arrays, messages, mailboxes) | 32-bit, `lw` / `sw` | 64-bit, `ld` / `sd` |
| 64-bit atomics for mailbox pointers | Not available (`lr.d` / `sc.d` and `amo*.d` are RV64 only) | Available |

MiniC's integers are 64-bit, so on RV32 every integer operation would have to
be expanded into multi-word sequences. RV64 keeps the back end a direct,
one-to-one translation of TAC. RV32 would only be justified for a
microcontroller target, which is not a goal of this project.

The compressed extension **C** (16-bit encodings) is common in Linux
toolchains (RV64GC). It changes code size, not what can be expressed, and the
assembler can apply it automatically, so the back end does not need to know
about it.

---

## Registers and Calling Convention

The standard calling convention (RISC-V ELF psABI) gives the integer
registers these roles:

| Register | ABI name | Role | Saved by |
|----------|----------|------|----------|
| `x0` | `zero` | Always zero | — |
| `x1` | `ra` | Return address | Caller |
| `x2` | `sp` | Stack pointer (grows downward, 16-byte aligned) | Callee |
| `x5`–`x7`, `x28`–`x31` | `t0`–`t6` | Temporaries | Caller |
| `x8` | `s0` / `fp` | Saved register / frame pointer | Callee |
| `x9`, `x18`–`x27` | `s1`–`s11` | Saved registers | Callee |
| `x10`–`x17` | `a0`–`a7` | Arguments; `a0` (and `a1`) hold the return value | Caller |

Floating-point arguments and results use `fa0`–`fa7`; `ft0`–`ft11` are
temporaries and `fs0`–`fs11` are callee-saved.

---

## MiniC Construct → RISC-V Instructions

In the tables, "TAC" refers to the `Instruction` and `Operator` variants of
`src/ir/tac.rs`. Operands are assumed to already be in registers; a real back
end also needs register allocation or stack slots for TAC variables and
temporaries, which is outside the scope of these notes.

### Arithmetic and comparison (`int`)

| MiniC | TAC | RISC-V (RV64) | Notes |
|-------|-----|---------------|-------|
| `x = y` | `CopyAssignment(x, y)` | `mv x, y` | Pseudo-instruction for `addi x, y, 0` |
| `x = 42` | `CopyAssignment(x, Constant)` | `li x, 42` | Pseudo-instruction; expands to `addi` or `lui` + `addi` (more for wide constants) |
| `a + b` | `BinaryAssignment(Add, …)` | `add t, a, b` | `addi t, a, imm` when one side is a small constant |
| `a - b` | `BinaryAssignment(Sub, …)` | `sub t, a, b` | There is no `subi`; use `addi` with a negative immediate |
| `-a` | `UnaryAssignment(Neg, …)` | `neg t, a` | Pseudo-instruction for `sub t, zero, a` |
| `a < b` | `BinaryAssignment(LT, …)` | `slt t, a, b` | Result is 0 or 1 |
| `a > b` | `BinaryAssignment(GT, …)` | `slt t, b, a` | Operands swapped (`sgt` pseudo-instruction) |
| `a <= b` | `BinaryAssignment(LTE, …)` | `slt t, b, a` ; `xori t, t, 1` | `not (b < a)` |
| `a >= b` | `BinaryAssignment(GTE, …)` | `slt t, a, b` ; `xori t, t, 1` | `not (a < b)` |
| `a == b` | `BinaryAssignment(EQ, …)` | `xor t, a, b` ; `seqz t, t` | `seqz` is a pseudo-instruction for `sltiu t, t, 1` |
| `a != b` | `BinaryAssignment(NE, …)` | `xor t, a, b` ; `snez t, t` | `snez` is a pseudo-instruction for `sltu t, zero, t` |
| shifts | `BinaryAssignment(SL / SR, …)` | `sll` / `sra` (`slli` / `srai` with a constant) | Used for index scaling, see arrays |
| `!b` | (boolean negation) | `xori t, b, 1` | Booleans are 0 or 1 |

### Multiplication and division (M extension)

| MiniC | TAC | RISC-V | Notes |
|-------|-----|--------|-------|
| `a * b` | `BinaryAssignment(Mul, …)` | `mul t, a, b` | Low 64 bits of the product; matches the interpreter's wrapping multiply |
| `a / b` | `BinaryAssignment(Div, …)` | `beqz b, div_by_zero` ; `div t, a, b` | See below |

RISC-V division **never traps**. The specification defines that the quotient
of a division by zero has all bits set and that signed overflow
(most-negative value divided by −1) returns the dividend. The MiniC
interpreter reports `division by zero` as a runtime error, so the generated
code must test the divisor explicitly (`beqz`) and branch to an error
routine before executing `div`. The overflow case already matches the
interpreter, which uses a wrapping division.

`rem` (remainder) also exists in M; MiniC has no `%` operator today.

### Floating point (F and D extensions)

| MiniC | RISC-V | Notes |
|-------|--------|-------|
| `x + y`, `x - y`, `x * y`, `x / y` on `float` | `fadd.d`, `fsub.d`, `fmul.d`, `fdiv.d` | Operands in `f` registers |
| `x < y`, `x <= y`, `x == y` | `flt.d`, `fle.d`, `feq.d` | Result (0 or 1) goes to an integer register |
| `int` used where `float` is expected | `fcvt.d.l f, x` | Signed 64-bit integer to double (the type checker's Int → Float coercion) |
| load / store a `float` | `fld f, off(base)` / `fsd f, off(base)` | |
| `sqrt(x)` | `fsqrt.d` | |

The TAC `Operator` enum has no separate floating-point operators; the back
end would pick the integer or the `.d` instruction from the `Type` carried by
each TAC `Address`.

### Control flow

| MiniC | TAC | RISC-V | Notes |
|-------|-----|--------|-------|
| label | `Label(L)` | `L:` | Assembler label |
| unconditional jump | `JMP(L)` | `j L` | Pseudo-instruction for `jal zero, L` |
| `if x goto L` | `ConditionalJMP(x, L)` | `bnez x, L` | Pseudo-instruction for `bne x, zero, L` |
| `ifFalse x goto L` | `ConditionalJMPFalse(x, L)` | `beqz x, L` | Pseudo-instruction for `beq x, zero, L` |
| `if a < b goto L` | `ConditionalJMPRelational(LT, a, b, L)` | `blt a, b, L` | |
| `if a >= b goto L` | `ConditionalJMPRelational(GTE, …)` | `bge a, b, L` | |
| `if a > b goto L` | `ConditionalJMPRelational(GT, …)` | `blt b, a, L` | Operands swapped (`bgt` pseudo-instruction) |
| `if a <= b goto L` | `ConditionalJMPRelational(LTE, …)` | `bge b, a, L` | Operands swapped (`ble` pseudo-instruction) |
| `if a == b goto L` | `ConditionalJMPRelational(EQ, …)` | `beq a, b, L` | |
| `if a != b goto L` | `ConditionalJMPRelational(NE, …)` | `bne a, b, L` | |

`if`, `while`, `and` and `or` need no instructions of their own: the TAC
generator (`src/codegen/tac_code_gen.rs`) already lowers them to labels and
the jumps above. RISC-V compares and branches in a single instruction, so
`ConditionalJMPRelational` maps to exactly one branch.

Conditional branches reach ±4 KiB and `jal` reaches ±1 MiB. For farther
targets the assembler (or the back end) inverts the branch around a `j`.

### Memory and arrays

| MiniC | TAC | RISC-V (RV64) | Notes |
|-------|-----|---------------|-------|
| `x = a[i]` | `Load(x, a, i)` | `slli t, i, 3` ; `add t, a, t` ; `ld x, 0(t)` | Elements are 8 bytes, so the index is scaled by 8 |
| `a[i] = y` | `Store(a, i, y)` | `slli t, i, 3` ; `add t, a, t` ; `sd y, 0(t)` | |
| local variable in the stack frame | (variable `Address`) | `ld x, off(sp)` / `sd x, off(sp)` | `off` assigned per variable |
| address of a global or string literal | — | `la t, symbol` | Pseudo-instruction (`auipc` + `addi`) |

`ld` / `sd` move 64-bit doublewords and are the natural choice on RV64 for
`int`, `pid` and pointers. `lw` / `sw` move 32-bit words (`lw` sign-extends
to 64 bits on RV64) and would be the choice on RV32, or on RV64 for 32-bit
fields such as a lock word or a message tag. `lb` / `lbu` / `sb` access bytes
(`bool`, characters of a `str`).

The comment at the end of `src/ir/tac.rs` already shows the scaling step as
TAC (`t2 = i * 8` followed by `Load`); in RISC-V the multiplication by 8
becomes the shift `slli t, i, 3`. The interpreter checks array bounds at
runtime, so generated code would also compare the index with the array
length (`bgeu i, len, out_of_bounds` covers both a negative and a too-large
index with one unsigned comparison).

### Function calls

| MiniC | TAC | RISC-V | Notes |
|-------|-----|--------|-------|
| pass argument *k* | `Param(x)` | `mv a`*k*`, x` | First eight integer arguments in `a0`–`a7`; further ones on the stack |
| `f(args)` | `Call(None, f, n)` | `call f` | Pseudo-instruction; `jal ra, f` for near targets, `auipc` + `jalr` otherwise |
| `y = f(args)` | `Call(Some(y), f, n)` | `call f` ; `mv y, a0` | Return value in `a0` (`fa0` for `float`) |
| `return x` | `Return(Some(x))` | `mv a0, x` ; epilogue ; `ret` | `ret` is a pseudo-instruction for `jalr zero, 0(ra)` |
| `return` | `Return(None)` | epilogue ; `ret` | |
| function entry | `Label(f)` | `f:` ; prologue | |

`jal` stores the address of the next instruction in `ra` and jumps; `jalr`
jumps to an address held in a register, which is how a function returns. A
function that itself makes calls must save `ra` (and any `s` register it
uses) in its stack frame:

```asm
f:
    addi sp, sp, -16      # allocate a 16-byte frame (sp stays 16-byte aligned)
    sd   ra, 8(sp)        # save return address
    sd   s0, 0(sp)        # save a callee-saved register we will use
    ...                   # body; may use `call`
    ld   s0, 0(sp)
    ld   ra, 8(sp)
    addi sp, sp, 16       # release the frame
    ret
```

### Input and output (`ecall`)

`ecall` transfers control to the execution environment (operating system or
simulator). The ISA only defines the instruction; the meaning of the
registers is defined by the environment:

| MiniC | Environment | RISC-V | Notes |
|-------|-------------|--------|-------|
| `print(x)` | Linux | format `x` into a buffer, then `li a7, 64` ; `li a0, 1` ; `la a1, buf` ; `li a2, len` ; `ecall` | `write(fd = 1, buf, len)`; the system-call number goes in `a7`, arguments in `a0`–`a5`, result in `a0` |
| `readInt()` etc. | Linux | `li a7, 63` ; … ; `ecall`, then parse the bytes | `read(fd = 0, buf, len)` |
| end of `main` | Linux | `li a7, 93` ; `li a0, 0` ; `ecall` | `exit(status)` |
| `print(x)` for an `int` | RARS simulator | `li a7, 1` ; `mv a0, x` ; `ecall` | RARS offers ready-made services (1 = print integer, 4 = print string, 10 = exit) |

In practice `print` would be a small runtime routine (number-to-text
conversion plus one `write`), called with the normal calling convention, and
only that routine would contain `ecall`. In TAC, `print(x)` is already an
ordinary `Param` + `Call`, so no new TAC instruction is needed.

### Atomic instructions (A extension)

These are not produced from any MiniC statement directly; they are what the
**runtime** behind `send` / `receive` needs when processes run on different
harts and share a mailbox. The A extension has two parts, named **Zalrsc**
and **Zaamo** in the current specification.

| Instruction | Part | What it does |
|-------------|------|--------------|
| `lr.w` / `lr.d rd, (rs1)` | Zalrsc | Load-reserved: loads a word / doubleword and registers a reservation on that address |
| `sc.w` / `sc.d rd, rs2, (rs1)` | Zalrsc | Store-conditional: stores only if the reservation is still valid; writes 0 to `rd` on success, non-zero on failure |
| `amoswap.w` / `amoswap.d rd, rs2, (rs1)` | Zaamo | Atomically loads the old value into `rd` and stores `rs2` |
| `amoadd`, `amoand`, `amoor`, `amoxor`, `amomin[u]`, `amomax[u]` | Zaamo | Atomic read-modify-write with the named operation |
| `fence` | base ISA | Orders earlier memory accesses before later ones as seen by other harts |

The `.w` forms work on 32-bit words, the `.d` forms (RV64 only) on 64-bit
doublewords. The AMO instructions accept the suffixes `.aq` and `.rl`
(acquire / release) to impose additional ordering, which is what makes them
usable to build locks.

---

## Summary: TAC Coverage

| TAC instruction | RISC-V counterpart | Status in `tac_code_gen.rs` |
|-----------------|--------------------|-----------------------------|
| `Label` | assembler label | Generated |
| `CopyAssignment` | `mv` / `li` | Generated |
| `UnaryAssignment(Neg)` | `neg` | Defined, not generated yet |
| `BinaryAssignment(Add)` | `add` | Generated |
| `BinaryAssignment(Sub, Mul, Div, relational, SL, SR)` | `sub`, `mul`, `div`, `slt` forms, `sll`, `sra` | Defined, not generated yet |
| `JMP` | `j` | Generated |
| `ConditionalJMP` / `ConditionalJMPFalse` | `bnez` / `beqz` | Generated |
| `ConditionalJMPRelational` | `blt`, `bge`, `beq`, `bne` | Generated |
| `Param` + `Call` | `mv a`*k* + `call` | Generated (statement calls) |
| `Load` / `Store` | `slli` + `add` + `ld` / `sd` | Defined, not generated yet |
| `Return` | `mv a0` + `ret` | Defined, not generated yet |
| actor constructs | runtime calls (next section) | No TAC yet |

Every existing TAC instruction has a direct RISC-V counterpart of one to
three instructions, so TAC is a suitable intermediate step toward RISC-V.

---

## Conceptual Sketch: `spawn`, `send` and `receive`

Nothing in this section is implemented. It only records how the actor
constructs *could* be compiled.

### Lowering to runtime calls

The simplest design keeps all concurrency machinery in a runtime library and
compiles each actor construct to an ordinary call. This needs no new TAC
instruction: `Param` and `Call` are enough.

| MiniC | TAC (existing instructions) | RISC-V |
|-------|-----------------------------|--------|
| `spawn worker(a, b)` | `Param worker` ; `Param a` ; `Param b` ; `p = Call rt_spawn, 3` | `la a0, worker` ; `mv a1, a` ; `mv a2, b` ; `call rt_spawn` ; `mv p, a0` |
| `self` | `p = Call rt_self, 0` | `call rt_self` |
| `send p ! tag(x)` | `Param p` ; `Param TAG` ; `Param x` ; `Call rt_send, 3` | `mv a0, p` ; `li a1, TAG` ; `mv a2, x` ; `call rt_send` |
| `receive { t1(…) => …  t2(…) => … }` | `Param tags` ; `Param n` ; `Param buf` ; `k = Call rt_receive, 3`, then relational jumps on `k` to the clause labels | `call rt_receive`, then `beq` / `bne` on `a0` to each clause; the message arguments are read from `buf` with `ld` |

Message tags would become small integer constants assigned at compile time
from the type checker's global message table, so that comparing a tag is a
single `beq`.

`rt_receive` implements the selective receive: it scans the caller's mailbox
for the oldest message whose tag is in `tags`, copies its arguments into
`buf` and returns the index of the matching clause. If there is none, it
blocks the calling process.

### Atomic enqueue

A mailbox is written by many senders and read by one owner. Two classic ways
to make the enqueue safe, both taken from the patterns shown in the A
extension chapter of the specification:

**1. A spinlock built from `amoswap`** — protects an ordinary linked queue.
`a0` holds the address of the mailbox's lock word (0 = free, 1 = held):

```asm
    li            t0, 1
again:
    lw            t1, (a0)           # cheap test first
    bnez          t1, again          # held: retry
    amoswap.w.aq  t1, t0, (a0)       # try to take it: t1 = old value, lock = 1
    bnez          t1, again          # somebody else got it first
    # ... critical section: link the new message at the tail ...
    amoswap.w.rl  zero, zero, (a0)   # release: lock = 0
```

**2. A lock-free push built from `lr` / `sc`** — the mailbox head is a single
pointer, and a sender swings it to the new message with a compare-and-swap.
`a0` = address of the head pointer, `a1` = expected old head, `a2` = new
message (whose `next` field was already set to `a1`):

```asm
cas:
    lr.d  t0, (a0)        # read the head and reserve it
    bne   t0, a1, fail    # head changed since we read it: caller retries
    sc.d  t0, a2, (a0)    # try to publish the new message
    bnez  t0, cas         # reservation lost: try again
    li    a0, 0           # success
    ret
fail:
    li    a0, 1
    ret
```

Senders push in LIFO order; the owning process takes the whole list with one
`amoswap.d` (swapping in an empty list) and reverses it into a private FIFO
queue, which is also where the selective-receive scan happens without any
locking.

### Blocking without busy-waiting

The interpreter's runtime puts a process to sleep on a `Condvar` when its
mailbox has no matching message, and a sender wakes it. Compiled code needs
an equivalent, and it cannot be expressed with unprivileged instructions
alone — it comes from the environment through `ecall`:

- **On Linux**, each process could be an OS thread (created with the `clone`
  system call), and an empty-mailbox `rt_receive` would sleep with the
  `futex` system call; `rt_send` would issue the matching wake-up only when
  the receiver is marked as waiting. This is the same design as the current
  interpreter runtime.
- **With a user-level scheduler**, the runtime would keep its own run queue
  and switch between processes by saving and restoring the callee-saved
  registers (`ra`, `sp`, `s0`–`s11`), in the style of Erlang's scheduler.
  `rt_receive` would then switch to another runnable process instead of
  sleeping.

Quiescence and deadlock detection (`waiting == alive` in
`src/interpreter/runtime.rs`) would remain a runtime concern in both cases,
implemented with atomic counters (`amoadd.d`).

---

## Sources

- RISC-V International, *The RISC-V Instruction Set Manual, Volume I:
  Unprivileged Architecture*, Version 20260120 (Official Release).
  <https://docs.riscv.org/reference/isa/v20260120/unpriv/unpriv-index.html>
  — chapters used: RV32I and RV64I base integer instruction sets; "M"
  extension for integer multiplication and division (division by zero and
  overflow results); "A" extension for atomic instructions (Zalrsc, Zaamo,
  and the compare-and-swap and spinlock examples); "F" and "D" extensions;
  RV32/64G instruction set listings (definition of G).
- RISC-V International, ratified specifications index.
  <https://riscv.org/specifications/ratified/>
- Source repository of the ISA manual.
  <https://github.com/riscv/riscv-isa-manual>
- *RISC-V ELF psABI Document* — procedure calling convention (register
  roles, argument passing, stack alignment).
  <https://github.com/riscv-non-isa/riscv-elf-psabi-doc>
- *RISC-V Assembly Programmer's Manual* — pseudo-instructions (`li`, `la`,
  `mv`, `neg`, `seqz`, `snez`, `j`, `call`, `ret`, `beqz`, `bnez`, `bgt`,
  `ble`). <https://github.com/riscv-non-isa/riscv-asm-manual>
- Linux system-call numbers for RISC-V (`read` = 63, `write` = 64,
  `exit` = 93): Linux kernel, `include/uapi/asm-generic/unistd.h`.
- RARS (RISC-V Assembler and Runtime Simulator), environment calls.
  <https://github.com/TheThirdOne/rars/wiki/Environment-Calls>
