//! Unit tests for `VBScript` routine shadowing, zero-argument intrinsics, member fallbacks, and fuel limits.

use super::super::ast::{Variant, VbExpr};
use super::super::VBScriptEngine;
use crate::error::{MsiError, Result};
use crate::execution::properties::EvaluationContext;
use crate::execution::script_engine::session::ScriptSession;

/// Verifies parameter shadowing restoration, non-object/unknown member fallbacks, and zero-arg intrinsics.
#[test]
fn test_vbscript_routine_shadowing_and_member_fallbacks() -> Result<()> {
    let mut session = ScriptSession::default();
    let mut engine = VBScriptEngine::new();

    let shadow_script = r#"
        Dim x, non_pub
        x = 100
        non_pub = "private"
        Sub ShadowParam(x, missingParam)
            x = 200
        End Sub
        Call ShadowParam(50)
        Session.Property("SHADOW_OUT") = CStr(x)
    "#;
    engine.execute(shadow_script, &mut session)?;
    crate::check_eq!(session.property("SHADOW_OUT"), "100");
    crate::check_eq!(session.property("non_pub"), "");

    let member_script = "
        Dim m1, m2, m3, num
        num = 42
        m1 = num.anything
        m2 = Err.UnknownProp
        Err.Clear
        m3 = Session.Database.UnknownProp
        Dim p1, p2, p3
        p1 = Session.Property()
        p2 = Session.Property(123)
        p3 = CInt() + CLng() + Len() + MsgBox()
        Dim s1, s2, s3, s4, b1
        s1 = CStr()
        s2 = UCase()
        s3 = LCase()
        s4 = Trim()
        b1 = CBool()
        Dim e1, e2, e3, e4, db1, db2
        e1 = Session.EvaluateCondition()
        e2 = Session.Message()
        e3 = Session.Mode()
        e4 = Session.DoAction()
        db1 = Session.Database.TableExists()
        db2 = Session.Database.RowCount()
        On Error Resume Next
        Err.Raise
        On Error Goto 0
    ";
    engine.execute(member_script, &mut session)?;

    let non_id_call = VbExpr::Call {
        callee: Box::new(VbExpr::Literal(Variant::Integer(1), 1, 1)),
        arguments: vec![],
        line: 1,
        col: 1,
    };
    crate::check_eq!(
        engine.eval_expression(&non_id_call, &mut session)?,
        Variant::Empty
    );

    engine.routines.insert(
        "weirdfn".to_string(),
        super::super::interpreter::VbRoutine {
            parameters: vec![],
            body: vec![super::super::ast::VbStmt::OnErrorGotoZero { line: 1, col: 1 }],
            is_function: true,
        },
    );
    crate::check_eq!(engine.execute("WeirdFn()", &mut session)?, Variant::Empty);

    let nested_exit_script = "
        Sub HelperExit()
            Exit Sub
        End Sub
        Sub OuterExitTest()
            If True Then
                Call HelperExit()
                Dim after_if : after_if = 1
            End If
        End Sub
        Call OuterExitTest()
    ";
    engine.execute(nested_exit_script, &mut session)?;

    for bad_assign in [
        r#"Dim o : o = 1 : o.Property("P") = "V""#,
        r#"Session.Database.Property("P") = "V""#,
        r#"Session.Other("P") = "V""#,
        r#"Session.Property() = "V""#,
        r#"Foo("P") = "V""#,
    ] {
        crate::check!(
            engine.execute(bad_assign, &mut session).is_err(),
            "{bad_assign}"
        );
    }

    let mut custom_obj_engine = VBScriptEngine::new();
    custom_obj_engine
        .variables
        .insert("otherobj".to_string(), Variant::Object("Other".to_string()));
    crate::check_eq!(
        custom_obj_engine.execute("Dim r : r = otherobj.foo : r", &mut session)?,
        Variant::Empty
    );
    crate::check!(custom_obj_engine
        .execute("Call otherobj.foo()", &mut session)
        .is_err());
    Ok(())
}

