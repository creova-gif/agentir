//! Incremental JSON lexer — byte stream → lexemes.
//!
//! Tokens (BPE pieces) routinely split lexemes: `"na`, `12`, `-`, `"}`.
//! The lexer buffers partial lexemes across `feed()` calls and only emits
//! *completed* lexemes. It validates escape syntax and number shape
//! eagerly so malformed continuations are rejected at the earliest token.
//!
//! Dialect note: floats and the `true`/`false`/`null` literals are
//! supported. Number shape is validated eagerly — `.`, `e`, and exponent
//! signs must appear in JSON-legal positions; literals are prefix-checked
//! per byte.

use std::hash::{Hash, Hasher};

use crate::error::DecodeError;
use crate::machine::Lexeme;

/// What the lexer is holding between tokens.
#[derive(Debug, Clone, PartialEq)]
pub enum Pending {
    /// Clean lexeme boundary — nothing buffered.
    None,
    /// Inside a string literal (raw bytes buffered, not yet decoded).
    Str,
    /// Inside a number literal; raw text so far (e.g. `-12`, `1.5e3`).
    Int(String),
    /// Inside a `true`/`false`/`null` literal; raw text so far.
    Lit(String),
}

#[derive(Debug, Clone, PartialEq)]
enum Esc {
    None,
    Backslash,
    /// Inside `\uXXXX`; `n` hex digits consumed so far.
    Unicode {
        n: u32,
    },
}

#[derive(Debug, Clone, PartialEq)]
enum State {
    Clean,
    Str { raw: Vec<u8>, esc: Esc },
    Num { text: String },
    Lit { text: String },
}

/// Where the byte-level number recognizer currently sits. `Whole` means
/// the integer part; the rest track `.`/`e` sections. Completion is only
/// legal from `Whole` (integer), `Frac`, or `ExpDigits` (float).
#[derive(Debug, Clone, PartialEq)]
enum NumPart {
    /// Integer digits so far; `zero` marks the leading-zero position
    /// (`0` may not be followed by another digit).
    Whole { zero: bool },
    /// Just consumed `.` — next byte must be a digit.
    FracDot,
    /// Fraction digits seen.
    Frac,
    /// Just consumed `e`/`E` — next byte must be sign or digit.
    ExpMark,
    /// Consumed exponent sign — next byte must be a digit.
    ExpSign,
    /// Exponent digits seen.
    ExpDigits,
}

/// Escape-parser position inside a pending string — public summary of
/// the private `Esc` state, used by the canonical state key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StrEsc {
    None,
    Backslash,
    /// Inside `\uXXXX`; digits consumed so far.
    Unicode(u32),
}

/// Incremental lexer. Cheap to clone — the mask compiler clones it per
/// candidate token during viability simulation.
#[derive(Debug, Clone)]
pub struct Lexer {
    state: State,
}

impl Default for Lexer {
    fn default() -> Self {
        Self::new()
    }
}

impl Lexer {
    pub fn new() -> Self {
        Self {
            state: State::Clean,
        }
    }

