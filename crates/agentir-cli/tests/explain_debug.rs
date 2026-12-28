//! Mask debugger e2e: `agentir explain` per-position reasons on ≥3
//! schema shapes — closed object with required fields, typed array,
//! and a patternProperties/additionalProperties map.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

const TOK: &str = r#"{"version":"1.0","truncation":null,"padding":null,"added_tokens":[],"normalizer":null,"pre_tokenizer":{"type":"WhitespaceSplit"},"post_processor":null,"decoder":null,"model":{"type":"WordLevel","unk_token":"<unk>","vocab":{"<unk>":0,"{\"name\":":1,"\"justin\"}":2,"123}":3}}}"#;

const OBJ_SCHEMA: &str = r#"{"type":"object","properties":{"name":{"type":"string"}},"required":["name"],"additionalProperties":false}"#;
const ARR_SCHEMA: &str = r#"{"type":"array","items":{"type":"integer"},"minItems":1,"maxItems":3}"#;
const MAP_SCHEMA: &str = r#"{"type":"object","patternProperties":{"^x-":{"type":"string"}},"additionalProperties":{"type":"integer"}}"#;

fn agentir() -> Command {
    Command::new(env!("CARGO_BIN_EXE_agentir"))
}

fn workdir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("agentir-explain-{tag}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn compile(dir: &Path, name: &str, schema: &str) -> PathBuf {
    let src = dir.join(format!("{name}.json"));
    let air = dir.join(format!("{name}.air"));
    std::fs::write(&src, schema).unwrap();
    let out = agentir()
        .args([
            "compile",
            src.to_str().unwrap(),
            "--tokenizer",
            dir.join("tok.json").to_str().unwrap(),
            "-o",
            air.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "compile failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    air
}

fn explain(dir: &Path, air: &Path, extra: &[&str]) -> Output {
    let mut args = vec![
        "explain".to_string(),
        air.to_str().unwrap().to_string(),
        "--tokenizer".to_string(),
        dir.join("tok.json").to_str().unwrap().to_string(),
    ];
    args.extend(extra.iter().map(|s| s.to_string()));
    agentir().args(&args).output().unwrap()
}

fn fixture(tag: &str) -> PathBuf {
    let dir = workdir(tag);
    std::fs::write(dir.join("tok.json"), TOK).unwrap();
    dir
}

#[test]
fn closed_object_start_and_value_position() {
    let dir = fixture("obj");
    let air = compile(&dir, "obj", OBJ_SCHEMA);

    // Start: only the object-opening token survives; the integer token
    // is blocked with a named reason.
    let out = explain(&dir, &air, &["--token", "3"]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success(), "{stdout}");
    assert!(
        stdout.contains("expecting value: object{name*}"),
        "{stdout}"
    );
    assert!(stdout.contains("token 3"), "{stdout}");
    assert!(stdout.contains("BLOCKED"), "{stdout}");
    assert!(stdout.contains("non-integer"), "{stdout}");

    // Per-position: after `{"name":` the value slot expects a string;
    // the string token is ALLOWED, the integer token is named out.
    let out = explain(&dir, &air, &["--prefix", "{\"name\":", "--token", "2"]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("expecting value for key \"name\": string"),
        "{stdout}"
    );
    assert!(stdout.contains("ALLOWED"), "{stdout}");

    let out = explain(&dir, &air, &["--prefix", "{\"name\":", "--token", "3"]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("BLOCKED"), "{stdout}");
    assert!(stdout.contains("non-integer expected"), "{stdout}");

    // Key position: required-outstanding is reported.
    let out = explain(&dir, &air, &["--prefix", "{", "--token", "3"]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("expecting key"), "{stdout}");
    assert!(stdout.contains("required outstanding: [name]"), "{stdout}");
    assert!(stdout.contains("object-key-or-}"), "{stdout}");
}

#[test]
fn typed_array_position() {
    let dir = fixture("arr");
    let air = compile(&dir, "arr", ARR_SCHEMA);

    let out = explain(&dir, &air, &[]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("expecting value: array of integer"),
        "{stdout}"
    );

    // `{` cannot start an array — reason names the divergence.
    let out = explain(&dir, &air, &["--token", "1"]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("BLOCKED"), "{stdout}");
    assert!(stdout.contains("non-object expected"), "{stdout}");
}

#[test]
fn map_object_routes_keys_and_reports_pattern_type() {
    let dir = fixture("map");
    let air = compile(&dir, "map", MAP_SCHEMA);

    let out = explain(&dir, &air, &[]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("pattern /^x-/"), "{stdout}");
    assert!(stdout.contains("additional:integer"), "{stdout}");

    // Key "x-a" matches ^x- → its value slot expects a string.
    let out = explain(&dir, &air, &["--prefix", "{\"x-a\":", "--token", "2"]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("expecting value for key \"x-a\": string"),
        "{stdout}"
    );
    assert!(stdout.contains("ALLOWED"), "{stdout}");

    // An integer under an ^x- key is blocked — the pattern's string
    // type is the named constraint.
    let out = explain(&dir, &air, &["--prefix", "{\"x-a\":", "--token", "3"]);
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("BLOCKED"), "{stdout}");
}