/// Verifies deterministic fuel exhaustion across `VBScript` loops, statements, and expressions.
#[test]
fn test_vbscript_fuel_budget_step_boundaries() {
    let mut engine = VBScriptEngine::new();

    let mut while_fuel = ScriptSession::with_fuel(EvaluationContext::new(), 10);
    assert!(matches!(
        engine.execute("While True : Wend", &mut while_fuel),
        Err(MsiError::ScriptRuntimeError { .. })
    ));

    let mut for_fuel = ScriptSession::with_fuel(EvaluationContext::new(), 5);
    assert!(matches!(
        engine.execute("For i = 1 To 100 : Next", &mut for_fuel),
        Err(MsiError::ScriptRuntimeError { .. })
    ));

    let lf = char::from(10u8);
    let bs = char::from(92u8);
    let fuel_stmts = vec![
        "Dim a".to_string(),
        "On Error Resume Next".to_string(),
        "On Error Goto 0".to_string(),
        "x = 1".to_string(),
        format!("Sub S(p){lf}x = p{lf}End Sub{lf}Call S(1)"),
        format!("Function F(p){lf}F = p{lf}End Function{lf}y = F(1)"),
        format!("If True Then{lf}x = 1{lf}End If"),
        format!("If False Then{lf}x = 1{lf}ElseIf True Then{lf}x = 2{lf}End If"),
        format!("If False Then{lf}x = 1{lf}Else{lf}x = 2{lf}End If"),
        format!("Dim w : w = 0{lf}While w < 1{lf}w = w + 1{lf}Wend"),
        format!("For i = 1 To 2 Step 1{lf}x = i{lf}Next"),
        r#"Session.Property("P") = "V""#.to_string(),
        r#"x = Session.Property("P")"#.to_string(),
        r#"x = Session.EvaluateCondition("1")"#.to_string(),
        r#"x = Session.Message(0, "m")"#.to_string(),
        "x = Session.Mode(1)".to_string(),
        r#"x = Session.DoAction("A")"#.to_string(),
        r#"x = Session.Database.TableExists("T")"#.to_string(),
        r#"x = Session.Database.RowCount("T")"#.to_string(),
        r#"On Error Resume Next : Err.Raise 1, "e" : Err.Clear"#.to_string(),
        "x = 1 + 2 - 1 * 2 / 1 Mod 2".to_string(),
        format!("x = 4 {bs} 2"),
        r#"x = "a" & "b""#.to_string(),
        "x = (1 = 1) And (1 <> 2) Or (1 < 2) Xor (2 > 1)".to_string(),
        "x = (1 <= 1) And (2 >= 2)".to_string(),
        "x = -1 : y = Not False".to_string(),
        r#"x = CInt("1") + CLng("2") + Len("ab") + MsgBox("hi")"#.to_string(),
        r#"x = CStr(1) & UCase("a") & LCase("B") & Trim(" c ") & CStr(CBool(1))"#.to_string(),
        "x = Session.Database : y = Err.Number : z = Err.Description".to_string(),
    ];

    for code in &fuel_stmts {
        let mut zero_fuel = ScriptSession::with_fuel(EvaluationContext::new(), 0);
        assert!(
            matches!(
                engine.execute(code, &mut zero_fuel),
                Err(MsiError::ScriptRuntimeError { .. })
            ),
            "zero fuel must fail on: {code}"
        );
        for step_fuel in 1..10 {
            let mut partial = ScriptSession::with_fuel(EvaluationContext::new(), step_fuel);
            let mut fresh = VBScriptEngine::new();
            let outcome = fresh.execute(code, &mut partial);
            assert!(outcome.is_ok() || matches!(outcome, Err(MsiError::ScriptRuntimeError { .. })));
        }
        let mut ample_fuel = ScriptSession::with_fuel(EvaluationContext::new(), 100);
        let mut fresh = VBScriptEngine::new();
        assert!(
            fresh.execute(code, &mut ample_fuel).is_ok(),
            "ample fuel must succeed on: {code}"
        );
    }
}
