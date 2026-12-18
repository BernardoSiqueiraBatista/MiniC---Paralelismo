//! Process (actor) declaration parser for MiniC.
//!
//! # Overview
//!
//! Exposes one public function:
//!
//! * [`process_decl`] — parses `process name(Type param, …) { … }` into a
//!   [`ProcessDecl`]. The shape of the body decides the [`ProcessKind`]:
//!   - a body that ends with a list of message clauses
//!     (`process counter(int n) { inc(int k) => { … } stop() => { exit; } }`)
//!     is a [`ProcessKind::Loop`]: the language repeats the `receive` over
//!     those clauses, so the programmer writes no `while running` and no
//!     recursive call;
//!   - any other body is an ordinary block, [`ProcessKind::Once`]: it runs
//!     once (or restarts through a tail-recursive self-call).
//!
//! # Design Decisions
//!
//! ## No return type, block-only body
//!
//! A process is not called — it is started with `spawn` and communicates
//! only through messages, so it has no return type. Unlike `fun_decl`, whose
//! body is any statement, a process body must be a block: this keeps the
//! syntax uniform with `receive` clauses and leaves room for per-process
//! scoping in the semantic phase.
//!
//! ## No extra keyword for the hidden loop
//!
//! A looping process body is a list of init statements followed by one or
//! more clauses. The parser stores it as `Block([init..., Receive { clauses }])`,
//! the same shape a hand-written process would have, so the type checker and
//! the interpreter reuse the existing rules for blocks and `receive`. Only
//! the runtime treats the final `Receive` differently: it repeats it, in the
//! same environment, until a clause runs `exit;`.
//!
//! The looping form is tried first. No statement can start like a clause
//! (`tag(Type x) =>`): a call statement needs `;` right after `)`, so
//! `stop() => …` fails as a statement and is then parsed as a clause. A body
//! with no clause at its top level fails the looping form and is parsed as a
//! plain block, exactly as before.

use crate::ir::ast::{ProcessDecl, ProcessKind, Statement, StatementD, UncheckedProcessDecl, UncheckedStmt};
use crate::parser::functions::param_list;
use crate::parser::identifiers::{identifier, keyword};
use crate::parser::statements::{block_statement, receive_clause, statement};
use nom::{
    branch::alt,
    character::complete::{char, multispace0, multispace1},
    combinator::map,
    multi::{many0, many1},
    sequence::preceded,
    IResult,
};

/// Parse a process declaration: `process name ( params ) body`, where body is
/// either `{ statement* clause+ }` (looping process) or a plain block.
pub fn process_decl(input: &str) -> IResult<&str, UncheckedProcessDecl> {
    let (rest, _) = preceded(multispace0, keyword("process"))(input)?;
    let (rest, name) = preceded(multispace1, identifier)(rest)?;
    let (rest, params) = param_list(rest)?;
    let (rest, (kind, body)) = preceded(
        multispace0,
        alt((
            map(loop_body, |b| (ProcessKind::Loop, b)),
            map(block_statement, |b| (ProcessKind::Once, b)),
        )),
    )(rest)?;
    Ok((
        rest,
        ProcessDecl {
            name: name.to_string(),
            kind,
            params,
            body: Box::new(body),
        },
    ))
}

/// Parse `{ statement* clause+ }` into `Block([init..., Receive { clauses }])`.
fn loop_body(input: &str) -> IResult<&str, UncheckedStmt> {
    let (rest, _) = char('{')(input)?;
    let (rest, mut seq) = many0(statement)(rest)?;
    let (rest, clauses) = many1(receive_clause)(rest)?;
    let (rest, _) = preceded(multispace0, char('}'))(rest)?;
    seq.push(StatementD {
        stmt: Statement::Receive { clauses },
        ty: (),
    });
    Ok((
        rest,
        StatementD {
            stmt: Statement::Block { seq },
            ty: (),
        },
    ))
}
