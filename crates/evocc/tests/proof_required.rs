//! Proof-required compilation (V06). The acceptance tests run the compiled Lean
//! checker. Build it with `lake build evoir-sem` in `lean/`, or name it with
//! `EVOCC_PROOF_CHECKER`. Each failure test shows a failure exit code, an
//! empty standard output, and no `output.s` or `record.json`.
#![cfg(unix)]

use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::time::{Duration, Instant};

mod proof_support;
use proof_support::*;

fn accept(source: &Path, extra: &[&str]) -> (Scratch, String) {
    let directory = new_directory();
    let output = run_proof(&directory, &lean_checker(), extra, source, &[]);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{stderr}");
    assert!(stderr.contains(SCOPE));

    // The proof mode changes no byte of the assembly.
    let ordinary = evocc(&["--emit=asm", "-O0", "-fno-builtin"], source, &[]);
    assert!(ordinary.status.success());
    let published = String::from_utf8(output.stdout.clone()).unwrap();
    let ordinary = String::from_utf8(ordinary.stdout).unwrap();
    assert_eq!(published, ordinary);
    assert_eq!(
        std::fs::read(directory.join("output.s")).unwrap(),
        output.stdout
    );
    assert!(!ordinary.contains("CHECKED") && !ordinary.to_lowercase().contains("verified"));

    let record = std::fs::read_to_string(directory.join("record.json")).unwrap();
    assert_record(
        &record,
        &[
            "source-to-evoir",
            "lowering",
            "allocation",
            "frame-emission",
        ],
    );
    // Without -Oeq-scalar, the rewrite row says that no rewrite ran, and
    // source-to-evoir and lowering read the same EvoIR file.
    assert!(row(&record, "rewrite").contains("no rewrite ran"));
    assert!(!directory.join("inputs/rewrite-000.proof.evp").exists());
    assert!(!record.contains("rewrite_checker"));
    assert_chain(&directory, &record, &[("evoir.evo", "evoir.evo")]);
    for digest in [
        evocc_proof::sha256_hex(&published.into_bytes()),
        evocc_proof::sha256_hex(&std::fs::read(lean_checker()).unwrap()),
        evocc_proof::sha256_hex(&std::fs::read(source).unwrap()),
    ] {
        assert!(record.contains(&digest), "record must name digest {digest}");
    }
    for input in std::fs::read_dir(directory.join("inputs")).unwrap() {
        let digest = evocc_proof::sha256_hex(&std::fs::read(input.unwrap().path()).unwrap());
        assert!(
            record.contains(&digest),
            "record must name input digest {digest}"
        );
    }
    (directory, record)
}

#[test]
fn pilot_entries_are_checked_to_final_assembly_text() {
    let (directory, record) = accept(&fixture("musl-abs.c"), &["--core-entry=abs"]);
    assert_eq!(record.matches("\"result\": \"ACCEPTED\"").count(), 5);
    // Live-range holes remove three identity moves and use w1 instead of w2
    // for zero. Pin the reviewed current outputs after the complete Lean
    // pipeline accepts them. Keep the historical fixtures unchanged: the
    // Lean self-tests still replay their earlier allocation and frame proof.
    for (exported, expected) in [
        (
            "allocation.json",
            "09afd2191c3984f27a2e6e39345b4f6f825fe298c5fc5db83f0ffb039fca4b11",
        ),
        (
            "asm-ast.json",
            "2c4cf48755eb176f32d4138ed7306c394b0ca80cefaa44055cc2fde40bb0eabc",
        ),
        (
            "assembly.s",
            "1ac2ceac191a6ebb8af0fd493865b2ab310f872f035774ce3c289ac7956326fc",
        ),
    ] {
        let actual = std::fs::read_to_string(directory.join("inputs").join(exported)).unwrap();
        let producer = format!(
            "EvoCC {} aarch64-unknown-linux-gnu",
            env!("CARGO_PKG_VERSION")
        );
        assert_eq!(
            actual.matches(&producer).count(),
            usize::from(exported != "allocation.json")
        );
        let normalized = actual.replace(&producer, "EvoCC 0.0.0 aarch64-unknown-linux-gnu");
        assert_eq!(
            evocc_proof::sha256_hex(normalized.as_bytes()),
            expected,
            "{exported}"
        );
    }
    drop(directory);
    accept(&fixture("doom-fixedmul.c"), &["--core-entry=FixedMul"]);
    let proposal = format!(
        "--proof-proposal=loop_join={}",
        fixture("loop-join.cutpoints.json").display()
    );
    let (directory, record) = accept(
        &fixture("control.c"),
        &[
            "--core-entry=loop_join",
            "--core-entry=short_circuit",
            &proposal,
        ],
    );
    assert!(directory.join("inputs/proposal-loop_join.json").is_file());
    assert!(record.contains("entry=loop_join route=loop"));
    assert_eq!(record.matches("\"result\": \"ACCEPTED\"").count(), 10);
    drop(directory);
    let (_, record) = accept(
        &fixture("pressure.c"),
        &["--core-entry=pressure", "--core-entry=wide"],
    );
    assert!(record.contains("entry=pressure route=call"));
    assert!(record.contains("stage=allocation entry=wide functions=2"));
    assert!(record.contains("stage=frame-emission entry=wide functions=2"));
}

/// Run `evo prove` on `source` with the checker of this build. The result is
/// the output of the command and the copy of the assembly.
fn evo_prove(source: &Path) -> (Output, PathBuf) {
    let assembly = new_directory().with_extension("s");
    let output = Command::new(env!("CARGO_BIN_EXE_evo"))
        .arg("prove")
        .arg(source)
        .arg("-o")
        .arg(&assembly)
        .env("EVOCC", env!("CARGO_BIN_EXE_evocc"))
        .env("EVOCC_PROOF_CHECKER", lean_checker())
        .output()
        .unwrap();
    (output, assembly)
}

/// The proposal text without whitespace and without the fuel of each plan.
fn without_fuel(text: &str) -> String {
    let compact = text.split_whitespace().collect::<String>();
    let (mut kept, mut rest) = (String::new(), compact.as_str());
    while let Some(at) = rest.find("\"core-") {
        let name_end = at + 1 + rest[at + 1..].find('"').unwrap();
        let fuel = &rest[name_end + 2..];
        let comma = fuel.find(',').unwrap();
        assert!(fuel[..comma].bytes().all(|byte| byte.is_ascii_digit()));
        kept.push_str(&rest[..name_end + 2]);
        rest = &fuel[comma..];
    }
    kept + rest
}

/// `--core-entry` for each function of the ordinary assembly, as `evo prove`
/// selects the entries.
fn entry_arguments(source: &Path) -> Vec<String> {
    let ordinary = evocc(&["--emit=asm", "-O0", "-fno-builtin"], source, &[]);
    let text = String::from_utf8(ordinary.stdout).unwrap();
    let functions = text.lines().filter_map(|line| line.strip_prefix(".type "));
    let functions = functions.filter_map(|line| line.strip_suffix(", %function"));
    functions
        .map(|name| format!("--core-entry={name}"))
        .collect()
}

/// The proposal that the driver writes for `entry`. The checker is `false`: the
/// driver writes the proposal before the first stage.
fn generated_proposal(source: &Path, entry: &str) -> String {
    let directory = new_directory();
    let entries = entry_arguments(source);
    let entries = entries.iter().map(String::as_str).collect::<Vec<_>>();
    let output = run_proof(
        &directory,
        Path::new("/usr/bin/false"),
        &entries,
        source,
        &[],
    );
    assert_eq!(output.status.code(), Some(REJECTED));
    std::fs::read_to_string(directory.join(format!("inputs/proposal-{entry}.json"))).unwrap()
}

#[test]
fn loops_need_no_hand_written_proposal() {
    let (directory, record) = accept(
        &fixture("control.c"),
        &["--core-entry=loop_join", "--core-entry=short_circuit"],
    );
    assert!(directory.join("inputs/proposal-loop_join.json").is_file());
    assert!(!directory
        .join("inputs/proposal-short_circuit.json")
        .exists());
    assert!(record.contains("entry=loop_join route=loop"));
    assert_eq!(record.matches("\"result\": \"ACCEPTED\"").count(), 10);
    // Two runs write the same proposal.
    let first = generated_proposal(&fixture("control.c"), "loop_join");
    assert_eq!(
        first,
        generated_proposal(&fixture("control.c"), "loop_join")
    );
}

/// One module for each family of the pilot, with the hand-written proposal of
/// each entry. The driver writes the same plans with no proposal.
#[test]
fn generated_proposals_are_the_hand_written_ones() {
    let loop_call = "loop-call.cutpoints.json";
    let nested = "call-loop-nested.cutpoints.json";
    for (module, written) in [
        ("control.c", vec![("loop_join", "loop-join.cutpoints.json")]),
        (
            "call-loop.c",
            vec![
                ("loop_call", loop_call),
                ("call_loop", "call-loop-closure.cutpoints.json"),
            ],
        ),
        (
            "call-loop-control.c",
            vec![
                ("loop_branch", loop_call),
                ("loop_checked", "loop-checked.cutpoints.json"),
                ("loop_forever", "loop-forever.cutpoints.json"),
            ],
        ),
        (
            "call-loop-deep-context.c",
            vec![
                ("loop_calls_loop", nested),
                ("deep_saved", nested),
                ("deep_outer_loop", "call-loop-deep-context.cutpoints.json"),
            ],
        ),
        (
            "source-execution.c",
            vec![("main", "source-execution.cutpoints.json")],
        ),
    ] {
        let entries = entry_arguments(&fixture(module));
        let entries = entries.iter().map(String::as_str).collect::<Vec<_>>();
        let (directory, _) = accept(&fixture(module), &entries);
        for (entry, name) in written {
            let path = directory.join(format!("inputs/proposal-{entry}.json"));
            let generated = std::fs::read_to_string(path).unwrap();
            let written = std::fs::read_to_string(fixture(name)).unwrap();
            assert_eq!(without_fuel(&generated), without_fuel(&written), "{entry}");
        }
    }
}

#[test]
fn a_changed_generated_proposal_is_rejected() {
    let source = fixture("control.c");
    let base = generated_proposal(&source, "loop_join");
    let row = base.lines().find(|line| line.contains("\"b10\"")).unwrap();
    let dropped = format!("{row}\n");
    // Each change is one wrong fact. The file wins over the generated one.
    for (change, from, to) in [
        ("link", "[7,3,\"uint\"]", "[7,2,\"uint\"]"),
        ("label", "\"b1\"", "\"b2\""),
        ("site", "[2,\"b1\"", "[3,\"b1\""),
        ("row", dropped.as_str(), ""),
    ] {
        assert_eq!(base.matches(from).count(), 1, "{change}");
        let changed = base.replace(from, to);
        let file = source_file(&changed);
        let argument = format!("--proof-proposal=loop_join={}", file.display());
        let directory = new_directory();
        let output = run_proof(
            &directory,
            &lean_checker(),
            &[
                "--core-entry=loop_join",
                "--core-entry=short_circuit",
                &argument,
            ],
            &source,
            &[],
        );
        let reason = "stage source-to-evoir for entry `loop_join` rejected";
        assert_refused(&output, &directory, REJECTED, reason);
        let kept = directory.join("inputs/proposal-loop_join.json");
        assert_eq!(std::fs::read_to_string(kept).unwrap(), changed, "{change}");
        std::fs::remove_file(file).unwrap();
    }
}

/// Accept `text` with every function of it as an entry.
fn accept_text(text: &str, entries: &[&str]) -> (Scratch, String) {
    let source = source_file(text);
    let arguments: Vec<String> = entries
        .iter()
        .map(|e| format!("--core-entry={e}"))
        .collect();
    let arguments: Vec<&str> = arguments.iter().map(String::as_str).collect();
    let (directory, record) = accept(&source, &arguments);
    for entry in entries {
        assert!(record.contains(&format!("entry={entry} ")), "{record}");
    }
    std::fs::remove_file(source).unwrap();
    (directory, record)
}

/// The head of the first loop carries `t`, which is declared after the loop,
/// as `uninitialized` data. The row names the parameter (`core-cutpoints-v3`).
#[test]
fn a_loop_may_carry_a_local_that_is_declared_after_it() {
    let (directory, _) = accept_text(
        "int two(int n) {\n    int s = 0;\n    for (int i = 0; i < n; i = i + 1)\n        s = s + i;\n    int t = 1;\n    for (int j = 0; j < n; j = j + 1)\n        t = t + s;\n    return t;\n}\n",
        &["two"],
    );
    let proposal = std::fs::read_to_string(directory.join("inputs/proposal-two.json")).unwrap();
    assert!(proposal.starts_with("[\"core-cutpoints-v3\""), "{proposal}");
    assert_eq!(proposal.matches("\"unset\"").count(), 1, "{proposal}");
}

