//! Unit tests for public property mirroring, `Object` member/index lookup, empty environment frames, and fuel limits.

use super::super::ast::{Expr, Stmt};
use super::super::{JScriptEngine, JsValue};
use crate::error::{MsiError, Result};
use crate::execution::properties::EvaluationContext;
use crate::execution::script_engine::session::ScriptSession;
use std::collections::HashMap;

/// Verifies public uppercase vs private mixed-case property mirroring across global and block scopes.
#[test]
fn test_jscript_public_property_mirroring() -> Result<()> {
    let mut session = ScriptSession::default();
    let mut engine = JScriptEngine::new();
    session.set_property("PUB_PROP", "InitialValue");

    let script = r#"
        var readBack = PUB_PROP;
        {
            var LOCAL_PUB = "Local1";
            LOCAL_PUB = "Local2";
        }
        PUB_PROP = "ModifiedValue";
        var non_pub = "local";
        non_pub = "updated";
        IMPLICIT_UPPER = "ImpVal";
        implicit_lower = "ImpLower";
    "#;
    engine.execute(script, &mut session)?;
    crate::check_eq!(session.property("PUB_PROP"), "ModifiedValue");
    crate::check_eq!(session.property("IMPLICIT_UPPER"), "ImpVal");
    crate::check_eq!(session.property("LOCAL_PUB"), "Local2");
    crate::check_eq!(session.property("implicit_lower"), "");
    crate::check_eq!(engine.lookup_var("UNBOUND_VARIABLE_XYZ", &session), None);
    Ok(())
}

/// Verifies member/index access on `Session`, `Database`, `Math`, primitives, and assignment LHS validation.
#[test]
fn test_jscript_member_index_and_assignment_validation() -> Result<()> {
    let mut session = ScriptSession::default();
    let mut engine = JScriptEngine::new();

    let access_script = r#"
        Session.DIRECT_MEMBER_SET = "DirectMemberVal";
        var direct_read = Session.DIRECT_MEMBER_SET;
        var d_prop = Session.Database.SomeProperty;
        var m_prop = Math.PI;
        var n_prop = (123).foo;
        var idx_num = (123)[0];
        var s_prop = "abc"[0];
        direct_read;
    "#;
    crate::check_eq!(
        engine.execute(access_script, &mut session)?,
        JsValue::String("DirectMemberVal".to_string())
    );
    crate::check_eq!(session.property("DIRECT_MEMBER_SET"), "DirectMemberVal");

    crate::check_eq!(
        engine.execute("Session.Property();", &mut session)?,
        JsValue::String(String::new())
    );
    crate::check_eq!(
        engine.execute("Session.Property(123);", &mut session)?,
        JsValue::String(String::new())
    );
    crate::check_eq!(
        engine.execute("Session.Property(123, 'val');", &mut session)?,
        JsValue::String("val".to_string())
    );
    crate::check_eq!(
        engine.execute("++(5); (5)++; --(5); (5)--;", &mut session)?,
        JsValue::Number(5.0)
    );
    crate::check_eq!(
        engine.execute("var m = Math; m.prop = 1;", &mut session)?,
        JsValue::Number(1.0)
    );
    crate::check_eq!(
        engine.execute(
            "(42).prop = 1; var s = 'str'; s[0] = 1; (42)[0] = 1;",
            &mut session
        )?,
        JsValue::Number(1.0)
    );

    for bad_lhs in [
        "Session.OtherMethod('arg') = 1;",
        "Session.Property() = 1;",
        "(42).Property('p') = 1;",
        "foo() = 1;",
    ] {
        crate::check!(engine.execute(bad_lhs, &mut session).is_err(), "{bad_lhs}");
    }
    Ok(())
}