    /// Feed bytes; returns lexemes completed by this chunk. Partial
    /// lexemes stay buffered. Lexical errors are `DeadEnd`-class: the
    /// byte stream cannot be part of a valid document.
    pub fn feed(&mut self, bytes: &[u8]) -> Result<Vec<Lexeme>, DecodeError> {
        let mut out = Vec::new();
        let mut i = 0;
        while i < bytes.len() {
            let b = bytes[i];
            match &mut self.state {
                State::Clean => match b {
                    b' ' | b'\t' | b'\n' | b'\r' => i += 1,
                    b'{' => {
                        out.push(Lexeme::LBrace);
                        i += 1;
                    }
                    b'}' => {
                        out.push(Lexeme::RBrace);
                        i += 1;
                    }
                    b'[' => {
                        out.push(Lexeme::LBracket);
                        i += 1;
                    }
                    b']' => {
                        out.push(Lexeme::RBracket);
                        i += 1;
                    }
                    b':' => {
                        out.push(Lexeme::Colon);
                        i += 1;
                    }
                    b',' => {
                        out.push(Lexeme::Comma);
                        i += 1;
                    }
                    b'"' => {
                        self.state = State::Str {
                            raw: Vec::new(),
                            esc: Esc::None,
                        };
                        i += 1;
                    }
                    b'-' | b'0'..=b'9' => {
                        self.state = State::Num {
                            text: (b as char).to_string(),
                        };
                        // do not consume: Num state validates the first
                        // char's legality on the next iteration? No —
                        // first char is always legal; consume it.
                        i += 1;
                    }
                    b't' | b'f' | b'n' => {
                        self.state = State::Lit {
                            text: (b as char).to_string(),
                        };
                        i += 1;
                    }
                    _ => return Err(lex_err("unexpected byte outside value")),
                },
                State::Num { text } => {
                    match num_part(text) {
                        NumPart::Whole { zero } => match b {
                            b'0'..=b'9' => {
                                let digits = text.strip_prefix('-').unwrap_or(text);
                                // JSON: no leading zeros; i64 bounds the
                                // integer part's digit count (floats with
                                // longer int parts reject too — f64 can't
                                // represent them anyway).
                                if zero || digits.len() >= 19 {
                                    return Err(lex_err("malformed integer literal"));
                                }
                                text.push(b as char);
                                i += 1;
                            }
                            b'.' | b'e' | b'E' => {
                                text.push(b as char);
                                i += 1;
                            }
                            _ => {
                                let n: i64 = text
                                    .parse()
                                    .map_err(|_| lex_err("integer literal out of range"))?;
                                out.push(Lexeme::Int(n));
                                self.state = State::Clean;
                                // no i += 1 — reprocess b
                            }
                        },
                        NumPart::FracDot => {
                            if !b.is_ascii_digit() {
                                return Err(lex_err("digit expected after `.`"));
                            }
                            text.push(b as char);
                            i += 1;
                        }
                        NumPart::Frac => match b {
                            b'0'..=b'9' | b'e' | b'E' => {
                                text.push(b as char);
                                i += 1;
                            }
                            _ => {
                                out.push(Lexeme::Float(text.clone()));
                                self.state = State::Clean;
                            }
                        },
                        NumPart::ExpMark => match b {
                            b'0'..=b'9' | b'+' | b'-' => {
                                text.push(b as char);
                                i += 1;
                            }
                            _ => return Err(lex_err("digit or sign expected after `e`")),
                        },
                        NumPart::ExpSign => {
                            if !b.is_ascii_digit() {
                                return Err(lex_err("digit expected after exponent sign"));
                            }
                            text.push(b as char);
                            i += 1;
                        }
                        NumPart::ExpDigits => match b {
                            b'0'..=b'9' => {
                                text.push(b as char);
                                i += 1;
                            }
                            _ => {
                                out.push(Lexeme::Float(text.clone()));
                                self.state = State::Clean;
                            }
                        },
                    }
                }
                State::Lit { text } => {
                    if b.is_ascii_alphabetic() {
                        text.push(b as char);
                        if !["true", "false", "null"]
                            .iter()
                            .any(|l| l.starts_with(text.as_str()))
                        {
                            return Err(lex_err("unknown literal"));
                        }
                        i += 1;
                    } else {
                        match text.as_str() {
                            "true" => out.push(Lexeme::Bool(true)),
                            "false" => out.push(Lexeme::Bool(false)),
                            "null" => out.push(Lexeme::Null),
                            // Prefix-checked per push, so only a strict
                            // prefix can land here (e.g. `tru` + `,`).
                            _ => return Err(lex_err("truncated literal")),
                        }
                        self.state = State::Clean;
                        // no i += 1 — reprocess b
                    }
                }
                State::Str { raw, esc } => match esc {
                    Esc::None => match b {
                        b'"' => {
                            let s = decode_string(raw)?;
                            out.push(Lexeme::Str(s));
                            self.state = State::Clean;
                            i += 1;
                        }
                        b'\\' => {
                            *esc = Esc::Backslash;
                            raw.push(b);
                            i += 1;
                        }
                        0x00..=0x1f => return Err(lex_err("control char in string")),
                        _ => {
                            raw.push(b);
                            i += 1;
                        }
                    },
                    Esc::Backslash => match b {
                        b'"' | b'\\' | b'/' | b'b' | b'f' | b'n' | b'r' | b't' | b'u' => {
                            *esc = if b == b'u' {
                                Esc::Unicode { n: 0 }
                            } else {
                                Esc::None
                            };
                            raw.push(b);
                            i += 1;
                        }
                        _ => return Err(lex_err("invalid escape sequence")),
                    },
                    Esc::Unicode { n } => {
                        if !b.is_ascii_hexdigit() {
                            return Err(lex_err("bad \\u escape"));
                        }
                        *n += 1;
                        raw.push(b);
                        i += 1;
                        if *n == 4 {
                            *esc = Esc::None;
                        }
                    }
                },
            }
        }
        Ok(out)
    }

