//! Small, conservative checks for common typed-context predicate mistakes.
//!
//! This is deliberately not a Lua type checker. It only diagnoses obvious
//! immediate misuse of `ctx:text(...)` and `ctx:integer(...)` so arbitrary Lua
//! expressions and the dynamically typed `ctx:get(...)` API keep Lua semantics.

use crate::ScriptError;

#[derive(Clone, Debug, PartialEq, Eq)]
enum Kind {
    Identifier,
    Number,
    String,
    Symbol,
}

#[derive(Clone, Debug)]
struct Token {
    kind: Kind,
    text: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LiteralKind {
    String,
    Number,
    Boolean,
    Nil,
    Other,
}

/// Return the established context capabilities used by direct host calls.
pub fn context_capabilities(source: &str) -> std::collections::BTreeSet<&'static str> {
    let tokens = tokenize(source);
    tokens
        .windows(4)
        .enumerate()
        .filter_map(|(i, t)| {
            if t[0].text != "ctx"
                || t[1].text != ":"
                || t[3].text != "("
                || (i > 0 && matches!(tokens[i - 1].text.as_str(), "." | ":"))
            {
                return None;
            }
            match t[2].text.as_str() {
                "get" | "text" | "integer" => Some("loom.expression.context.get"),
                "has" => Some("loom.expression.context.has"),
                _ => None,
            }
        })
        .collect()
}

/// Reject only unambiguous typed-read/literal mismatches and bare typed reads
/// in common boolean positions. The scanner ignores comments and string text.
pub(crate) fn check(source: &str) -> Result<(), ScriptError> {
    if !source.contains("ctx") || (!source.contains("text") && !source.contains("integer")) {
        return Ok(());
    }
    let tokens = tokenize(source);
    let close_parens = matching_parens(&tokens);
    for index in 0..tokens.len() {
        let Some((method, end)) = typed_read(&tokens, &close_parens, index) else {
            continue;
        };

        let expected = match method {
            "text" => LiteralKind::String,
            "integer" => LiteralKind::Number,
            _ => continue,
        };

        // Include grouping parentheses, but never unwrap a surrounding call.
        let (mut left, mut right) = (index, end);
        while left > 0 && close_parens[left - 1] == Some(right + 1) {
            if left >= 2 {
                let before = &tokens[left - 2];
                if matches!(before.text.as_str(), ")" | "]")
                    || (before.kind == Kind::Identifier
                        && !matches!(
                            before.text.as_str(),
                            "return" | "if" | "elseif" | "while" | "until" | "not" | "or" | "and"
                        ))
                {
                    break;
                }
            }
            left -= 1;
            right += 1;
        }
        if compound_before(&tokens, left) || compound_after(&tokens, right) {
            continue;
        }
        let previous = left.checked_sub(1).map(|i| tokens[i].text.as_str());
        let next = tokens.get(right + 1).map(|token| token.text.as_str());
        if previous == Some("not") {
            return Err(type_error(method, "an explicit comparison before negation"));
        }
        if previous.is_some_and(is_comparison) {
            if let Some((literal, i)) = literal_before(&tokens, left)
                && !compound_before(&tokens, i)
            {
                check_literal(method, expected, literal)?;
            }
        } else if next.is_some_and(is_comparison) {
            if let Some((other, other_end)) = typed_read(&tokens, &close_parens, right + 2) {
                if method != other && !compound_after(&tokens, other_end) {
                    return Err(type_error(method, "two operands of the same type"));
                }
            } else if let Some((literal, i)) = literal_after(&tokens, right + 1)
                && !compound_after(&tokens, i)
            {
                check_literal(method, expected, literal)?;
            }
        } else if matches!(
            previous,
            Some("if" | "elseif" | "while" | "until" | "and" | "or")
        ) || matches!(next, Some("then" | "do" | "and" | "or"))
        {
            return Err(type_error(method, "an explicit comparison in a condition"));
        }
    }
    Ok(())
}

fn check_literal(
    method: &str,
    expected: LiteralKind,
    actual: LiteralKind,
) -> Result<(), ScriptError> {
    if actual == LiteralKind::Nil || actual == LiteralKind::Other || actual == expected {
        return Ok(());
    }
    Err(type_error(
        method,
        match expected {
            LiteralKind::String => "string literal",
            LiteralKind::Number => "number literal",
            _ => "matching literal",
        },
    ))
}

fn type_error(method: &str, expected: &str) -> ScriptError {
    ScriptError::PredicateType(format!(
        "ctx:{method}(...) requires {expected}. Compare like types explicitly."
    ))
}

