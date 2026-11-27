//! Unit tests for `JScript` control flow, expressions, `Session`/`Database`/`Math` automation, and builtins.

use super::super::{JScriptEngine, JsValue};
use crate::error::Result;
use crate::execution::script_engine::session::ScriptSession;
use std::collections::HashMap;

/// Verifies arithmetic precedence, variable bindings, recursion, and loops.
#[test]
fn test_jscript_arithmetic_control_structures_and_functions() -> Result<()> {
    let mut session = ScriptSession::default();
    let mut engine = JScriptEngine::new();

    crate::check_eq!(
        engine.execute(
            "var x = 10; var y = 20; var z = x + y * 2; z;",
            &mut session
        )?,
        JsValue::Number(50.0)
    );

    let fact_script = "
        function factorial(n) {
            if (n <= 1) {
                return 1;
            }
            return n * factorial(n - 1);
        }
        var sum = 0;
        for (var i = 1; i <= 4; i = i + 1) {
            sum += factorial(i);
        }
        sum;
    ";
    crate::check_eq!(
        engine.execute(fact_script, &mut session)?,
        JsValue::Number(33.0)
    );

    let while_script = r#"
        var i = 0;
        var acc = 0;
        while (i < 5) {
            acc += i;
            i++;
        }
        var cond = (acc > 5) ? "HIGH" : "LOW";
        var negated = !false;
        Session.Property("LEVEL") = cond;
        acc;
    "#;
    crate::check_eq!(
        engine.execute(while_script, &mut session)?,
        JsValue::Number(10.0)
    );
    crate::check_eq!(session.property("LEVEL"), "HIGH");
    Ok(())
}

/// Verifies block scoping, omitted `for` clauses, and implicit/explicit `return` statements.
#[test]
fn test_jscript_statements_scoping_and_returns() -> Result<()> {
    let mut session = ScriptSession::default();
    let mut engine = JScriptEngine::new();

    crate::check_eq!(
        engine.execute("var uninit; uninit;", &mut session)?,
        JsValue::Undefined
    );
    crate::check_eq!(
        engine.execute(
            "var outer = 1; { var inner = 2; outer = outer + inner; } outer;",
            &mut session
        )?,
        JsValue::Number(3.0)
    );

    let if_script = "
        var v = 0;
        if (false) { v = 1; } else { v = 2; }
        if (false) { v = 3; }
        v;
    ";
    crate::check_eq!(
        engine.execute(if_script, &mut session)?,
        JsValue::Number(2.0)
    );
    crate::check_eq!(
        engine.execute("var a = 0; for (; a < 3; ) { a++; } a;", &mut session)?,
        JsValue::Number(3.0)
    );

    let fn_script = "
        function earlyRet() { var x = 10; return; }
        function noRet() { var y = 20; }
        var r1 = earlyRet();
        var r2 = noRet();
        (r1 === undefined) && (r2 === undefined);
    ";
    crate::check_eq!(
        engine.execute(fn_script, &mut session)?,
        JsValue::Boolean(true)
    );
    Ok(())
}

