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
    accept_with(source, extra, false)
}

/// With `kept_extension`, the program has a sign extension of a block parameter.
/// The proof path keeps it and the ordinary compiler replaces it with a move.
fn accept_with(source: &Path, extra: &[&str], kept_extension: bool) -> (Scratch, String) {
    let directory = new_directory();
    let output = run_proof(&directory, &lean_checker(), extra, source, &[]);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{stderr}");
    assert!(stderr.contains(SCOPE));

    // The proof mode changes no byte of the assembly, except for the sign extension
    // of a block parameter, which the checker has no range fact to remove.
    let ordinary = evocc(&["--emit=asm", "-O0", "-fno-builtin"], source, &[]);
    assert!(ordinary.status.success());
    let published = String::from_utf8(output.stdout.clone()).unwrap();
    let ordinary = String::from_utf8(ordinary.stdout).unwrap();
    if kept_extension {
        assert!(published.contains("sxtw") && !ordinary.contains("sxtw"));
        assert_eq!(published.lines().count(), ordinary.lines().count());
    } else {
        assert_eq!(published, ordinary);
    }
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
    accept_text_with(text, entries, false)
}

fn accept_text_with(text: &str, entries: &[&str], kept_extension: bool) -> (Scratch, String) {
    let source = source_file(text);
    let arguments: Vec<String> = entries
        .iter()
        .map(|e| format!("--core-entry={e}"))
        .collect();
    let arguments: Vec<&str> = arguments.iter().map(String::as_str).collect();
    let (directory, record) = accept_with(&source, &arguments, kept_extension);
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

/// The selector keeps the sign extension of a join of two constants on the
/// proof path, so the checker sees the extension that the source has. The ordinary
/// compiler replaces it with a move.
#[test]
fn a_conditional_of_constants_may_widen() {
    accept_text_with("long f(int a) { return a ? 1 : 0; }\n", &["f"], true);
    accept_text_with(
        "long g(int a, int b) { long r = (a < b) ? 1 : 0; return r; }\n",
        &["g"],
        true,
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
