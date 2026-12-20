use crate::diagnostics::{ByteSpan, LineIndex, StageDiagnostic};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TokenKind {
    Ident(String),
    StringLit(String),
    Arrow,
    LBrace,
    RBrace,
    LBracket,
    RBracket,
    LParen,
    RParen,
    Colon,
    Comma,
    At,
    Eof,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Token {
    pub kind: TokenKind,
    pub span: ByteSpan,
}

pub fn tokenize(source: &str, line_index: &LineIndex) -> (Vec<Token>, Vec<StageDiagnostic>) {
    let bytes = source.as_bytes();
    let len = bytes.len();
    let mut pos = 0;
    let mut tokens = Vec::new();
    let mut diagnostics = Vec::new();

    while pos < len {
        let ch = bytes[pos];
        if ch.is_ascii_whitespace() || ch == b';' {
            pos += 1;
            continue;
        }
        if ch == b'#' || (ch == b'/' && pos + 1 < len && bytes[pos + 1] == b'/') {
            while pos < len && bytes[pos] != b'\n' {
                pos += 1;
            }
            continue;
        }
        if ch == b'/' && pos + 1 < len && bytes[pos + 1] == b'*' {
            pos += 2;
            while pos + 1 < len && !(bytes[pos] == b'*' && bytes[pos + 1] == b'/') {
                pos += 1;
            }
            pos = (pos + 2).min(len);
            continue;
        }

        match ch {
            b'{' => {
                tokens.push(Token {
                    kind: TokenKind::LBrace,
                    span: ByteSpan { start: pos, end: pos + 1 },
                });
                pos += 1;
            }
            b'}' => {
                tokens.push(Token {
                    kind: TokenKind::RBrace,
                    span: ByteSpan { start: pos, end: pos + 1 },
                });
                pos += 1;
            }
            b'[' => {
                tokens.push(Token {
                    kind: TokenKind::LBracket,
                    span: ByteSpan { start: pos, end: pos + 1 },
                });
                pos += 1;
            }
            b']' => {
                tokens.push(Token {
                    kind: TokenKind::RBracket,
                    span: ByteSpan { start: pos, end: pos + 1 },
                });
                pos += 1;
            }
            b'(' => {
                tokens.push(Token {
                    kind: TokenKind::LParen,
                    span: ByteSpan { start: pos, end: pos + 1 },
                });
                pos += 1;
            }
            b')' => {
                tokens.push(Token {
                    kind: TokenKind::RParen,
                    span: ByteSpan { start: pos, end: pos + 1 },
                });
                pos += 1;
            }
            b':' | b'=' => {
                tokens.push(Token {
                    kind: TokenKind::Colon,
                    span: ByteSpan { start: pos, end: pos + 1 },
                });
                pos += 1;
            }
            b',' => {
                tokens.push(Token {
                    kind: TokenKind::Comma,
                    span: ByteSpan { start: pos, end: pos + 1 },
                });
                pos += 1;
            }
            b'@' => {
                tokens.push(Token {
                    kind: TokenKind::At,
                    span: ByteSpan { start: pos, end: pos + 1 },
                });
                pos += 1;
            }
            b'-' if pos + 2 < len && bytes[pos + 1] == b'-' && bytes[pos + 2] == b'>' => {
                tokens.push(Token {
                    kind: TokenKind::Arrow,
                    span: ByteSpan { start: pos, end: pos + 3 },
                });
                pos += 3;
            }
            b'-' if pos + 1 < len && bytes[pos + 1] == b'>' => {
                tokens.push(Token {
                    kind: TokenKind::Arrow,
                    span: ByteSpan { start: pos, end: pos + 2 },
                });
                pos += 2;
            }
            b'"' | b'\'' => {
                let quote = ch;
                let start = pos;
                pos += 1;
                let mut value = String::new();
                let mut terminated = false;
                while pos < len {
                    let b = bytes[pos];
                    if b == b'\\' && pos + 1 < len {
                        pos += 1;
                        if let Some(escaped) = source[pos..].chars().next() {
                            match escaped {
                                'n' => value.push('\n'),
                                't' => value.push('\t'),
                                'r' => value.push('\r'),
                                '"' => value.push('"'),
                                '\'' => value.push('\''),
                                '\\' => value.push('\\'),
                                other => {
                                    value.push('\\');
                                    value.push(other);
                                }
                            }
                            pos += escaped.len_utf8();
                        } else {
                            break;
                        }
                    } else if b == quote {
                        pos += 1;
                        terminated = true;
                        break;
                    } else {
                        let rest = &source[pos..];
                        if let Some(c) = rest.chars().next() {
                            value.push(c);
                            pos += c.len_utf8();
                        } else {
                            break;
                        }
                    }
                }
                if !terminated {
                    let (line, column) = line_index.line_col(start);
                    diagnostics.push(StageDiagnostic {
                        line,
                        column,
                        code: "E_UNTERMINATED_STRING".to_string(),
                        message: "unterminated string literal".to_string(),
                        suggestions: Vec::new(),
                    });
                }
                tokens.push(Token {
                    kind: TokenKind::StringLit(value),
                    span: ByteSpan { start, end: pos },
                });
            }
            c if is_ident_start(c) => {
                let start = pos;
                pos += 1;
                while pos < len && is_ident_continue(bytes[pos]) {
                    if bytes[pos] == b'-'
                        && ((pos + 1 < len && bytes[pos + 1] == b'>')
                            || (pos + 2 < len && bytes[pos + 1] == b'-' && bytes[pos + 2] == b'>'))
                    {
                        break;
                    }
                    pos += 1;
                }
                tokens.push(Token {
                    kind: TokenKind::Ident(source[start..pos].to_string()),
                    span: ByteSpan { start, end: pos },
                });
            }
            _ => {
                let (line, column) = line_index.line_col(pos);
                let ch_char = source[pos..].chars().next().unwrap_or('?');
                diagnostics.push(StageDiagnostic {
                    line,
                    column,
                    code: "E_UNEXPECTED_CHAR".to_string(),
                    message: format!("unexpected character '{ch_char}'"),
                    suggestions: Vec::new(),
                });
                pos += ch_char.len_utf8();
            }
        }
    }

    tokens.push(Token {
        kind: TokenKind::Eof,
        span: ByteSpan { start: len, end: len },
    });
    (tokens, diagnostics)
}

fn is_ident_start(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

fn is_ident_continue(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_' || b == b'-' || b == b'.'
}
