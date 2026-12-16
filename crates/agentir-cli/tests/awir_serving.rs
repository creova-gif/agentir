//! Serving-path end-to-end: `awir run --model` against a mock
//! OpenAI-compatible `/chat/completions` endpoint.
//!
//! Proves the generate-then-verify contract over real HTTP: the request
//! carries `response_format: json_schema`, returned text is re-encoded
//! through the bound vocab, and every token is checked against the live
//! mask — schema-violating output fails the run, it does not pass through.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::mpsc::{self, Receiver};
use std::thread;

const TOK: &str = r#"{"version":"1.0","truncation":null,"padding":null,"added_tokens":[],"normalizer":null,"pre_tokenizer":{"type":"WhitespaceSplit"},"post_processor":null,"decoder":null,"model":{"type":"WordLevel","unk_token":"<unk>","vocab":{"<unk>":0,"{\"name\":":1,"\"justin\"}":2,"123}":3}}}"#;

const SCHEMA: &str = r#"{"type":"object","properties":{"name":{"type":"string"}},"required":["name"],"additionalProperties":false}"#;

fn agentir() -> Command {
    Command::new(env!("CARGO_BIN_EXE_agentir"))
}

fn workdir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("agentir-serving-{tag}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn json_escape(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

/// One-shot mock OpenAI endpoint: answers every POST with `content` as
/// `choices[0].message.content` and ships each captured request line +
/// body over the channel. Returns (port, receiver).
fn mock_endpoint(content: &'static str) -> (u16, Receiver<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        for conn in listener.incoming() {
            let Ok(mut stream) = conn else { break };
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut request_line = String::new();
            if reader.read_line(&mut request_line).is_err() {
                continue;
            }
            let mut content_len = 0usize;
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).is_err() {
                    break;
                }
                let l = line.trim().to_ascii_lowercase();
                if l.is_empty() {
                    break;
                }
                if let Some(v) = l.strip_prefix("content-length:") {
                    content_len = v.trim().parse().unwrap_or(0);
                }
            }
            let mut body = vec![0u8; content_len];
            if reader.read_exact(&mut body).is_err() {
                continue;
            }
            let captured = format!("{}{}", request_line.trim(), String::from_utf8_lossy(&body));
            let _ = tx.send(captured);
            let resp_body = format!(
                r#"{{"id":"cmpl-mock","choices":[{{"index":0,"message":{{"role":"assistant","content":"{}"}},"finish_reason":"stop"}}]}}"#,
                json_escape(content)
            );
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{resp_body}",
                resp_body.len()
            );
            if stream.write_all(resp.as_bytes()).is_err() {
                break;
            }
        }
    });
    (port, rx)
}

/// Import the test schema into a .awir doc bound to the test vocab.
fn import_flow(dir: &Path) -> PathBuf {
    let schema = dir.join("schema.json");
    let flow = dir.join("flow.awir");
    std::fs::write(&schema, SCHEMA).unwrap();
    let out = agentir()
        .args([
            "awir",
            "import",
            schema.to_str().unwrap(),
            "--tokenizer",
            dir.join("tok.json").to_str().unwrap(),
            "--out",
            flow.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "import failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    flow
}

fn run_against(flow: &Path, dir: &Path, port: u16, extra: &[&str]) -> Output {
    let mut args = vec![
        "awir".to_string(),
        "run".to_string(),
        flow.to_str().unwrap().to_string(),
        "--tokenizer".to_string(),
        dir.join("tok.json").to_str().unwrap().to_string(),
        "--model".to_string(),
        "mock-m".to_string(),
        "--endpoint".to_string(),
        format!("http://127.0.0.1:{port}"),
        "--api-key-env".to_string(),
        String::new(),
        "--json".to_string(),
    ];
    args.extend(extra.iter().map(|s| s.to_string()));
    agentir().args(&args).output().unwrap()
}

#[test]
fn endpoint_run_mask_verifies_and_records_evidence() {
    let dir = workdir("ok");
    std::fs::write(dir.join("tok.json"), TOK).unwrap();
    let flow = import_flow(&dir);
    let (port, rx) = mock_endpoint("{\"name\": \"justin\"}");
    let evid = dir.join("evid.awir");

    let out = run_against(
        &flow,
        &dir,
        port,
        &["--evidence-out", evid.to_str().unwrap()],
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        out.status.success(),
        "run failed rc={:?}\nstdout:{stdout}\nstderr:{stderr}",
        out.status.code()
    );
    assert!(
        stdout.contains("\"executed\""),
        "no trace in stdout: {stdout}"
    );
    assert!(stdout.contains("justin"), "model output missing: {stdout}");

    // The serving request must carry the structured-output contract.
    let captured = rx.recv_timeout(std::time::Duration::from_secs(5)).unwrap();
    assert!(
        captured.contains("POST /chat/completions"),
        "unexpected request line: {captured}"
    );
    assert!(
        captured.contains("json_schema"),
        "response_format missing: {captured}"
    );

    // Evidence trail: the run appended an agentir-exec record.
    let evid_text = std::fs::read_to_string(&evid).unwrap();
    assert!(
        evid_text.contains("agentir-exec"),
        "no evidence record: {evid_text}"
    );

    // Generator provenance: the record names the provider contract,
    // never credentials.
    assert!(
        evid_text.contains("\"openai_chat_completions\""),
        "generator kind missing: {evid_text}"
    );
    assert!(
        evid_text.contains("mock-m") && evid_text.contains("json_schema"),
        "generator model/mode missing: {evid_text}"
    );
    assert!(
        !evid_text.contains("api_key") && !evid_text.contains("OPENAI_API_KEY"),
        "credentials leaked into evidence: {evid_text}"
    );
}

#[test]
fn endpoint_run_rejects_schema_violating_tokens() {
    let dir = workdir("bad");
    std::fs::write(dir.join("tok.json"), TOK).unwrap();
    let flow = import_flow(&dir);
    // name: integer violates the schema (string required) — token 3 is
    // `123}`, which encodes cleanly but must be masked at the value slot.
    let (port, _rx) = mock_endpoint("{\"name\": 123}");

    let out = run_against(&flow, &dir, port, &[]);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        !out.status.success(),
        "schema-violating output must not pass: {}",
        String::from_utf8_lossy(&out.stdout)
    );
    assert!(
        stderr.contains("MASKED"),
        "expected mask rejection: {stderr}"
    );
}
