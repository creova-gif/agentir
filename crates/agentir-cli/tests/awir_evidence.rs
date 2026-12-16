//! Evidence-trail lifecycle end-to-end: `awir run --evidence-out`
//! accumulates `agentir-exec/0.1` records across runs, `validate` still
//! accepts the doc, `compact` folds older records into a tombstone, and
//! `export-evidence` emits JSONL. Uses the deterministic first-allowed
//! generator — no provider needed.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const TOK: &str = r#"{"version":"1.0","truncation":null,"padding":null,"added_tokens":[],"normalizer":null,"pre_tokenizer":{"type":"WhitespaceSplit"},"post_processor":null,"decoder":null,"model":{"type":"WordLevel","unk_token":"<unk>","vocab":{"<unk>":0,"{\"name\":":1,"\"justin\"}":2,"123}":3}}}"#;

const SCHEMA: &str = r#"{"type":"object","properties":{"name":{"type":"string"}},"required":["name"],"additionalProperties":false}"#;

fn agentir() -> Command {
    Command::new(env!("CARGO_BIN_EXE_agentir"))
}

fn workdir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("agentir-evidence-{tag}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn run_ok(args: &[&str]) -> Output {
    let out = agentir().args(args).output().unwrap();
    assert!(
        out.status.success(),
        "{args:?} failed rc={:?}\nstdout:{}\nstderr:{}",
        out.status.code(),
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    out
}

fn import_flow(dir: &Path) -> PathBuf {
    let schema = dir.join("schema.json");
    let flow = dir.join("flow.awir");
    std::fs::write(&schema, SCHEMA).unwrap();
    run_ok(&[
        "awir",
        "import",
        schema.to_str().unwrap(),
        "--tokenizer",
        dir.join("tok.json").to_str().unwrap(),
        "--out",
        flow.to_str().unwrap(),
    ]);
    flow
}

/// Deterministic run (first-allowed generator) appending an evidence
/// record to `out` — returns nothing; the doc at `out` carries it.
fn run_recording(flow: &Path, dir: &Path, out: &Path, run_id: Option<&str>) {
    let mut args = vec![
        "awir".to_string(),
        "run".to_string(),
        flow.to_str().unwrap().to_string(),
        "--tokenizer".to_string(),
        dir.join("tok.json").to_str().unwrap().to_string(),
        "--evidence-out".to_string(),
        out.to_str().unwrap().to_string(),
    ];
    if let Some(id) = run_id {
        args.push("--run-id".to_string());
        args.push(id.to_string());
    }
    run_ok(&args.iter().map(|s| s.as_str()).collect::<Vec<_>>());
}

fn count_records(doc_text: &str) -> usize {
    doc_text.matches("\"agentir-exec/0.1\"").count()
}

#[test]
fn evidence_records_accumulate_compact_and_export() {
    let dir = workdir("life");
    std::fs::write(dir.join("tok.json"), TOK).unwrap();
    let flow = import_flow(&dir);

    // Two conformant runs, second reading the first's evidence doc —
    // records must accumulate at the JSON level.
    let e1 = dir.join("e1.awir");
    let e2 = dir.join("e2.awir");
    run_recording(&flow, &dir, &e1, Some("run-1"));
    run_recording(&e1, &dir, &e2, Some("run-2"));

    let e2_text = std::fs::read_to_string(&e2).unwrap();
    assert_eq!(
        count_records(&e2_text),
        2,
        "records must accumulate: {e2_text}"
    );
    assert!(
        e2_text.contains("run-1") && e2_text.contains("run-2"),
        "run_id provenance missing: {e2_text}"
    );
    assert!(
        e2_text.contains("\"first_allowed\""),
        "generator provenance missing: {e2_text}"
    );

    // The doc with accumulated records still validates.
    run_ok(&["awir", "validate", e2.to_str().unwrap()]);

    // Compact: keep 1, fold the other into a tombstone — nothing lost.
    let compacted = dir.join("compacted.awir");
    run_ok(&[
        "awir",
        "compact",
        e2.to_str().unwrap(),
        "--keep",
        "1",
        "--out",
        compacted.to_str().unwrap(),
    ]);
    let c_text = std::fs::read_to_string(&compacted).unwrap();
    assert!(
        c_text.contains("agentir-exec-compaction"),
        "tombstone missing: {c_text}"
    );
    assert_eq!(
        count_records(&c_text),
        1,
        "exactly one live record must survive --keep 1: {c_text}"
    );
    assert!(
        c_text.contains("run-2"),
        "newest record must survive: {c_text}"
    );

    // Export: JSONL, one record per line, tombstone included.
    let jsonl = dir.join("evidence.jsonl");
    run_ok(&[
        "awir",
        "export-evidence",
        compacted.to_str().unwrap(),
        "--out",
        jsonl.to_str().unwrap(),
    ]);
    let jsonl_text = std::fs::read_to_string(&jsonl).unwrap();
    let lines: Vec<&str> = jsonl_text
        .lines()
        .filter(|l| !l.trim().is_empty())
        .collect();
    assert_eq!(
        lines.len(),
        2,
        "expected tombstone + live record in JSONL: {lines:?}"
    );
    for line in &lines {
        let v: serde_json::Value = serde_json::from_str(line).expect("each JSONL line is a record");
        assert!(
            v.get("record").is_some(),
            "line lacks a record kind: {line}"
        );
    }
}

#[test]
fn openai_tools_roundtrips_through_tool_call() {
    let dir = workdir("tools");
    std::fs::write(dir.join("tok.json"), TOK).unwrap();
    let tools = dir.join("tools.json");
    std::fs::write(
        &tools,
        r#"{"tools":[{"type":"function","function":{"name":"lookup","description":"look up","parameters":{"type":"object","properties":{"id":{"type":"integer"}},"required":["id"],"additionalProperties":false}}}]}"#,
    )
    .unwrap();
    let flow = dir.join("tools.awir");
    run_ok(&[
        "awir",
        "import",
        tools.to_str().unwrap(),
        "--from",
        "openai-tools",
        "--tokenizer",
        dir.join("tok.json").to_str().unwrap(),
        "--out",
        flow.to_str().unwrap(),
    ]);
    let exported = dir.join("tools-out.json");
    run_ok(&[
        "awir",
        "export",
        flow.to_str().unwrap(),
        "--to",
        "openai-tools",
        "--out",
        exported.to_str().unwrap(),
    ]);
    let spec: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&exported).unwrap()).unwrap();
    let names: Vec<&str> = spec["tools"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|t| t.pointer("/function/name").and_then(|n| n.as_str()))
        .collect();
    assert_eq!(names, ["lookup"], "roundtripped tools: {spec}");
}

