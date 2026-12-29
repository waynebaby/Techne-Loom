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
        let err = eval("return not ctx:bool('approved')", text.clone(), &context).unwrap_err();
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
    // Existing hand-written workflows may still return one strict boolean.
    compile_predicate(b"return true", &fields).unwrap();
    for source in [
        "return",
        "return true, false",
        "return false, nil",
        "return ((function() return 'false' end)()) == false",
        "return ((function() return true, false end)()) == true",
        "return ((function() return {} end)()) == false",
    ] {
        assert_eq!(
            eval(source, fields.clone(), no),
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
        "return ctx:text('word') == false",
        "return false == ctx:text('word')",
        "return ctx:integer('amount') == '2'",
        "return '2' == ctx:integer('amount')",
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
    let source = "return ctx:text('false_word') == 'false' and ctx:text('true_word') == 'true' and ctx:text('empty') == '' and ctx:text('capital') == 'True' and ctx:text('unknown') == 'unknown'";
    compile_source(source.as_bytes()).unwrap();
    assert_eq!(eval(source, catalog(&fields), context), Ok(true));

    for field in ["empty", "capital", "unknown"] {
        for flag in ["true", "false"] {
            let guard = format!("return ctx:text('{field}') == '{flag}'");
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
    let source = "return not ctx:has('missing') and ctx:has('nullable') and ctx:get('nullable') == nil and ctx:has('disabled') and ctx:get('disabled') == false";
    compile_source(source.as_bytes()).unwrap();
    assert_eq!(eval(source, catalog.clone(), context), Ok(true));

    let error = eval("return ctx:get('missing') == nil", catalog, context)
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
        let source = format!("return not ctx:bool('{path}')");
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
    let short = "return ctx:bool('flag') and ctx:bool('missing')";
    techne_loom_script_engine::compile_predicate(short.as_bytes(), &fields).unwrap();
    assert_eq!(eval(short, fields.clone(), data), Ok(false));
    assert_eq!(
        eval(
            "return not ctx:bool('flag') and not ctx:bool('word')",
            fields.clone(),
            data
        ),
        Ok(true)
    );
    assert_eq!(
        eval(
            "return ctx:text('flag') == ctx:text('word')",
            fields.clone(),
            data
        ),
        Ok(true)
    );
    assert_eq!(
        eval(
            "return ctx:get('flag') == false and ctx:get('word') == 'false'",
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
    let source =
        "return ctx:integer('ten') > ctx:integer('two') and ctx:text('ten') < ctx:text('two')";
    compile_source(source.as_bytes()).unwrap();
    assert_eq!(eval(source, fields, r#"{"ten":"10","two":"2"}"#), Ok(true));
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

    let explicit = "return ctx:text('text_two') == ctx:text('number_two')";
    compile_source(explicit.as_bytes()).unwrap();
    assert_eq!(eval(explicit, fields, context), Ok(true));
}
