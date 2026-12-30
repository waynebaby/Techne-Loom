//! Workflow decisions use a bounded grammar. The general Lua syntax helper
//! also diagnoses common mistakes in standalone Lua snippets.

mod decision_contract;
pub(crate) use decision_contract::validate as validate_decision;

use crate::{ContextCatalog, FieldKind, ScriptError};
use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq, Eq)]
enum Kind {
    Identifier,
    Number,
    String,
    Symbol,
}

#[derive(Clone, Debug)]
struct Token {
    offset: usize,
    kind: Kind,
    text: String,
    literal: Option<String>,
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
            if t[0].kind != Kind::Identifier
                || t[0].text != "ctx"
                || t[1].text != ":"
                || t[2].kind != Kind::Identifier
                || t[3].text != "("
                || (i > 0 && matches!(tokens[i - 1].text.as_str(), "." | ":"))
            {
                return None;
            }
            match t[2].text.as_str() {
                "get" | "list" | "text" | "integer" | "bool" | "nonblank" => {
                    Some("loom.expression.context.get")
                }
                "has" => Some("loom.expression.context.has"),
                _ => None,
            }
        })
        .collect()
}

/// The left operand and expected truth value of an explicit workflow decision.
#[derive(Debug)]
pub(crate) struct Decision {
    pub body: std::ops::Range<usize>,
    pub expected: bool,
}

// Recognize just the single-statement authoring form. Do not split at a
// textual "==" inside a string, comment, function or nested comparison.
fn decision(tokens: &[Token], parens: &[Option<usize>]) -> Option<Decision> {
    let end = tokens.len() - usize::from(tokens.last()?.text == ";");
    if end < 6
        || tokens[0].text != "return"
        || tokens[1].text != "("
        || parens[1] != Some(end - 3)
        || tokens[end - 2].text != "=="
    {
        return None;
    }
    let expected = match tokens[end - 1].text.as_str() {
        "true" => true,
        "false" => false,
        _ => return None,
    };
    Some(Decision {
        body: tokens[1].offset + 1..tokens[end - 3].offset,
        expected,
    })
}

#[cfg(test)]
fn check(source: &str) -> Result<(), ScriptError> {
    check_with_catalog(source, None).map(|_| ())
}

