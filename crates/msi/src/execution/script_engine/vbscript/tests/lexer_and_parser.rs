//! Unit tests for `Variant` coercions, `VbLexer` tokenization, and `VbParser` error diagnostics.

use super::super::lexer::{VbLexer, VbToken, VbTokenKind};
use super::super::parser::VbParser;
use super::super::{VBScriptEngine, Variant};
use crate::error::Result;
use crate::execution::script_engine::session::ScriptSession;

/// Verifies `Variant` truthiness, integer, and string representations across all variants.
#[test]
fn test_vbscript_variant_methods() {
    assert!(!Variant::Empty.is_truthy());
    assert!(!Variant::Null.is_truthy());
    assert!(!Variant::Boolean(false).is_truthy());
    assert!(Variant::Boolean(true).is_truthy());
    assert!(!Variant::Integer(0).is_truthy());
    assert!(Variant::Integer(1).is_truthy());
    assert!(!Variant::String(String::new()).is_truthy());
    assert!(!Variant::String("0".to_string()).is_truthy());
    assert!(Variant::String("1".to_string()).is_truthy());
    assert!(Variant::Object("Session".to_string()).is_truthy());

    assert_eq!(Variant::Boolean(true).to_integer(), -1);
    assert_eq!(Variant::Boolean(false).to_integer(), 0);
    assert_eq!(Variant::Integer(42).to_integer(), 42);
    assert_eq!(Variant::String(" 100 ".to_string()).to_integer(), 100);
    assert_eq!(Variant::String("abc".to_string()).to_integer(), 0);
    assert_eq!(Variant::Empty.to_integer(), 0);
    assert_eq!(Variant::Null.to_integer(), 0);
    assert_eq!(Variant::Object("Session".to_string()).to_integer(), 0);

    assert_eq!(Variant::Empty.to_string_value(), "");
    assert_eq!(Variant::Null.to_string_value(), "Null");
    assert_eq!(Variant::Boolean(true).to_string_value(), "True");
    assert_eq!(Variant::Boolean(false).to_string_value(), "False");
    assert_eq!(Variant::Integer(42).to_string_value(), "42");
    assert_eq!(
        Variant::String("hello".to_string()).to_string_value(),
        "hello"
    );
    assert_eq!(
        Variant::Object("Session".to_string()).to_string_value(),
        "[object Session]"
    );
}

