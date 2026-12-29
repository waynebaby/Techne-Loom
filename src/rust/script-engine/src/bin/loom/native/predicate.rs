//! Explicit migration of a small C# predicate grammar. Never execute the source.
use super::*;
use techne_loom_script_engine::FieldKind;

pub(super) fn translate(source: &str, fields: &ContextCatalog) -> Result<String> {
    if source.len() > 16 * 1024 {
        return Err("predicate exceeds automatic migration limit".into());
    }
    let mut p = Parser {
        rest: source,
        fields,
    };
    let expr = p.or(0, false)?;
    if !p.rest.trim().is_empty() {
        return Err("unsupported trailing syntax".into());
    }
    let lua = format!("return ({expr}) == true");
    if lua.len() > EvalLimits::default().source_bytes_limit {
        return Err("translated predicate exceeds Lua source limit".into());
    }
    Ok(lua)
}

struct Access {
    path: String,
    key: String,
    kind: &'static str,
    nullable: bool,
}

// The C# defaults are values, not Lua truthiness fallbacks. Keep the
// distinction between missing, nullable null, an empty string and false.
#[derive(PartialEq)]
enum Literal {
    Null,
    Bool(bool),
    Integer(i64),
    String(String),
}

impl Literal {
    fn lua(&self) -> String {
        match self {
            Self::Null => "nil".into(),
            Self::Bool(value) => value.to_string(),
            // Lua parses the positive magnitude of MIN as a float before negation.
            Self::Integer(i64::MIN) => "(-9223372036854775807 - 1)".into(),
            Self::Integer(value) => value.to_string(),
            Self::String(value) => author::literal(&json!(value)),
        }
    }
}

enum Operand {
    Field(Access),
    Literal(Literal),
}

fn reverse(op: &str) -> &str {
    match op {
        "<" => ">",
        ">" => "<",
        "<=" => ">=",
        ">=" => "<=",
        _ => op,
    }
}

fn negate_if(value: String, negated: bool) -> String {
    if negated {
        format!("not ({value})")
    } else {
        value
    }
}

fn equality(op: &str) -> bool {
    matches!(op, "==" | "~=")
}

impl Access {
    fn missing(&self) -> Literal {
        match (self.kind, self.nullable) {
            ("long", false) => Literal::Integer(0),
            ("bool", false) => Literal::Bool(false),
            _ => Literal::Null,
        }
    }

    fn has(&self) -> String {
        format!("ctx:has({})", self.key)
    }

    fn compare_literal(&self, op: &str, literal: &Literal) -> Result<String> {
        let compatible = match literal {
            Literal::Bool(_) => matches!(self.kind, "bool" | "has"),
            Literal::String(_) => self.kind == "string",
            Literal::Integer(_) => matches!(self.kind, "long" | "count"),
            Literal::Null => self.nullable || matches!(self.kind, "object" | "string" | "list"),
        };
        if !compatible
            || (!equality(op) && (self.nullable || !matches!(self.kind, "long" | "count")))
        {
            return Err(format!("unsupported {} comparison for {}", self.kind, self.path).into());
        }
        Ok(self.literal_test(op, literal))
    }

    // Also used for one-sided missing fields in lifted equality, where the
    // other operand can have a different nullability (e.g. bool vs bool?).
    fn literal_test(&self, op: &str, literal: &Literal) -> String {
        let key = &self.key;
        let has = self.has();
        let value = match (self.kind, self.nullable) {
            ("has", _) => return format!("({has} {op} {})", literal.lua()),
            ("count", _) => return format!("(#ctx:list({key}) {op} {})", literal.lua()),
            ("list", _) => format!("ctx:list({key})"),
            ("bool", false) => format!("ctx:bool({key})"),
            ("long", false) => format!("ctx:integer({key})"),
            _ => format!("ctx:get({key})"),
        };
        if *literal == Literal::Null && self.missing() != Literal::Null {
            return (op == "~=").to_string();
        }
        let present = format!("({has} and {value} {op} {})", literal.lua());
        let missing = match (op, literal) {
            ("==", lit) => self.missing() == *lit,
            ("~=", lit) => self.missing() != *lit,
            ("<", Literal::Integer(n)) => 0 < *n,
            (">", Literal::Integer(n)) => 0 > *n,
            ("<=", Literal::Integer(n)) => 0 <= *n,
            (">=", Literal::Integer(n)) => 0 >= *n,
            _ => unreachable!("only integer operands support ordering"),
        };
        if missing {
            format!("(not {has} or {present})")
        } else {
            present
        }
    }

