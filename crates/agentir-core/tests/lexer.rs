//! Incremental lexer tests — partial-token buffering, escapes, numbers.

use agentir_core::lexer::{Lexer, Pending};
use agentir_core::machine::Lexeme;

fn feed_all(chunks: &[&str]) -> Result<Vec<Lexeme>, agentir_core::DecodeError> {
    let mut lx = Lexer::new();
    let mut out = vec![];
    for c in chunks {
        out.extend(lx.feed(c.as_bytes())?);
    }
    Ok(out)
}

#[test]
fn punct_and_ws() {
    let out = feed_all(&[" { \n\t: , } [ ] "]).unwrap();
    assert_eq!(
        out,
        vec![
            Lexeme::LBrace,
            Lexeme::Colon,
            Lexeme::Comma,
            Lexeme::RBrace,
            Lexeme::LBracket,
            Lexeme::RBracket,
        ]
    );
}

#[test]
fn string_split_across_feeds() {
    let mut lx = Lexer::new();
    assert!(lx.feed(b"\"he").unwrap().is_empty());
    assert_eq!(lx.pending(), Pending::Str);
    let out = lx.feed(b"llo\"").unwrap();
    assert_eq!(out, vec![Lexeme::Str("hello".into())]);
    assert_eq!(lx.pending(), Pending::None);
}

#[test]
fn string_emits_on_close() {
    let out = feed_all(&["\"hello\""]).unwrap();
    assert_eq!(out, vec![Lexeme::Str("hello".into())]);
}

#[test]
fn string_content_and_escapes() {
    let out = feed_all(&["\"a\\nb\\u0041\\\"\""]).unwrap();
    assert_eq!(out, vec![Lexeme::Str("a\nbA\"".into())]);
}

#[test]
fn surrogate_pair_decodes() {
    let out = feed_all(&["\"\\uD83D\\uDE00\""]).unwrap();
    assert_eq!(out, vec![Lexeme::Str("\u{1F600}".into())]);
}

#[test]
fn lone_surrogate_rejected() {
    assert!(feed_all(&["\"\\uD83Dx\""]).is_err());
    assert!(feed_all(&["\"\\uDE00\""]).is_err());
}

#[test]
fn bad_escape_and_control_char_rejected() {
    assert!(feed_all(&["\"a\\x\""]).is_err());
    assert!(feed_all(&["\"a\u{1}b\""]).is_err());
}

#[test]
fn integer_split_and_delimiters() {
    let mut lx = Lexer::new();
    assert!(lx.feed(b"12").unwrap().is_empty());
    assert_eq!(lx.pending(), Pending::Int("12".into()));
    let out = lx.feed(b",}").unwrap();
    assert_eq!(out, vec![Lexeme::Int(12), Lexeme::Comma, Lexeme::RBrace]);
    assert_eq!(lx.pending(), Pending::None);
}

#[test]
fn negative_integer() {
    let out = feed_all(&["-42,"]).unwrap();
    assert_eq!(out, vec![Lexeme::Int(-42), Lexeme::Comma]);
}

#[test]
fn malformed_numbers_rejected() {
    assert!(feed_all(&["01,"]).is_err()); // leading zero
    assert!(feed_all(&["1.", "x"]).is_err()); // `.` needs a digit next
    assert!(feed_all(&["1e,"]).is_err()); // `e` needs digit/sign
    assert!(feed_all(&["1e+,"]).is_err()); // sign needs a digit
    assert!(feed_all(&["-"]).is_ok()); // pending prefix is fine...
    assert!(feed_all(&["-x"]).is_err()); // ...but a letter kills it
    assert!(feed_all(&["12a"]).is_err()); // letter after digits = literal start... no —
                                          // `a` isn't t/f/n → lex err
    assert!(feed_all(&["99999999999999999999,"]).is_err()); // i64 overflow
}

#[test]
fn float_literals() {
    for (src, repr) in [
        ("1.5,", "1.5"),
        ("-2.5e3]", "-2.5e3"),
        ("0.25 ", "0.25"),
        ("1e-2,", "1e-2"),
        ("3.14E+10}", "3.14E+10"),
    ] {
        let out = feed_all(&[src]).unwrap();
        assert_eq!(out[0], Lexeme::Float(repr.to_string()), "{src}");
    }
    // Int still emits for integer-shaped literals
    assert_eq!(feed_all(&["42,"]).unwrap()[0], Lexeme::Int(42));
}

#[test]
fn true_false_null_literals() {
    let out = feed_all(&["true,false,null,"]).unwrap();
    assert_eq!(
        out,
        vec![
            Lexeme::Bool(true),
            Lexeme::Comma,
            Lexeme::Bool(false),
            Lexeme::Comma,
            Lexeme::Null,
            Lexeme::Comma
        ]
    );
}

#[test]
fn literals_rejected() {
    assert!(feed_all(&["nul,"]).is_err()); // truncated
    assert!(feed_all(&["truex"]).is_err()); // `x` not a valid continuation
    assert!(feed_all(&["truely"]).is_err());
    // pending literal buffers across chunks
    let mut lx = Lexer::new();
    assert!(lx.feed(b"tr").unwrap().is_empty());
    assert_eq!(lx.pending(), Pending::Lit("tr".into()));
    let out = lx.feed(b"ue ").unwrap();
    assert_eq!(out, vec![Lexeme::Bool(true)]);
}

#[test]
fn unterminated_string_stays_pending() {
    let mut lx = Lexer::new();
    lx.feed(b"\"abc").unwrap();
    assert_eq!(lx.pending(), Pending::Str);
    // machine-level eof() reports IncompleteOutput; lexer just pends.
}