    /// Buffered partial lexeme, if any.
    pub fn pending(&self) -> Pending {
        match &self.state {
            State::Clean => Pending::None,
            State::Num { text } => Pending::Int(text.clone()),
            State::Lit { text } => Pending::Lit(text.clone()),
            State::Str { .. } => Pending::Str,
        }
    }

    /// Inside a string literal: the raw buffered bytes (escape-encoded,
    /// not yet decoded) and the escape-parser position. `None` otherwise.
    /// Used by the canonical state key — see docs/architecture/MASK_TABLE.md.
    pub fn str_state(&self) -> Option<(&[u8], StrEsc)> {
        match &self.state {
            State::Str { raw, esc } => {
                let e = match esc {
                    Esc::None => StrEsc::None,
                    Esc::Backslash => StrEsc::Backslash,
                    Esc::Unicode { n } => StrEsc::Unicode(*n),
                };
                Some((raw, e))
            }
            _ => None,
        }
    }

    /// Decoded content of a pending string, excluding a trailing
    /// incomplete escape (whose parser position is keyed separately via
    /// `StrEsc`). Escape-free prefixes return the raw bytes unchanged.
    /// Used by the canonical state key's decoded-prefix quotient — see
    /// docs/architecture/MASK_TABLE.md.
    pub(crate) fn decoded_str_prefix(&self) -> Option<Vec<u8>> {
        let (raw, esc) = self.str_state()?;
        let cut = match esc {
            StrEsc::None => 0,
            StrEsc::Backslash => 1,
            StrEsc::Unicode(n) => 2 + n as usize,
        };
        let body = &raw[..raw.len() - cut];
        if !body.contains(&b'\\') {
            return Some(body.to_vec());
        }
        Some(decode_prefix_bytes(body))
    }

    /// Stable hash of the buffered state — cache key component.
    pub fn fingerprint(&self) -> u64 {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        match &self.state {
            State::Clean => 0u8.hash(&mut h),
            State::Num { text } => {
                1u8.hash(&mut h);
                text.hash(&mut h);
            }
            State::Lit { text } => {
                3u8.hash(&mut h);
                text.hash(&mut h);
            }
            State::Str { raw, esc } => {
                2u8.hash(&mut h);
                raw.hash(&mut h);
                match esc {
                    Esc::None => 0u8.hash(&mut h),
                    Esc::Backslash => 1u8.hash(&mut h),
                    Esc::Unicode { n } => {
                        2u8.hash(&mut h);
                        n.hash(&mut h);
                    }
                }
            }
        }
        h.finish()
    }
}

/// Decode the raw string bytes (escapes still encoded) into the final
/// string content. Runs once at the closing quote.
fn decode_string(raw: &[u8]) -> Result<String, DecodeError> {
    let mut out: Vec<u8> = Vec::with_capacity(raw.len());
    let mut i = 0;
    while i < raw.len() {
        if raw[i] != b'\\' {
            out.push(raw[i]);
            i += 1;
            continue;
        }
        // raw[i] == '\\'; the escape letter was validated during scan.
        let e = raw[i + 1];
        let ch = match e {
            b'"' => '"',
            b'\\' => '\\',
            b'/' => '/',
            b'b' => '\u{8}',
            b'f' => '\u{c}',
            b'n' => '\n',
            b'r' => '\r',
            b't' => '\t',
            b'u' => {
                let cp = hex4(&raw[i + 2..i + 6])?;
                if (0xD800..0xDC00).contains(&cp) {
                    // High surrogate: must pair with \uDC00-\uDFFF.
                    if raw.get(i + 6) == Some(&b'\\') && raw.get(i + 7) == Some(&b'u') {
                        let lo = hex4(&raw[i + 8..i + 12])?;
                        if (0xDC00..0xE000).contains(&lo) {
                            i += 6; // consume "\uXXXX" of the pair below
                            let c = 0x10000 + ((cp - 0xD800) << 10) + (lo - 0xDC00);
                            push_char(&mut out, c)?;
                            i += 6;
                            continue;
                        }
                    }
                    return Err(lex_err("lone high surrogate"));
                }
                if (0xDC00..0xE000).contains(&cp) {
                    return Err(lex_err("lone low surrogate"));
                }
                i += 4;
                push_char(&mut out, cp)?;
                i += 2;
                continue;
            }
            _ => return Err(lex_err("invalid escape (internal)")),
        };
        let mut buf = [0u8; 4];
        out.extend_from_slice(ch.encode_utf8(&mut buf).as_bytes());
        i += 2;
    }
    String::from_utf8(out).map_err(|_| lex_err("invalid UTF-8 in string"))
}

