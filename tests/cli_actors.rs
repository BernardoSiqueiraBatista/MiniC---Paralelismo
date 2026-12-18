//! End-to-end CLI tests for the MiniC binary on actor programs (`--check` and `--run`).

use std::process::Command;

fn run_cli(flag: &str, fixture: &str) -> (i32, String, String) {
    let bin = env!("CARGO_BIN_EXE_mini_c");
    let path = format!("tests/fixtures/{}", fixture);
    let out = Command::new(bin)
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .args([flag, &path])
        .output()
        .expect("failed to execute mini_c binary");
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).to_string(),
        String::from_utf8_lossy(&out.stderr).to_string(),
    )
}

#[test]
fn test_cli_check_actor_counter() {
    let (code, stdout, stderr) = run_cli("--check", "actor_counter.minic");
    assert_eq!(code, 0, "stderr: {}", stderr);
    assert_eq!(stdout.trim(), "'tests/fixtures/actor_counter.minic' is well-typed.");
}

#[test]
fn test_cli_check_bad_message_exits_1() {
    let (code, _stdout, stderr) = run_cli("--check", "actor_bad_message.minic");
    assert_eq!(code, 1);
    assert!(stderr.contains("never received"), "stderr: {}", stderr);
}

#[test]
fn test_cli_run_actor_counter_prints_7() {
    let (code, stdout, stderr) = run_cli("--run", "actor_counter.minic");
    assert_eq!(code, 0, "stderr: {}", stderr);
    assert_eq!(stdout, "7\n");
}

#[test]
fn test_cli_run_actor_pingpong_deterministic_output() {
    let (code, stdout, stderr) = run_cli("--run", "actor_pingpong.minic");
    assert_eq!(code, 0, "stderr: {}", stderr);
    let expected = "pong\n0\nping\n0\npong\n1\nping\n1\npong\n2\nping\n2\n";
    assert_eq!(stdout, expected);
}

#[test]
fn test_cli_run_actor_isolation_and_pid_display() {
    let (code, stdout, stderr) = run_cli("--run", "actor_isolation.minic");
    assert_eq!(code, 0, "stderr: {}", stderr);
    assert_eq!(stdout, "<pid 0>\n<pid 1>\n99\n10\n");
}

#[test]
fn test_cli_run_actor_deadlock_exits_1() {
    let (code, _stdout, stderr) = run_cli("--run", "actor_deadlock.minic");
    assert_eq!(code, 1);
    assert!(stderr.contains("deadlock"), "stderr: {}", stderr);
}

// The three fixtures below print a single line, from `main`, only after every
// worker has reported. The total does not depend on the order in which the
// messages arrive, so the output is the same for every interleaving.

#[test]
fn test_cli_run_actor_cpu_bound_prints_total() {
    // 4 workers, each computing sum(i * i) for i in 0..20000.
    let (code, stdout, stderr) = run_cli("--run", "actor_cpu_bound.minic");
    assert_eq!(code, 0, "stderr: {}", stderr);
    assert_eq!(stdout, "10665866680000\n");
}

#[test]
fn test_cli_run_actor_fanin_prints_total() {
    // 4 producers x 1000 items of value 1.
    let (code, stdout, stderr) = run_cli("--run", "actor_fanin.minic");
    assert_eq!(code, 0, "stderr: {}", stderr);
    assert_eq!(stdout, "4000\n");
}

#[test]
fn test_cli_run_actor_pingpong_pairs_prints_total() {
    // 4 pairs x 500 rounds.
    let (code, stdout, stderr) = run_cli("--run", "actor_pingpong_pairs.minic");
    assert_eq!(code, 0, "stderr: {}", stderr);
    assert_eq!(stdout, "2000\n");
}

#[test]
fn test_cli_run_actor_pingpong_loop_deterministic_output() {
    // Two different processes. The output order is fixed by a causal chain:
    // `pong` prints only after receiving `ping(self, n)`, and `ping` prints
    // only after receiving the reply, before sending the next round. At any
    // moment at most one of them holds a message, so they alternate strictly.
    let (code, stdout, stderr) = run_cli("--run", "actor_pingpong_loop.minic");
    assert_eq!(code, 0, "stderr: {}", stderr);
    let expected = "pong\n0\nping\n0\npong\n1\nping\n1\npong\n2\nping\n2\n";
    assert_eq!(stdout, expected);
}

#[test]
fn test_cli_run_actor_peers_deterministic_output() {
    // Two instances of the same process. There is a single `ball` in the
    // system: a peer prints only while it holds the ball and then passes it
    // on, so `b` and `a` alternate strictly (b:1, a:2, ..., a:6). `main`
    // prints nothing.
    let (code, stdout, stderr) = run_cli("--run", "actor_peers.minic");
    assert_eq!(code, 0, "stderr: {}", stderr);
    let expected = "b\n1\na\n2\nb\n3\na\n4\nb\n5\na\n6\n";
    assert_eq!(stdout, expected);
}

#[test]
fn test_cli_run_actor_counter_server_prints_7() {
    let (code, stdout, stderr) = run_cli("--run", "actor_counter_server.minic");
    assert_eq!(code, 0, "stderr: {}", stderr);
    assert_eq!(stdout, "7\n");
}

#[test]
fn test_cli_run_actor_pingpong_sender_prints_2000() {
    let (code, stdout, stderr) = run_cli("--run", "actor_pingpong_sender.minic");
    assert_eq!(code, 0, "stderr: {}", stderr);
    assert_eq!(stdout, "2000\n");
}

#[test]
fn test_cli_check_exit_outside_server_exits_1() {
    let (code, _stdout, stderr) = run_cli("--check", "actor_server_exit_misplaced.minic");
    assert_eq!(code, 1);
    assert!(stderr.contains("only valid inside the clauses of a looping process"), "stderr: {}", stderr);
}

#[test]
fn test_cli_check_sender_outside_receive_exits_1() {
    let (code, _stdout, stderr) = run_cli("--check", "actor_sender_outside_receive.minic");
    assert_eq!(code, 1);
    assert!(stderr.contains("only valid inside the body of a receive clause"), "stderr: {}", stderr);
}

#[test]
fn test_cli_run_actor_pingpong_simples_alternates() {
    let (code, stdout, stderr) = run_cli("--run", "actor_pingpong_simples.minic");
    assert_eq!(code, 0, "stderr: {}", stderr);
    assert_eq!(stdout, "pong\n1\nping\n1\npong\n2\nping\n2\npong\n3\nping\n3\n");
}
