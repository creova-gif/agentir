//! Real-tokenizer smoke test — gated on AGENTIR_TOKENIZER_JSON pointing
//! at a tokenizer.json (e.g. Qwen2.5). Not run in CI by default.
//!
//!   AGENTIR_TOKENIZER_JSON=/tmp/qwen25-tokenizer.json \
//!     cargo test -p agentir-core --test hf_smoke -- --ignored

use std::time::Instant;

use agentir_core::{compile_schema, HfVocab, MaskProvider, Vocab};

#[test]
#[ignore]
fn qwen_vocab_mask_smoke() {
    let path = std::env::var("AGENTIR_TOKENIZER_JSON")
        .expect("set AGENTIR_TOKENIZER_JSON to a tokenizer.json path");
    let t0 = Instant::now();
    let vocab = HfVocab::from_file(&path).expect("tokenizer load");
    eprintln!("vocab load: {:?} ({} tokens)", t0.elapsed(), vocab.len());

    let schema = r#"{"type":"object","properties":{
        "name":{"type":"string"},
        "age":{"type":"integer"},
        "role":{"enum":["admin","user"]},
        "tags":{"type":"array","items":{"type":"string"}}
    },"required":["name","age"]}"#;
    let node = compile_schema(schema).unwrap();

    let mut p = MaskProvider::new(&node, vocab);

    // Walk a valid document token-by-token is impractical without the
    // model; instead feed the doc's text directly and check masks along
    // the way at lexeme boundaries we choose.
    let mut fed = String::new();
    for chunk in [
        "{", "\"name", "\": \"", "ada", "\"", ", \"age", "\": ", "3", "0", ",",
    ] {
        fed.push_str(chunk);
        p.feed_text(chunk).unwrap();
        let t = Instant::now();
        let m = p.mask();
        let n_allowed = m.iter_allowed().count();
        eprintln!(
            "after {:?}: {} tokens allowed, mask took {:?}, complete={}",
            fed,
            n_allowed,
            t.elapsed(),
            p.is_complete()
        );
        assert!(n_allowed > 0 || p.is_complete(), "dead mask at {fed}");
    }
}
