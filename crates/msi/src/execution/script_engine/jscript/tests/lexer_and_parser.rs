//! Unit tests for `JsValue` coercions, `Lexer` tokenization/escapes, and `Parser` error diagnostics.

use super::super::lexer::TokenKind;
use super::super::parser::Parser;
use super::super::{JScriptEngine, JsValue};
use crate::error::Result;
use crate::execution::script_engine::session::ScriptSession;
use std::collections::HashMap;

/// Verifies `JsValue` truthiness, string formatting, and numeric conversions across all variants.
#[test]
#[allow(
    clippy::float_cmp,
    reason = "Tests exact IEEE-754 float representations for integer/literal coercions"
)]
fn test_jscript_jsvalue_methods_and_coercions() {
    assert!(!JsValue::Undefined.is_truthy());
    assert!(!JsValue::Null.is_truthy());
    assert!(!JsValue::Boolean(false).is_truthy());
    assert!(JsValue::Boolean(true).is_truthy());
    assert!(!JsValue::Number(0.0).is_truthy());
    assert!(!JsValue::Number(f64::NAN).is_truthy());
    assert!(JsValue::Number(1.0).is_truthy());
    assert!(!JsValue::String(String::new()).is_truthy());
    assert!(JsValue::String("hello".to_string()).is_truthy());
    assert!(JsValue::Object(HashMap::new()).is_truthy());
    assert!(JsValue::SessionObject.is_truthy());
    assert!(JsValue::DatabaseObject.is_truthy());
    assert!(JsValue::MathObject.is_truthy());

    assert_eq!(JsValue::Undefined.to_string_value(), "undefined");
    assert_eq!(JsValue::Null.to_string_value(), "null");
    assert_eq!(JsValue::Boolean(true).to_string_value(), "true");
    assert_eq!(JsValue::Boolean(false).to_string_value(), "false");
    assert_eq!(JsValue::Number(42.0).to_string_value(), "42");
    assert_eq!(JsValue::Number(42.5).to_string_value(), "42.5");
    assert_eq!(JsValue::Number(f64::NAN).to_string_value(), "NaN");
    assert_eq!(JsValue::Number(f64::INFINITY).to_string_value(), "inf");
    assert_eq!(JsValue::String("val".to_string()).to_string_value(), "val");
    assert_eq!(
        JsValue::Object(HashMap::new()).to_string_value(),
        "[object Object]"
    );
    assert_eq!(JsValue::SessionObject.to_string_value(), "[object Session]");
    assert_eq!(
        JsValue::DatabaseObject.to_string_value(),
        "[object Database]"
    );
    assert_eq!(JsValue::MathObject.to_string_value(), "[object Math]");

    assert!(JsValue::Undefined.to_number().is_nan());
    assert_eq!(JsValue::Null.to_number(), 0.0);
    assert_eq!(JsValue::Boolean(true).to_number(), 1.0);
    assert_eq!(JsValue::Boolean(false).to_number(), 0.0);
    assert_eq!(JsValue::Number(12.5).to_number(), 12.5);
    assert_eq!(JsValue::String(" 123 ".to_string()).to_number(), 123.0);
    assert!(JsValue::String("abc".to_string()).to_number().is_nan());
    assert!(JsValue::Object(HashMap::new()).to_number().is_nan());
    assert!(JsValue::SessionObject.to_number().is_nan());
    assert!(JsValue::DatabaseObject.to_number().is_nan());
    assert!(JsValue::MathObject.to_number().is_nan());
}