/// `last` has no value on the way in and has one on the way round. The head
/// has a row for each case.
#[test]
fn a_loop_may_assign_a_local_that_has_no_value_before_it() {
    let (directory, _) = accept_text(
        "int inloop(int n) {\n    int last;\n    int s = 0;\n    for (int i = 0; i < n; i = i + 1) {\n        last = i;\n        s = s + last;\n    }\n    return s;\n}\n",
        &["inloop"],
    );
    let proposal = std::fs::read_to_string(directory.join("inputs/proposal-inloop.json")).unwrap();
    assert_eq!(proposal.matches("\"b1\"").count(), 2, "{proposal}");
    assert_eq!(proposal.matches("\"unset\"").count(), 1, "{proposal}");
    accept_text(
        "int last(int n) {\n    int t;\n    for (int i = 0; i < n; i++)\n        t = i;\n    return n;\n}\n",
        &["last"],
    );
    // The first loop assigns `t`, so the head of the second loop has a row with and without it.
    let (directory, _) = accept_text(
        "int later(int n) {\n    int t;\n    int s = 0;\n    int i = 0;\n    while (i < n) {\n        t = i;\n        s = s + t;\n        i = i + 1;\n    }\n    for (int j = 0; j < n; j = j + 1)\n        s = s + j;\n    return s;\n}\n",
        &["later"],
    );
    let proposal = std::fs::read_to_string(directory.join("inputs/proposal-later.json")).unwrap();
    assert_eq!(proposal.matches("\"b4\"").count(), 2, "{proposal}");
}

/// A read of `x` before its assignment is outside the profile with and
/// without the new rows.
#[test]
fn a_loop_that_reads_an_unset_local_is_still_refused() {
    let source = source_file(
        "int stale(int n) {\n    int x;\n    int s = 0;\n    for (int i = 0; i < n; i++) {\n        s = s + x;\n        x = i;\n    }\n    return s;\n}\n",
    );
    let directory = new_directory();
    let output = run_proof(
        &directory,
        &lean_checker(),
        &["--core-entry=stale"],
        &source,
        &[],
    );
    assert_refused(
        &output,
        &directory,
        UNSUPPORTED,
        "entry `stale` is outside core-v1",
    );
    std::fs::remove_file(source).unwrap();
}

/// Widths of 64 bits: the comparison is an `int`, and EvoIR widens its bit
/// at once, with `zext.bits<64>`.
#[test]
fn a_comparison_widens_to_a_64_bit_type() {
    accept_text("long f(long a, long b) { return a < b; }\n", &["f"]);
    accept_text(
        "unsigned long g(unsigned long a, long b) { return !a && b; }\n",
        &["g"],
    );
}

/// The selection puts the immediate second, so `7u & a` is `and a, #7`.
#[test]
fn a_constant_on_the_left_of_a_commutative_operator_is_selected() {
    accept_text("unsigned f(unsigned a) { return 7u & a; }\n", &["f"]);
    accept_text("int g(int a) { return 7 == a; }\n", &["g"]);
}

/// A conversion to `int` and back to a 64-bit type is a truncation and a sign
/// extension of the low half.
#[test]
fn a_64_bit_value_converts_to_int_and_back() {
    accept_text(
        "long f(long a, long b) { long r = (int)a; return r; }\n",
        &["f"],
    );
}

/// The count of a shift has the type of its own operand, which may be wider
/// than the shifted value.
#[test]
fn the_count_of_a_32_bit_shift_may_be_a_64_bit_value() {
    accept_text(
        "unsigned long f(unsigned long a) { return 7 >> a; }\n",
        &["f"],
    );
}

/// The callee has the plan with an unset parameter. The proposal of its caller holds
/// that plan inside `core-call-cutpoints-v1`.
#[test]
fn a_closure_may_hold_a_plan_with_an_unset_parameter() {
    let (directory, _) = accept_text(
        "static int step(int v)\n{\n    int s = 0;\n    for (int i = 0; i < v; i = i + 1)\n        s = s + 2;\n    int t = 1;\n    for (int j = 0; j < v; j = j + 1)\n        t = t + s;\n    return t;\n}\nint caller(int n)\n{\n    int u = 0;\n    for (int k = 0; k < n; k = k + 1)\n        u = u + step(k);\n    return u;\n}\n",
        &["step", "caller"],
    );
    let proposal = std::fs::read_to_string(directory.join("inputs/proposal-caller.json")).unwrap();
    assert!(
        proposal.starts_with("[\"core-call-cutpoints-v1\""),
        "{proposal}"
    );
    assert!(proposal.contains("[0,[\"core-cutpoints-v3\""), "{proposal}");
}

/// The conditional in the test of another conditional has an `int` arm and an
/// `unsigned` arm. The closure of `f1` checks the loop of `f0` under the branches
/// that its path has decided.
#[test]
fn a_callee_loop_may_decide_a_branch_twice() {
    accept_text(
        "unsigned f0(int p0, unsigned p1)\n{\n    int acc = p0;\n    int cf = 0;\n    while (cf < 7) {\n        acc = acc + ((acc < ((acc < p1) ? acc : p1)) ? acc : p1);\n        if ((p1 > 0))\n            cf++;\n    }\n    return 1;\n}\nunsigned f1(unsigned p0, unsigned p1, int p2)\n{\n    unsigned acc = 0;\n    acc = acc + f0(p0, p1);\n    return 0;\n}\n",
        &["f0", "f1"],
    );
}

/// A move that only renames comes before the move that narrows `p0`.
#[test]
fn a_narrowing_move_may_follow_a_renaming_move() {
    accept_text(
        "long f(long long p0, int p1)\n{\n    int acc = (p1 < p1);\n    int extra = p0;\n    return acc + extra;\n}\n",
        &["f"],
    );
}

/// The comparison is an `int` that the loop adds to a 64-bit counter. The
/// source widens it with a sign extension and EvoIR with a zero extension, in the
/// next state of the loop and in its test.
#[test]
fn a_comparison_may_widen_to_a_64_bit_type_in_a_loop() {
    accept_text(
        "long f(long n)\n{\n    long c = 0;\n    for (long i = 0; i < n; i = i + 1)\n        c = c + (i < 3);\n    return c;\n}\n",
        &["f"],
    );
    accept_text(
        "long g(long n)\n{\n    long i = 0;\n    while ((i < 3) + 0L < n)\n        i = i + 1;\n    return i;\n}\n",
        &["g"],
    );
}

/// The join of the constants 1 and 0 widens to `long`. The compiler replaces the sign extension of the
/// join with a move, and the checker accepts the move.
#[test]
fn a_conditional_of_constants_may_widen() {
    accept_text("long f(int a) { return a ? 1 : 0; }\n", &["f"]);
    accept_text(
        "long g(int a, int b) { long r = (a < b) ? 1 : 0; return r; }\n",
        &["g"],
    );
}

/// The selector swaps the constants of `1 ^ 0` into an immediate.
#[test]
fn a_commutative_operation_of_two_constants_is_selected() {
    accept_text("int f(int a) { return a + (1 ^ 0); }\n", &["f"]);
}

/// The guard of the product reads the shifted operand. The machine masks the
/// count of the shift and EvoIR keeps its width.
#[test]
fn a_signed_product_may_have_a_shifted_operand() {
    accept_text("int f(int a, int b) { return a * (b >> 7); }\n", &["f"]);
    accept_text(
        "long g(long a, long b) { return (a >> 3) * (b >> 7); }\n",
        &["g"],
    );
}

/// The argument of a call is a comparison widened to 64 bits, and the callee holds a loop. The
/// source widens the comparison with a sign extension and EvoIR with a zero extension. The check
/// of the call reads both spellings of the argument as one value.
#[test]
fn a_call_argument_may_be_a_widened_comparison_when_the_callee_loops() {
    accept_text(
        "unsigned long long f0(long long p0, unsigned long long p1)\n{\n    unsigned long acc = p1;\n    int cf = 0;\n    while (cf < (p0 & 15)) {\n        acc = acc + 1;\n        cf++;\n    }\n    return acc;\n}\nunsigned long long f1(long p0, long long p1, unsigned long p2)\n{\n    long long acc = (p2 < p0);\n    return f0(p1, acc);\n}\n",
        &["f0", "f1"],
    );
}

/// A `switch` runs the statements of its body from the label that matches. A `case` falls
/// through to the next label, `break` leaves the `switch`, and `default` is taken when no
/// `case` matches.
#[test]
fn a_switch_falls_through_from_one_case_to_the_next() {
    accept_text(
        "int sw(int x)\n{\n    int y = 0;\n    switch (x) {\n    case 1:\n        y = 10;\n        break;\n    case 2:\n        y = 20;\n    case 3:\n        y = y + 1;\n        break;\n    default:\n        y = 7;\n    }\n    return y;\n}\n",
        &["sw"],
    );
}

/// `default` may stand first, in the middle or last. It is taken when no `case` matches,
/// wherever it stands, and a statement falls through into it and out of it.
#[test]
fn default_may_stand_first_in_the_middle_or_last() {
    accept_text(
        "int d_first(int x)\n{\n    int y = 0;\n    switch (x) {\n    default:\n        y = 5;\n    case 1:\n        y = y + 1;\n        break;\n    case 2:\n        y = y + 2;\n    }\n    return y;\n}\nint d_middle(int x)\n{\n    int y = 0;\n    switch (x) {\n    case 1:\n        y = 1;\n        break;\n    default:\n        y = y + 3;\n    case 2:\n        y = y + 2;\n        break;\n    case 3:\n        y = 9;\n    }\n    return y;\n}\nint d_last(int x)\n{\n    int y = 0;\n    switch (x) {\n    case 1:\n        y = 1;\n    case 2:\n        y = y + 2;\n        break;\n    default:\n        y = 4;\n    }\n    return y;\n}\n",
        &["d_first", "d_middle", "d_last"],
    );
}

/// With no `default` and no matching `case`, control goes past the `switch`. An empty body and
/// statements before the first label run nothing.
#[test]
fn a_switch_may_match_no_case_and_have_no_default() {
    accept_text(
        "int nodefault(int x)\n{\n    int y = 3;\n    switch (x) {\n    case 1:\n        y = 10;\n        break;\n    case 2:\n        y = 20;\n        break;\n    }\n    return y;\n}\nint empty(int x)\n{\n    int y = 1;\n    switch (x) {\n    }\n    return y;\n}\nint dead(int x)\n{\n    int y = 1;\n    switch (x) {\n        y = 2;\n    }\n    return y;\n}\n",
        &["nodefault", "empty", "dead"],
    );
}

/// The lowering joins stacked `case` labels with consecutive constants into one range test
/// (`1 <= x && x <= 3`). The checker builds the same test, also for negative and unsigned
/// constants. Labels that are descending, apart, split by `default` or at the ends of the type are
/// not joined.
#[test]
fn stacked_case_labels_with_consecutive_constants_are_one_range() {
    accept_text(
        "int run3(int x)\n{\n    int r = 0;\n    switch (x) {\n    case 1:\n    case 2:\n    case 3:\n        r = 6;\n        break;\n    case 4:\n    default:\n    case 5:\n        r = 9;\n    }\n    return r;\n}\nint neg(int x)\n{\n    int r = 0;\n    switch (x) {\n    case -2:\n    case -1:\n    case 0:\n        r = 1;\n        break;\n    case 7:\n        r = 2;\n    }\n    return r;\n}\nunsigned wrap(unsigned x)\n{\n    unsigned r = 0;\n    switch (x) {\n    case -2:\n    case -1:\n        r = 1;\n        break;\n    case 0:\n        r = 2;\n    }\n    return r;\n}\nint apart(int x)\n{\n    int r = 0;\n    switch (x) {\n    case 3:\n    case 2:\n    case 1:\n        r = 1;\n        break;\n    case 10:\n    case 12:\n        r = 2;\n        break;\n    case 2147483647:\n    case -2147483647 - 1:\n        r = 3;\n    }\n    return r;\n}\nlong wide(long x)\n{\n    long r = 0;\n    switch (x) {\n    case 4294967295L:\n    case 4294967296L:\n    case 4294967297L:\n        r = 1;\n    }\n    return r;\n}\n",
        &["run3", "neg", "wrap", "apart", "wide"],
    );
}