#[test]
fn failed_run_records_too() {
    let dir = workdir("fail");
    std::fs::write(dir.join("tok.json"), TOK).unwrap();
    let flow = import_flow(&dir);

    // A replay whose token is MASKED must still produce a record —
    // a trail of successes only would be self-serving. `123}` encodes
    // cleanly but is masked at the string-value slot.
    let trace = dir.join("bad.trace");
    std::fs::write(&trace, "3\n").unwrap();
    let evid = dir.join("fail.awir");
    let out = agentir()
        .args([
            "awir",
            "run",
            flow.to_str().unwrap(),
            "--tokenizer",
            dir.join("tok.json").to_str().unwrap(),
            "--replay",
            trace.to_str().unwrap(),
            "--evidence-out",
            evid.to_str().unwrap(),
            "--run-id",
            "bad-run",
        ])
        .output()
        .unwrap();
    assert!(
        !out.status.success(),
        "masked replay must fail: {}",
        String::from_utf8_lossy(&out.stdout)
    );
    let text = std::fs::read_to_string(&evid).unwrap();
    assert!(
        text.contains("agentir-exec") && text.contains("bad-run"),
        "failure must leave a record: {text}"
    );
    assert!(
        text.contains("\"violated\"") || text.contains("\"failed\""),
        "record must not claim conformant: {text}"
    );
}