/// Verifies lexer string escapes, comments, identifiers, operators, and lexical error diagnostics.
#[test]
fn test_jscript_lexer_tokens_escapes_and_errors() -> Result<()> {
    let mut session = ScriptSession::default();
    let mut engine = JScriptEngine::new();

    let lf = char::from(10u8);
    let tab = char::from(9u8);
    let cr = char::from(13u8);
    let dq = char::from(34u8);
    let bs = char::from(92u8);
    let script = format!(r#"var s = "a{bs}nb{bs}tc{bs}rd{bs}"e{bs}'f{bs}{bs}g{bs}xh"; s;"#);
    let expected = format!("a{lf}b{tab}c{cr}d{dq}e'f{bs}gxh");
    let res = engine.execute(&script, &mut session)?;
    crate::check_eq!(res.to_string_value(), expected);

    crate::check_eq!(
        engine.execute("var s = 'single quote'; s;", &mut session)?,
        JsValue::String("single quote".to_string())
    );
    crate::check_eq!(
        engine.execute("// trailing comment without newline", &mut session)?,
        JsValue::Undefined
    );
    crate::check_eq!(
        engine.execute("/* unclosed comment at EOF", &mut session)?,
        JsValue::Undefined
    );
    crate::check_eq!(
        engine.execute("/* comment with * and then * / */", &mut session)?,
        JsValue::Undefined
    );
    crate::check_eq!(engine.execute("42", &mut session)?, JsValue::Number(42.0));
    crate::check_eq!(
        engine.execute("var _under$score = 10; _under$score", &mut session)?,
        JsValue::Number(10.0)
    );
    crate::check_eq!(
        engine.execute("var $dollar_var = 20; $dollar_var", &mut session)?,
        JsValue::Number(20.0)
    );

    for bad_lex in [
        r#"var s = "unterminated"#,
        &format!("var s = {dq}unterminated escape {bs}"),
        "var n = 12.34.56;",
        "var a = 1 & 2;",
        "var a = 1 | 2;",
        "var a = @;",
    ] {
        crate::check!(engine.execute(bad_lex, &mut session).is_err(), "{bad_lex}");
    }

    let op_script = "
        let x = 10;
        x += 5;
        x -= 3;
        var isStrictEq = (x === 12);
        var isStrictNeq = (x !== 13);
        var isLooseEq = (x == 12);
        var isLooseNeq = (x != 13);
        var modVal = x % 5;
        var isLe = (x <= 12);
        var isGe = (x >= 12);
        var isLt = (x < 20);
        var isGt = (x > 5);
        var n = null;
        x;
    ";
    crate::check_eq!(
        engine.execute(op_script, &mut session)?,
        JsValue::Number(12.0)
    );
    Ok(())
}

/// Verifies `Parser::advance` EOF clamping, syntax error line reporting, and malformed grammar rejection.
#[test]
fn test_jscript_parser_errors_and_eof() {
    let mut p = Parser::new(vec![]);
    assert_eq!(p.advance().kind, TokenKind::Eof);
    assert_eq!(p.advance().kind, TokenKind::Eof);

    let mut session = ScriptSession::default();
    let mut engine = JScriptEngine::new();

    let err = engine.execute("var x = ;", &mut session).err();
    assert!(err.is_some_and(|e| e.to_string().contains("at line 1")));
    assert_eq!(
        engine.execute("function f(123) {}", &mut session),
        Ok(JsValue::Undefined)
    );

    let parse_errors = [
        "var 123 = 4;",
        "if x > 0 { }",
        "if (x > 0 { }",
        "while x > 0 { }",
        "while (x > 0 { }",
        "for x; y; z) { }",
        "for (var i = 0 i < 10) { }",
        "for (var i = 0; i < 10; i++ { }",
        "function 123() { }",
        "function foo { }",
        "function foo(a, b { }",
        "function foo(a, b) ;",
        "function unclosed() { var a = 1;",
        "{ var b = 2;",
        "var x = obj.123;",
        "var x = obj[1;",
        "foo(1, 2;",
        "var x = (1 + 2;",
        "var x = 1 ? 2 ;",
        "var x = 1 + ;",
        "if (",
        "if (true)",
        "if (true) var a = ;",
        "if (true) { var a = 1; } else var b = ;",
        "while (",
        "while (true)",
        "while (true) var a = ;",
        "for (;",
        "for (var i = ;",
        "for (var i = 0; ;",
        "for (var i = 0; i < ;",
        "for (var i = 0; i < 5; i = ;",
        "for (var i = 0; i < 5; i++) var b = ;",
        "function f() { var a = ; }",
        "{ var a = ; }",
        "x = true ? : 2;",
        "x = true ? 1 : ;",
        "x = 1 - ;",
        "x = 1 * ;",
        "x = 1 / ;",
        "x = 1 % ;",
        "x = 1 == ;",
        "x = 1 != ;",
        "x = 1 === ;",
        "x = 1 !== ;",
        "x = 1 < ;",
        "x = 1 <= ;",
        "x = 1 > ;",
        "x = 1 >= ;",
        "x = 1 && ;",
        "x = 1 || ;",
        "x = -;",
        "x = !;",
        "obj[;",
        "fn(;",
        "fn(1, ;",
        "( ;",
        "return ( ;",
        "x += ( ;",
        "x -= ( ;",
        "++( ;",
        "--( ;",
    ];
    for bad_code in parse_errors {
        assert!(
            engine.execute(bad_code, &mut session).is_err(),
            "{bad_code}"
        );
    }
    assert!(engine
        .execute(
            "// line comment\n/* star * inside */ var z = 1;",
            &mut session
        )
        .is_ok());
}