/// `break` leaves the `switch` from inside an `if`, and the `if` that does not break falls
/// through to the next label.
#[test]
fn break_may_leave_a_switch_from_a_nested_if() {
    accept_text(
        "int nested_break(int x, int z)\n{\n    int y = 0;\n    switch (x) {\n    case 1:\n        if (z > 3) {\n            y = 1;\n            break;\n        }\n        y = 2;\n    case 2:\n        y = y + 5;\n    }\n    return y;\n}\n",
        &["nested_break"],
    );
}

/// `continue` in a `switch` goes to the loop around it, and `break` leaves only the `switch`.
#[test]
fn continue_in_a_switch_goes_to_the_loop() {
    accept_text(
        "int cont(int n)\n{\n    int s = 0;\n    for (int i = 0; i < n; i++) {\n        switch (i & 3) {\n        case 0:\n            continue;\n        case 1:\n            s = s + 1;\n            break;\n        default:\n            s = s + 10;\n        }\n        s = s + 100;\n    }\n    return s;\n}\n",
        &["cont"],
    );
}

/// A loop stands in a case, and control reaches the loop of the second case by the
/// dispatch and by falling through from the first.
#[test]
fn a_loop_may_stand_in_a_case() {
    accept_text(
        "int loop_in_case(int x, int n)\n{\n    int s = 0;\n    switch (x) {\n    case 1:\n        for (int i = 0; i < n; i++)\n            s = s + i;\n    case 2:\n        while (n > 0) {\n            s = s + 2;\n            n = n - 1;\n        }\n        break;\n    default:\n        s = 5;\n    }\n    return s;\n}\n",
        &["loop_in_case"],
    );
}

/// A `switch` stands in the body of a loop.
#[test]
fn a_switch_may_stand_in_a_loop() {
    accept_text(
        "int in_loop(int n)\n{\n    int s = 0;\n    int i = 0;\n    while (i < n) {\n        switch (i % 3) {\n        case 0:\n            s = s + 1;\n            break;\n        case 1:\n            s = s + 2;\n        default:\n            s = s + 3;\n        }\n        i = i + 1;\n    }\n    return s;\n}\n",
        &["in_loop"],
    );
}

/// A `switch` stands in a case of another. `break` leaves the inner one only.
#[test]
fn a_switch_may_stand_in_a_switch() {
    accept_text(
        "int nested(int x, int y)\n{\n    int r = 0;\n    switch (x) {\n    case 1:\n        switch (y) {\n        case 1:\n            r = 11;\n            break;\n        case 2:\n            r = 12;\n        default:\n            r = r + 1;\n        }\n        r = r + 100;\n        break;\n    case 2:\n        r = 2;\n    }\n    return r;\n}\n",
        &["nested"],
    );
}

/// The selector is evaluated once, with its side effect.
#[test]
fn the_selector_of_a_switch_is_evaluated_once() {
    accept_text(
        "int once(int x)\n{\n    int n = 0;\n    switch (n = x + 1) {\n    case 1:\n        n = n + 10;\n        break;\n    case 2:\n        n = n + 20;\n        break;\n    default:\n        n = n + 30;\n    }\n    return n;\n}\nint post(int x)\n{\n    switch (x++) {\n    case 0:\n        x = x + 100;\n        break;\n    case 1:\n        x = x + 200;\n    }\n    return x;\n}\n",
        &["once", "post"],
    );
}

/// A `case` constant converts to the type of the selector: -1 is the largest `unsigned`.
/// A `long` selector has `case` constants above 2^32.
#[test]
fn a_case_constant_converts_to_the_type_of_the_selector() {
    accept_text(
        "unsigned neg(unsigned x)\n{\n    unsigned r = 0;\n    switch (x) {\n    case -1:\n        r = 1;\n        break;\n    case 0:\n        r = 2;\n        break;\n    default:\n        r = 3;\n    }\n    return r;\n}\nlong wide(long x)\n{\n    long r = 0;\n    switch (x) {\n    case 4294967296L:\n        r = 1;\n        break;\n    case -4294967296L:\n        r = 2;\n        break;\n    case 7:\n        r = 3;\n    default:\n        r = r + 4;\n    }\n    return r;\n}\n",
        &["neg", "wide"],
    );
}

/// A call stands in the selector and in the cases, and the callee holds a `switch`.
#[test]
fn a_switch_may_hold_calls_and_stand_in_a_callee() {
    accept_text(
        "int callee(int x)\n{\n    int y = 0;\n    switch (x) {\n    case 1:\n        y = 4;\n    case 2:\n        y = y + 5;\n        break;\n    default:\n        y = 1;\n    }\n    return y;\n}\nint caller(int x)\n{\n    int s = 0;\n    switch (callee(x)) {\n    case 4:\n        s = callee(x + 1);\n        break;\n    case 9:\n        s = 1;\n        break;\n    default:\n        s = callee(x - 1) + 2;\n    }\n    return s;\n}\n",
        &["callee", "caller"],
    );
}

/// The forms of `switch` that the profile does not admit give exit 6: a label in a nested
/// statement (Duff's device), a declaration directly in the body, a body that is no compound
/// statement and a GNU case range are statements outside the profile, and a function whose
/// last statement is a `switch` may fall off its end.
#[test]
fn a_switch_outside_the_profile_is_refused() {
    for (text, reason) in [
        (
            "int f(int x)\n{\n    int y = 0;\n    switch (x) {\n    case 0:\n        if (x) {\n    case 1:\n            y = 1;\n        }\n    }\n    return y;\n}\n",
            "Statement",
        ),
        (
            "int f(int x)\n{\n    int y = 0;\n    switch (x) {\n        int z = 1;\n    case 0:\n        y = 1;\n    }\n    return y;\n}\n",
            "Statement",
        ),
        (
            "int f(int x)\n{\n    int y = 0;\n    switch (x)\n    case 1:\n        y = 1;\n    return y;\n}\n",
            "Statement",
        ),
        (
            "int f(int x)\n{\n    int y = 0;\n    switch (x) {\n    case 1 ... 3:\n        y = 1;\n    }\n    return y;\n}\n",
            "Statement",
        ),
        (
            "int f(int x)\n{\n    switch (x) {\n    case 1:\n        return 1;\n    default:\n        return 2;\n    }\n}\n",
            "Fallthrough",
        ),
    ] {
        let source = source_file(text);
        let directory = new_directory();
        let output = run_proof(&directory, &lean_checker(), &["--core-entry=f"], &source, &[]);
        let message = format!("entry `f` is outside core-v1: {reason}");
        assert_refused(&output, &directory, UNSUPPORTED, &message);
        std::fs::remove_file(source).unwrap();
    }
}

/// A narrow integer type is a type of its own, and a local may have any of the six. Plain
/// `char` is unsigned on the target. The initializer converts to the type of the local.
#[test]
fn each_narrow_type_may_be_a_local() {
    accept_text(
        "int l_char(int x) { char v = x; return v; }\nint l_schar(int x) { signed char v = x; return v; }\nint l_uchar(int x) { unsigned char v = x; return v; }\nint l_short(int x) { short v = x; return v; }\nint l_ushort(int x) { unsigned short v = x; return v; }\nint l_bool(int x) { _Bool v = x; return v; }\nint l_const(int x) { const unsigned char k = 200; const short m = -3; return k + m + x; }\nint l_late(int x) { signed char v; v = x; return v; }\n",
        &["l_char", "l_schar", "l_uchar", "l_short", "l_ushort", "l_bool", "l_const", "l_late"],
    );
}

/// A cast to a narrow type converts the value, from each of the twelve types. A cast to
/// a signed type wraps modulo 2^N, as GCC defines it.
#[test]
fn each_narrow_type_may_be_a_cast_target() {
    accept_text(
        "int c_char(int x) { return (char)x; }\nint c_schar(int x) { return (signed char)x; }\nint c_uchar(int x) { return (unsigned char)x; }\nint c_short(int x) { return (short)x; }\nint c_ushort(int x) { return (unsigned short)x; }\nint c_bool(int x) { return (_Bool)x; }\nlong c_wide(long x) { return (unsigned char)x + (short)(x >> 3) + (signed char)(x >> 9) + (unsigned short)(x >> 20); }\nint c_unsigned(unsigned x) { return (signed char)x + (unsigned char)x + (short)x; }\nint c_narrow(int x) { return (short)(unsigned char)x + (unsigned char)(signed char)x + (char)(short)x + (signed char)(_Bool)x; }\n",
        &["c_char", "c_schar", "c_uchar", "c_short", "c_ushort", "c_bool", "c_wide", "c_unsigned", "c_narrow"],
    );
}

/// A conversion to `_Bool` is `value != 0` (C11 6.3.1.2), not a truncation: 256 is 1, and the
/// bits above bit 31 of a `long` count.
#[test]
fn a_conversion_to_bool_tests_against_zero() {
    accept_text(
        "int b_const(void) { return (_Bool)256; }\nint b_local(void) { _Bool b = 256; return b; }\nint b_int(int x) { _Bool b = x & 256; return b; }\nint b_long(long x) { return (_Bool)x; }\nunsigned b_mul(unsigned x) { return (_Bool)(x * 256u); }\nint b_neg(int x) { _Bool b = -x; return b + (_Bool)(unsigned char)x; }\n",
        &["b_const", "b_local", "b_int", "b_long", "b_mul", "b_neg"],
    );
}

/// A loop carries a narrow local, and the local wraps in its type.
#[test]
fn a_narrow_local_may_be_carried_by_a_loop() {
    accept_text(
        "int sum8(int n) { unsigned char c = 0; for (int i = 0; i < n; i++) c += 100; return c; }\nint sgn8(int n) { signed char c = 0; int i = 0; while (i < n) { c = c + 100; i++; } return c; }\nint tog(int n) { _Bool b = 0; for (int i = 0; i < n; i++) b = !b; return b; }\nint tri16(int n) { short s = 1; for (int i = 0; i < n; i++) s = s * 3; return s; }\nint wrap16(int n) { unsigned short u = 65535; do { u++; n--; } while (n > 0); return u; }\nint chars(int n) { char c = 250; int k = 0; while (k < n) { c = c + 3; k++; } return c; }\nint two(int n) { unsigned char a = 1; signed char b = -1; for (int i = 0; i < n; i++) { a = a * 2 + b; b = b - a; } return a + b; }\n",
        &["sum8", "sgn8", "tog", "tri16", "wrap16", "chars", "two"],
    );
}

/// The nine compound assignments of a narrow local compute in `int` and convert back. The tenth,
/// `<<=`, promotes to a signed left shift, which is outside the profile.
#[test]
fn a_compound_assignment_converts_back_to_the_narrow_type() {
    accept_text(
        "int k_uchar(int x) { unsigned char u = x; u += 200; u -= 3; u *= 5; u /= 3; u %= 100; u &= 243; u |= 4; u ^= 33; u >>= 1; return u; }\nint k_schar(int x) { signed char s = x; s += 100; s -= 3; s *= 5; s /= 3; s %= 100; s &= 123; s |= 4; s ^= 33; s >>= 1; return s; }\nint k_short(int x) { short s = x; s += 30000; s -= 3; s *= 5; s /= 3; s %= 1000; s &= 4095; s |= 4; s ^= 33; s >>= 1; return s; }\nint k_ushort(int x) { unsigned short u = x; u += 60000; u -= 3; u *= 5; u /= 3; u %= 1000; u &= 4095; u |= 4; u ^= 33; u >>= 1; return u; }\nint k_char(int x) { char c = x; c += 100; c -= 3; c *= 5; c /= 3; c %= 100; c &= 123; c |= 4; c ^= 33; c >>= 1; return c; }\nint k_bool(int x) { _Bool b = x; b += 1; b -= 1; b *= 3; b /= 1; b %= 2; b &= 1; b |= x; b ^= 1; b >>= 1; return b; }\nint k_value(int x) { unsigned char u = x; int r = (u += 250); return r + u; }\n",
        &["k_uchar", "k_schar", "k_short", "k_ushort", "k_char", "k_bool", "k_value"],
    );
}

/// `++` and `--` convert back to the narrow type, so `255 + 1` is 0 in `unsigned char` and
/// `-128 - 1` is 127 in `signed char`. The value of a post-increment is the old value.
#[test]
fn an_increment_wraps_in_a_narrow_type() {
    accept_text(
        "int inc(int x) { unsigned char u = 255; u++; return u + x; }\nint dec(int x) { signed char s = -128; s--; return s + x; }\nint pre(int x) { unsigned short u = 65535; int r = ++u; return r + x; }\nint post(int x) { signed char s = 127; int r = s++; return r + s + x; }\nint pdec(int x) { unsigned char u = 0; int r = u--; r += --u; return r + u + x; }\nint bool_inc(int x) { _Bool b = 1; b++; _Bool c = 0; c--; return b + c + x; }\n",
        &["inc", "dec", "pre", "post", "pdec", "bool_inc"],
    );
}