fn typed_read(
    tokens: &[Token],
    close_parens: &[Option<usize>],
    start: usize,
) -> Option<(&'static str, usize)> {
    if tokens.get(start)?.text != "ctx"
        || tokens.get(start + 1)?.text != ":"
        || tokens.get(start + 3)?.text != "("
    {
        return None;
    }
    let method = match tokens.get(start + 2)?.text.as_str() {
        "text" => "text",
        "integer" => "integer",
        _ => return None,
    };
    Some((method, close_parens.get(start + 3).copied().flatten()?))
}

fn is_comparison(text: &str) -> bool {
    matches!(text, "==" | "~=" | "<" | ">" | "<=" | ">=")
}

fn literal_before(tokens: &[Token], index: usize) -> Option<(LiteralKind, usize)> {
    let literal_index = index.checked_sub(2)?;
    let token = tokens.get(literal_index)?;
    Some((literal_kind(&token.kind, &token.text), literal_index))
}

fn literal_after(tokens: &[Token], index: usize) -> Option<(LiteralKind, usize)> {
    let literal_index = index + 1;
    let token = tokens.get(literal_index)?;
    if token.text == "-" || token.text == "+" {
        let signed_index = index + 2;
        let signed = tokens.get(signed_index)?;
        return (signed.kind == Kind::Number).then_some((LiteralKind::Number, signed_index));
    }
    Some((literal_kind(&token.kind, &token.text), literal_index))
}

fn compound_before(tokens: &[Token], literal_index: usize) -> bool {
    literal_index > 0 && is_compound_operator(&tokens[literal_index - 1].text)
}

fn compound_after(tokens: &[Token], literal_index: usize) -> bool {
    tokens
        .get(literal_index + 1)
        .is_some_and(|token| is_compound_operator(&token.text))
}

fn is_compound_operator(text: &str) -> bool {
    matches!(text, ".." | "+" | "-" | "*" | "/" | "//" | "%" | "^")
}

fn matching_parens(tokens: &[Token]) -> Vec<Option<usize>> {
    let mut matches = vec![None; tokens.len()];
    let mut stack = Vec::new();
    for (index, token) in tokens.iter().enumerate() {
        match token.text.as_str() {
            "(" => stack.push(index),
            ")" => {
                if let Some(open) = stack.pop() {
                    matches[open] = Some(index);
                }
            }
            _ => {}
        }
    }
    matches
}

fn literal_kind(kind: &Kind, text: &str) -> LiteralKind {
    match kind {
        Kind::String => LiteralKind::String,
        Kind::Number => LiteralKind::Number,
        Kind::Identifier if matches!(text, "true" | "false") => LiteralKind::Boolean,
        Kind::Identifier if text == "nil" => LiteralKind::Nil,
        _ => LiteralKind::Other,
    }
}

fn tokenize(source: &str) -> Vec<Token> {
    let bytes = source.as_bytes();
    let mut tokens = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let byte = bytes[i];
        if byte.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        if byte == b'-' && bytes.get(i + 1) == Some(&b'-') {
            i += 2;
            if let Some((equals, after_open)) = long_bracket_open(bytes, i) {
                i = skip_long_bracket(bytes, after_open, equals);
            } else {
                while i < bytes.len() && bytes[i] != b'\n' {
                    i += 1;
                }
            }
            continue;
        }
        if byte == b'\'' || byte == b'"' {
            let quote = byte;
            i += 1;
            while i < bytes.len() {
                if bytes[i] == b'\\' {
                    i = (i + 2).min(bytes.len());
                } else if bytes[i] == quote {
                    i += 1;
                    break;
                } else {
                    i += 1;
                }
            }
            tokens.push(Token {
                kind: Kind::String,
                text: "<string>".into(),
            });
            continue;
        }
        if let Some((equals, after_open)) = long_bracket_open(bytes, i) {
            i = skip_long_bracket(bytes, after_open, equals);
            tokens.push(Token {
                kind: Kind::String,
                text: "<string>".into(),
            });
            continue;
        }
        if byte.is_ascii_alphabetic() || byte == b'_' {
            let start = i;
            i += 1;
            while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            tokens.push(Token {
                kind: Kind::Identifier,
                text: source[start..i].into(),
            });
            continue;
        }
        if byte.is_ascii_digit()
            || (byte == b'.' && bytes.get(i + 1).is_some_and(u8::is_ascii_digit))
        {
            let start = i;
            i = consume_number(bytes, i);
            tokens.push(Token {
                kind: Kind::Number,
                text: source[start..i].into(),
            });
            continue;
        }
        if i + 1 < bytes.len()
            && matches!(
                &bytes[i..i + 2],
                b"==" | b"~=" | b"<=" | b">=" | b".." | b"//"
            )
        {
            tokens.push(Token {
                kind: Kind::Symbol,
                text: source[i..i + 2].into(),
            });
            i += 2;
        } else {
            tokens.push(Token {
                kind: Kind::Symbol,
                text: String::from_utf8_lossy(&bytes[i..i + 1]).into_owned(),
            });
            i += 1;
        }
    }
    tokens
}

