//! A garde / validator `pattern` (Rust's `regex` syntax) written as a JavaScript `RegExp` source
//! for the `u` flag, matching the same strings. Read with `regex-syntax`, the parser the `regex`
//! crate uses, so case-insensitive groups, `\d`, `.` and the like arrive as plain character
//! classes; what JavaScript cannot express is refused.

use std::fmt::Write as _;

use regex_syntax::hir::{Class, Hir, HirKind, Look};

/// The JavaScript source of `pattern`, for `new RegExp(source, "u")`, or why it has none.
pub(crate) fn to_js(pattern: &str) -> Result<String, String> {
    let hir = regex_syntax::parse(pattern).map_err(|e| format!("not a valid regex: {e}"))?;
    let mut out = String::new();
    emit(&hir, &mut out)?;
    Ok(out)
}

fn emit(hir: &Hir, out: &mut String) -> Result<(), String> {
    match hir.kind() {
        HirKind::Empty => {}
        HirKind::Literal(literal) => {
            let text = std::str::from_utf8(&literal.0)
                .map_err(|_| "a byte outside UTF-8 ((?-u) with a byte past 0x7F)".to_owned())?;
            for c in text.chars() {
                char_escape(c, false, out);
            }
        }
        HirKind::Class(Class::Unicode(class)) => {
            out.push('[');
            for range in class.ranges() {
                range_escape(range.start(), range.end(), out);
            }
            out.push(']');
        }
        HirKind::Class(Class::Bytes(class)) => {
            out.push('[');
            for range in class.ranges() {
                if range.end() > 0x7F {
                    return Err("a byte class past 0x7F ((?-u))".to_owned());
                }
                range_escape(char::from(range.start()), char::from(range.end()), out);
            }
            out.push(']');
        }
        HirKind::Look(look) => out.push_str(&look_js(*look)?),
        HirKind::Repetition(rep) => {
            // A quantifier binds to one atom: a class, one character or a group stands alone.
            let atom = match rep.sub.kind() {
                HirKind::Class(_) | HirKind::Capture(_) => true,
                HirKind::Literal(literal) => {
                    std::str::from_utf8(&literal.0).is_ok_and(|s| s.chars().count() == 1)
                }
                _ => false,
            };
            if !atom {
                out.push_str("(?:");
            }
            emit(&rep.sub, out)?;
            if !atom {
                out.push(')');
            }
            match (rep.min, rep.max) {
                (0, None) => out.push('*'),
                (1, None) => out.push('+'),
                (0, Some(1)) => out.push('?'),
                (min, None) => {
                    let _ = write!(out, "{{{min},}}");
                }
                (min, Some(max)) if min == max => {
                    let _ = write!(out, "{{{min}}}");
                }
                (min, Some(max)) => {
                    let _ = write!(out, "{{{min},{max}}}");
                }
            }
            if !rep.greedy {
                out.push('?');
            }
        }
        HirKind::Capture(capture) => {
            out.push_str("(?:");
            emit(&capture.sub, out)?;
            out.push(')');
        }
        HirKind::Concat(parts) => {
            for part in parts {
                if matches!(part.kind(), HirKind::Alternation(_)) {
                    out.push_str("(?:");
                    emit(part, out)?;
                    out.push(')');
                } else {
                    emit(part, out)?;
                }
            }
        }
        HirKind::Alternation(choices) => {
            for (i, choice) in choices.iter().enumerate() {
                if i > 0 {
                    out.push('|');
                }
                emit(choice, out)?;
            }
        }
    }
    Ok(())
}

/// An assertion. Without the `m` flag, JavaScript's `^` and `$` are the text's ends, as `\A`
/// and `\z` are; a Unicode word boundary is built from the `regex` crate's own `\w`.
fn look_js(look: Look) -> Result<String, String> {
    let word = || to_js(r"\w").expect(r"\w parses");
    Ok(match look {
        Look::Start => "^".to_owned(),
        Look::End => "$".to_owned(),
        Look::StartLF => r"(?<![^\n])".to_owned(),
        Look::EndLF => r"(?![^\n])".to_owned(),
        Look::WordAscii => r"\b".to_owned(),
        Look::WordAsciiNegate => r"\B".to_owned(),
        Look::WordUnicode => {
            let w = word();
            format!("(?:(?<={w})(?!{w})|(?<!{w})(?={w}))")
        }
        Look::WordUnicodeNegate => {
            let w = word();
            format!("(?:(?<={w})(?={w})|(?<!{w})(?!{w}))")
        }
        other => return Err(format!("the assertion {other:?}, which JavaScript lacks")),
    })
}

/// One character: printable ASCII as it is (a syntax character behind a `\`, and `-` too inside a
/// class), anything else as `\u{...}`.
fn char_escape(c: char, in_class: bool, out: &mut String) {
    if c.is_ascii_graphic() || c == ' ' {
        if "^$\\.*+?()[]{}|/".contains(c) || (in_class && c == '-') {
            out.push('\\');
        }
        out.push(c);
    } else {
        let _ = write!(out, "\\u{{{:X}}}", u32::from(c));
    }
}

fn range_escape(start: char, end: char, out: &mut String) {
    char_escape(start, true, out);
    if end != start {
        out.push('-');
        char_escape(end, true, out);
    }
}