pub(crate) fn check_with_catalog(
    source: &str,
    catalog: Option<&ContextCatalog>,
) -> Result<Option<Decision>, ScriptError> {
    if !source.contains("ctx") && !source.contains("==") {
        return Ok(None);
    }
    let tokens = tokenize(source);
    let close_parens = matching_parens(&tokens);
    let decision = decision(&tokens, &close_parens);
    if decision.is_some() {
        // Reject a known non-boolean before Lua equality can hide its type.
        for (i, token) in tokens.iter().enumerate() {
            if !matches!(
                literal_kind(&token.kind, &token.text),
                LiteralKind::String | LiteralKind::Number | LiteralKind::Nil
            ) {
                continue;
            }
            let (left, right) = grouped_bounds(&tokens, &close_parens, i, i);
            let previous = left.checked_sub(1).map(|i| tokens[i].text.as_str());
            let next = tokens.get(right + 1).map(|t| t.text.as_str());
            if (left == 1 && next == Some("=="))
                || previous == Some("not")
                || (matches!(previous, Some("and" | "or"))
                    && !next.is_some_and(is_comparison)
                    && !compound_after(&tokens, right)
                    && !has_postfix(&tokens, right))
                || (matches!(next, Some("and" | "or"))
                    && !previous.is_some_and(is_comparison)
                    && !compound_before(&tokens, left))
            {
                return Err(ScriptError::PredicateType(
                    "A decision requires boolean operands, not a string, number or nil".into(),
                ));
            }
        }
    }
    let aliases = local_aliases(&tokens, &close_parens, catalog);
    for index in 0..tokens.len() {
        let Some((read_type, start, end, method)) =
            read_at(&tokens, &close_parens, &aliases, catalog, index)
        else {
            continue;
        };
        let (left, right) = grouped_bounds(&tokens, &close_parens, start, end);
        if has_postfix(&tokens, right)
            || compound_before(&tokens, left)
            || compound_after(&tokens, right)
        {
            continue;
        }
        let previous = left.checked_sub(1).map(|i| tokens[i].text.as_str());
        let next = tokens.get(right + 1).map(|token| token.text.as_str());
        if matches!(read_type, ReadType::Boolean | ReadType::Container)
            && [previous, next]
                .iter()
                .any(|op| matches!(op, Some("<" | "<=" | ">" | ">=")))
        {
            return Err(type_error(method, "an orderable scalar for ordering"));
        }
        if previous == Some("not") && read_type != ReadType::Boolean {
            return Err(type_error(method, "an explicit comparison before negation"));
        }
        if previous.is_some_and(is_comparison) {
            if let Some((literal, i)) = literal_before(&tokens, left)
                && !literal_compound_before(&tokens, i)
            {
                check_literal(read_type, method, literal)?;
            }
        } else if next.is_some_and(is_comparison) {
            // Check a pair only from the left. A function call ends in ')',
            // so walking back one token from the right cannot identify it.
            let mut rhs = right + 2;
            while tokens.get(rhs).is_some_and(|t| t.text == "(") {
                rhs += 1;
            }
            if let Some((other, _, end, _)) =
                read_at(&tokens, &close_parens, &aliases, catalog, rhs)
            {
                let (begin, end) = grouped_bounds(&tokens, &close_parens, rhs, end);
                if begin == right + 2 && !compound_after(&tokens, end) && !has_postfix(&tokens, end)
                {
                    check_read_pair(read_type, method, other)?;
                }
            } else if let Some((literal, i)) = literal_after(&tokens, right + 1)
                && !compound_after(&tokens, i)
            {
                check_literal(read_type, method, literal)?;
            }
        } else if read_type != ReadType::Boolean
            && (matches!(
                previous,
                Some("if" | "elseif" | "while" | "until" | "and" | "or")
            ) || matches!(next, Some("then" | "do" | "and" | "or")))
        {
            return Err(type_error(method, "an explicit comparison in a condition"));
        }
    }
    Ok(decision)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ReadType {
    Text,
    Integer,
    Boolean,
    Container,
    Unknown,
}

type AliasType = Option<(ReadType, &'static str)>;

/// Return direct, statically known context reads with literal path arguments.
/// Escaped and computed paths are omitted so callers never mistake source text
/// for the runtime-decoded path.
pub fn static_reads(source: &str) -> Vec<(String, String)> {
    let tokens = tokenize(source);
    let close_parens = matching_parens(&tokens);
    let mut reads = Vec::new();
    for index in 0..tokens.len() {
        if let Some((method, _)) = typed_read(&tokens, &close_parens, index)
            && let Some(path) = static_path_arg(&tokens, &close_parens, index)
        {
            reads.push((method.to_owned(), path.to_owned()));
        }
    }
    reads
}

fn read_at(
    tokens: &[Token],
    close_parens: &[Option<usize>],
    aliases: &[AliasType],
    catalog: Option<&ContextCatalog>,
    index: usize,
) -> Option<(ReadType, usize, usize, &'static str)> {
    if let Some((kind, end, method)) = direct_read(tokens, close_parens, catalog, index) {
        return Some((kind, index, end, method));
    }
    let (kind, method) = aliases.get(index).copied().flatten()?;
    Some((kind, index, index, method))
}

fn static_path_arg<'a>(
    tokens: &'a [Token],
    close_parens: &[Option<usize>],
    index: usize,
) -> Option<&'a str> {
    if close_parens.get(index + 3).copied().flatten() != Some(index + 5) {
        return None;
    }
    tokens.get(index + 4)?.literal.as_deref()
}