/// Byte-level decode of a string prefix whose escapes are all complete
/// (the caller cuts any trailing partial escape). Mirrors
/// `decode_string` but tolerant by construction: unpaired surrogates
/// emit the code point's raw UTF-8 triple instead of erroring, so the
/// output stays finite and deterministic for canonical keying — such
/// prefixes can never match a valid candidate string anyway.
fn decode_prefix_bytes(raw: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(raw.len());
    let mut i = 0;
    while i < raw.len() {
        if raw[i] != b'\\' {
            out.push(raw[i]);
            i += 1;
            continue;
        }
        // raw[i] == '\\'; the escape letter and hex digits were
        // validated during feed, and trailing partials are cut.
        if raw[i + 1] == b'u' {
            let cp = raw
                .get(i + 2..i + 6)
                .and_then(|s| hex4(s).ok())
                .unwrap_or(0xFFFD);
            if (0xD800..0xDC00).contains(&cp)
                && raw.get(i + 6) == Some(&b'\\')
                && raw.get(i + 7) == Some(&b'u')
            {
                if let Some(lo) = raw.get(i + 8..i + 12).and_then(|s| hex4(s).ok()) {
                    if (0xDC00..0xE000).contains(&lo) {
                        push_cp(&mut out, 0x10000 + ((cp - 0xD800) << 10) + (lo - 0xDC00));
                        i += 12;
                        continue;
                    }
                }
            }
            push_cp(&mut out, cp);
            i += 6;
            continue;
        }
        let cp = match raw[i + 1] {
            b'"' => '"' as u32,
            b'\\' => '\\' as u32,
            b'/' => '/' as u32,
            b'b' => 0x08,
            b'f' => 0x0c,
            b'n' => '\n' as u32,
            b'r' => '\r' as u32,
            b't' => '\t' as u32,
            // Unreachable: feed() validated the escape letter.
            _ => {
                out.push(raw[i]);
                i += 1;
                continue;
            }
        };
        push_cp(&mut out, cp);
        i += 2;
    }
    out
}

/// UTF-8-encode `cp` into `out`; surrogate code points (which
/// `char::from_u32` rejects) emit their raw 3-byte UTF-8 triple — a
/// deterministic placeholder for canonical keying.
fn push_cp(out: &mut Vec<u8>, cp: u32) {
    match char::from_u32(cp) {
        Some(c) => {
            let mut buf = [0u8; 4];
            out.extend_from_slice(c.encode_utf8(&mut buf).as_bytes());
        }
        None => out.extend_from_slice(&[
            0xED,
            0xA0 | ((cp >> 6) & 0x3F) as u8,
            0x80 | (cp & 0x3F) as u8,
        ]),
    }
}

fn hex4(b: &[u8]) -> Result<u32, DecodeError> {
    if b.len() < 4 {
        return Err(lex_err("short \\u escape"));
    }
    let mut v = 0u32;
    for &c in &b[..4] {
        let d = (c as char)
            .to_digit(16)
            .ok_or_else(|| lex_err("bad hex digit"))?;
        v = v * 16 + d;
    }
    Ok(v)
}

fn push_char(out: &mut Vec<u8>, cp: u32) -> Result<(), DecodeError> {
    let c = char::from_u32(cp).ok_or_else(|| lex_err("invalid code point"))?;
    let mut buf = [0u8; 4];
    out.extend_from_slice(c.encode_utf8(&mut buf).as_bytes());
    Ok(())
}

/// Position inside a pending number literal, derived from the buffered
/// text. Recomputed per byte (texts are ~25 chars — cheaper than
/// tracking state alongside).
fn num_part(text: &str) -> NumPart {
    let body = text.strip_prefix('-').unwrap_or(text);
    if let Some(ei) = body.find(['e', 'E']) {
        let exp = &body[ei + 1..];
        return if exp.is_empty() {
            NumPart::ExpMark
        } else if exp == "+" || exp == "-" {
            NumPart::ExpSign
        } else {
            NumPart::ExpDigits
        };
    }
    if let Some(di) = body.find('.') {
        return if di == body.len() - 1 {
            NumPart::FracDot
        } else {
            NumPart::Frac
        };
    }
    NumPart::Whole { zero: body == "0" }
}

fn lex_err(reason: &str) -> DecodeError {
    DecodeError::DeadEnd {
        path: format!("lex: {reason}"),
    }
}
