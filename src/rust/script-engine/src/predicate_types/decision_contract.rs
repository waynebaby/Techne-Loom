//! Type-check the restricted workflow language before Lua can apply truthiness.
//! The Lua parser checks syntax. Only these expressions can reach workflow
//! evaluation. General Build/Edit/Verify chunks keep their own Lua environment.
use super::{Decision, Kind, Token, decision, matching_parens, tokenize};
use crate::{ContextCatalog, FieldKind, ScriptError};

type Result<T> = std::result::Result<T, ScriptError>;

#[derive(Clone, Copy, Eq, PartialEq, Debug)]
enum Type {
    Bool,
    NullableBool,
    Integer,
    Text,
    Nil,
    Array,
    Object,
    Unknown,
}

#[derive(Clone, Copy, Eq, PartialEq, Debug)]
enum Source {
    Literal,
    Field,
    // Parsing numeric text loses leading zeros. A parsed value is still a
    // field for comparison, but cannot use the legacy empty-string suffix.
    ParsedInteger,
    Projection,
    Presence,
    Guarded,
    Computed,
}

#[derive(Clone, Copy, Debug)]
struct Operand(Type, Source);

fn invalid(reason: &str) -> ScriptError {
    ScriptError::PredicateType(reason.to_owned())
}

impl Operand {
    fn boolean(self) -> Result<()> {
        // Only syntax-only validation can defer the type of ctx:get to the catalog.
        if !matches!(self.0, Type::Bool | Type::Unknown) {
            return Err(invalid(
                "Logic requires boolean scalars. Use ctx:bool for flags or compare typed operands.",
            ));
        }
        Ok(())
    }

    fn negatable(self) -> Result<()> {
        self.boolean()?;
        if self.1 == Source::Guarded {
            return Err(invalid(
                "Negating a presence guard can accept a missing value. Keep ctx:has outside the negation and test the flag itself.",
            ));
        }
        Ok(())
    }

    fn comparison(self, op: &str, right: Self) -> Result<Self> {
        use Source::*;
        use Type::*;
        let eq = matches!(op, "==" | "~=");
        let pair = |s| matches!(s, Field | ParsedInteger | Projection);
        if eq && pair(self.1) && pair(right.1) && !(self.1 == Projection && right.1 == Projection) {
            return Err(invalid(
                "Compare two context fields with ctx:text on both sides for equality or inequality.",
            ));
        }
        if !eq {
            if !matches!(self.0, Integer | Unknown) || !matches!(right.0, Integer | Unknown) {
                return Err(invalid(
                    "Numeric ordering requires two integers. Use ctx:integer on numeric strings.",
                ));
            }
        } else if self.0 != Nil && right.0 != Nil {
            if (self.1 == Projection) != (right.1 == Projection) {
                return Err(invalid(
                    "Use ctx:get with a typed literal. Reserve ctx:text for comparing two context fields.",
                ));
            }
            let scalar = |v| if v == NullableBool { Bool } else { v };
            if matches!(self.0, Array | Object)
                || matches!(right.0, Array | Object)
                || (self.0 != Unknown && right.0 != Unknown && scalar(self.0) != scalar(right.0))
            {
                return Err(invalid(
                    "Compare compatible scalars. Containers can only be checked against nil.",
                ));
            }
        }
        if self.1 == Guarded || right.1 == Guarded {
            return Err(invalid(
                "Use the presence guard directly and compare the guarded value separately.",
            ));
        }
        // Preserve presence checks through an extra Boolean comparison.
        // Otherwise (has(...) == true and flag) == false would accept missing input.
        Ok(Self(
            Bool,
            if self.1 == Presence || right.1 == Presence {
                Presence
            } else {
                Computed
            },
        ))
    }
}