fn local_aliases(
    tokens: &[Token],
    close_parens: &[Option<usize>],
    catalog: Option<&ContextCatalog>,
) -> Vec<AliasType> {
    let mut aliases = vec![None; tokens.len()];
    let mut scopes: Vec<BTreeMap<String, AliasType>> = vec![BTreeMap::new()];
    let mut pending_loop_names = Vec::new();
    for index in 0..tokens.len() {
        let text = tokens[index].text.as_str();
        if matches!(text, "end" | "until" | "else" | "elseif") && scopes.len() > 1 {
            scopes.pop();
        }
        if text == "function" {
            scopes.push(BTreeMap::new());
            let mut open = index + 1;
            while open < tokens.len()
                && (tokens[open].kind == Kind::Identifier
                    || matches!(tokens[open].text.as_str(), "." | ":"))
            {
                open += 1;
            }
            if tokens.get(open).is_some_and(|token| token.text == "(")
                && let Some(close) = close_parens.get(open).copied().flatten()
            {
                for token in &tokens[open + 1..close] {
                    if token.kind == Kind::Identifier && token.text != "..." {
                        scopes.last_mut().unwrap().insert(token.text.clone(), None);
                    }
                }
            }
        }
        if matches!(text, "then" | "repeat" | "else") {
            scopes.push(BTreeMap::new());
        }
        if text == "for" {
            let mut cursor = index + 1;
            while cursor < tokens.len()
                && !matches!(tokens[cursor].text.as_str(), "=" | "in" | "do")
            {
                if tokens[cursor].kind == Kind::Identifier {
                    pending_loop_names.push(tokens[cursor].text.clone());
                }
                cursor += 1;
            }
        }
        if text == "do" {
            scopes.push(BTreeMap::new());
            for name in pending_loop_names.drain(..) {
                scopes.last_mut().unwrap().insert(name, None);
            }
        }

        if text == "local"
            && tokens
                .get(index + 1)
                .is_some_and(|token| token.kind == Kind::Identifier)
        {
            let name_index = index + 1;
            let name = tokens[name_index].text.clone();
            let value = if tokens.get(index + 2).is_some_and(|token| token.text == "=") {
                let mut rhs = index + 3;
                while tokens.get(rhs).is_some_and(|t| t.text == "(") {
                    rhs += 1;
                }
                direct_read(tokens, close_parens, catalog, rhs)
                    .or_else(|| {
                        let (kind, method) = lookup_alias(&scopes, &tokens.get(rhs)?.text)?;
                        Some((kind, rhs, method))
                    })
                    .and_then(|(kind, end, method)| {
                        let (left, right) = grouped_bounds(tokens, close_parens, rhs, end);
                        // A comparison produces a new boolean, not an alias of its left operand.
                        (left == index + 3
                            && !has_postfix(tokens, right)
                            && !compound_after(tokens, right)
                            && tokens.get(right + 1).is_none_or(|t| {
                                !is_comparison(&t.text)
                                    && !matches!(t.text.as_str(), "and" | "or" | ",")
                            }))
                        .then_some((kind, method))
                    })
            } else {
                None
            };
            scopes.last_mut().unwrap().insert(name, value);
            continue;
        }

        if tokens[index].kind == Kind::Identifier
            && tokens
                .get(index.wrapping_sub(1))
                .is_none_or(|token| !matches!(token.text.as_str(), "." | ":" | "local"))
        {
            if tokens.get(index + 1).is_some_and(|token| token.text == "=") {
                invalidate_alias(&mut scopes, text);
            } else {
                aliases[index] = lookup_alias(&scopes, text);
            }
        }
    }
    aliases
}

fn lookup_alias(scopes: &[BTreeMap<String, AliasType>], name: &str) -> AliasType {
    scopes
        .iter()
        .rev()
        .find_map(|scope| scope.get(name).copied())?
}

fn invalidate_alias(scopes: &mut [BTreeMap<String, AliasType>], name: &str) {
    if let Some(scope) = scopes
        .iter_mut()
        .rev()
        .find(|scope| scope.contains_key(name))
    {
        scope.insert(name.to_owned(), None);
    }
}