/// A narrow value or a `_Bool` is a condition (`value != 0`) of `if`, `while`, `do`, `for`,
/// `?:`, `!`, `&&` and `||`.
#[test]
fn a_bool_may_be_a_condition() {
    accept_text(
        "int b_if(int x) { _Bool b = x > 3; if (b) return 1; return 2; }\nint b_while(int x) { _Bool b = x > 0; int n = 0; while (b) { n++; b = n < 5; } return n; }\nint b_ops(int x) { _Bool b = x; return !b + (b && x > 2) + (b || x < -2) + (b ? 10 : 20); }\nint b_do(int x) { unsigned char c = x; int n = 0; do { n++; c >>= 1; } while (c); return n; }\nint b_for(int x) { signed char c = x; int n = 0; for (; c; c--) n++; return n; }\nint b_ne(int x) { unsigned short s = x; return s != 0 ? s : -1; }\n",
        &["b_if", "b_while", "b_ops", "b_do", "b_for", "b_ne"],
    );
}

/// The operand of a unary or binary operator has its integer promotion (C11 6.3.1.1p2, 6.5.3.3,
/// 6.3.1.8), so the result has type `int` or wider. The count of a shift keeps its type.
#[test]
fn narrow_operands_are_promoted_to_int() {
    accept_text(
        "int ops(int x, int y)\n{\n    signed char a = x;\n    unsigned char b = y;\n    short s = x;\n    unsigned short t = y;\n    int r = -a + ~b + +s + !t;\n    r += a * b + a / (b | 1) + s % 7 + (a & b) + (s | t) + (a ^ t);\n    r += (a < b) + (s >= t) + (a == s) + (b != t) + (a > s) + (b <= t);\n    unsigned char c = y & 7;\n    r += (x >> c) + (a >> 2) + (t >> (b & 7)) + (1 >> (b & 1)) + (int)(1u << c);\n    return r;\n}\nlong mixed(long x) { unsigned char c = x; signed char s = x; return c + s + (long)(short)x; }\nunsigned long widen(unsigned x) { short s = x; return s; }\nunsigned to_unsigned(int x) { signed char s = x; return s; }\nint pick(int x) { char c = x; short s = x; return x ? c : s; }\nint comma(int x) { unsigned char c = x; return (c, c + 1); }\nunsigned long ul(unsigned long x) { unsigned short u = x; _Bool b = x; return u + b + (unsigned char)(x >> 8); }\n",
        &["ops", "mixed", "widen", "to_unsigned", "pick", "comma", "ul"],
    );
}

/// The selector of a `switch` has its integer promotion, and a `case` constant converts to the
/// promoted type. A negative constant never matches an unsigned selector, and a constant
/// above the range of the type never matches.
#[test]
fn a_switch_may_select_on_a_char_and_on_a_short() {
    accept_text(
        "int sw_char(int x) { char c = x; int y = 0; switch (c) { case 97: y = 1; break; case 200: y = 2; break; case -1: y = 3; break; case 'z': y = 4; break; default: y = 5; } return y; }\nint sw_schar(int x) { signed char c = x; int y = 0; switch (c) { case -128: y = 1; break; case -1: y = 2; break; case 127: y = 3; break; case 255: y = 4; break; default: y = 5; } return y; }\nint sw_short(int x) { short s = x; int y = 0; switch (s) { case -32768: y = 1; break; case -1: y = 2; break; case 300: y = 3; break; case 32767: y = 4; break; case 65535: y = 6; break; default: y = 5; } return y; }\nint sw_ushort(int x) { unsigned short s = x; int y = 0; switch (s) { case 0: y = 1; break; case 65535: y = 2; break; case -1: y = 3; break; default: y = 5; } return y; }\nint sw_bool(int x) { _Bool b = x; int y = 0; switch (b) { case 0: y = 10; break; case 1: y = 20; break; case 2: y = 30; } return y; }\nint sw_range(int x) { signed char c = x; int y = 0; switch (c) { case -2: case -1: case 0: y = 1; break; case 100: case 101: y = 2; } return y; }\nint sw_loop(int n) { unsigned char c = 0; int s = 0; for (int i = 0; i < n; i++) { switch (c) { case 0: s += 1; break; case 250: s += 10; default: s += 100; } c += 125; } return s; }\n",
        &["sw_char", "sw_schar", "sw_short", "sw_ushort", "sw_bool", "sw_range", "sw_loop"],
    );
}

/// The call converts a narrow value to the type of the parameter: with sign extension for a
/// signed type, with zero extension for an unsigned type. The callee may hold a loop.
#[test]
fn a_narrow_value_may_be_passed_to_a_wider_parameter_of_a_callee_with_a_loop() {
    accept_text(
        "static int spin(int n) { int s = 0; for (int i = 0; i < n; i++) s += i; return s; }\nstatic long lspin(long n) { long s = 0; for (long i = 0; i < n; i++) s += i; return s; }\nint call_u8(int x) { unsigned char c = x; return spin(c); }\nint call_s8(int x) { signed char c = x; return spin(c & 15) + lspin(c); }\nlong call_s16(int x) { short c = x; return lspin(c) + spin(x & 7); }\nint call_bool(int x) { _Bool b = x; return spin(b + 3); }\nint call_loop(int n) { unsigned char c = 0; int s = 0; for (int i = 0; i < n; i++) { s += spin(c & 7); c += 3; } return s; }\n",
        &["spin", "lspin", "call_u8", "call_s8", "call_s16", "call_bool", "call_loop"],
    );
}

/// A character constant has type `int` (C11 6.4.4.4p10). Plain `char` is unsigned, so `'\377'` is 255.
#[test]
fn a_character_constant_is_an_int() {
    accept_text(
        "int ch_eq(int x) { return x == 'a'; }\nint ch_oct(int x) { return x == '\\377'; }\nint ch_nl(int x) { return x + '\\n'; }\nint ch_local(int x) { char c = 'z'; return c - 'a' + x; }\nint ch_switch(int x) { int y = 0; switch (x) { case 'a': y = 1; break; case '\\0': y = 2; break; case '~': y = 3; } return y; }\n",
        &["ch_eq", "ch_oct", "ch_nl", "ch_local", "ch_switch"],
    );
}

/// A `case` constant converts to the promoted type of the selector (C11 6.8.4.2p5), so its own
/// type may be below `int`. The exporter writes it as an `int` with the same value.
#[test]
fn a_case_constant_may_have_a_narrow_type() {
    accept_text(
        "int k_bool(int x) { _Bool b = x; int y = 0; switch (b) { case (_Bool)(0): y = 1; break; case (_Bool)(1): y = 2; } return y; }\nint k_char(int x) { signed char c = x; int y = 0; switch (c) { case (signed char)(-1): y = 1; break; case (char)(200): y = 2; break; default: y = 3; } return y; }\nint k_short(unsigned x) { int y = 0; switch (x) { case (short)(-1): y = 1; break; case (unsigned short)(7): y = 2; } return y; }\n",
        &["k_bool", "k_char", "k_short"],
    );
}

/// The result of `&&` and `||` is an `int` of 0 or 1. It converts to a narrow type, and a `_Bool`
/// made from it takes part in unsigned arithmetic.
#[test]
fn a_logical_result_may_be_converted_to_a_narrow_type() {
    accept_text(
        "int l_schar(int a, int b) { signed char n = (a && b); return n; }\nint l_short(int a, int b) { short n = (a || b); return n + 1; }\nunsigned l_bool(unsigned p) { _Bool n = (p & 127); _Bool m = (p & 1) && n; return p + m; }\nint l_assign(int a, int b) { signed char n = b; n = (a && b); return n; }\n",
        &["l_schar", "l_short", "l_bool", "l_assign"],
    );
}

/// A `_Bool` that a loop carries beside a `short` is a raw register. `tbnz` tests its bit 0.
#[test]
fn a_bool_may_be_carried_beside_a_short_in_a_loop() {
    accept_text(
        "int bs_and(int p) { _Bool n = p & 3; short c = 0; while (c < 7 && n) { c++; } return n; }\nunsigned bs_or(unsigned p) { _Bool n = p & 3; short c = 0; unsigned acc = p; while (c < (p & 7) && n) { n = ((acc & 1) || n); acc = acc + n; c++; } return acc; }\n",
        &["bs_and", "bs_or"],
    );
}

/// `!` of an unsigned short that a signed char made: the source tests the promoted value at 32 bits,
/// and EvoIR tests the 16-bit sign extension, which the compare lifts again to the byte. The
/// conditional of `s4` carries a signed char across a block edge.
#[test]
fn the_not_of_a_sign_extended_narrow_value_is_checked() {
    accept_text(
        "int s1(unsigned p) { signed char a = p; unsigned short n = a; return !n; }\nint s2(unsigned p) { signed char a = p; short n = a; return !n; }\nint s3(unsigned p) { unsigned char a = p; unsigned short n = a; return !n; }\nint s4(unsigned p, unsigned q) { signed char a = (p < p); unsigned short n = ((unsigned short)((a < q) ? a : q)); return n; }\n",
        &["s1", "s2", "s3", "s4"],
    );
}

/// A `_Bool` is a word of 0 or 1. The compare that makes it is the branch of `if`, and `&&` tests
/// the words against zero.
#[test]
fn a_bool_word_is_a_condition_and_an_operand() {
    accept_text(
        "int w_cmp(int x) { _Bool b = x > 3; if (b) return 1; return 2; }\nint w_val(int x) { _Bool b = x; if (b) return 1; return 2; }\nint w_toggle(int n) { _Bool b = 0; for (int i = 0; i < n; i++) b = !b; return b; }\nint w_and(int x) { _Bool a = x > 1; _Bool b = x < 9; return a && b; }\n",
        &["w_cmp", "w_val", "w_toggle", "w_and"],
    );
}

/// The operand of `!`, `-`, `~` and `+` has its integer promotion (C11 6.5.3.3p1 and p5), so
/// `!t` of an `unsigned short` tests the promoted `int`.
#[test]
fn the_operators_promote_a_narrow_operand_before_they_test_it() {
    accept_text(
        "int n_all(int x, int y) { signed char a = x; unsigned char b = y; short s = x; unsigned short t = y; return -a + ~b + +s + !t; }\nint n_short(int x) { unsigned short t = x; return !t; }\nint n_char(int x) { char c = x; return !c + !!c; }\nint n_bool(int x) { _Bool b = x; return !b; }\n",
        &["n_all", "n_short", "n_char", "n_bool"],
    );
}

/// The count of a shift keeps its own type and is not promoted to the type of the left operand
/// (C11 6.5.7p3), also when the count is narrow.
#[test]
fn the_count_of_a_shift_may_be_a_narrow_value() {
    accept_text(
        "int s_all(int x, int y) { signed char a = x; unsigned short t = y; unsigned char b = y; unsigned char c = y & 7; return (x >> c) + (a >> 2) + (t >> (b & 7)) + (1 >> (b & 1)); }\nint s_left(int x, int y) { unsigned char c = y & 7; return (int)(1u << c); }\nunsigned s_uint(unsigned x, int y) { unsigned char c = y & 31; return (x >> c) + (1u << c); }\n",
        &["s_all", "s_left", "s_uint"],
    );
}

/// A signed narrow value crosses a block edge in a register of 32 bits. The proof output is the ordinary
/// output, whose bit-width analysis shows the value small.
#[test]
fn a_signed_narrow_value_may_cross_a_block_edge() {
    accept_text(
        "unsigned s_signed(unsigned x, int y) { signed char c = y & 31; return (x >> c) + (1u << c); }\n",
        &["s_signed"],
    );
}

/// A comparison has type `int`. It converts to a narrow type without a loss: 0 and 1 fit.
#[test]
fn a_comparison_may_convert_to_a_narrow_type() {
    accept_text(
        "int d_uchar(int x) { unsigned char c = (x > 5); if (x > 9) c = 2; return c + 1; }\nint d_schar(int x) { signed char c = (x == 4); return c; }\nint d_ushort(int x, int y) { unsigned short u = (x < y) + (x == y); return u; }\nint d_cast(int x) { return (unsigned char)(x > 5) + (short)(x != 0); }\nint d_bool(int x) { _Bool b = (x > 5) && (x < 9); return b; }\n",
        &["d_uchar", "d_schar", "d_ushort", "d_cast", "d_bool"],
    );
}