pub(crate) fn validate(source: &str, catalog: Option<&ContextCatalog>) -> Result<Decision> {
    let tokens = tokenize(source);
    let bounds = matching_parens(&tokens);
    let form = decision(&tokens, &bounds).ok_or_else(|| {
        if tokens.len() >= 2 && tokens[0].text == "return" && (tokens[1].text == "nil"
            || matches!(tokens[1].kind, Kind::String | Kind::Number)
            || tokens.get(2).is_some_and(|t| t.text == ",")) {
            ScriptError::NonBooleanResult
        } else {
            invalid("Expected a single return (<boolean expression>) == true or == false with an unquoted boolean literal.")
        }
    })?;
    let mut parser = Parser {
        tokens: &tokens[2..bounds[1].expect("checked decision parentheses")],
        catalog,
    };
    let operand = parser.expr(0, 0)?;
    if !parser.tokens.is_empty() {
        return Err(invalid(
            "Unexpected operation. Use scalar comparisons, grouping and boolean logic only.",
        ));
    }
    if form.expected {
        operand.boolean()?;
    } else {
        operand.negatable()?;
    }
    Ok(form)
}

struct Parser<'a> {
    tokens: &'a [Token],
    catalog: Option<&'a ContextCatalog>,
}

impl<'a> Parser<'a> {
    fn next(&mut self) -> Result<&'a Token> {
        let (head, tail) = self
            .tokens
            .split_first()
            .ok_or_else(|| invalid("Incomplete decision operand."))?;
        self.tokens = tail;
        Ok(head)
    }

    fn need(&mut self, expected: &str) -> Result<()> {
        if self.next()?.text != expected {
            return Err(invalid(
                "Expected a grouped expression or a direct ctx:method('literal.path') read.",
            ));
        }
        Ok(())
    }

    // Lua precedence in descending order: unary, comparison, and, or.
    fn expr(&mut self, min: u8, depth: usize) -> Result<Operand> {
        if depth > 96 {
            return Err(ScriptError::ResourceLimit(
                "Decision nesting exceeds 96 levels".into(),
            ));
        }
        let token = self.next()?;
        let mut left = match token.text.as_str() {
            "(" => {
                let operand = self.expr(0, depth + 1)?;
                self.need(")")?;
                operand
            }
            "not" => {
                let value = self.expr(5, depth + 1)?;
                value.negatable()?;
                // Negating a presence check changes its truth, not its role as a guard.
                Operand(
                    Type::Bool,
                    if value.1 == Source::Presence {
                        Source::Presence
                    } else {
                        Source::Computed
                    },
                )
            }
            "#" => {
                let value = self.expr(5, depth + 1)?;
                if !matches!(value.0, Type::Array | Type::Unknown) {
                    return Err(invalid("Use # only for a catalog array."));
                }
                Operand(Type::Integer, Source::Computed)
            }
            "ctx" => self.read()?,
            "true" | "false" => Operand(Type::Bool, Source::Literal),
            "nil" => Operand(Type::Nil, Source::Literal),
            _ if token.kind == Kind::String => Operand(Type::Text, Source::Literal),
            _ if token.text == "-" || token.kind == Kind::Number => {
                let digits = if token.text == "-" {
                    self.next()?
                } else {
                    token
                };
                if !digits.text.bytes().all(|c| c.is_ascii_digit())
                    || digits.text.parse::<i64>().is_err()
                {
                    return Err(invalid("Use a signed 64-bit decimal integer literal."));
                }
                // C# long.MinValue would round through a Lua float as a single literal.
                if token.text == "-"
                    && digits.text == "9223372036854775807"
                    && self
                        .tokens
                        .get(0..2)
                        .is_some_and(|s| s[0].text == "-" && s[1].text == "1")
                {
                    self.tokens = &self.tokens[2..];
                }
                Operand(Type::Integer, Source::Literal)
            }
            _ => {
                return Err(invalid(
                    "Only literal-path context reads and scalar predicates are allowed. Dynamic paths, helper functions and variables cannot prove a boolean result.",
                ));
            }
        };
        // Published v1 hosts predate ctx:text. The only legacy projection
        // accepted here appends the empty string to a typed scalar.
        if min <= 4 && self.tokens.first().is_some_and(|op| op.text == "..") {
            self.next()?;
            if left.1 != Source::Field
                || !matches!(left.0, Type::Text | Type::Integer | Type::Unknown)
                || self.next()?.literal.as_deref() != Some("")
            {
                return Err(invalid(
                    "Only a direct ctx:get of a string or integer may use an empty suffix. Use ctx:text before any numeric conversion.",
                ));
            }
            left = Operand(Type::Text, Source::Projection);
        }
        while let Some(op) = self.tokens.first() {
            let precedence = match op.text.as_str() {
                "or" => 1,
                "and" => 2,
                "==" | "~=" | "<" | "<=" | ">" | ">=" => 3,
                _ => break,
            };
            if precedence < min {
                break;
            }
            self.next()?;
            let right = self.expr(precedence + 1, depth + 1)?;
            if precedence == 3 {
                left = left.comparison(&op.text, right)?;
            } else {
                left.boolean()?;
                right.boolean()?;
                let presence = left.1 == Source::Presence || right.1 == Source::Presence;
                let guarded = left.1 == Source::Guarded
                    || right.1 == Source::Guarded
                    || (op.text == "and" && presence);
                left = Operand(
                    Type::Bool,
                    if guarded {
                        Source::Guarded
                    } else if presence {
                        Source::Presence
                    } else {
                        Source::Computed
                    },
                );
            }
        }
        Ok(left)
    }

    fn read(&mut self) -> Result<Operand> {
        use FieldKind as K;
        self.need(":")?;
        let method = self.next()?.text.as_str();
        self.need("(")?;
        let path = self.next()?.literal.as_deref()
            .ok_or_else(||invalid("Context paths must be unescaped string literals. Computed paths are not supported."))?;
        self.need(")")?;
        let field = self
            .catalog
            .map(|catalog| {
                catalog
                    .field_spec(path)
                    .ok_or_else(|| ScriptError::UndeclaredField(path.into()))
            })
            .transpose()?;
        let kind = field.map(|s| s.kind);
        let allowed = |kinds: &[K]| kind.is_none_or(|k| kinds.contains(&k));
        let operand = match method {
            "has" => Operand(Type::Bool, Source::Presence),
            "list"
                if allowed(&[K::Array]) && field.is_none_or(|s| s.item_kind == Some(K::String)) =>
            {
                Operand(Type::Array, Source::Field)
            }
            "nonblank" if allowed(&[K::String]) => Operand(Type::Bool, Source::Computed),
            "bool" if allowed(&[K::Boolean, K::String]) => Operand(Type::Bool, Source::Field),
            "integer" if allowed(&[K::Integer, K::String]) => {
                Operand(Type::Integer, Source::ParsedInteger)
            }
            "text" if allowed(&[K::Boolean, K::String, K::Integer]) => {
                Operand(Type::Text, Source::Projection)
            }
            "get" => Operand(
                match kind {
                    Some(K::Boolean) if field.is_some_and(|s| s.nullable) => Type::NullableBool,
                    Some(K::Boolean) => Type::Bool,
                    Some(K::Integer) => Type::Integer,
                    Some(K::String) => Type::Text,
                    Some(K::Null) => Type::Nil,
                    Some(K::Array) => Type::Array,
                    Some(K::Object) => Type::Object,
                    Some(K::Decimal) => {
                        return Err(invalid(
                            "Decimal context fields are unsupported in decisions.",
                        ));
                    }
                    None => Type::Unknown,
                },
                Source::Field,
            ),
            _ => {
                return Err(invalid(&format!(
                    "Unsupported ctx:{method} read for field '{path}' ({kind:?})."
                )));
            }
        };
        Ok(operand)
    }
}