fn direct_read(
    tokens: &[Token],
    close_parens: &[Option<usize>],
    catalog: Option<&ContextCatalog>,
    index: usize,
) -> Option<(ReadType, usize, &'static str)> {
    let (method, end) = typed_read(tokens, close_parens, index)?;
    let kind = match method {
        "text" => ReadType::Text,
        "integer" => ReadType::Integer,
        "bool" | "has" | "nonblank" => ReadType::Boolean,
        "get" => match catalog?
            .field_spec(static_path_arg(tokens, close_parens, index)?)?
            .kind
        {
            FieldKind::String => ReadType::Text,
            FieldKind::Integer => ReadType::Integer,
            FieldKind::Boolean => ReadType::Boolean,
            FieldKind::Array | FieldKind::Object | FieldKind::Null => ReadType::Container,
            FieldKind::Decimal => ReadType::Unknown,
        },
        _ => return None,
    };
    Some((kind, end, method))
}

fn check_read_pair(left: ReadType, left_method: &str, right: ReadType) -> Result<(), ScriptError> {
    if left == ReadType::Container || right == ReadType::Container {
        return Err(type_error(
            left_method,
            "a scalar field for a value comparison",
        ));
    }
    if left == ReadType::Unknown || right == ReadType::Unknown || left == right {
        return Ok(());
    }
    Err(type_error(left_method, "two operands of the same type"))
}