/// Verifies lexer line continuations, `'`/`rem` comments, escaped `""` quotes, keywords, and lexical errors.
#[test]
fn test_vbscript_lexer_tokens_and_errors() -> Result<()> {
    let mut session = ScriptSession::default();
    let mut engine = VBScriptEngine::new();

    let script = "
        ' single line comment
        rem another comment
        Dim a _
            , b
        a = 10
        b = 20
        Dim c : c = a + b
    ";
    engine.execute(script, &mut session)?;
    crate::check_eq!(engine.get_var("c", &session), Variant::Integer(30));

    let tab = char::from(9u8);
    let cr = char::from(13u8);
    let lf = char::from(10u8);
    let ws_script = format!("{tab}{cr} Dim _leading_under {cr}{lf} _leading_under = 10");
    engine.execute(&ws_script, &mut session)?;
    crate::check_eq!(
        engine.get_var("_leading_under", &session),
        Variant::Integer(10)
    );

    crate::check_eq!(
        engine.execute("' trailing comment without newline", &mut session)?,
        Variant::Empty
    );
    crate::check_eq!(
        engine.execute("rem trailing rem comment", &mut session)?,
        Variant::Empty
    );

    let quote_script = r#"
        Dim s
        s = "He said ""Hello"""
        s
    "#;
    crate::check_eq!(
        engine.execute(quote_script, &mut session)?,
        Variant::String(r#"He said "Hello""#.to_string())
    );

    let mut lex = VbLexer::new("Do Loop Until");
    crate::check_eq!(lex.tokenize_all()?.len(), 4);

    let dq = char::from(34u8);
    crate::check!(engine
        .execute(&format!("Dim s : s = {dq}unterminated"), &mut session)
        .is_err());
    crate::check!(engine
        .execute(
            "Dim n : n = 99999999999999999999999999999999999999999999999999999999999999999",
            &mut session
        )
        .is_err());
    crate::check!(engine.execute("Dim x : x = @", &mut session).is_err());

    let bs = char::from(92u8);
    let op_script = format!(
        "Dim v1, v2, v3, v4, v5, v6, v7 : v1 = (10 <> 20) : v2 = (10 <= 10) : v3 = (5 < 10) : v4 = (20 >= 20) : v5 = (20 > 10) : v6 = 10 {bs} 3 : v7 = 10 Mod 3"
    );
    engine.execute(&op_script, &mut session)?;
    crate::check_eq!(engine.get_var("v6", &session), Variant::Integer(3));
    crate::check_eq!(engine.get_var("v7", &session), Variant::Integer(1));
    Ok(())
}

/// Verifies `VbParser` EOF clamping, `End` boundary checks, and syntax error propagation.
#[test]
fn test_vbscript_parser_errors_and_boundaries() {
    let mut session = ScriptSession::default();
    let mut engine = VBScriptEngine::new();

    let mut p = VbParser::new(vec![]);
    assert_eq!(p.advance().kind, VbTokenKind::Eof);
    assert_eq!(p.advance().kind, VbTokenKind::Eof);

    let parser = VbParser::new(vec![
        VbToken {
            kind: VbTokenKind::KeywordEnd,
            line: 1,
            col: 1,
        },
        VbToken {
            kind: VbTokenKind::KeywordDim,
            line: 1,
            col: 5,
        },
    ]);
    assert!(!parser.is_end_sub());
    assert!(!parser.is_end_function());
    assert!(!parser.is_end_if());

    let lf = char::from(10u8);
    let bs = char::from(92u8);
    let parse_errors = vec![
        "Dim 123".to_string(),
        "On Error Foo".to_string(),
        "On Error Goto 1".to_string(),
        "On Error Resume Foo".to_string(),
        "On Resume Next".to_string(),
        "On Error Resume :".to_string(),
        "Sub 123".to_string(),
        "Sub Foo(a, b".to_string(),
        "Sub Foo(a, b) : Dim x".to_string(),
        format!("Sub f(){lf}a = :{lf}End Sub"),
        format!("Sub f(){lf}End 123"),
        "Function 123".to_string(),
        "Function Foo(a, b".to_string(),
        "Function Foo(a, b) : Dim x".to_string(),
        format!("Function f(){lf}a = :{lf}End Function"),
        format!("Function f(){lf}End 123"),
        "If 1 = 1".to_string(),
        "If 1 = 1 Then : Dim x".to_string(),
        "If False Then ElseIf True Then Dim x".to_string(),
        "If False Then Else Dim x".to_string(),
        format!("If {lf}"),
        format!("If True Then{lf}a = :{lf}End If"),
        format!("If True Then{lf}ElseIf {lf}Then"),
        format!("If True Then{lf}ElseIf True {lf}"),
        format!("If True Then{lf}ElseIf True Then{lf}a = :{lf}End If"),
        format!("If True Then{lf}Else{lf}a = :{lf}End If"),
        "While 1 = 1".to_string(),
        format!("While {lf}"),
        format!("While True{lf}a = :{lf}Wend"),
        "For 123".to_string(),
        "For i 10".to_string(),
        "For i = 1 10".to_string(),
        "For i = 1 To 10 : Dim x".to_string(),
        format!("For i = {lf}"),
        format!("For i = 1 To {lf}"),
        format!("For i = 1 To 5 Step {lf}"),
        format!("For i = 1 To 5{lf}a = :{lf}Next"),
        "Exit While".to_string(),
        "Set x 1".to_string(),
        "Set (1 + = 2".to_string(),
        "Set x = 1 +".to_string(),
        "Call (1 +".to_string(),
        "Call foo(:".to_string(),
        "Call foo(1, :".to_string(),
        "MySub 1, (1 +".to_string(),
        "Dim x : x = obj.123".to_string(),
        "Dim x : x = (1 + ".to_string(),
        "Dim x : x = 1 + +".to_string(),
        "x = 1 - :".to_string(),
        "x = 1 * :".to_string(),
        "x = 1 / :".to_string(),
        format!("x = 1 {bs} :"),
        "x = 1 Mod :".to_string(),
        r#"x = "a" & :"#.to_string(),
        "x = 1 = :".to_string(),
        "x = 1 <> :".to_string(),
        "x = 1 < :".to_string(),
        "x = 1 <= :".to_string(),
        "x = 1 > :".to_string(),
        "x = 1 >= :".to_string(),
        "x = 1 And :".to_string(),
        "x = 1 Or :".to_string(),
        "x = 1 Xor :".to_string(),
        "x = Not :".to_string(),
        "x = -:".to_string(),
    ];
    for bad_code in &parse_errors {
        assert!(
            engine.execute(bad_code, &mut session).is_err(),
            "{bad_code}"
        );
    }
    assert!(
        engine.execute("Sub BareNoParens\nEnd Sub\nSub IgnoredParam(123)\nEnd Sub\nSub LoopExit()\nWhile True\nIf True Then\nExit Sub\nx = 99\nEnd If\nWend\nEnd Sub\nCall LoopExit()", &mut session).is_ok()
    );
}