/// Verifies `JsValue::Object` map access and defensive empty `env_stack` handling.
#[test]
fn test_jscript_object_map_and_empty_env_resilience() -> Result<()> {
    let mut session = ScriptSession::default();
    let mut engine = JScriptEngine::new();

    let mut map = HashMap::new();
    map.insert("test_key".to_string(), JsValue::Number(42.0));
    let obj = JsValue::Object(map);
    let expr_member = Expr::MemberAccess {
        object: Box::new(Expr::Literal(obj.clone(), 1, 1)),
        property: "test_key".to_string(),
        line: 1,
        col: 1,
    };
    crate::check_eq!(
        engine.eval_expression(&expr_member, &mut session)?,
        JsValue::Number(42.0)
    );
    let expr_index = Expr::IndexAccess {
        object: Box::new(Expr::Literal(obj, 1, 1)),
        index: Box::new(Expr::Literal(JsValue::String("test_key".to_string()), 1, 1)),
        line: 1,
        col: 1,
    };
    crate::check_eq!(
        engine.eval_expression(&expr_index, &mut session)?,
        JsValue::Number(42.0)
    );

    let mut empty_engine = JScriptEngine {
        env_stack: Vec::new(),
    };
    empty_engine.set_var("ANY_VAR", &JsValue::Null, &mut session);
    crate::check_eq!(
        empty_engine.eval_statement(
            &Stmt::VarDecl {
                name: "DUMMY".to_string(),
                init: None,
                line: 1,
                col: 1,
            },
            &mut session,
        )?,
        None
    );
    crate::check_eq!(
        empty_engine.eval_statement(
            &Stmt::FunctionDecl {
                name: "DUMMY_FN".to_string(),
                parameters: vec![],
                body: vec![],
                line: 1,
                col: 1,
            },
            &mut session,
        )?,
        None
    );
    Ok(())
}

/// Verifies deterministic fuel exhaustion across loops, statements, binary/unary operators, and calls.
#[test]
fn test_jscript_fuel_budget_step_boundaries() {
    let mut engine = JScriptEngine::new();

    let mut while_fuel = ScriptSession::with_fuel(EvaluationContext::new(), 10);
    let while_err = engine.execute("while (true) { }", &mut while_fuel).err();
    assert!(while_err.is_some_and(|e| e.to_string().contains("step limit")));

    let mut for_fuel = ScriptSession::with_fuel(EvaluationContext::new(), 10);
    assert!(matches!(
        engine.execute("for (var b = 0; ; b++) {}", &mut for_fuel),
        Err(MsiError::ScriptRuntimeError { .. })
    ));

    let valid_expressions = [
        "var x = 1;",
        "if (true) { var a = 1; } else { var b = 2; }",
        "return 42;",
        "function f(a, b) { return a; } f(1);",
        "1 + 2;",
        "1 - 2;",
        "1 * 2;",
        "1 / 2;",
        "1 % 2;",
        "1 == 2;",
        "1 != 2;",
        "1 === 2;",
        "1 !== 2;",
        "1 < 2;",
        "1 <= 2;",
        "1 > 2;",
        "1 >= 2;",
        "true && 2;",
        "false || 2;",
        "var x = 1; x = 2;",
        "var x = 1; x += 2;",
        "var x = 1; x -= 2;",
        "Session.Property('P');",
        "Session.Property('P', 'V');",
        "Session.DoAction('A');",
        "Session.Message(1, 'M');",
        "Session.Mode(1);",
        "Session.EvaluateCondition('1');",
        "var x = 0; while (x < 2) { x++; }",
        "for (var i = 0; i < 2; i++) { var y = i; }",
        "var t = true ? 1 : 2;",
        "var f = false ? 1 : 2;",
        "var u1 = -1; var u3 = !1;",
        "var x = 1; ++x; --x; x++; x--;",
        "Session.foo; Session['P']; Session.foo = 1; Session['P'] = 1;",
        "Math.abs(-1); Math.max(1, 2); Math.min(1, 2);",
        "Session.Database.TableExists('T'); Session.Database.RowCount('T');",
    ];
    for expr in valid_expressions {
        let mut zero_fuel = ScriptSession::with_fuel(EvaluationContext::new(), 0);
        assert!(
            matches!(
                engine.execute(expr, &mut zero_fuel),
                Err(MsiError::ScriptRuntimeError { .. })
            ),
            "zero fuel must fail on: {expr}"
        );
        for step_fuel in 1..8 {
            let mut partial = ScriptSession::with_fuel(EvaluationContext::new(), step_fuel);
            let outcome = engine.execute(expr, &mut partial);
            assert!(outcome.is_ok() || matches!(outcome, Err(MsiError::ScriptRuntimeError { .. })));
        }
        let mut ample_fuel = ScriptSession::with_fuel(EvaluationContext::new(), 100);
        assert!(
            engine.execute(expr, &mut ample_fuel).is_ok(),
            "ample fuel must succeed on: {expr}"
        );
    }
}