/// The dispatch of a `switch` compares the promoted selector with the converted constants
/// (C11 6.8.4.2p5), so the selector of a narrow type and the constants meet at `int`.
#[test]
fn a_narrow_selector_is_promoted_before_the_dispatch() {
    accept_text(
        "int d_uchar(int x) { unsigned char c = x; int y = 0; switch (c) { case 1: y = 10; break; case 200: y = 20; break; default: y = 0; } return y; }\nint d_short(int x) { short s = x; int y = 0; switch (s) { case -1: y = 10; break; case 300: y = 20; break; default: y = 0; } return y; }\nint d_schar(int x) { signed char c = x; int y = 0; switch (c) { case -128: y = 1; break; case -1: y = 2; break; case 127: y = 3; break; default: y = 5; } return y; }\nint d_ushort(int x) { unsigned short s = x; int y = 0; switch (s) { case 0: y = 1; break; case 65535: y = 2; break; case 300: case 301: case 302: y = 3; break; default: y = 5; } return y; }\nint d_bool(int x) { _Bool b = x; int y = 0; switch (b) { case 0: y = 10; break; case 1: y = 20; break; } return y; }\n",
        &["d_uchar", "d_short", "d_schar", "d_ushort", "d_bool"],
    );
}

/// A narrow value is tested against zero by `if`, `?:`, `!`, `&&` and `||`.
#[test]
fn a_narrow_value_is_tested_against_zero() {
    accept_text(
        "int z_if(int x) { unsigned char c = x; if (c) return 1; return 2; }\nint z_cond(int x) { unsigned char c = x; return c ? 10 : 20; }\nint z_ops(int x) { unsigned char c = x; return !c + (c && x) + (c || x); }\nint z_short(int x) { unsigned short t = x; return !t; }\nint z_schar(int x) { signed char c = x; return c ? c : -c; }\n",
        &["z_if", "z_cond", "z_ops", "z_short", "z_schar"],
    );
}

/// The machine keeps `2 & n` in a 32-bit register and EvoIR truncates it to the 8 bits of a `char`.
/// The truncation cuts nothing, because the mask has two bits (V10g, reduced from `p002` of seed
/// 20261102).
#[test]
fn a_loop_may_carry_the_mask_of_a_narrow_local() {
    accept_text(
        "unsigned long long f0(unsigned p0, unsigned long long p1)\n{\n    char n1 = (+((p0 < 17) ? p0 : 17));\n    char n3 = 0;\n    char n5 = 3;\n    char cf = 0;\n    do {\n        n1 = (2 & n1);\n    } while (cf < 5 && (!n5));\n    return n3;\n}\n",
        &["f0"],
    );
}

/// A comparison widens to a mask, and the result narrows to an `unsigned char` (V10g, reduced from
/// `p054` of seed 20261102). The bit `p0 < n3` has one bit, so the `and` has one bit.
#[test]
fn a_narrow_value_may_be_the_bit_and_of_a_comparison() {
    accept_text(
        "unsigned f0(unsigned p0, unsigned p1, int p2)\n{\n    unsigned extra = (p0 % 10);\n    unsigned char n1 = 1;\n    unsigned char n2;\n    unsigned char n3 = ((unsigned char)((unsigned)n1));\n    unsigned char n4 = ((p0 < n3) & (~n1));\n    _Bool n5 = 0;\n    n2 = '\\t';\n    n5 = (((short)p1) && (((n2 & 3) ? n3 : n2) < (n3 < n4)));\n    char cf = 0;\n    while (cf < (p0 & 7) && (!n2)) {\n    }\n    return extra;\n}\n",
        &["f0"],
    );
}

/// The machine compares the 32-bit `p0 & 128` with zero, and EvoIR compares its 16-bit truncation (V10g,
/// reduced from `p290` of seed 20261102).
#[test]
fn a_narrow_truncation_of_a_mask_may_be_compared_with_zero() {
    accept_text(
        "unsigned f0(int p0)\n{\n    int acc = p0;\n    unsigned extra = (p0 & '\\200');\n    unsigned char n2 = ((unsigned char)((unsigned)p0));\n    unsigned short n3 = extra;\n    signed char n4 = ((n3 && (n3 > (acc, extra))) ? (n2, p0) : (n2 - n3));\n    short n5;\n    n5 = 'z';\n    int cf = 0;\n    do {\n        switch (((signed char)p0)) {\n        }\n    } while (cf < (p0 & 15) && n5);\n    return n4;\n}\nunsigned f1(int p0, int p1, unsigned p2)\n{\n    unsigned short n10;\n    signed char n12;\n    n10 = ((unsigned short)(p2 * 3));\n    n12 = f0(((signed char)((signed char)n10)));\n    return (!n12);\n}\n",
        &["f0", "f1"],
    );
}

/// Each of the six narrow types may be a parameter. The ABI leaves the bits above the width open,
/// and the callee extends the parameter before it reads it.
#[test]
fn each_narrow_type_may_be_a_parameter() {
    accept_text(
        "int p_char(char c) { return c; }\nint p_schar(signed char c) { return c; }\nint p_uchar(unsigned char c) { return c; }\nint p_short(short c) { return c; }\nint p_ushort(unsigned short c) { return c; }\nint p_bool(_Bool c) { return c; }\nint p_mixed(signed char a, unsigned short b, _Bool c) { return a + b + c; }\n",
        &["p_char", "p_schar", "p_uchar", "p_short", "p_ushort", "p_bool", "p_mixed"],
    );
}

/// A caller passes a narrow argument as its register holds it, and the callee extends it. A callee with
/// external linkage stays a call, and the compiler inlines a static callee without a loop.
#[test]
fn a_call_may_pass_narrow_arguments_and_return_a_narrow_result() {
    accept_text(
        "unsigned char add8(unsigned char a, signed char b) { return a + b; }\nint f(int x, int y) { return add8(x, y); }\nshort neg(short v) { return -v; }\nshort h(short s) { return neg(neg(s)); }\n",
        &["add8", "f", "neg", "h"],
    );
}

/// A loop reads a narrow parameter and carries it.
#[test]
fn a_loop_may_read_a_narrow_parameter() {
    accept_text(
        "int sum(unsigned char n) { int s = 0; for (unsigned char i = 0; i < n; i++) s += i; return s; }\nint countdown(signed char n) { int s = 0; while (n > 0) { s += n; n--; } return s; }\nint flags(_Bool b, unsigned short k) { int s = 0; for (int i = 0; i < k; i++) s += b; return s; }\n",
        &["sum", "countdown", "flags"],
    );
}

/// A callee with a loop and a narrow parameter stays a call, and every function of the output is a checked entry.
#[test]
fn a_callee_loop_may_read_a_narrow_parameter() {
    accept_text(
        "static int g(unsigned char n) { int s = 0; while (n) { s += n; n--; } return s; }\nint f(int x) { return g(x); }\nstatic signed char h(signed char n) { while (n > 0) n -= 3; return n; }\nint k(int x) { return h(x) + h(-x); }\n",
        &["g", "f", "h", "k"],
    );
}

/// Each of the six narrow types may be a result, with parameters of 32 and 64 bits. The ABI leaves
/// the bits above the width open, so the caller reads the low bits of the register.
#[test]
fn each_narrow_type_may_be_a_result() {
    accept_text(
        "char r_char(int x) { return x; }\nsigned char r_schar(int x) { return x; }\nunsigned char r_uchar(int x) { return x; }\nshort r_short(int x) { return x; }\nunsigned short r_ushort(int x) { return x; }\n_Bool r_bool(int x) { return x; }\nunsigned char r_wide(long x) { return x >> 3; }\n",
        &["r_char", "r_schar", "r_uchar", "r_short", "r_ushort", "r_bool", "r_wide"],
    );
}

/// A comparison converts to a `_Bool` result. The byte of the register is 0 or 1.
#[test]
fn a_bool_result_may_be_a_comparison() {
    accept_text(
        "_Bool lt(int a, int b) { return a < b; }\n_Bool both(int a, unsigned b) { return a && b; }\n_Bool same(long a, long b) { return a == b; }\n",
        &["lt", "both", "same"],
    );
}

/// A loop computes the `_Bool` result, and a second loop carries a narrow value to the result.
#[test]
fn a_bool_result_may_come_from_a_loop() {
    accept_text(
        "_Bool odd(int n) { _Bool b = 0; for (int i = 0; i < n; i++) b = !b; return b; }\nunsigned char sum8(int n) { unsigned char s = 0; for (int i = 0; i < n; i++) s += i; return s; }\nshort count(unsigned n) { short c = 0; while (n) { c++; n >>= 1; } return c; }\n",
        &["odd", "sum8", "count"],
    );
}

/// The caller widens a narrow result before it reads the upper bits. A callee with external linkage
/// or with a loop stays a call and is a checked entry too; the compiler inlines the other callees.
#[test]
fn a_caller_may_widen_a_narrow_result() {
    accept_text(
        "short g(int x) { return x * 3; }\nlong f(int x) { return g(x) + 1L; }\nunsigned char u(int x) { return x; }\nunsigned long w(int x) { return u(x); }\nsigned char s(int x) { return x; }\nlong v(int x) { return s(x); }\n_Bool b(int x) { return x; }\nint z(int x) { return b(x) + 1; }\nstatic unsigned char t(int n) { unsigned char c = 0; for (int i = 0; i < n; i++) c += i; return c; }\nint y(int n) { return t(n) + t(n + 1); }\nstatic signed char r(int n) { signed char c = 0; for (int i = 0; i < n; i++) c -= i; return c; }\nlong q(int n) { return r(n) + r(n + 1); }\nint lp(int n) { int c = 0; for (int i = 0; i < n; i++) c += u(i) + b(i); return c; }\n",
        &["g", "f", "u", "w", "s", "v", "b", "z", "t", "y", "r", "q", "lp"],
    );
}

/// The left operand of `<<` and `<<=` has its integer promotion. A narrow operand promotes to
/// the signed `int`, and a signed left shift is outside the profile.
#[test]
fn a_left_shift_of_a_narrow_operand_is_refused() {
    for text in [
        "int f(int x) { unsigned char c = x; return c << 1; }",
        "int f(int x) { short s = x; return s << 2; }",
        "int f(int x) { _Bool b = x; return b << 1; }",
        "int f(int x) { unsigned short u = x; u <<= 1; return u; }",
        "int f(int x) { char c = x; c <<= 1; return c; }",
    ] {
        let source = source_file(text);
        let directory = new_directory();
        let output = run_proof(
            &directory,
            &lean_checker(),
            &["--core-entry=f"],
            &source,
            &[],
        );
        let message = "entry `f` is outside core-v1: SignedLeftShift";
        assert_refused(&output, &directory, UNSUPPORTED, message);
        std::fs::remove_file(source).unwrap();
    }
}

/// Plain `char` is signed with `-fsigned-char`, which the target of the proof path does not use.
#[test]
fn a_signed_plain_char_is_refused() {
    let source = source_file("int f(int x) { char c = x; return c; }");
    let directory = new_directory();
    let output = run_proof(
        &directory,
        &lean_checker(),
        &["--core-entry=f", "-fsigned-char"],
        &source,
        &[],
    );
    assert_refused(
        &output,
        &directory,
        UNSUPPORTED,
        "entry `f` is outside core-v1",
    );
    std::fs::remove_file(source).unwrap();
}

#[test]
fn evo_prove_checks_the_loop_of_the_book() {
    let book = std::fs::read_to_string(repository().join("book/src/proof.md")).unwrap();
    let start = book.find("int sum_to(int n) {").unwrap();
    let end = start + book[start..].find("\n}\n").unwrap() + 3;
    let source = source_file(&book[start..end]);
    let (output, assembly) = evo_prove(&source);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{stderr}");
    let stdout = String::from_utf8(output.stdout).unwrap();
    let record = stdout.trim().rsplit(": ").next().unwrap();
    let text = std::fs::read_to_string(record).unwrap();
    assert!(text.contains("entry=sum_to route=loop"), "{text}");
    assert!(std::fs::metadata(&assembly).unwrap().len() > 0);
    let root = Path::new(record).parent().unwrap().parent().unwrap();
    assert!(root.join("checked/inputs/proposal-sum_to.json").is_file());
    std::fs::remove_dir_all(root).unwrap();
    std::fs::remove_file(assembly).unwrap();
    std::fs::remove_file(source).unwrap();
}