fn check_literal(
    read_type: ReadType,
    method: &str,
    actual: LiteralKind,
) -> Result<(), ScriptError> {
    if actual == LiteralKind::Nil || actual == LiteralKind::Other || read_type == ReadType::Unknown
    {
        return Ok(());
    }
    let expected = match read_type {
        ReadType::Text => LiteralKind::String,
        ReadType::Integer => LiteralKind::Number,
        ReadType::Boolean => LiteralKind::Boolean,
        ReadType::Container => return Err(type_error(method, "nil when compared directly")),
        ReadType::Unknown => return Ok(()),
    };
    if actual == expected {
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
    if tokens.get(start)?.kind != Kind::Identifier
        || tokens.get(start)?.text != "ctx"
        || (start > 0 && matches!(tokens[start - 1].text.as_str(), "." | ":"))
        || tokens.get(start + 1)?.text != ":"
        || tokens.get(start + 3)?.text != "("
    {
        return None;
    }
    let method = match tokens.get(start + 2)?.text.as_str() {
        "text" => "text",
        "integer" => "integer",
        "bool" => "bool",
        "has" => "has",
        "get" => "get",
        "list" => "list",
        "nonblank" => "nonblank",
        _ => return None,
    };
    Some((method, close_parens.get(start + 3).copied().flatten()?))
}

fn grouped_bounds(
    tokens: &[Token],
    close_parens: &[Option<usize>],
    start: usize,
    end: usize,
) -> (usize, usize) {
    let (mut left, mut right) = (start, end);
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
    (left, right)
}

fn has_postfix(tokens: &[Token], end: usize) -> bool {
    tokens
        .get(end + 1)
        .is_some_and(|token| matches!(token.text.as_str(), "[" | "." | ":"))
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
    if literal_index == 0 {
        return false;
    }
    let previous = tokens[literal_index - 1].text.as_str();
    if previous == "-" || previous == "+" {
        return literal_index >= 2
            && matches!(
                tokens[literal_index - 2].kind,
                Kind::Identifier | Kind::Number | Kind::String
            );
    }
    is_compound_operator(previous)
}

fn literal_compound_before(tokens: &[Token], literal_index: usize) -> bool {
    if literal_index == 0 {
        return false;
    }
    let previous = tokens[literal_index - 1].text.as_str();
    if previous == "-" || previous == "+" {
        let Some(before) = literal_index.checked_sub(2).and_then(|i| tokens.get(i)) else {
            return false;
        };
        return match before.kind {
            Kind::Number | Kind::String => true,
            Kind::Symbol => matches!(before.text.as_str(), ")" | "]"),
            Kind::Identifier => !matches!(
                before.text.as_str(),
                "return" | "if" | "elseif" | "then" | "do" | "and" | "or" | "not" | "until"
            ),
        };
    }
    is_compound_operator(previous)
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
        let offset = i;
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
                while i < bytes.len() && !matches!(bytes[i], b'\n' | b'\r') {
                    i += 1;
                }
            }
            continue;
        }
        if byte == b'\'' || byte == b'"' {
            let quote = byte;
            i += 1;
            let content_start = i;
            let mut content_end = i;
            while i < bytes.len() {
                if bytes[i] == b'\\' {
                    i = (i + 2).min(bytes.len());
                } else if bytes[i] == quote {
                    content_end = i;
                    i += 1;
                    break;
                } else {
                    i += 1;
                }
            }
            tokens.push(Token {
                offset,
                kind: Kind::String,
                text: "<string>".into(),
                literal: (!source[content_start..content_end].contains('\\'))
                    .then(|| source[content_start..content_end].to_owned()),
            });
            continue;
        }
        if let Some((equals, after_open)) = long_bracket_open(bytes, i) {
            let (content_end, end) = long_bracket_parts(bytes, after_open, equals);
            // Lua drops only one initial newline from a long string. Further
            // newlines are data, including when checking an empty suffix.
            let content = &source[after_open..content_end];
            let content = ["\r\n", "\n\r", "\r", "\n"]
                .into_iter()
                .find_map(|prefix| content.strip_prefix(prefix))
                .unwrap_or(content);
            i = end;
            tokens.push(Token {
                offset,
                kind: Kind::String,
                text: "<string>".into(),
                literal: Some(content.to_owned()),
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
                offset,
                kind: Kind::Identifier,
                text: source[start..i].into(),
                literal: None,
            });
            continue;
        }
        if byte.is_ascii_digit()
            || (byte == b'.' && bytes.get(i + 1).is_some_and(u8::is_ascii_digit))
        {
            let start = i;
            i = consume_number(bytes, i);
            tokens.push(Token {
                offset,
                kind: Kind::Number,
                text: source[start..i].into(),
                literal: None,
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
                offset,
                kind: Kind::Symbol,
                text: source[i..i + 2].into(),
                literal: None,
            });
            i += 2;
        } else {
            tokens.push(Token {
                offset,
                kind: Kind::Symbol,
                text: String::from_utf8_lossy(&bytes[i..i + 1]).into_owned(),
                literal: None,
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

fn skip_long_bracket(bytes: &[u8], i: usize, equals: usize) -> usize {
    long_bracket_parts(bytes, i, equals).1
}

fn long_bracket_parts(bytes: &[u8], mut i: usize, equals: usize) -> (usize, usize) {
    while i < bytes.len() {
        if bytes[i] == b']' {
            let mut j = i + 1;
            let mut count = 0;
            while count < equals && bytes.get(j) == Some(&b'=') {
                count += 1;
                j += 1;
            }
            if count == equals && bytes.get(j) == Some(&b']') {
                return (i, j + 1);
            }
        }
        i += 1;
    }
    (bytes.len(), bytes.len())
}

#[cfg(test)]
mod tests {
    use super::check;
    use crate::{ContextCatalog, FieldKind, FieldSpec, ScriptError};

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
        mismatch("return -1 == ctx:text('x')");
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

    fn typed_catalog() -> ContextCatalog {
        ContextCatalog::new([
            FieldSpec {
                path: "name".into(),
                kind: FieldKind::String,
                nullable: false,
                item_kind: None,
            },
            FieldSpec {
                path: "count".into(),
                kind: FieldKind::Integer,
                nullable: false,
                item_kind: None,
            },
            FieldSpec {
                path: "ready".into(),
                kind: FieldKind::Boolean,
                nullable: false,
                item_kind: None,
            },
            FieldSpec {
                path: "items".into(),
                kind: FieldKind::Array,
                nullable: false,
                item_kind: Some(FieldKind::String),
            },
            FieldSpec {
                path: "options".into(),
                kind: FieldKind::Object,
                nullable: true,
                item_kind: None,
            },
        ])
        .unwrap()
    }

    #[test]
    fn bool_reads_are_boolean_scalars_and_context_get_uses_catalog_type() {
        assert!(super::check("return ctx:bool('a') and ctx:bool('b')").is_ok());
        mismatch("return ctx:bool('a') == 'true'");
        mismatch("return ctx:text('a') == ctx:bool('b')");
        let catalog = typed_catalog();
        assert!(super::check_with_catalog("return ctx:get('name') == 'x'", Some(&catalog)).is_ok());
        assert!(
            super::check_with_catalog("return ctx:get('ready') and ctx:bool('x')", Some(&catalog))
                .is_ok()
        );
        mismatch_catalog("return ctx:get('name') == true", &catalog);
        mismatch_catalog("return ctx:get('count') == '1'", &catalog);
        assert!(
            super::check_with_catalog("return ctx:get('ready') and true", Some(&catalog)).is_ok()
        );
        mismatch_catalog("return ctx:get('name') and true", &catalog);
        mismatch_catalog("return ctx:get('items') == (ctx:get('options'))", &catalog);
        mismatch_catalog("return ctx:get('items') or true", &catalog);
        assert!(
            super::check_with_catalog("return ctx:get('items') == nil", Some(&catalog)).is_ok()
        );
        mismatch_catalog("return ctx:get('items') or {}", &catalog);
        mismatch_catalog("if ctx:get('items') or {} then return true end", &catalog);
        mismatch("return ctx:bool('x') < true");
        mismatch("return false >= ctx:has('x')");
        assert!(
            super::check_with_catalog("return consume(ctx:get('options'))", Some(&catalog)).is_ok()
        );
        assert!(
            super::check_with_catalog(
                "if ctx:get('items')[1] then return true end",
                Some(&catalog)
            )
            .is_ok()
        );
    }

    fn mismatch_catalog(source: &str, catalog: &ContextCatalog) {
        assert!(
            super::check_with_catalog(source, Some(catalog)).is_err(),
            "{source}"
        );
    }

    #[test]
    fn static_reads_return_only_direct_literal_paths() {
        let reads = super::static_reads(
            "return ctx:get('a') and ctx:has(\"b\") and ctx:bool('c') and ctx:text('d') and ctx:integer(path) -- ctx:get('hidden')",
        );
        assert_eq!(
            reads,
            vec![
                ("get".into(), "a".into()),
                ("has".into(), "b".into()),
                ("bool".into(), "c".into()),
                ("text".into(), "d".into())
            ]
        );
        assert_eq!(
            super::static_reads("return ctx:get([=[nested.path]=])"),
            vec![("get".into(), "nested.path".into())]
        );
    }

    #[test]
    fn immutable_aliases_preserve_types_but_writes_and_shadowing_do_not() {
        mismatch("local a = ctx:text('x'); if a then return true end");
        mismatch("local a = ctx:text('x'); local b = a; if (b) then return true end");
        mismatch("local a = (ctx:text('x')); return not a");
        assert!(check("local ok = ctx:text('x') == 'ready'; if ok then return true end").is_ok());
        assert!(check("local a = ctx:text('x'); local ok = a == 'ready'; return not ok").is_ok());
        assert!(
            check("if true then return true else local a = ctx:text('x') end; return not a")
                .is_ok()
        );
        mismatch_catalog(
            "local a = ctx:get('name'); local b = ctx:get('count'); return a == b",
            &typed_catalog(),
        );
        mismatch("local flag = ctx:text('response'); return not flag");
        assert!(check("local flag = ctx:bool('response'); return not flag").is_ok());
        assert!(check("local text_value = 'if'; local result = true; return result").is_ok());
        assert!(check("local a = ctx:text('x'); a = true; if a then return true end").is_ok());
        assert!(
            check("local a = ctx:text('x'); do local a = true; if a then return true end end")
                .is_ok()
        );
        mismatch(
            "local a = ctx:text('x'); do local a = true; if a then end end; if a then return true end",
        );
    }
}