    fn compare_field(&self, op: &str, other: &Self) -> Result<String> {
        if self.kind != other.kind || !matches!(self.kind, "string" | "bool" | "long") {
            return Err("incompatible C# field comparison or reference equality".into());
        }
        if !equality(op) && (self.kind != "long" || self.nullable || other.nullable) {
            return Err("ordering requires non-nullable integer operands".into());
        }
        // Each alternative is boolean. Short-circuit before reading a missing
        // field, without introducing Lua helpers or stringifying null values.
        let a = self.has();
        let b = other.has();
        let method = if equality(op) { "text" } else { "integer" };
        let left = &self.key;
        let right = &other.key;
        let only_left = self.literal_test(op, &other.missing());
        let only_right = other.literal_test(reverse(op), &self.missing());
        Ok(format!(
            "(({a} and {b} and ctx:{method}({left}) {op} ctx:{method}({right})) or (not {b} and {only_left}) or (not {a} and {only_right}))"
        ))
    }
}

struct Parser<'a> {
    rest: &'a str,
    fields: &'a ContextCatalog,
}

impl Parser<'_> {
    fn take(&mut self, token: &str) -> bool {
        if let Some(tail) = self.rest.trim_start().strip_prefix(token) {
            self.rest = tail;
            true
        } else {
            false
        }
    }
    fn need(&mut self, token: &str) -> Result<()> {
        if self.take(token) {
            Ok(())
        } else {
            Err(format!("expected {token}").into())
        }
    }
    fn string(&mut self) -> Result<String> {
        let s = self.rest.trim_start();
        if !s.starts_with('"') {
            return Err("expected an ordinary C# string literal".into());
        }
        let mut chars = s.char_indices().skip(1);
        let mut out = String::new();
        while let Some((i, ch)) = chars.next() {
            match ch {
                '"' => {
                    self.rest = &s[i + 1..];
                    return Ok(out);
                }
                '\\' => out.push(match chars.next().map(|(_, c)| c) {
                    Some(c @ ('"' | '\\' | '\'')) => c,
                    Some('0') => '\0',
                    Some('a') => '\x07',
                    Some('b') => '\x08',
                    Some('f') => '\x0c',
                    Some('v') => '\x0b',
                    Some('n') => '\n',
                    Some('t') => '\t',
                    Some('r') => '\r',
                    _ => return Err("unsupported string escape".into()),
                }),
                '\r' | '\n' | '\u{0085}' | '\u{2028}' | '\u{2029}' => {
                    return Err("newline in string".into());
                }
                _ => out.push(ch),
            }
        }
        Err("unterminated string".into())
    }
    // Push negation down to the actual values. De Morgan preserves C#
    // short-circuit order and keeps generated presence guards positive.
    fn or(&mut self, depth: usize, negated: bool) -> Result<String> {
        let mut parts = vec![self.and(depth, negated)?];
        while self.take("||") {
            parts.push(self.and(depth, negated)?);
        }
        Ok(parts.join(if negated { " and " } else { " or " }))
    }
    fn and(&mut self, depth: usize, negated: bool) -> Result<String> {
        let mut parts = vec![self.atom(depth, negated)?];
        while self.take("&&") {
            parts.push(self.atom(depth, negated)?);
        }
        if negated && parts.len() > 1 {
            Ok(format!("({})", parts.join(" or ")))
        } else {
            Ok(parts.join(" and "))
        }
    }
    fn atom(&mut self, depth: usize, mut negated: bool) -> Result<String> {
        if depth > 24 {
            return Err("excessive predicate nesting".into());
        }
        // Unary negation binds more tightly than equality in C#.
        // Require parentheses before negating a comparison.
        let mut unary = false;
        while self.take("!") {
            unary = true;
            negated = !negated;
        }
        let next = self.rest.trim_start();
        if unary || next.starts_with('(') || next.starts_with("Regex") || next.starts_with("string")
        {
            return self.primary(depth, negated);
        }
        let left = self.operand()?;
        let Some(op) = ["==", "!=", "<=", ">=", "<", ">"]
            .into_iter()
            .find(|op| self.take(op))
        else {
            return Self::boolean(left, negated);
        };
        let op = match (op, negated) {
            ("==", true) | ("!=", false) => "~=",
            ("!=", true) => "==",
            ("<", true) => ">=",
            (">", true) => "<=",
            ("<=", true) => ">",
            (">=", true) => "<",
            _ => op,
        };
        match (left, self.operand()?) {
            (Operand::Field(field), Operand::Literal(value)) => field.compare_literal(op, &value),
            (Operand::Literal(value), Operand::Field(field)) => {
                field.compare_literal(reverse(op), &value)
            }
            (Operand::Field(a), Operand::Field(b)) => a.compare_field(op, &b),
            _ => Err("expected at least one context field in a comparison".into()),
        }
    }

    fn primary(&mut self, depth: usize, negated: bool) -> Result<String> {
        if self.take("(") {
            let sub = self.or(depth + 1, negated)?;
            self.need(")")?;
            return Ok(format!("({sub})"));
        }
        if self.take("string") {
            self.need(".")?;
            let blank = self.take("IsNullOrWhiteSpace");
            if !blank {
                self.need("IsNullOrEmpty")?;
            }
            self.need("(")?;
            let read = self.access()?;
            self.need(")")?;
            if read.kind != "string" {
                return Err("string check requires a declared string".into());
            }
            let key = read.key;
            let value = if blank {
                format!("(not ctx:nonblank({key}))")
            } else {
                format!("(not ctx:has({key}) or ctx:get({key}) == nil or ctx:get({key}) == \"\")")
            };
            return Ok(negate_if(value, negated));
        }
        if self.take("Regex") {
            // Only the bounded nonblank predicate used by the plan template.
            // Do not invoke a regex engine or reinterpret arbitrary patterns.
            self.need(".")?;
            self.need("IsMatch")?;
            self.need("(")?;
            let read = self.access()?;
            if read.kind != "string" || read.nullable {
                return Err("nonblank pattern requires a non-nullable string".into());
            }
            for token in [
                ",",
                r#"@"\S""#,
                ",",
                "RegexOptions",
                ".",
                "CultureInvariant",
                "|",
                "RegexOptions",
                ".",
                "NonBacktracking",
                ",",
                "TimeSpan",
                ".",
                "FromMilliseconds",
                "(",
                "100.0",
                ")",
                ")",
            ] {
                self.need(token)?;
            }
            let key = read.key;
            // Regex.IsMatch on a missing value throws in C#. Keep the read
            // strict even when the original writer forgot the presence guard.
            return Ok(negate_if(
                format!("(ctx:get({key}) ~= nil and ctx:nonblank({key}))"),
                negated,
            ));
        }
        Self::boolean(self.operand()?, negated)
    }

    fn boolean(operand: Operand, negated: bool) -> Result<String> {
        match operand {
            Operand::Literal(Literal::Bool(value)) => Ok((value != negated).to_string()),
            Operand::Field(read) if read.kind == "has" => Ok(negate_if(read.has(), negated)),
            Operand::Field(read) if read.kind == "bool" && !read.nullable => {
                Ok(read.literal_test("==", &Literal::Bool(!negated)))
            }
            _ => Err("non-boolean value requires an explicit comparison".into()),
        }
    }

    fn operand(&mut self) -> Result<Operand> {
        if self.rest.trim_start().starts_with("context") {
            return self.access().map(Operand::Field);
        }
        let value = if self.take("null") {
            Literal::Null
        } else if self.take("true") {
            Literal::Bool(true)
        } else if self.take("false") {
            Literal::Bool(false)
        } else if self.rest.trim_start().starts_with('"') {
            Literal::String(self.string()?)
        } else {
            let s = self.rest.trim_start();
            let digits = s.strip_prefix('-').unwrap_or(s);
            let tail = digits.trim_start_matches(|c: char| c.is_ascii_digit());
            let number = s[..s.len() - tail.len()]
                .parse::<i64>()
                .map_err(|_| "expected a signed 64-bit integer or a typed context read")?;
            self.rest = tail.strip_prefix('L').unwrap_or(tail);
            Literal::Integer(number)
        };
        Ok(Operand::Literal(value))
    }
    fn access(&mut self) -> Result<Access> {
        self.need("context")?;
        self.need(".")?;
        let presence = self.take("Has");
        let ty = if presence {
            None
        } else {
            self.need("Get")?;
            self.need("<")?;
            let ty = if self.take("IReadOnlyList") {
                self.need("<")?;
                self.need("string")?;
                self.need(">")?;
                "list"
            } else {
                ["bool", "long", "string", "object"]
                    .into_iter()
                    .find(|ty| self.take(ty))
                    .ok_or("unsupported or dynamic context type")?
            };
            let nullable = self.take("?");
            self.need(">")?;
            Some((ty, nullable))
        };
        self.need("(")?;
        let path = self.string()?;
        // The .NET expression consumer limits both Has and Get to six segments.
        if path.split('.').count() > 6 {
            return Err(format!(
                "LOOM.EXPR.RESOURCE.CONTEXT_DEPTH: {path} exceeds six path segments"
            )
            .into());
        }
        self.need(")")?;
        let spec = self
            .fields
            .field_spec(&path)
            .ok_or_else(|| format!("undeclared field {path}"))?;
        let key = author::literal(&json!(path));
        let Some((ty, nullable)) = ty else {
            return Ok(Access {
                key,
                path,
                kind: "has",
                nullable: false,
            });
        };
        let expected = match spec.kind {
            FieldKind::String => "string",
            FieldKind::Integer => "long",
            FieldKind::Boolean => "bool",
            FieldKind::Object => "object",
            FieldKind::Array if spec.item_kind == Some(FieldKind::String) => "list",
            _ => return Err(format!("unsupported field type for {path}").into()),
        };
        if ty != expected || nullable != spec.nullable {
            let suffix = if spec.nullable { "?" } else { "" };
            return Err(format!("field {path} requires Get<{expected}{suffix}>").into());
        }
        let kind = if ty == "list" && !nullable && self.take(".") {
            self.need("Count")?;
            "count"
        } else {
            ty
        };
        Ok(Access {
            key,
            path,
            kind,
            nullable,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fields() -> ContextCatalog {
        ContextCatalog::from_json(
            &json!([
               {"path":"flag","type":"boolean","nullable":false},
               {"path":"input","type":"string","nullable":false},
               {"path":"count","type":"integer","nullable":false},
               {"path":"maybe","type":"boolean","nullable":true},
               {"path":"second_flag","type":"boolean","nullable":false},
               {"path":"second_input","type":"string","nullable":false},
               {"path":"second_count","type":"integer","nullable":false},
               {"path":"items","type":"array","itemType":"string","nullable":false},
               {"path":"optional","type":"string","nullable":true},
               {"path":"record","type":"object","nullable":true}
            ])
            .to_string(),
        )
        .unwrap()
    }

    fn evaluate(original: &str, data: V) -> bool {
        let catalog = fields();
        let lua = translate(original, &catalog).unwrap();
        techne_loom_script_engine::compile_decision(lua.as_bytes(), &catalog).unwrap();
        eval_bool_with_context(&lua, catalog, &data.to_string(), EvalLimits::default()).unwrap()
    }

    #[test]
    fn lifted_equality_distinguishes_absent_null_empty_and_literal_false() {
        let eq = r#"context.Get<string?>("optional") == context.Get<string>("input")"#;
        let reverse = r#"context.Get<string>("input") != context.Get<string?>("optional")"#;
        for (data, expected) in [
            (json!({"optional":null}), true),
            (json!({"optional":null,"input":""}), false),
            (json!({"optional":"false","input":"false"}), true),
            (json!({"optional":"false","input":"False"}), false),
        ] {
            assert_eq!(evaluate(eq, data.clone()), expected);
            assert_eq!(evaluate(reverse, data.clone()), !expected);
            assert_eq!(evaluate(&format!("!({eq})"), data), !expected);
        }
        let flag = r#"context.Get<bool?>("maybe") == context.Get<bool>("flag")"#;
        assert!(!evaluate(flag, json!({"maybe":null})));
        assert!(evaluate(flag, json!({"maybe":false})));
        assert!(!evaluate(flag, json!({"maybe":true})));
    }

    #[test]
    fn negated_disjunction_skips_missing_list_only_when_guarded_first() {
        let count = r#"context.Get<IReadOnlyList<string>>("items").Count > 0"#;
        let absence = r#"!context.Has("items")"#;
        let guarded = format!("!({absence} || {count})");
        assert!(!evaluate(&guarded, json!({})));
        assert!(evaluate(&guarded, json!({"items":[]})));
        assert!(!evaluate(&guarded, json!({"items":["x"]})));
        for source in [
            format!("!({count} || {absence})"),
            format!("true && {count}"),
        ] {
            let lua = translate(&source, &fields()).unwrap();
            let error =
                eval_bool_with_context(&lua, fields(), "{}", EvalLimits::default()).unwrap_err();
            assert!(
                error.to_string().contains("LOOM.LUA.CONTEXT.MISSING"),
                "{source}: {error}"
            );
        }
    }

    #[test]
    fn list_budget_counts_projected_utf8_and_not_json_escapes() {
        let count = r#"context.Get<IReadOnlyList<string>>("items").Count == 2"#;
        let escaped = "\n".repeat(16384);
        let unicode = "🙂".repeat(4096);
        assert!(evaluate(count, json!({"items":[escaped,unicode]})));
        let data = json!({"items":[escaped,format!("{unicode}x")]});
        let lua = translate(count, &fields()).unwrap();
        let error =
            eval_bool_with_context(&lua, fields(), &data.to_string(), EvalLimits::default())
                .unwrap_err();
        assert!(error.to_string().contains("COLLECTION_BYTES"), "{error}");
        assert!(!evaluate(&format!("false && {count}"), data));
        let empty = r#"context.Get<IReadOnlyList<string>>("items") != null"#;
        assert!(evaluate(empty, json!({"items":vec!["";32]})));
    }

    #[test]
    fn numeric_edges_reverse_without_rounding_or_overflow() {
        let left = r#"-9223372036854775808L < context.Get<long>("count")"#;
        let right = r#"!(context.Get<long>("count") <= -9223372036854775808L)"#;
        for n in [i64::MIN, i64::MIN + 1, i64::MAX - 1, i64::MAX] {
            let data = json!({"count":n});
            assert_eq!(evaluate(left, data.clone()), n > i64::MIN);
            assert_eq!(evaluate(right, data.clone()), n > i64::MIN);
            assert_eq!(
                evaluate(
                    r#"9223372036854775807L == context.Get<long>("count")"#,
                    data
                ),
                n == i64::MAX
            );
        }
        for token in [
            "-9223372036854775809L",
            "9223372036854775808L",
            "0.0L",
            "1\nL",
            "1\tL",
            "-1\r\nL",
            "-1LL",
            "--1",
        ] {
            for source in [
                format!(r#"{token} == context.Get<long>("count")"#),
                format!(r#"context.Get<long>("count") != {token}"#),
            ] {
                assert!(translate(&source, &fields()).is_err(), "{source}");
            }
        }
    }

    #[test]
    fn bounded_nonblank_keeps_csharp_missing_errors_and_whitespace_rules() {
        let check = r#"Regex.IsMatch(context.Get<string>("input"), @"\S", RegexOptions.CultureInvariant | RegexOptions.NonBacktracking, TimeSpan.FromMilliseconds(100.0))"#;
        for source in [
            check.to_owned(),
            format!("!{check}"),
            format!("false || {check}"),
        ] {
            let lua = translate(&source, &fields()).unwrap();
            let error =
                eval_bool_with_context(&lua, fields(), "{}", EvalLimits::default()).unwrap_err();
            assert!(
                error.to_string().contains("LOOM.LUA.CONTEXT.MISSING"),
                "{source}: {error}"
            );
        }
        assert!(evaluate(&format!("true || {check}"), json!({})));
        for (text, expected) in [
            ("", false),
            ("\r\n\u{2003}", false),
            ("false", true),
            ("\u{200b}", true),
        ] {
            assert_eq!(evaluate(check, json!({"input":text})), expected);
            assert_eq!(
                evaluate(&format!("!{check}"), json!({"input":text})),
                !expected
            );
        }
    }

    #[test]
    fn escaped_line_endings_compare_exactly_in_both_operand_orders() {
        for (escaped, actual) in [
            (r"\r", "\r"),
            (r"\r\n", "\r\n"),
            (r"\n\r", "\n\r"),
            (r"\r\r", "\r\r"),
        ] {
            for source in [
                format!(r#"context.Get<string>("input") == "{escaped}""#),
                format!(r#""{escaped}" == context.Get<string>("input")"#),
            ] {
                assert!(evaluate(&source, json!({"input":actual})));
                assert!(!evaluate(&source, json!({"input":"\n"})));
            }
        }
    }

    #[test]
    fn migration_limits_use_utf8_bytes_and_apply_inside_short_circuits() {
        // A multibyte literal at the source cap still has to compile.
        let expr = r#"context.Get<string>("input") == "拓""#;
        for (delta, valid) in [(-1_i32, true), (0, true), (1, false), (2, false)] {
            let bytes = (16 * 1024 + delta) as usize;
            let source = format!("{expr}{}", " ".repeat(bytes - expr.len()));
            assert_eq!(
                translate(&source, &fields()).is_ok(),
                valid,
                "{} bytes",
                source.len()
            );
        }
        for n in [23, 24, 25, 26] {
            let source = format!("true || {}false{}", "!(".repeat(n), ")".repeat(n));
            assert_eq!(
                translate(&source, &fields()).is_ok(),
                n <= 24,
                "{n} nested groups"
            );
        }
    }

    #[test]
    fn migration_depth_and_source_byte_limits_include_the_boundary() {
        let nested = |n| format!("{}true{}", "(".repeat(n), ")".repeat(n));
        assert!(evaluate(&nested(24), json!({})));
        assert!(translate(&nested(25), &fields()).is_err());
        let limit = format!("true{}", " ".repeat(16 * 1024 - 4));
        assert!(evaluate(&limit, json!({})));
        assert!(translate(&format!("{limit} "), &fields()).is_err());
        let catalog = ContextCatalog::from_json(
            r#"[
            {"path":"a.b.c.d.e.f.g","type":"string","nullable":false}
        ]"#,
        )
        .unwrap();
        for source in [
            r#"true || context.Has("a.b.c.d.e.f.g")"#,
            r#""x" == context.Get<string>("a.b.c.d.e.f.g")"#,
            r#"string.IsNullOrEmpty(context.Get<string>("a.b.c.d.e.f.g"))"#,
        ] {
            let error = translate(source, &catalog).unwrap_err();
            assert!(
                error.to_string().contains("CONTEXT_DEPTH"),
                "{source}: {error}"
            );
        }
    }

    #[test]
    fn negation_keeps_defaults_grouping_and_short_circuit_order() {
        let source = r#"!(context.Get<bool>("flag") && context.Get<long>("count") > 0 || context.Get<string>("input") == "stop")"#;
        for (data, expected) in [
            (json!({}), true),
            (json!({"flag":true,"count":0}), true),
            (json!({"flag":true,"count":1}), false),
            (json!({"flag":false,"input":"stop"}), false),
        ] {
            assert_eq!(evaluate(source, data), expected);
        }
        let list =
            r#"!(context.Has("items") && context.Get<IReadOnlyList<string>>("items").Count > 0)"#;
        assert!(evaluate(list, json!({})));
        assert!(evaluate(list, json!({"items":[]})));
        assert!(!evaluate(list, json!({"items":["x"]})));
        assert!(evaluate(r#"!context.Get<bool>("flag")"#, json!({})));
        assert!(!evaluate(r#"!!context.Get<bool>("flag")"#, json!({})));
    }

    #[test]
    fn literal_left_preserves_ordering_and_marks_unknown_fields() {
        for (left, right) in [
            (
                r#""ready" == context.Get<string>("input")"#,
                r#"context.Get<string>("input") == "ready""#,
            ),
            (
                r#"null != context.Get<string>("input")"#,
                r#"context.Get<string>("input") != null"#,
            ),
            (
                r#"false == context.Get<bool>("flag")"#,
                r#"context.Get<bool>("flag") == false"#,
            ),
            (r#"true == context.Has("flag")"#, r#"context.Has("flag")"#),
            (
                r#"9L < context.Get<long>("count")"#,
                r#"context.Get<long>("count") > 9"#,
            ),
            (
                r#"-1 >= context.Get<long>("count")"#,
                r#"context.Get<long>("count") <= -1"#,
            ),
        ] {
            for data in [
                json!({}),
                json!({"input":"ready","flag":true,"count":10}),
                json!({"count":-1}),
            ] {
                assert_eq!(
                    evaluate(left, data.clone()),
                    evaluate(right, data),
                    "{left}"
                );
            }
        }
    }

    #[test]
    fn string_helpers_distinguish_absent_null_empty_and_whitespace() {
        let empty = r#"string.IsNullOrEmpty(context.Get<string?>("optional"))"#;
        let blank = r#"string.IsNullOrWhiteSpace(context.Get<string?>("optional"))"#;
        for data in [json!({}), json!({"optional":null}), json!({"optional":""})] {
            assert!(evaluate(empty, data.clone()));
            assert!(evaluate(blank, data));
        }
        assert!(!evaluate(empty, json!({"optional":" \t"})));
        assert!(evaluate(blank, json!({"optional":" \t"})));
        assert!(!evaluate(blank, json!({"optional":"false"})));
        let positive = r#"!string.IsNullOrEmpty(context.Get<string>("input")) && context.Get<string>("input") == "ok""#;
        assert!(evaluate(positive, json!({"input":"ok"})));
        assert!(!evaluate(positive, json!({})));
    }

    #[test]
    fn recognized_plan_nonblank_and_bounded_list_count_keep_their_guards() {
        let regex = r#"context.Has("input") && Regex.IsMatch(context.Get<string>("input"), @"\S", RegexOptions.CultureInvariant | RegexOptions.NonBacktracking, TimeSpan.FromMilliseconds(100.0))"#;
        assert!(evaluate(regex, json!({"input":"\tvalue "})));
        assert!(!evaluate(regex, json!({"input":"\t "})));
        assert!(!evaluate(regex, json!({})));
        for invalid in [
            regex.replace(r"\S", r"\s"),
            regex.replace("100.0", "30000.0"),
            regex.replace("NonBacktracking", "None"),
        ] {
            assert!(translate(&invalid, &fields()).is_err());
        }
        let list = r#"context.Get<IReadOnlyList<string>>("items") != null && context.Get<IReadOnlyList<string>>("items").Count == 0"#;
        assert!(!evaluate(list, json!({})));
        assert!(evaluate(list, json!({"items":[]})));
        assert!(!evaluate(list, json!({"items":["missing"]})));
    }

    #[test]
    fn list_migration_enforces_projected_bytes_and_items_only_on_reads() {
        let count = r#"context.Get<IReadOnlyList<string>>("items").Count > 0"#;
        let present = r#"context.Get<IReadOnlyList<string>>("items") != null"#;
        let exact = json!({"items":vec!["é".repeat(512);32]});
        assert!(evaluate(count, exact));
        for (items, code) in [
            (json!(vec!["x"; 33]), "COLLECTION_ITEMS"),
            (json!(vec![""; 33]), "COLLECTION_ITEMS"),
            (json!(vec!["é".repeat(512); 33]), "COLLECTION_ITEMS"),
            (json!(["é".repeat(16384), "x"]), "COLLECTION_BYTES"),
        ] {
            let data = json!({"items":items});
            for source in [count, present] {
                let lua = translate(source, &fields()).unwrap();
                techne_loom_script_engine::compile_decision(lua.as_bytes(), &fields()).unwrap();
                let err = eval_bool_with_context(
                    &lua,
                    fields(),
                    &data.to_string(),
                    EvalLimits::default(),
                )
                .unwrap_err();
                assert!(err.to_string().contains(code), "{source}: {err}");
            }
            assert!(evaluate(&format!("true || {count}"), data.clone()));
            assert!(evaluate(r#"context.Has("items")"#, data));
        }
    }

    #[test]
    fn six_segment_csharp_limit_applies_to_both_presence_and_reads() {
        let catalog = ContextCatalog::from_json(
            r#"[
            {"path":"a.b.c.d.e.f","type":"boolean","nullable":false},
            {"path":"a.b.c.d.e.f.g","type":"boolean","nullable":false}
        ]"#,
        )
        .unwrap();
        for reader in ["Has", "Get<bool>"] {
            assert!(translate(&format!(r#"context.{reader}("a.b.c.d.e.f")"#), &catalog).is_ok());
            let err =
                translate(&format!(r#"context.{reader}("a.b.c.d.e.f.g")"#), &catalog).unwrap_err();
            assert!(err.to_string().contains("LOOM.EXPR.RESOURCE.CONTEXT_DEPTH"));
        }
    }

    #[test]
    fn field_pairs_use_only_typed_paths_and_boolean_alternatives() {
        let unequal = r#"context.Get<bool>("flag") != context.Get<bool?>("maybe")"#;
        let ordered = r#"context.Get<long>("count") < context.Get<long>("second_count")"#;
        let unequal_lua = translate(unequal, &fields()).unwrap();
        assert!(!unequal_lua.contains("function"));
        assert!(evaluate(unequal, json!({})));
        assert!(evaluate(unequal, json!({"flag":false,"maybe":null})));
        assert!(!evaluate(unequal, json!({"maybe":false})));
        assert!(!evaluate(ordered, json!({})));
        assert!(evaluate(ordered, json!({"count":-1})));
        assert!(!evaluate(ordered, json!({"count":1})));
        assert!(evaluate(ordered, json!({"second_count":1})));
        assert!(!evaluate(ordered, json!({"second_count":-1})));
        assert!(evaluate(ordered, json!({"count":2,"second_count":10})));
    }

    #[test]
    fn preserves_missing_defaults_and_nullable_presence() {
        for (source, expected) in [
            (r#"context.Get<bool>("flag")"#, false),
            (r#"context.Get<bool>("flag") == false"#, true),
            (r#"context.Get<long>("count") >= 0"#, true),
            (r#"context.Get<string>("input") != null"#, false),
            (r#"context.Get<string>("input") != "false""#, true),
            (r#"context.Get<bool?>("maybe") == false"#, false),
            (r#"context.Get<object?>("record") == null"#, true),
        ] {
            assert_eq!(evaluate(source, json!({})), expected, "{source}");
        }
        let null = r#"context.Has("maybe") && context.Get<bool?>("maybe") == null"#;
        assert!(evaluate(null, json!({"maybe":null})));
        assert!(!evaluate(null, json!({"maybe":false})));
        assert!(!evaluate(null, json!({})));
        assert!(evaluate(
            r#"context.Get<string>("input") != null"#,
            json!({"input":""})
        ));
        assert!(evaluate(
            r#"context.Get<object?>("record") != null"#,
            json!({"record":{}})
        ));
    }

    #[test]
    fn preserves_logic_precedence_escaped_text_and_exact_integers() {
        let expr = r#"!context.Get<bool>("flag") && (context.Get<string>("input") == "a\"b\\字\n" || context.Get<long>("count") > 9007199254740992L)"#;
        assert!(evaluate(expr, json!({"input":"a\"b\\字\n"})));
        assert!(evaluate(expr, json!({"count":9007199254740993_i64})));
        assert!(!evaluate(expr, json!({"count":9007199254740992_i64})));
        assert!(!evaluate(expr, json!({"flag":true,"count":i64::MAX})));
        assert!(evaluate(
            r#"context.Get<long>("count") == -9223372036854775808"#,
            json!({"count":i64::MIN})
        ));
        assert!(evaluate("true || false && false", json!({})));
    }

    #[test]
    fn field_equality_preserves_absent_defaults_without_coercing_empty_values() {
        for source in [
            r#"context.Get<bool>("flag") == context.Get<bool>("second_flag")"#,
            r#"context.Get<long>("count") == context.Get<long>("second_count")"#,
            r#"context.Get<string>("input") == context.Get<string>("second_input")"#,
        ] {
            assert!(evaluate(source, json!({})), "{source}");
        }
        let numbers = r#"context.Get<long>("count") == context.Get<long>("second_count")"#;
        assert!(evaluate(numbers, json!({"second_count":0})));
        assert!(!evaluate(numbers, json!({"count":1})));
        let text = r#"context.Get<string>("input") == context.Get<string>("second_input")"#;
        assert!(!evaluate(text, json!({"input":""})));
    }
    #[test]
    fn logical_flags_stay_boolean_and_only_field_equality_projects_text() {
        let flags = r#"context.Get<bool>("flag") && !context.Get<bool>("flag")"#;
        let lua = translate(flags, &fields()).unwrap();
        assert!(lua.contains("ctx:bool(") && !lua.contains("ctx:text("));
        assert!(!evaluate(flags, json!({"flag":true})));
        let pair = r#"context.Get<bool>("flag") == context.Get<bool?>("maybe")"#;
        let lua = translate(pair, &fields()).unwrap();
        assert_eq!(lua.matches("ctx:text(").count(), 2);
        assert!(evaluate(pair, json!({"flag":false,"maybe":false})));
        assert!(!evaluate(pair, json!({"flag":false,"maybe":null})));
        assert!(evaluate(pair, json!({"maybe":false})));
        assert!(!evaluate(pair, json!({"flag":true,"maybe":false})));
        let literal = r#"context.Get<string>("input") == "true""#;
        assert!(translate(literal, &fields()).unwrap().contains("ctx:get("));
        assert!(!evaluate(literal, json!({"input":"false"})));
        assert!(evaluate(
            r#"context.Get<long>("count") >= context.Get<long>("count")"#,
            json!({"count":10})
        ));
        assert!(
            translate(
                r#"context.Get<bool>("flag") == context.Get<string>("input")"#,
                &fields()
            )
            .is_err()
        );
    }

    #[test]
    fn rejects_mixed_dynamic_and_unsupported_predicates() {
        for bad in [
            r#"context.Get<string>("input") == true"#,
            r#"context.Get<bool>("flag") == "false""#,
            r#"context.Get<string>("input") == 0"#,
            r#"context.Get<string>("input")"#,
            r#"context.Get<bool>("input")"#,
            r#"context.Get<dynamic>("input") == false"#,
            r#"context.Get<bool>("maybe")"#,
            r#"context.Get<bool?>("maybe")"#,
            r#"context.Get<bool>("undeclared")"#,
            r#"context.Has(dynamicPath)"#,
            r#"context.Get<int>("count") > 0"#,
            r#"context.Get<long>("count") > 9223372036854775808"#,
            r#"context.Get<long>("count") >= 1.0"#,
            r#"context.Get<long>("count") == 1 L"#,
            r#"1 L != context.Get<long>("count")"#,
            r#"context.Get<long>("count") <= 1e2"#,
            r#"context.Get<long>("count") == 1m"#,
            r#"context.Get<long>("count") == 1 + 1"#,
            r#"context.Get<long>("count") == 0x10"#,
            r#"context.Get<bool>("flag") ? true : false"#,
            r#"context.Get<string>("input" + "suffix") == "x""#,
            r#"context.Get<string>("input") == (string) null"#,
            r#"1.1 == context.Get<long>("count")"#,
            r#"null == context.Get<bool>("flag")"#,
            r#""true" == context.Get<bool>("flag")"#,
            r#"false == context.Get<bool>("unknown")"#,
            r#"context.Get<bool>("flag") == context.Get<string>("input")"#,
            r#"context.Get<object?>("record") == context.Get<object?>("record")"#,
            r#"string.IsNullOrEmpty(context.Get<long>("count"))"#,
            r#"context.Get<IReadOnlyList<string>>("items").Count == 0.0"#,
            r#"context.Get<IReadOnlyList<string>>("items") == context.Get<IReadOnlyList<string>>("items")"#,
            r#"!context.Get<long>("count") > 0"#,
            r#"context.Get<string>("input").ToLower() == "x""#,
            r#"context.Get<string>("input") == "false"; Other()"#,
            "true &&",
            "true;",
            "x => true",
            "true /* unknown */",
        ] {
            assert!(translate(bad, &fields()).is_err(), "{bad}");
        }
        assert!(
            translate(
                &format!("{}true{}", "(".repeat(30), ")".repeat(30)),
                &fields()
            )
            .is_err()
        );
    }
}
