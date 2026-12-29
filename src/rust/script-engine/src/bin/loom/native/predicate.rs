//! Explicit migration of a small C# predicate grammar. Never execute the source.
use super::*;
use techne_loom_script_engine::FieldKind;

pub(super) fn translate(source: &str, fields: &ContextCatalog) -> Result<String> {
    if source.len() > 8192 {
        return Err("predicate exceeds automatic migration limit".into());
    }
    let mut p = Parser {
        rest: source,
        fields,
    };
    let expr = p.or(0)?;
    if !p.rest.trim().is_empty() {
        return Err("unsupported trailing syntax".into());
    }
    Ok(format!("return ({expr}) == true"))
}

struct Access {
    path: String,
    key: String,
    kind: &'static str,
    nullable: bool,
}

impl Access {
    // A read can be absent even when the declared type is non-nullable.
    // Return its C# default without using Lua's truthiness as a coalescing operator.
    fn comparison_value(&self, textual: bool) -> String {
        let key = &self.key;
        let method = if textual { "text" } else { "integer" };
        let default = match (self.kind, self.nullable, textual) {
            ("long", false, true) => "\"0\"",
            ("long", false, false) => "0",
            ("bool", false, true) => "\"false\"",
            _ => "nil",
        };
        format!(
            "(function() if ctx:has({key}) then return ctx:{method}({key}) end return {default} end)()"
        )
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
    fn or(&mut self, depth: usize) -> Result<String> {
        let mut parts = vec![self.and(depth)?];
        while self.take("||") {
            parts.push(self.and(depth)?);
        }
        Ok(parts.join(" or "))
    }
    fn and(&mut self, depth: usize) -> Result<String> {
        let mut parts = vec![self.atom(depth)?];
        while self.take("&&") {
            parts.push(self.atom(depth)?);
        }
        Ok(parts.join(" and "))
    }
    fn atom(&mut self, depth: usize) -> Result<String> {
        if depth > 24 {
            return Err("excessive predicate nesting".into());
        }
        let negate = self.take("!");
        let value = if self.take("(") {
            let sub = self.or(depth + 1)?;
            self.need(")")?;
            format!("({sub})")
        } else if self.take("true") {
            "true".into()
        } else if self.take("false") {
            "false".into()
        } else {
            self.read(negate)?
        };
        Ok(if negate {
            format!("not ({value})")
        } else {
            value
        })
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
            let ty = ["bool", "long", "string", "object"]
                .into_iter()
                .find(|ty| self.take(ty))
                .ok_or("unsupported or dynamic context type")?;
            let nullable = self.take("?");
            self.need(">")?;
            Some((ty, nullable))
        };
        self.need("(")?;
        let path = self.string()?;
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
            _ => return Err(format!("unsupported field type for {path}").into()),
        };
        if ty != expected || nullable != spec.nullable {
            let suffix = if spec.nullable { "?" } else { "" };
            return Err(format!("field {path} requires Get<{expected}{suffix}>").into());
        }
        Ok(Access {
            key,
            path,
            kind: ty,
            nullable,
        })
    }

    fn read(&mut self, negate: bool) -> Result<String> {
        let left = self.access()?;
        let Access {
            ref key,
            ref path,
            kind: ty,
            nullable,
        } = left;
        let has = format!("ctx:has({key})");
        if ty == "has" {
            return Ok(has);
        }
        let comparison = ["==", "!=", "<=", ">=", "<", ">"]
            .into_iter()
            .find(|op| self.take(op));
        if negate && (ty != "bool" || nullable || comparison.is_some()) {
            return Err("negate a boolean or a parenthesized comparison".into());
        }
        // Reflect Get<T>'s missing defaults without folding present null, empty text or zero.
        let (method, default) = match ty {
            "long" if !nullable => ("integer", "0"),
            "bool" if !nullable => ("bool", "false"),
            _ => ("get", "nil"),
        };
        let value = format!("ctx:{method}({key})");
        let Some(op) = comparison else {
            if ty == "bool" && !nullable {
                return Ok(format!("({has} and {value})"));
            }
            return Err(format!("{ty} field {path} requires an explicit comparison").into());
        };
        if !matches!(op, "==" | "!=") && (ty != "long" || nullable) {
            return Err(format!("ordering requires a non-nullable long, got {ty}").into());
        }
        let op = if op == "!=" { "~=" } else { op };
        if self.rest.trim_start().starts_with("context") {
            let right = self.access()?;
            if right.kind != ty || ty == "object" {
                return Err("incompatible C# field comparison or reference equality".into());
            }
            let equality = matches!(op, "==" | "~=");
            if !equality && right.nullable {
                return Err("ordering requires non-nullable integer operands".into());
            }
            let a = left.comparison_value(equality);
            let b = right.comparison_value(equality);
            return Ok(format!("({a} {op} {b})"));
        }
        let literal = if (nullable || matches!(ty, "object" | "string")) && self.take("null") {
            "nil".to_owned()
        } else {
            match ty {
                "bool" if self.take("true") => "true".into(),
                "bool" if self.take("false") => "false".into(),
                "string" => author::literal(&json!(self.string()?)),
                "long" => self.integer()?,
                _ => return Err(format!("unsupported {ty} comparison for {path}").into()),
            }
        };
        let present = format!("({has} and {value} {op} {literal})");
        if default == "nil" {
            let missing_passes = (literal == "nil") == (op == "==");
            return Ok(if missing_passes {
                format!("(not {has} or {present})")
            } else {
                present
            });
        }
        Ok(format!(
            "({present} or (not {has} and {default} {op} {literal}))"
        ))
    }
    fn integer(&mut self) -> Result<String> {
        let s = self.rest.trim_start();
        let digits = s.strip_prefix('-').unwrap_or(s);
        let tail = digits.trim_start_matches(|c: char| c.is_ascii_digit());
        let number = s[..s.len() - tail.len()]
            .parse::<i64>()
            .map_err(|_| "expected signed 64-bit integer")?;
        self.rest = tail;
        self.take("L");
        // Lua parses the positive magnitude of MIN as a float before negation.
        Ok(if number == i64::MIN {
            "(-9223372036854775807 - 1)".into()
        } else {
            number.to_string()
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
