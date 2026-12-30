use techne_loom_script_engine::{
    ContextCatalog, EvalLimits, FieldKind, FieldSpec, compile_source, eval_bool_with_context,
};

fn field(path: &str, kind: FieldKind, nullable: bool) -> FieldSpec {
    FieldSpec {
        path: path.to_owned(),
        kind,
        nullable,
        item_kind: None,
    }
}

fn catalog(fields: &[(&str, FieldKind, bool)]) -> ContextCatalog {
    ContextCatalog::new(
        fields
            .iter()
            .map(|(path, kind, nullable)| field(path, *kind, *nullable)),
    )
    .unwrap()
}

fn eval(
    source: &str,
    catalog: ContextCatalog,
    context: &str,
) -> Result<bool, techne_loom_script_engine::ScriptError> {
    eval_bool_with_context(source, catalog, context, EvalLimits::default())
}

#[test]
fn positive_gate_accepts_only_exact_true() {
    let source = r#"return (ctx:has("approved") and ctx:bool("approved")) == true"#;
    compile_source(source.as_bytes()).unwrap();
    let text = catalog(&[("approved", FieldKind::String, true)]);
    for (context, pass) in [
        (r#"{"approved":"true"}"#, true),
        (r#"{"approved":"false"}"#, false),
        ("{}", false),
    ] {
        assert_eq!(eval(source, text.clone(), context), Ok(pass), "{context}");
    }
    for bad in ["TRUE", "1", " true ", "", "unknown"] {
        let context = serde_json::json!({"approved":bad}).to_string();
        let err = eval(
            "return (not ctx:bool('approved')) == true",
            text.clone(),
            &context,
        )
        .unwrap_err();
        assert!(err.to_string().contains("LOOM.LUA.CONTEXT.BOOLEAN_INVALID"));
    }
    assert!(eval(source, text.clone(), r#"{"approved":null}"#).is_err());
    let flag = catalog(&[("approved", FieldKind::Boolean, false)]);
    assert_eq!(
        eval(source, flag.clone(), r#"{"approved":false}"#),
        Ok(false)
    );
    assert_eq!(eval(source, flag, r#"{"approved":true}"#), Ok(true));
    assert!(eval(source, text, r#"{"approved":true}"#).is_err());
}

#[test]
fn explicit_decision_requires_a_boolean_expectation_and_one_boolean_result() {
    use techne_loom_script_engine::{ScriptError, compile_decision, compile_predicate};
    let fields = catalog(&[("approved", FieldKind::String, false)]);
    let denied = "return (ctx:has('approved') and not ctx:bool('approved')) == true";
    let required = "return (ctx:bool('approved')) == false";
    let no = r#"{"approved":"false"}"#;
    for src in [
        denied,
        required,
        "return (('== true' == '== true')) == true; -- == false",
        "return (false or false) == false",
        "return (true --[=[ ) == false ]=] ) == true",
    ] {
        compile_decision(src.as_bytes(), &fields).unwrap();
        assert_eq!(eval(src, fields.clone(), no), Ok(true), "{src}");
    }
    assert_eq!(eval(denied, fields.clone(), "{}"), Ok(false));
    assert!(eval(required, fields.clone(), "{}").is_err());
    for source in [
        "return true",
        "return (true) == 'true'",
        "return (false) ~= true",
        "return (true) == (not false)",
        "return (true) and (false) == false",
        "return ('false') == true",
        "return (nil) == false",
        "return (0 and true) == true",
        "return (ctx:get('approved')) == false",
        "return true, false",
    ] {
        assert!(
            compile_decision(source.as_bytes(), &fields).is_err(),
            "{source}"
        );
    }
    assert!(compile_predicate(b"return true", &fields).is_err());
    for source in ["return true, false", "return false, nil"] {
        assert_eq!(
            techne_loom_script_engine::eval_bool(source),
            Err(ScriptError::NonBooleanResult),
            "{source}"
        );
    }
}

#[test]
fn mixed_typed_reads_reject_comparisons_in_both_operand_orders() {
    let catalog = catalog(&[
        ("word", FieldKind::String, false),
        ("amount", FieldKind::Integer, false),
    ]);
    let context = r#"{"word":"false","amount":2}"#;
    for source in [
        "return (ctx:text('word') == false) == true",
        "return (false == ctx:text('word')) == true",
        "return (ctx:integer('amount') == '2') == true",
        "return ('2' == ctx:integer('amount')) == true",
    ] {
        let compile_error = compile_source(source.as_bytes()).unwrap_err().to_string();
        assert!(
            compile_error.contains("LOOM.LUA.EXPR.TYPE_MISMATCH"),
            "{source}: {compile_error}"
        );
        let eval_error = eval(source, catalog.clone(), context)
            .unwrap_err()
            .to_string();
        assert!(
            eval_error.contains("LOOM.LUA.EXPR.TYPE_MISMATCH"),
            "{source}: {eval_error}"
        );
    }
}

#[test]
fn bare_text_guard_is_rejected_instead_of_using_lua_string_truthiness() {
    let source = "if ctx:text('word') then return true end; return false";
    let error = compile_source(source.as_bytes()).unwrap_err().to_string();
    assert!(error.contains("LOOM.LUA.EXPR.TYPE_MISMATCH"));
    let error = eval(
        source,
        catalog(&[("word", FieldKind::String, false)]),
        r#"{"word":"false"}"#,
    )
    .unwrap_err()
    .to_string();
    assert!(error.contains("LOOM.LUA.EXPR.TYPE_MISMATCH"));
}

#[test]
fn text_values_preserve_false_true_empty_case_and_unknown_as_strings() {
    let context = r#"{"false_word":"false","true_word":"true","empty":"","capital":"True","unknown":"unknown"}"#;
    let fields = [
        ("false_word", FieldKind::String, false),
        ("true_word", FieldKind::String, false),
        ("empty", FieldKind::String, false),
        ("capital", FieldKind::String, false),
        ("unknown", FieldKind::String, false),
    ];
    let source = "return (ctx:get('false_word') == 'false' and ctx:get('true_word') == 'true' and ctx:get('empty') == '' and ctx:get('capital') == 'True' and ctx:get('unknown') == 'unknown') == true";
    compile_source(source.as_bytes()).unwrap();
    assert_eq!(eval(source, catalog(&fields), context), Ok(true));

    for field in ["empty", "capital", "unknown"] {
        for flag in ["true", "false"] {
            let guard = format!("return (ctx:get('{field}') == '{flag}') == true");
            assert_eq!(eval(&guard, catalog(&fields), context), Ok(false));
        }
    }
    assert!(
        eval(
            "return ctx:get('false_word') and ctx:get('false_word') == 'false'",
            catalog(&fields),
            context
        )
        .is_err()
    );
}

#[test]
fn has_and_get_distinguish_missing_nullable_null_and_false() {
    let catalog = catalog(&[
        ("missing", FieldKind::Boolean, false),
        ("nullable", FieldKind::Boolean, true),
        ("disabled", FieldKind::Boolean, false),
    ]);
    let context = r#"{"nullable":null,"disabled":false}"#;
    let source = "return (not ctx:has('missing') and ctx:has('nullable') and ctx:get('nullable') == nil and ctx:has('disabled') and ctx:get('disabled') == false) == true";
    compile_source(source.as_bytes()).unwrap();
    assert_eq!(eval(source, catalog.clone(), context), Ok(true));

    let error = eval(
        "return (ctx:get('missing') == nil) == true",
        catalog,
        context,
    )
    .unwrap_err()
    .to_string();
    assert!(error.contains("LOOM.LUA.CONTEXT.MISSING: missing"));
}

#[test]
fn scalar_logic_rejects_containers_and_short_circuits() {
    let fields = catalog(&[
        ("flag", FieldKind::Boolean, false),
        ("missing", FieldKind::Boolean, false),
        ("word", FieldKind::String, false),
        ("rows", FieldKind::Array, false),
        ("info", FieldKind::Object, false),
        ("count", FieldKind::Integer, false),
    ]);
    let data = r#"{"flag":false,"word":"false","rows":[],"info":{},"count":1}"#;
    for path in ["rows", "info", "count"] {
        let source = format!("return (not ctx:bool('{path}')) == true");
        assert!(techne_loom_script_engine::compile_predicate(source.as_bytes(), &fields).is_err());
        assert!(eval(&source, fields.clone(), data).is_err());
    }
    for source in [
        "if ctx:get('rows') then return true end return false",
        "return not ctx:get('info')",
        "return ctx:get('word') and true",
    ] {
        assert!(
            techne_loom_script_engine::compile_predicate(source.as_bytes(), &fields).is_err(),
            "{source}"
        );
        assert!(eval(source, fields.clone(), data).is_err(), "{source}");
    }
    let short = "return (ctx:bool('flag') and ctx:bool('missing')) == true";
    techne_loom_script_engine::compile_predicate(short.as_bytes(), &fields).unwrap();
    assert_eq!(eval(short, fields.clone(), data), Ok(false));
    assert_eq!(
        eval(
            "return (not ctx:bool('flag') and not ctx:bool('word')) == true",
            fields.clone(),
            data
        ),
        Ok(true)
    );
    assert_eq!(
        eval(
            "return (ctx:text('flag') == ctx:text('word')) == true",
            fields.clone(),
            data
        ),
        Ok(true)
    );
    assert_eq!(
        eval(
            "return (ctx:get('flag') == false and ctx:get('word') == 'false') == true",
            fields,
            data
        ),
        Ok(true)
    );
}

#[test]
fn integer_reads_order_numeric_ten_above_two_while_text_orders_lexically() {
    let fields = catalog(&[
        ("ten", FieldKind::String, false),
        ("two", FieldKind::String, false),
    ]);
    let source = "return (ctx:integer('ten') > ctx:integer('two')) == true";
    let data = r#"{"ten":"10","two":"2"}"#;
    assert_eq!(eval(source, fields.clone(), data), Ok(true));
    assert!(
        eval(
            "return (ctx:text('ten') < ctx:text('two')) == true",
            fields,
            data
        )
        .is_err()
    );
}

#[test]
fn direct_aliases_require_explicit_text_for_cross_type_equality() {
    let fields = catalog(&[
        ("text_two", FieldKind::String, false),
        ("number_two", FieldKind::Integer, false),
    ]);
    let context = r#"{"text_two":"2","number_two":2}"#;
    let dynamic = "local text_value = ctx:get('text_two'); local number_value = ctx:get('number_two'); return text_value == number_value";
    compile_source(dynamic.as_bytes()).unwrap();
    assert!(eval(dynamic, fields.clone(), context).is_err());

    let explicit = "return (ctx:text('text_two') == ctx:text('number_two')) == true";
    compile_source(explicit.as_bytes()).unwrap();
    assert_eq!(eval(explicit, fields, context), Ok(true));
}

fn decision_catalog() -> ContextCatalog {
    catalog(&[
        ("word", FieldKind::String, false),
        ("other", FieldKind::String, false),
        ("enabled", FieldKind::Boolean, true),
    ])
}

fn reject_decisions(cases: &[&str]) {
    use techne_loom_script_engine::{ScriptError, compile_predicate};
    let fields = decision_catalog();
    let data = r#"{"word":"false","other":"false"}"#;
    for &source in cases {
        let compile_error = compile_predicate(source.as_bytes(), &fields).expect_err(source);
        assert!(
            matches!(
                compile_error,
                ScriptError::PredicateType(_) | ScriptError::UndeclaredField(_)
            ),
            "{source}: {compile_error}"
        );
        let runtime_error = eval(source, fields.clone(), data).expect_err(source);
        assert_eq!(runtime_error, compile_error, "{source}");
    }
}

#[test]
fn dynamic_paths_must_not_be_hidden_by_grouping_or_short_circuit() {
    reject_decisions(&[
        "return (ctx:get('wo' .. 'rd') and true) == true",
        "return (ctx:get(('word')) and true) == true",
        "return (ctx.get(ctx, 'word') or false) == true",
        "return (false and ctx:has('wo' .. 'rd')) == false",
        "return (true or ctx:get([=[word]=] .. '') == 'false') == true",
    ]);
}

#[test]
fn function_wrappers_cannot_use_lua_truthiness_or_discard_extra_results() {
    reject_decisions(&[
        "return ((function() return ctx:get('word') end)() and true) == true",
        "return (not (function() return 'false' end)()) == true",
        "return ((function() return true, false end)()) == true",
        "return ((function(key) return ctx:bool(key) end)('word')) == false",
    ]);
}

#[test]
fn field_comparisons_use_two_unmodified_text_projections() {
    reject_decisions(&[
        "return (ctx:get('word') == (ctx:get('other'))) == true",
        "return (ctx:bool('word') ~= ctx:bool('other')) == false",
        "return (ctx:get('word') == false) == true",
        "return (ctx:text('word') == 'false') == true",
        "return ((ctx:integer('word') .. '') == ctx:text('other')) == true",
        "return (ctx:text('other') ~= (ctx:integer('word') .. '')) == true",
        "return ((ctx:integer('word') .. '') == (ctx:integer('other') .. '')) == false",
        "return (true or ((ctx:integer('word')) .. '' == ctx:text('other'))) == true",
        "return (ctx:get('word') == ctx:text('other')) == true",
    ]);
}

#[test]
fn negating_a_missing_guard_cannot_be_disguised_by_logic_or_comparison() {
    reject_decisions(&[
        "return (ctx:has('word') and ctx:bool('word')) == false",
        "return (not (ctx:has('word') and ctx:bool('word'))) == true",
        "return ((ctx:has('word') == true) and ctx:bool('word')) == false",
        "return ((ctx:has('word') and ctx:bool('word')) or false) == false",
        "return ((not not ctx:has('enabled')) and ctx:bool('enabled')) == false",
        "return ((ctx:has('enabled') or false) and ctx:bool('enabled')) == false",
        "return (((ctx:has('enabled') ~= false) and ctx:bool('enabled')) == false) == true",
        "return (not ((false or ctx:has('enabled')) and not ctx:bool('enabled'))) == true",
        "return (false or ((true == ctx:has('enabled')) and ctx:bool('enabled'))) == false",
    ]);
}

#[test]
fn long_brackets_must_not_erase_repeated_line_breaks() {
    reject_decisions(&[
        "return (ctx:get('word') .. [[\r\r]] == ctx:get('other') .. '') == true",
        "return (ctx:has([[\n\nword]])) == true",
        "return (ctx:has([==[\n\r\rword]==])) == true",
        "return (ctx:get('word') .. [=[\r\n\n]=] == ctx:get('other') .. '') == true",
    ]);
}

#[test]
fn short_comments_must_end_on_every_lua_line_break() {
    reject_decisions(&[
        "return (false or -- comment\r ctx:get('word')) == true",
        "return (true -- comment\r and ctx:get('word')\n) == true",
        "return (true -- skip\n\r and ctx:get('word')) == true",
        "return (true -- skip\r\n and ctx:get('word')) == true",
    ]);
}

#[test]
fn workflow_decisions_reject_indirect_reads_and_negated_guard_bypasses() {
    reject_decisions(&[
        "return (ctx:get('enabled') or true) == true",
        "return (#ctx:get('word') > 0) == true",
        "return (true or (function() return ctx:get('word') end)()) == true",
        "return (not ((ctx:has('enabled') or false) and ctx:bool('enabled'))) == true",
    ]);
}

#[test]
fn one_initial_newline_and_typed_reads_still_work() {
    use techne_loom_script_engine::compile_predicate;
    let fields = decision_catalog();
    let data = r#"{"word":"false","other":"false"}"#;
    for source in [
        "return (ctx:text('word') == ctx:text('other')) == true",
        "return ((ctx:get('word') .. '') == (ctx:get('other') .. '')) == true",
        "return (ctx:has('enabled') and ctx:bool('enabled') or not ctx:bool('word')) == true",
        "return (ctx:has('enabled')) == false",
        "return (ctx:has([=[\r\nword]=]) and ctx:has([[\n\rother]])) == true",
        "return (ctx:get('word') .. [[\r\n]] == ctx:get('other') .. '') == true",
    ] {
        compile_predicate(source.as_bytes(), &fields).unwrap();
        assert_eq!(eval(source, fields.clone(), data), Ok(true), "{source}");
    }
}

#[test]
fn numeric_identifiers_keep_leading_zeros_but_allow_integer_order() {
    let fields = decision_catalog();
    for (word, other) in [
        ("0002", "2"),
        ("-0", "0"),
        ("000", "0"),
        ("-09223372036854775808", "-9223372036854775808"),
    ] {
        let data = serde_json::json!({"word":word,"other":other}).to_string();
        for source in [
            "return (ctx:text('word') ~= ctx:text('other')) == true",
            "return ((ctx:get('word') .. '') ~= (ctx:get('other') .. '')) == true",
            "return (ctx:integer('word') <= ctx:integer('other')) == true",
        ] {
            assert_eq!(
                eval(source, fields.clone(), &data),
                Ok(true),
                "{word} and {other}: {source}"
            );
        }
    }
}

#[test]
fn decision_depth_boundary_rejects_one_extra_group_even_in_dead_code() {
    use techne_loom_script_engine::{ScriptError, compile_predicate};
    let fields = decision_catalog();
    for (depth, accepted) in [(94, true), (95, true), (96, false)] {
        let source = format!(
            "return (true or {}false{}) == true",
            "(".repeat(depth),
            ")".repeat(depth)
        );
        let compiled = compile_predicate(source.as_bytes(), &fields);
        let result = eval(&source, fields.clone(), "{}");
        if accepted {
            assert_eq!(compiled, Ok(()));
            assert_eq!(result, Ok(true));
        } else {
            assert!(
                matches!(compiled, Err(ScriptError::ResourceLimit(_))),
                "{compiled:?}"
            );
            assert!(
                matches!(result, Err(ScriptError::ResourceLimit(_))),
                "{result:?}"
            );
        }
    }
}