#[test]
fn evo_prove_checks_the_switch_of_the_book() {
    let book = std::fs::read_to_string(repository().join("book/src/proof.md")).unwrap();
    let start = book.find("int days(int month, int leap) {").unwrap();
    let end = start + book[start..].find("\n}\n").unwrap() + 3;
    let source = source_file(&book[start..end]);
    let (output, assembly) = evo_prove(&source);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{stderr}");
    let stdout = String::from_utf8(output.stdout).unwrap();
    let record = stdout.trim().rsplit(": ").next().unwrap();
    let text = std::fs::read_to_string(record).unwrap();
    assert!(text.contains("entry=days route=leaf"), "{text}");
    assert!(std::fs::metadata(&assembly).unwrap().len() > 0);
    let root = Path::new(record).parent().unwrap().parent().unwrap();
    std::fs::remove_dir_all(root).unwrap();
    std::fs::remove_file(assembly).unwrap();
    std::fs::remove_file(source).unwrap();
}

#[test]
fn evo_prove_checks_the_narrow_local_of_the_book() {
    let book = std::fs::read_to_string(repository().join("book/src/proof.md")).unwrap();
    let start = book.find("int wrap(int n) {").unwrap();
    let end = start + book[start..].find("\n}\n").unwrap() + 3;
    let source = source_file(&book[start..end]);
    let (output, assembly) = evo_prove(&source);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{stderr}");
    let stdout = String::from_utf8(output.stdout).unwrap();
    let record = stdout.trim().rsplit(": ").next().unwrap();
    let text = std::fs::read_to_string(record).unwrap();
    assert!(text.contains("entry=wrap route=loop"), "{text}");
    assert!(std::fs::metadata(&assembly).unwrap().len() > 0);
    let root = Path::new(record).parent().unwrap().parent().unwrap();
    let proposal = std::fs::read_to_string(root.join("checked/inputs/proposal-wrap.json")).unwrap();
    assert!(proposal.contains("[2,\"uchar\",false,true]"), "{proposal}");
    std::fs::remove_dir_all(root).unwrap();
    std::fs::remove_file(assembly).unwrap();
    std::fs::remove_file(source).unwrap();
}

/// `-Oeq-scalar` with the pinned Rust certificate checker of this build.
fn rewrite_arguments(policy: Option<&str>) -> Vec<String> {
    let checker = env!("CARGO_BIN_EXE_evocc-checker");
    let mut arguments = vec![
        "-Oeq-scalar".to_owned(),
        format!("--eq-checker={checker}"),
        format!("--eq-checker-sha256={}", digest(Path::new(checker))),
    ];
    arguments.extend(policy.map(|policy| format!("--eq-policy={policy}")));
    arguments
}

/// Accept an optimized compilation. Check the stage order, the assembly and
/// the digest chain from source-to-evoir through each rewrite step to lowering
/// and allocation.
fn accept_rewrites(source: &Path, entries: &[&str], rewrite: &[String]) -> (Scratch, String) {
    let directory = new_directory();
    let mut extra = entries.to_vec();
    extra.extend(rewrite.iter().map(String::as_str));
    let output = run_proof(&directory, &lean_checker(), &extra, source, &[]);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{stderr}");
    assert!(stderr.contains(SCOPE));

    // The assembly is the assembly of the ordinary optimized compilation.
    let mut ordinary = vec!["--emit=asm", "-O0", "-fno-builtin"];
    ordinary.extend(rewrite.iter().map(String::as_str));
    let ordinary = evocc(&ordinary, source, &[]);
    assert!(ordinary.status.success());
    assert_eq!(output.stdout, ordinary.stdout);
    assert_eq!(
        std::fs::read(directory.join("output.s")).unwrap(),
        ordinary.stdout
    );

    let record = std::fs::read_to_string(directory.join("record.json")).unwrap();
    assert_record(&record, &STAGES);
    assert!(row(&record, "source-to-evoir").contains("\"path\": \"inputs/evoir.evo\""));
    assert!(row(&record, "lowering").contains("\"path\": \"inputs/evoir-rewritten.evo\""));
    // The chain names each rewrite step with the stage identifier.
    assert!(record.contains("\"stage\": \"rewrite step 0\""));
    // The record names the Rust certificate checker that accepted each step.
    let rust_checker = digest(Path::new(env!("CARGO_BIN_EXE_evocc-checker")));
    let at = record.find("\"rewrite_checker\"").unwrap();
    assert!(record[at..].starts_with(&format!(
        "\"rewrite_checker\": {{\n    \"path\": \"{}\",\n    \"sha256\": \"{rust_checker}\"",
        env!("CARGO_BIN_EXE_evocc-checker")
    )));

    // Adjacent stages read the same bytes, and the record names each link in
    // stage order.
    let inputs = directory.join("inputs");
    let steps = (0..)
        .take_while(|step| {
            inputs
                .join(format!("rewrite-{step:03}.proof.evp"))
                .is_file()
        })
        .count();
    assert!(steps >= 1);
    let mut files = vec!["evoir.evo".to_owned()];
    for step in 0..steps {
        files.push(format!("rewrite-{step:03}.before.evo"));
        files.push(format!("rewrite-{step:03}.after.evo"));
    }
    files.push("evoir-rewritten.evo".to_owned());
    let pairs = files
        .chunks(2)
        .map(|pair| (pair[0].as_str(), pair[1].as_str()))
        .collect::<Vec<_>>();
    assert_chain(&directory, &record, &pairs);
    for input in std::fs::read_dir(&inputs).unwrap() {
        let digest = digest(&input.unwrap().path());
        assert!(
            record.contains(&digest),
            "record must name input digest {digest}"
        );
    }
    (directory, record)
}

#[test]
fn rewrites_are_checked_between_v01_and_v02() {
    let fixtures = fixture("rewrite");
    let same = |directory: &Path, name: &str| {
        for (exported, frozen) in [
            ("rewrite-000.before.evo", "before.evo"),
            ("rewrite-000.after.evo", "after.evo"),
            ("rewrite-000.proof.evp", "proof.evp"),
        ] {
            assert_eq!(
                std::fs::read(directory.join("inputs").join(exported)).unwrap(),
                std::fs::read(fixtures.join(format!("{name}.{frozen}"))).unwrap(),
                "{name}.{frozen}"
            );
        }
    };

    // g0: the FixedMul shift count guard fold.
    let (directory, record) = accept_rewrites(
        &fixture("doom-fixedmul.c"),
        &["--core-entry=FixedMul"],
        &rewrite_arguments(Some("guard-known-true")),
    );
    same(&directory, "fixedmul-g0");
    assert!(record.contains(
        "stage=rewrite entry=FixedMul registry=g0.ub.v1 regions=FixedMul/entry/6 rules=g0_007_signed_count"
    ));
    let certificate = digest(&directory.join("inputs/rewrite-000.proof.evp"));
    assert!(row(&record, "rewrite").contains(&certificate));
    drop(directory);

    // p0: the short_circuit comparison folds.
    let proposal = format!(
        "--proof-proposal=loop_join={}",
        fixture("loop-join.cutpoints.json").display()
    );
    let (directory, record) = accept_rewrites(
        &fixture("control.c"),
        &[
            "--core-entry=loop_join",
            "--core-entry=short_circuit",
            &proposal,
        ],
        &rewrite_arguments(None),
    );
    same(&directory, "control-p0");
    assert!(record.contains(
        "stage=rewrite entry=short_circuit registry=p0.scalar.v1 regions=short_circuit/b1/2,short_circuit/b7/2 rules=p0_107_fold_icmp_ne"
    ));
    assert!(record.contains("entry=loop_join route=loop"));

    // The same module with no proposal: the driver writes the one of `loop_join`.
    let (directory, record) = accept_rewrites(
        &fixture("control.c"),
        &["--core-entry=loop_join", "--core-entry=short_circuit"],
        &rewrite_arguments(None),
    );
    same(&directory, "control-p0");
    assert!(directory.join("inputs/proposal-loop_join.json").is_file());
    assert!(record.contains("entry=loop_join route=loop"));
}

/// A test checker. For each `ROLE=PATH` binding of a role in the
/// space-separated list `EVOCC_TEST_ROLE`, it applies the sed program
/// `EVOCC_TEST_SED` to the proof input. Then it runs the real Lean checker.
/// The stage argument, for example `allocation`, is not a binding, also when
/// it is equal to a role name.
const CHANGING_ROLE_CHECKER: &str = r#"#!/bin/sh
set -e
if [ -n "$EVOCC_TEST_COMMAND" ] && [ "$1" != "$EVOCC_TEST_COMMAND" ]; then
    exec "$EVOCC_TEST_LEAN_CHECKER" "$@"