fn consume_number(bytes: &[u8], start: usize) -> usize {
    let mut i = start;
    if bytes.get(i) == Some(&b'0') && matches!(bytes.get(i + 1), Some(b'x' | b'X')) {
        i += 2;
        while bytes.get(i).is_some_and(u8::is_ascii_hexdigit) {
            i += 1;
        }
        if bytes.get(i) == Some(&b'.') && bytes.get(i + 1) != Some(&b'.') {
            i += 1;
            while bytes.get(i).is_some_and(u8::is_ascii_hexdigit) {
                i += 1;
            }
        }
        if matches!(bytes.get(i), Some(b'p' | b'P')) {
            i += 1;
            if matches!(bytes.get(i), Some(b'+' | b'-')) {
                i += 1;
            }
            while bytes.get(i).is_some_and(u8::is_ascii_digit) {
                i += 1;
            }
        }
        return i;
    }
    while bytes.get(i).is_some_and(u8::is_ascii_digit) {
        i += 1;
    }
    if bytes.get(i) == Some(&b'.') && bytes.get(i + 1) != Some(&b'.') {
        i += 1;
        while bytes.get(i).is_some_and(u8::is_ascii_digit) {
            i += 1;
        }
    }
    if matches!(bytes.get(i), Some(b'e' | b'E')) {
        i += 1;
        if matches!(bytes.get(i), Some(b'+' | b'-')) {
            i += 1;
        }
        while bytes.get(i).is_some_and(u8::is_ascii_digit) {
            i += 1;
        }
    }
    i
}

fn long_bracket_open(bytes: &[u8], start: usize) -> Option<(usize, usize)> {
    if bytes.get(start) != Some(&b'[') {
        return None;
    }
    let mut i = start + 1;
    while bytes.get(i) == Some(&b'=') {
        i += 1;
    }
    (bytes.get(i) == Some(&b'[')).then_some((i - start - 1, i + 1))
}

fn skip_long_bracket(bytes: &[u8], mut i: usize, equals: usize) -> usize {
    while i < bytes.len() {
        if bytes[i] == b']' {
            let mut j = i + 1;
            let mut count = 0;
            while count < equals && bytes.get(j) == Some(&b'=') {
                count += 1;
                j += 1;
            }
            if count == equals && bytes.get(j) == Some(&b']') {
                return j + 1;
            }
        }
        i += 1;
    }
    bytes.len()
}

#[cfg(test)]
mod tests {
    use super::check;
    use crate::ScriptError;

    fn mismatch(source: &str) {
        assert!(
            matches!(check(source), Err(ScriptError::PredicateType(_))),
            "{source}"
        );
    }

    #[test]
    fn rejects_immediate_wrong_literal_types_in_both_orders() {
        mismatch("return ctx:text('x') == true");
        mismatch("return (ctx:text('x')) == true");
        mismatch("return not ctx:text('x') == 'true'");
        mismatch("if (ctx:text('x')) then return true end");
        mismatch("return 4 ~= ctx:text('x')");
        mismatch("return ctx:integer('x') == '4'");
        mismatch("return false == ctx:integer('x')");
        mismatch("return '4' == ctx:integer('x')");
    }

    #[test]
    fn rejects_bare_typed_reads_in_boolean_positions() {
        mismatch("if ctx:text('x') then return true end");
        mismatch("return not ctx:text('x')");
        mismatch("return ctx:text('x') and true");
        mismatch("return true or ctx:integer('x')");
    }

    #[test]
    fn allows_matching_nil_and_nested_boolean_comparisons() {
        assert!(check("return ctx:text('x') == 'true'").is_ok());
        assert!(check("return ctx:integer('x') >= 1").is_ok());
        assert!(check("return ctx:text('x') == nil").is_ok());
        assert!(check("return not (ctx:text('x') == 'true')").is_ok());
        assert!(check("return true and ctx:text('x') == 'true'").is_ok());
        assert!(check("return ctx:text('x') == 1 .. suffix").is_ok());
        assert!(check("return ctx:text('x') == 1 .. 'id'").is_ok());
        assert!(check("return ctx:has('n') and ctx:integer('n') + 1 > 0").is_ok());
        mismatch("return ctx:text('x') == ctx:integer('n')");
        assert!(check("return ctx:get('x') and ctx:get('y')").is_ok());
    }

    #[test]
    fn ignores_comments_and_quoted_or_long_string_contents() {
        assert!(
            check("-- ctx:text('x') == true\nreturn 'ctx:integer(x) == false' == 'ok'").is_ok()
        );
        assert!(check("return [[ ctx:text('x') and true ]] == [[ok]]").is_ok());
        assert!(check("--[=[ ctx:integer('x') == '7' ]=]\nreturn true").is_ok());
    }
}