/// Verifies unary prefix/postfix operators, binary short-circuiting, string `.length`, and index access.
#[test]
fn test_jscript_expressions_and_operators() -> Result<()> {
    let mut session = ScriptSession::default();
    let mut engine = JScriptEngine::new();

    let inc_dec = "
        var x = 5;
        var pre = ++x;
        var post = x++;
        var pre_d = --x;
        var post_d = x--;
        pre + post + pre_d + post_d + x;
    ";
    crate::check_eq!(
        engine.execute(inc_dec, &mut session)?,
        JsValue::Number(29.0)
    );
    crate::check_eq!(
        engine.execute(
            "var n = -(-10); var b = !(!true); (n === 10) && (b === true);",
            &mut session
        )?,
        JsValue::Boolean(true)
    );

    let bin_script = r#"
        var s = "hello";
        var len = s.length;
        var unk = s.unknown;
        var concat1 = 10 + " apples";
        var concat2 = "apples: " + 10;
        var div = 10 / 2;
        var sub = 10 - 2;
        var mul = 10 * 2;
        (len === 5) && (unk === undefined) && (div === 5) && (sub === 8) && (mul === 20);
    "#;
    crate::check_eq!(
        engine.execute(bin_script, &mut session)?,
        JsValue::Boolean(true)
    );

    let logic_script = r#"
        var falseAnd = false && (1 / 0);
        var trueOr = true || (1 / 0);
        var andT = true && 42;
        var orF = false || 99;
        var ternTrue = true ? "yes" : "no";
        var ternFalse = false ? "yes" : "no";
        (ternTrue == "yes") && (ternFalse == "no") && (andT === 42) && (orF === 99);
    "#;
    crate::check_eq!(
        engine.execute(logic_script, &mut session)?,
        JsValue::Boolean(true)
    );

    let session_index = r#"
        Session["MY_INDEX_PROP"] = "IndexVal";
        var readBack = Session["MY_INDEX_PROP"];
        readBack;
    "#;
    crate::check_eq!(
        engine.execute(session_index, &mut session)?,
        JsValue::String("IndexVal".to_string())
    );

    crate::check!(engine.execute("10 = 20;", &mut session).is_err());
    crate::check!(engine.execute("var f = 1; f();", &mut session).is_err());
    crate::check!(engine.execute("(123)(456);", &mut session).is_err());
    Ok(())
}

/// Verifies `Session`, `Session.Database`, `Math`, and global functions (`parseInt`, `parseFloat`, `String`, `isNaN`).
#[test]
fn test_jscript_session_database_math_and_builtins() -> Result<()> {
    let mut session = ScriptSession::default();
    session.set_property("PRODUCTNAME", "TestProduct");
    session.set_property("VersionNT", "600");
    let mut row = HashMap::new();
    row.insert("Property".to_string(), "TestProp".to_string());
    session.database_mut().insert_row("Property", row);

    let mut engine = JScriptEngine::new();
    let prop_script = r#"
        var current = Session.Property("PRODUCTNAME");
        Session.Property("PRODUCTNAME") = current + " v2";
        MY_FLAG = "ENABLED";
    "#;
    engine.execute(prop_script, &mut session)?;
    crate::check_eq!(session.property("PRODUCTNAME"), "TestProduct v2");
    crate::check_eq!(session.property("MY_FLAG"), "ENABLED");

    let auto_script = r#"
        var isWin = Session.EvaluateCondition("VersionNT >= 500");
        Session.Message(1, "Condition is: " + isWin);
        Session.DoAction("DoSomething");
        var sched = Session.Mode(16);
        var exists = Session.Database.TableExists("Property");
        var count = Session.Database.RowCount("Property");
        var mathVal = Math.floor(4.9);
        mathVal + count;
    "#;
    crate::check_eq!(
        engine.execute(auto_script, &mut session)?,
        JsValue::Number(5.0)
    );
    crate::check_eq!(session.messages().len(), 1);
    crate::check_eq!(
        crate::error::slice_get(session.messages(), 0)?.text,
        "Condition is: 1"
    );
    crate::check_eq!(session.executed_actions(), &["DoSomething".to_string()]);

    let math_script = r#"
        var parsed = parseInt("42");
        var badInt = parseInt("invalid");
        var floatVal = parseFloat("3.14");
        var badFloat = parseFloat("invalid");
        var strVal = String(100);
        var isNotNum = isNaN("abc");
        var isNum = isNaN(10);
        var c = Math.ceil(4.1);
        var r = Math.round(4.6);
        var a = Math.abs(-10);
        var mx = Math.max(5, 10);
        var mn = Math.min(5, 10);
        c + r + a + mx + mn;
    "#;
    crate::check_eq!(
        engine.execute(math_script, &mut session)?,
        JsValue::Number(35.0)
    );
    crate::check_eq!(
        engine.execute(
            "parseInt() + parseFloat() + String(); isNaN();",
            &mut session
        )?,
        JsValue::Boolean(true)
    );

    for bad_call in [
        "Session.UnknownMethod();",
        "Session.Database.UnknownMethod();",
        "Math.unknownMethod();",
        "(123).someMethod();",
    ] {
        crate::check!(
            engine.execute(bad_call, &mut session).is_err(),
            "{bad_call}"
        );
    }
    Ok(())
}