fi
for binding in "$@"; do
    case "$binding" in
        *=*) ;;
        *) continue ;;
    esac
    role=${binding%%=*}
    case " $EVOCC_TEST_ROLE " in
        *" $role "*)
            file=${binding#*=}
            sed -e "$EVOCC_TEST_SED" "$file" > "$file.changed"
            if cmp -s "$file" "$file.changed"; then
                echo "test mutation did not change $role" >&2
                exit 97
            fi
            mv "$file.changed" "$file"
            ;;
    esac
done
exec "$EVOCC_TEST_LEAN_CHECKER" "$@"
"#;

/// Run proof-required mode with `CHANGING_ROLE_CHECKER`: the proof input of
/// `role` changes after export and before the Lean checker reads it.
fn run_changed(directory: &Path, extra: &[&str], source: &Path, role: &str, sed: &str) -> Output {
    run_changed_in("", directory, extra, source, role, sed)
}

/// As `run_changed`, but if `command` is not empty, the change occurs only in
/// the checker runs with that first argument.
fn run_changed_in(
    command: &str,
    directory: &Path,
    extra: &[&str],
    source: &Path,
    role: &str,
    sed: &str,
) -> Output {
    use std::os::unix::fs::PermissionsExt;
    let tools = new_directory();
    std::fs::create_dir(&*tools).unwrap();
    let script = tools.join("changing-role-checker.sh");
    std::fs::write(&script, CHANGING_ROLE_CHECKER).unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    run_proof(
        directory,
        &script,
        extra,
        source,
        &[
            ("EVOCC_TEST_LEAN_CHECKER", &lean_checker()),
            ("EVOCC_TEST_ROLE", Path::new(role)),
            ("EVOCC_TEST_SED", Path::new(sed)),
            ("EVOCC_TEST_COMMAND", Path::new(command)),
        ],
    )
}

#[test]
fn the_pipeline_check_is_the_final_decision() {
    // Every stage row accepts the original files. Then the text changes, and
    // only the pipeline check reads the changed text. It refuses, and the
    // driver publishes nothing.
    let directory = new_directory();
    let output = run_changed_in(
        "--check-pipeline",
        &directory,
        &["--core-entry=abs"],
        &fixture("musl-abs.c"),
        "text",
        "s/cmp w0, #0/cmp w0, #1/",
    );
    assert_refused(&output, &directory, REJECTED, "stage pipeline");
    assert_refused(
        &output,
        &directory,
        REJECTED,
        "PIPELINE_REJECTED stage=frame-emission",
    );
    let accepted =
        std::fs::read_to_string(directory.join("checks/frame-emission-abs.out")).unwrap();
    assert!(accepted.starts_with("STAGE_ACCEPTED stage=frame-emission entry=abs"));
}

#[test]
fn a_stale_mutation_is_a_checker_error_not_a_proof_rejection() {
    let directory = new_directory();
    let output = run_changed(
        &directory,
        &["--core-entry=abs"],
        &fixture("musl-abs.c"),
        "allocation",
        "s/nonexistent-proof-input/changed-proof-input/",
    );
    assert_refused(
        &output,
        &directory,
        CHECKER,
        "test mutation did not change allocation",
    );
}

#[test]
fn changed_allocation_exports_are_rejected() {
    let read = |directory: &Path| {
        std::fs::read_to_string(directory.join("inputs/allocation.json")).unwrap()
    };

    // Two exchanged registers: `subs` computes x - 0 instead of 0 - x.
    let directory = new_directory();
    let output = run_changed(
        &directory,
        &["--core-entry=abs"],
        &fixture("musl-abs.c"),
        "allocation",
        r#"s/\["gpr",1,"w"],\["gpr",0,"w"],"w"]/["gpr",0,"w"],["gpr",1,"w"],"w"]/"#,
    );
    assert_refused(&output, &directory, REJECTED, "stage allocation for entry");
    assert_refused(&output, &directory, REJECTED, "allocation not confirmed");
    assert!(read(&directory).contains(r#"["flags"],["gpr",0,"w"],["gpr",1,"w"],"w"]"#));
    drop(directory);

    // A reload from a wrong spill slot before an outgoing stack argument.
    let directory = new_directory();
    let output = run_changed(
        &directory,
        &["--core-entry=pressure", "--core-entry=wide"],
        &fixture("pressure.c"),
        "allocation",
        r#"s/\["spill_reload",\["gpr",8,"x"],7]/["spill_reload",["gpr",8,"x"],0]/"#,
    );
    assert_refused(&output, &directory, REJECTED, "stage allocation for entry");
    assert_refused(
        &output,
        &directory,
        REJECTED,
        "allocation not confirmed in function pressure",
    );
    assert!(!read(&directory).contains(r#"["spill_reload",["gpr",8,"x"],7]"#));
    drop(directory);

    // The program before allocation in the export is not the post-SSA file
    // that lowering accepted: the comparison constant changes from 0 to 1.
    let directory = new_directory();
    let output = run_changed(
        &directory,
        &["--core-entry=abs"],
        &fixture("musl-abs.c"),
        "allocation",
        r#"s/\[0,"gpr32"],0,"w"]/[0,"gpr32"],1,"w"]/"#,
    );
    assert_refused(&output, &directory, REJECTED, "stage allocation for entry");
    assert_refused(&output, &directory, REJECTED, "is not the post-SSA input");
    assert!(read(&directory).contains(r#"[0,"gpr32"],1,"w"]"#));
    let post_ssa = directory.join("inputs/post-ssa-evomir.json");
    assert!(std::fs::read_to_string(post_ssa)
        .unwrap()
        .contains(r#"[0,"gpr32"],0,"w"]"#));
}

#[test]
fn changed_assembly_inputs_are_rejected() {
    let read = |directory: &Path, file: &str| {
        std::fs::read_to_string(directory.join("inputs").join(file)).unwrap()
    };

    // One changed instruction in the text that the driver would publish.
    let directory = new_directory();
    let output = run_changed(
        &directory,
        &["--core-entry=abs"],
        &fixture("musl-abs.c"),
        "text",
        "s/cmp w0, #0/cmp w0, #1/",
    );
    assert_refused(
        &output,
        &directory,
        REJECTED,
        "stage frame-emission for entry",
    );
    assert_refused(
        &output,
        &directory,
        REJECTED,
        "the printed AST is not the assembly text at line 11",
    );
    assert!(read(&directory, "assembly.s").contains("cmp w0, #1"));
    drop(directory);

    // The prologue of `wide` saves x19 and x20 in exchanged slots, and the
    // AST and the text agree. The print check passes; checkAsm refuses.
    // The second change puts x19 at a wrong stack offset.
    let pressure = ["--core-entry=pressure", "--core-entry=wide"];
    for (sed, changed) in [
        (
            r#"1s/\["str","x",19,"sp",56],\["str","x",20,"sp",64]/["str","x",20,"sp",56],["str","x",19,"sp",64]/;11s/x19/x20/;12s/x20/x19/"#,
            r#"["str","x",20,"sp",56],["str","x",19,"sp",64]"#,
        ),
        (
            r#"1s/\["str","x",19,"sp",56]/["str","x",19,"sp",48]/;11s/#56/#48/"#,
            r#"["str","x",19,"sp",48]"#,
        ),
    ] {
        let directory = new_directory();
        let output = run_changed(
            &directory,
            &pressure,
            &fixture("pressure.c"),
            "asm text",
            sed,
        );
        assert_refused(
            &output,
            &directory,
            REJECTED,
            "stage frame-emission for entry",
        );
        assert_refused(
            &output,
            &directory,
            REJECTED,
            "frame layout or emission not confirmed",
        );
        assert!(read(&directory, "asm-ast.json").contains(changed));
    }
}

#[test]
fn private_frame_objects_are_refused() {
    // A source that keeps a private frame object is outside core-v1. The
    // driver refuses it before any stage runs.
    let source =
        source_file("unsigned f(unsigned x) { unsigned a = x; unsigned *p = &a; return *p; }");
    let directory = new_directory();
    let output = run_proof(
        &directory,
        &lean_checker(),
        &["--core-entry=f"],
        &source,
        &[],
    );
    assert_refused(&output, &directory, UNSUPPORTED, "outside core-v1");
    assert!(!directory.exists());
    std::fs::remove_file(source).unwrap();

    // frame-emission itself refuses the frozen private frame objects of
    // `machine-private`:
    // the printed AST is the text, but checkAsm does not accept the frame.
    let scratch = new_directory();
    std::fs::create_dir(&*scratch).unwrap();
    let entry = scratch.join("source.json");
    let exported = evocc(
        &[
            "--emit=core-c-hir",
            "--core-entry=private_word",
            "-O0",
            "-fno-builtin",
        ],
        &fixture("machine-private.c"),
        &[],
    );
    assert!(exported.status.success());
    std::fs::write(&entry, exported.stdout).unwrap();
    let frozen = fixture("asm");
    let binding = |role: &str, path: &Path| format!("{role}={}", path.display());
    let output = Command::new(lean_checker())
        .args(["--check-stage", "frame-emission"])
        .arg(binding("source", &entry))
        .arg(binding(
            "allocation",
            &frozen.join("machine-private.alloc.json"),
        ))
        .arg(binding("asm", &frozen.join("machine-private.ast.json")))
        .arg(binding("text", &frozen.join("machine-private.s")))
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(String::from_utf8_lossy(&output.stderr).contains(
        "STAGE_REJECTED stage=frame-emission entry=private_word frame layout or emission not confirmed"
    ));
}

#[test]
fn rejected_rewrites_give_no_output() {
    // The Lean checker does not support the p0 alias form. There is no
    // fallback to the program without the rewrite.
    let directory = new_directory();
    let mut extra = vec!["--core-entry=pressure", "--core-entry=wide"];
    let p0 = rewrite_arguments(None);
    extra.extend(p0.iter().map(String::as_str));
    let output = run_proof(
        &directory,
        &lean_checker(),
        &extra,
        &fixture("pressure.c"),
        &[],
    );
    assert_refused(&output, &directory, REJECTED, "stage rewrite for entry");
    assert_refused(
        &output,
        &directory,
        REJECTED,
        "regions=pressure/entry/1 rules=p0_001_add_zero_rhs",
    );
    drop(directory);

    // A certificate that changes after export: the premise says that the
    // guard is false.
    let directory = new_directory();
    let mut extra = vec!["--core-entry=FixedMul"];
    let g0 = rewrite_arguments(Some("guard-known-true"));
    extra.extend(g0.iter().map(String::as_str));
    let output = run_changed(
        &directory,
        &extra,
        &fixture("doom-fixedmul.c"),
        "certificate",
        "s/premises c6:1:1/premises c6:1:0/",
    );
    assert_refused(&output, &directory, REJECTED, "stage rewrite for entry");
    assert_refused(&output, &directory, REJECTED, "for entry `FixedMul` step 0");
    let changed = std::fs::read_to_string(directory.join("inputs/rewrite-000.proof.evp")).unwrap();
    assert!(
        changed.contains("premises c6:1:0"),
        "the test checker must change the certificate"
    );
}

#[test]
fn changed_evoir_is_rejected_by_the_lean_checker() {
    let directory = new_directory();
    let output = run_proof(
        &directory,
        &test_checker("changing-checker.sh"),
        &["--core-entry=abs"],
        &fixture("musl-abs.c"),
        &[
            ("EVOCC_TEST_LEAN_CHECKER", &lean_checker()),
            ("EVOCC_TEST_ACTION", Path::new("change-ir")),
        ],
    );
    assert_refused(
        &output,
        &directory,
        REJECTED,
        "stage source-to-evoir for entry",
    );
    let ir = std::fs::read_to_string(directory.join("inputs/evoir.evo")).unwrap();
    assert!(
        ir.contains("ret %v8"),
        "the test checker must change the EvoIR"
    );
}

#[test]
fn evoir_changed_after_acceptance_is_refused() {
    let directory = new_directory();
    let output = run_proof(
        &directory,
        &test_checker("changing-checker.sh"),
        &["--core-entry=abs"],
        &fixture("musl-abs.c"),
        &[
            ("EVOCC_TEST_LEAN_CHECKER", &lean_checker()),
            ("EVOCC_TEST_ACTION", Path::new("change-ir-after-acceptance")),
        ],
    );
    assert_refused(
        &output,
        &directory,
        INPUT,
        "changed or is missing after the check",
    );
    let accepted = std::fs::read_to_string(directory.join("checks/lowering-abs.out")).unwrap();
    assert!(accepted.starts_with("STAGE_ACCEPTED stage=lowering entry=abs"));
}

#[test]
fn missing_proof_input_is_refused() {
    let directory = new_directory();
    let output = run_proof(
        &directory,
        &test_checker("changing-checker.sh"),
        &["--core-entry=abs"],
        &fixture("musl-abs.c"),
        &[
            ("EVOCC_TEST_LEAN_CHECKER", &lean_checker()),
            ("EVOCC_TEST_ACTION", Path::new("remove-ssa")),
        ],
    );
    assert_refused(&output, &directory, INPUT, "not supported or not readable");
    assert!(!directory.join("inputs/ssa-evomir.json").exists());

    let directory = new_directory();
    let output = run_proof(
        &directory,
        &lean_checker(),
        &[
            "--core-entry=loop_join",
            "--core-entry=short_circuit",
            "--proof-proposal=loop_join=/nonexistent/loop.json",
        ],
        &fixture("control.c"),
        &[],
    );
    assert_refused(&output, &directory, INPUT, "is not readable");
    assert!(!directory.exists());
}

#[test]
fn missing_checker_is_refused() {
    let directory = new_directory();
    let output = run_proof(
        &directory,
        Path::new("/nonexistent/evoir-sem"),
        &["--core-entry=abs"],
        &fixture("musl-abs.c"),
        &[],
    );
    assert_refused(&output, &directory, CHECKER, "is not readable");
    assert!(!directory.exists());

    let arguments = [
        "--emit=asm".to_owned(),
        format!("--proof-required={}", directory.display()),
        "--core-entry=abs".to_owned(),
        "-O0".to_owned(),
        "-fno-builtin".to_owned(),
    ];
    let arguments = arguments.iter().map(String::as_str).collect::<Vec<_>>();
    let output = evocc(&arguments, &fixture("musl-abs.c"), &[]);
    assert_refused(&output, &directory, CHECKER, "no checker");

    let output = run_proof(
        &directory,
        &lean_checker(),
        &[
            "--core-entry=abs",
            &format!("--proof-checker-sha256={}", "0".repeat(64)),
        ],
        &fixture("musl-abs.c"),
        &[],
    );
    assert_refused(&output, &directory, CHECKER, "is not the pinned digest");
}

#[test]
fn checker_time_out_is_refused() {
    let directory = new_directory();
    let start = Instant::now();
    let output = run_proof(
        &directory,
        &test_checker("sleeping-checker.sh"),
        &["--core-entry=abs", "--proof-timeout-ms=300"],
        &fixture("musl-abs.c"),
        &[],
    );
    assert_refused(
        &output,
        &directory,
        CHECKER,
        "timed out after 300 ms in stage source-to-evoir",
    );
    assert!(start.elapsed() < Duration::from_secs(25));
}

#[test]
fn checker_without_matching_acceptance_is_refused() {
    let directory = new_directory();
    let output = run_proof(
        &directory,
        &test_checker("wrong-entry-checker.sh"),
        &["--core-entry=abs"],
        &fixture("musl-abs.c"),
        &[],
    );
    assert_refused(&output, &directory, CHECKER, "no acceptance line");
}

#[test]
fn checker_responses_cannot_publish_a_failed_or_unbound_result() {
    use std::os::unix::fs::PermissionsExt;
    // These are protocol faults, not counterexamples to a Lean theorem. Each
    // case runs through the actual driver and checks publication as well as exit.
    for (reply, checker_exit, driver_exit, reason) in [
        (
            "STAGE_ACCEPTED stage=source-to-evoir entry=abs",
            "1",
            REJECTED,
            "rejected",
        ),
        (
            "STAGE_ACCEPTED stage=source-to-evoir entry=abs",
            "2",
            INPUT,
            "not supported or not readable",
        ),
        (
            "STAGE_ACCEPTED stage=source-to-evoir entry=abs",
            "64",
            CHECKER,
            "checker failed",
        ),
        ("", "0", CHECKER, "no acceptance line"),
        (
            "STAGE_ACCEPTED stage=lowering entry=abs",
            "0",
            CHECKER,
            "no acceptance line",
        ),
        (
            "STAGE_ACCEPTED stage=source-to-evoir entry=abs_extra",
            "0",
            CHECKER,
            "no acceptance line",
        ),
        (
            "STAGE_ACCEPTED stage=source-to-evoir entry=abs\nextra",
            "0",
            CHECKER,
            "no acceptance line",
        ),
    ] {
        let work = new_directory();
        std::fs::create_dir(&*work).unwrap();
        let checker = work.join("checker.sh");
        std::fs::write(
            &checker,
            format!("#!/bin/sh\nprintf '%s\\n' '{reply}'\nexit {checker_exit}\n"),
        )
        .unwrap();
        std::fs::set_permissions(&checker, std::fs::Permissions::from_mode(0o700)).unwrap();
        let directory = work.join("proof");
        let output = run_proof(
            &directory,
            &checker,
            &["--core-entry=abs"],
            &fixture("musl-abs.c"),
            &[],
        );
        assert_refused(&output, &directory, driver_exit, reason);
    }
}

#[test]
fn source_outside_core_v1_is_refused() {
    let checker = lean_checker();
    for (text, reason) in [
        ("int f(int *p) { return *p; }", "outside core-v1"),
        (
            "int f(int x) { if (0) { asm(\"nop\"); } return x; }",
            "outside core-v1",
        ),
        (
            "int ext(int); int f(int x) { return ext(x); }",
            "outside core-v1",
        ),
        ("int g; int f(int x) { return x; }", "data object"),
        (
            "int f(int x) { return x; } int h(int x) { return x + 1; }",
            "add --core-entry=h",
        ),
    ] {
        let source = source_file(text);
        let directory = new_directory();
        let output = run_proof(&directory, &checker, &["--core-entry=f"], &source, &[]);
        assert_refused(&output, &directory, UNSUPPORTED, reason);
        assert!(
            !directory.exists(),
            "no proof input for an unsupported source"
        );
        std::fs::remove_file(source).unwrap();
    }
}

#[test]
fn proof_options_are_admitted_only_with_the_baseline_path() {
    let source = fixture("musl-abs.c");
    let directory = new_directory();
    let checker = lean_checker();
    for extra in [
        vec!["--core-entry=abs", "-O2"],
        // -Oeq-scalar requires the pinned Rust certificate checker.
        vec!["--core-entry=abs", "-Oeq-scalar"],
        vec!["--core-entry=abs", "--eq-proof-dir=/tmp/x"],
        vec!["--core-entry=abs", "--ub-checks=unchecked"],
        vec!["--core-entry=abs", "--frame-opt=paired-saves"],
        vec!["--core-entry=abs", "-fwrapv"],
        vec!["--core-entry=abs", "-frounding-math"],
        vec!["--core-entry=abs", "-fstack-protector-strong"],
        vec!["--core-entry=abs", "-ftrivial-auto-var-init=zero"],
        vec!["--core-entry=abs", "--proof-proposal=other=/dev/null"],
        vec![],
    ] {
        let output = run_proof(&directory, &checker, &extra, &source, &[]);
        assert_eq!(output.status.code(), Some(1));
        assert!(output.stdout.is_empty());
        assert!(!directory.exists());
    }
    for arguments in [
        vec!["--emit=asm", "--proof-checker=/x", "-O0", "-fno-builtin"],
        vec![
            "--emit=evoir",
            "--proof-required=/tmp/x",
            "--core-entry=abs",
            "-O0",
            "-fno-builtin",
        ],
    ] {
        let output = evocc(&arguments, &source, &[]);
        assert_eq!(output.status.code(), Some(1));
        assert!(output.stdout.is_empty());
    }

    // The proof directory must be new.
    std::fs::create_dir(&*directory).unwrap();
    let output = run_proof(&directory, &checker, &["--core-entry=abs"], &source, &[]);
    assert_refused(&output, &directory, INPUT, "cannot create");
}

#[test]
fn cc_actions_do_not_publish_outside_the_proof_command_contract() {
    for action in ["-S", "-c"] {
        let directory = new_directory();
        let destination = new_directory().with_extension("out");
        let output = evocc(
            &[
                action,
                "-o",
                destination.to_str().unwrap(),
                "--target=aarch64-unknown-linux-gnu",
                &format!("--proof-required={}", directory.display()),
                &format!("--proof-checker={}", lean_checker().display()),
                "--core-entry=abs",
                "-O0",
                "-fno-builtin",
            ],
            &fixture("musl-abs.c"),
            &[],
        );
        assert_eq!(
            output.status.code(),
            Some(1),
            "{action}\n{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(String::from_utf8_lossy(&output.stderr).contains("requires --emit=asm"));
        assert!(output.stdout.is_empty());
        assert!(!directory.exists());
        assert!(!destination.exists());
    }
}

#[test]
fn record_publication_failure_removes_the_assembly_output() {
    let directory = new_directory();
    let output = run_proof(
        &directory,
        &test_checker("changing-checker.sh"),
        &["--core-entry=abs"],
        &fixture("musl-abs.c"),
        &[
            ("EVOCC_TEST_LEAN_CHECKER", &lean_checker()),
            ("EVOCC_TEST_ACTION", Path::new("block-record")),
        ],
    );
    assert_refused(&output, &directory, INPUT, "cannot write");
    assert!(std::fs::symlink_metadata(directory.join("record.json")).is_err());
}

#[test]
fn selected_entries_keep_their_full_argument_domain() {
    for second in [3, 4] {
        let source = source_file(&format!(
            "static int g(int a, int b) {{ int result = a + b; return result; }}\n\
             int f(int a) {{ return g(a, 3) + g(a + 1, {second}); }}\n"
        ));
        let directory = new_directory();
        let output = run_proof(
            &directory,
            &lean_checker(),
            &["--core-entry=g", "--core-entry=f"],
            &source,
            &[],
        );
        assert!(
            output.status.success(),
            "second={second}\n{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let record = std::fs::read_to_string(directory.join("record.json")).unwrap();
        assert_record(
            &record,
            &[
                "source-to-evoir",
                "lowering",
                "allocation",
                "frame-emission",
            ],
        );
        std::fs::remove_file(source).unwrap();
    }
}

#[test]
fn selected_private_entry_is_retained_without_a_c_caller() {
    let source = source_file("static int entry(int a) { return a + 2; }\n");
    let directory = new_directory();
    let output = run_proof(
        &directory,
        &lean_checker(),
        &["--core-entry=entry"],
        &source,
        &[],
    );
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(directory.join("output.s").is_file());
    std::fs::remove_file(source).unwrap();
}

#[test]
fn copied_zero_branches_are_checked_to_final_assembly_text() {
    for predicate in ["==", "!="] {
        let source = source_file(&format!(
            "int entry(unsigned a) {{ if ((unsigned long)a {predicate} 0) return 3; return 7; }}\n"
        ));
        let (directory, _) = accept(&source, &["--core-entry=entry"]);
        let assembly = std::fs::read_to_string(directory.join("output.s")).unwrap();
        assert!(
            assembly.contains("cbz") || assembly.contains("cbnz"),
            "{assembly}"
        );
        std::fs::remove_file(source).unwrap();
    }
}

#[test]
fn changed_copied_zero_branches_are_rejected() {
    let source =
        source_file("int entry(unsigned a) { if ((unsigned long)a == 0) return 3; return 7; }\n");
    // Flip the edge polarity, or test the emitted zero constant instead of
    // the argument. Both are well-formed branches with different behavior.
    for (sed, changed) in [
        (r#"s/\["cb",false,/["cb",true,/"#, r#"["cb",true,"#),
        (
            r#"s/\["cb",false,\[0,"gpr32"\]/["cb",false,[2,"gpr32"]/"#,
            r#"["cb",false,[2,"gpr32"]"#,
        ),
    ] {
        let directory = new_directory();
        let output = run_changed(
            &directory,
            &["--core-entry=entry"],
            &source,
            "ssa postssa",
            sed,
        );
        assert_refused(
            &output,
            &directory,
            REJECTED,
            "stage lowering for entry `entry`",
        );
        let input = std::fs::read_to_string(directory.join("inputs/post-ssa-evomir.json")).unwrap();
        assert!(
            input.contains(changed),
            "the test checker must apply `{sed}`"
        );
    }
    std::fs::remove_file(source).unwrap();
}

fn guarded_division() -> PathBuf {
    repository().join("tests/fixtures/d06-guarded-division/evocc-demo-core-integer.c")
}

/// The arguments of the original D06 command, after the arguments that
/// `proof_arguments` adds.
const GUARDED_DIVISION: [&str; 4] = [
    "--target=aarch64-unknown-linux-gnu",
    "--color=never",
    "--core-entry=divide",
    "--core-entry=main",
];

/// D06: the signed overflow guard of `12 / divisor` is the 32-bit OR of two
/// `cset` results. The unused second parameter needs no physical copy.
/// Both entries are checked to the final assembly text.
#[test]
fn guarded_division_is_checked_to_final_assembly_text() {
    let (directory, record) = accept(&guarded_division(), &GUARDED_DIVISION);
    assert_eq!(record.matches("\"result\": \"ACCEPTED\"").count(), 10);
    for entry in ["divide", "main"] {
        for (stage, report) in [
            (
                "lowering",
                format!("STAGE_ACCEPTED stage=lowering entry={entry} scope=evoir-to-post-ssa-mir"),
            ),
            (
                "allocation",
                format!("STAGE_ACCEPTED stage=allocation entry={entry} functions=2"),
            ),
            (
                "frame-emission",
                format!("STAGE_ACCEPTED stage=frame-emission entry={entry} functions=2"),
            ),
            (
                "pipeline",
                format!("PIPELINE_ACCEPTED entry={entry} rewrites=0 functions=2"),
            ),
        ] {
            let checked =
                std::fs::read_to_string(directory.join(format!("checks/{stage}-{entry}.out")))
                    .unwrap();
            assert!(checked.starts_with(&report), "{stage} {entry}: {checked}");
        }
    }
}

/// D06 controls. Each change of one proof input is refused, and the driver
/// publishes nothing. The lowering changes trap for a divisor that reaches
/// the division, where the source returns `12 / divisor`. The allocation
/// changes read a register that holds no argument, use the numerator as the
/// divisor, or state a false entry hint.
#[test]
fn changed_guarded_division_inputs_are_rejected() {
    let lowering = "stage lowering for entry `divide`";
    let allocation = "stage allocation for entry `divide`";
    for (roles, sed, file, changed, stage) in [
        (
            "ssa postssa",
            r#"s/\["tb",false,/["tb",true,/"#,
            "post-ssa-evomir.json",
            r#"["tb",true,"#,
            lowering,
        ),
        (
            "ssa postssa",
            r#"s/\["b_cond",\[13,"flags"\],"eq"/["b_cond",[13,"flags"],"ne"/"#,
            "post-ssa-evomir.json",
            r#"["b_cond",[13,"flags"],"ne""#,
            lowering,
        ),
        (
            "ssa postssa",
            r#"s/"binary","orr"/"binary","and"/;s/\[20,"gpr32"\],4294967295\]/[20,"gpr32"],1]/"#,
            "post-ssa-evomir.json",
            r#""binary","and""#,
            lowering,
        ),
        (
            "ssa postssa",
            r#"s/\[17,"gpr32"\],2147483648\]/[17,"gpr32"],12]/;s/\[20,"gpr32"\],4294967295\]/[20,"gpr32"],1]/"#,
            "post-ssa-evomir.json",
            r#"[17,"gpr32"],12]"#,
            lowering,
        ),
        (
            "allocation",
            r#"s/\["cmp_imm",\["flags"\],\["gpr",0,"w"\],0,"w"\]/["cmp_imm",["flags"],["gpr",3,"w"],0,"w"]/"#,
            "allocation.json",
            r#"["cmp_imm",["flags"],["gpr",3,"w"],0,"w"]"#,
            allocation,
        ),
        (
            "allocation",
            r#"s/\["binary","sdiv",\["gpr",0,"w"\],\["gpr",1,"w"\],\["gpr",0,"w"\],"w"\]/["binary","sdiv",["gpr",0,"w"],["gpr",1,"w"],["gpr",1,"w"],"w"]/"#,
            "allocation.json",
            r#"["binary","sdiv",["gpr",0,"w"],["gpr",1,"w"],["gpr",1,"w"],"w"]"#,
            allocation,
        ),
        (
            "allocation",
            r#"s/\[0,\[\[\["gpr",0\],\[0,"gpr32"\]\]\]\]/[0,[[["gpr",1],[0,"gpr32"]]]]/"#,
            "allocation.json",
            r#"[0,[[["gpr",1],[0,"gpr32"]]]]"#,
            allocation,
        ),
    ] {
        let directory = new_directory();
        let output = run_changed(
            &directory,
            &GUARDED_DIVISION,
            &guarded_division(),
            roles,
            sed,
        );
        assert_refused(&output, &directory, REJECTED, stage);
        let input = std::fs::read_to_string(directory.join("inputs").join(file)).unwrap();
        assert!(
            input.contains(changed),
            "the test checker must apply `{sed}`"
        );
    }
}
