//! Unit tests for `VBScript` subroutines, functions, `On Error Resume Next`, `Err`, and COM `Session` automation.

use super::super::VBScriptEngine;
use crate::error::Result;
use crate::execution::script_engine::session::ScriptSession;
use std::collections::HashMap;

/// Verifies case-insensitive variables, `For ... To ... Next`, and `Session.Property`.
#[test]
fn test_vbscript_basic_and_session() -> Result<()> {
    let mut session = ScriptSession::default();
    session.set_property("INSTALLDIR", r"C:\App");

    let mut engine = VBScriptEngine::new();
    let script = r#"
        Dim dir, count
        dir = Session.Property("INSTALLDIR")
        Session.Property("INSTALLDIR") = dir & "\Sub"
        count = 0
        For i = 1 To 5
            count = count + i
        Next
        MY_OUT = CStr(count)
    "#;
    engine.execute(script, &mut session)?;
    crate::check_eq!(session.property("INSTALLDIR"), r"C:\App\Sub");
    crate::check_eq!(session.property("MY_OUT"), "15");
    Ok(())
}

/// Verifies `Sub`, `Function`, `Exit Sub`, `Exit Function`, and parameter restoration.
#[test]
fn test_vbscript_subroutines_and_functions() -> Result<()> {
    let mut session = ScriptSession::default();
    let mut engine = VBScriptEngine::new();
    let script = r#"
        Function AddNumbers(a, b)
            AddNumbers = a + b
        End Function

        Sub UpdateProp(val)
            If val > 10 Then
                Session.Property("STATUS") = "HIGH"
                Exit Sub
            End If
            Session.Property("STATUS") = "LOW"
        End Sub

        Dim res
        res = AddNumbers(7, 8)
        Call UpdateProp(res)
    "#;
    engine.execute(script, &mut session)?;
    crate::check_eq!(session.property("STATUS"), "HIGH");
    Ok(())
}

/// Verifies `On Error Resume Next`, `On Error Goto 0`, and the built-in `Err` object.
#[test]
fn test_vbscript_on_error_resume_next_and_err_object() -> Result<()> {
    let mut session = ScriptSession::default();
    let mut engine = VBScriptEngine::new();
    let script = r#"
        On Error Resume Next
        Dim x
        x = 10 / 0
        If Err.Number <> 0 Then
            Session.Property("CAUGHT_ERR") = "YES:" & CStr(Err.Number)
            Err.Clear
        End If
        Session.Property("AFTER_CLEAR") = CStr(Err.Number)
        On Error Goto 0
    "#;
    engine.execute(script, &mut session)?;
    crate::check_eq!(session.property("CAUGHT_ERR"), "YES:5");
    crate::check_eq!(session.property("AFTER_CLEAR"), "0");

    let fail_script = r#"
        On Error Goto 0
        Call Err.Raise(42, "Custom fatal error")
    "#;
    let err = engine.execute(fail_script, &mut session).err();
    crate::check!(err.is_some_and(|e| e.to_string().contains("#42")));
    Ok(())
}

/// Verifies `If`/`ElseIf`/`Else`, negative `For ... Step`, `While ... Wend`, and early routine exits inside loops.
#[test]
fn test_vbscript_control_flow_and_exits() -> Result<()> {
    let mut session = ScriptSession::default();
    let mut engine = VBScriptEngine::new();

    let if_script = r#"
        Dim res1, res2, res3
        If False Then
            res1 = 1
        ElseIf True Then
            res1 = 2
        Else
            res1 = 3
        End If

        If False Then
            res2 = 1
        ElseIf False Then
            res2 = 2
        Else
            res2 = 3
        End If

        If False Then
            res3 = 1
        End If
        Session.Property("IF_RES") = CStr(res1) & "," & CStr(res2) & "," & CStr(res3)
    "#;
    engine.execute(if_script, &mut session)?;
    crate::check_eq!(session.property("IF_RES"), "2,3,");

    let for_step_script = r#"
        Dim acc, i
        acc = 0
        For i = 5 To 1 Step -2
            acc = acc + i
        Next i
        Session.Property("STEP_ACC") = CStr(acc)
    "#;
    engine.execute(for_step_script, &mut session)?;
    crate::check_eq!(session.property("STEP_ACC"), "9");

    let while_script = r#"
        Dim w
        w = 0
        While w < 3
            w = w + 1
        Wend
        Session.Property("WHILE_W") = CStr(w)
    "#;
    engine.execute(while_script, &mut session)?;
    crate::check_eq!(session.property("WHILE_W"), "3");

    let exit_script = r#"
        Function EarlyExitFn(x)
            Dim k
            For k = 1 To 10
                If k = 3 Then
                    EarlyExitFn = 99
                    Exit Function
                End If
            Next
            EarlyExitFn = 0
        End Function

        Sub EarlyWhileSub()
            Dim c
            c = 0
            While c < 10
                c = c + 1
                If c = 2 Then
                    Exit Sub
                End If
            Wend
            Session.Property("UNREACHABLE") = "1"
        End Sub

        Sub BareCallSub(a, b)
            Session.Property("BARE_SUM") = CStr(a + b)
        End Sub

        Dim fn_out
        fn_out = EarlyExitFn(5)
        EarlyWhileSub
        BareCallSub 10, 25
        Session.Property("FN_OUT") = CStr(fn_out)
    "#;
    engine.execute(exit_script, &mut session)?;
    crate::check_eq!(session.property("FN_OUT"), "99");
    crate::check_eq!(session.property("UNREACHABLE"), "");
    crate::check_eq!(session.property("BARE_SUM"), "35");
    Ok(())
}

/// Verifies `Session`, `Database`, `Err` automation methods, built-in conversions, and string intrinsics.
#[test]
fn test_vbscript_builtins_automation_and_operators() -> Result<()> {
    let mut session = ScriptSession::default();
    session.set_property("EXISTING_PROP", "PropVal");
    session.set_property("VersionNT", "600");
    let mut row = HashMap::new();
    row.insert("Key".to_string(), "Val".to_string());
    session.database_mut().insert_row("CustomTable", row);

    let mut engine = VBScriptEngine::new();
    let expr_script = r#"
        Dim neg, inv, bAnd1, bAnd2, bOr1, bOr2, bXor, mul, subV, eVal, nVal, nothVal
        neg = -10
        inv = Not False
        bAnd1 = False And (1 / 0)
        bAnd2 = True And True
        bOr1 = True Or (1 / 0)
        bOr2 = False Or True
        bXor = True Xor False
        mul = 6 * 7
        subV = 20 - 5
        eVal = Empty
        nVal = Null
        Set nothVal = Nothing
        Dim fromProp
        fromProp = EXISTING_PROP
        Session.Property("EXPR_OUT") = fromProp & ":" & CStr(mul) & ":" & CStr(subV)
    "#;
    engine.execute(expr_script, &mut session)?;
    crate::check_eq!(session.property("EXPR_OUT"), "PropVal:42:15");

    let builtin_script = r#"
        Dim i1, i2, b1, l1, u1, lc1, t1, m1
        i1 = CInt("12")
        i2 = CLng("34")
        b1 = CBool(1)
        l1 = Len("hello")
        u1 = UCase("abc")
        lc1 = LCase("XYZ")
        t1 = Trim("  padded  ")
        m1 = MsgBox("Hello MsgBox")
        Session.Property("BUILTINS") = CStr(i1 + i2 + l1 + m1) & ":" & u1 & ":" & lc1 & ":" & t1 & ":" & CStr(b1)
    "#;
    engine.execute(builtin_script, &mut session)?;
    crate::check_eq!(session.property("BUILTINS"), "52:ABC:xyz:padded:True");
    crate::check_eq!(session.messages().len(), 1);
    crate::check_eq!(
        crate::error::slice_get(session.messages(), 0)?.text,
        "Hello MsgBox"
    );

    let auto_script = r#"
        Call Session.Property("DIRECT_SET", "Val2")
        Dim condRes, msgRes, modeRes, actRes, tblExists, tblCount, directProp
        condRes = Session.EvaluateCondition("VersionNT >= 500")
        msgRes = Session.Message(1, "Info msg")
        modeRes = Session.Mode(16)
        actRes = Session.DoAction("RunCustom")
        tblExists = Session.Database.TableExists("CustomTable")
        tblCount = Session.Database.RowCount("CustomTable")
        directProp = Session.DIRECT_SET
        Session.Property("AUTO_RES") = directProp & ":" & CStr(condRes) & ":" & CStr(tblExists) & ":" & CStr(tblCount)
    "#;
    engine.execute(auto_script, &mut session)?;
    crate::check_eq!(session.property("AUTO_RES"), "Val2:1:True:1");

    let err_script = r#"
        On Error Resume Next
        Call Err.Raise(99, "Recoverable error")
        Dim desc
        desc = Err.Description
        Call Err.Clear()
        Dim modZero
        modZero = 10 Mod 0
        Call NonExistentRoutine()
        Call Session.UnknownMethod()
        Call Session.Database.UnknownDbMethod()
        Call Err.UnknownErrMethod()
        10 = 20
        Session.DoAction("A") = 20
        Dim dummy : dummy = 5
        Call dummy.SomeMethod()
        Session.Property("ERR_DESC") = desc
    "#;
    engine.execute(err_script, &mut session)?;
    crate::check_eq!(session.property("ERR_DESC"), "Recoverable error");

    let mut strict_engine = VBScriptEngine::new();
    for bad in [
        "Dim x : x = 10 / 0",
        "Dim x : x = 10 Mod 0",
        "Call UndefinedFunc()",
        "10 = 20",
        "Call Session.NoSuchMethod()",
    ] {
        crate::check!(strict_engine.execute(bad, &mut session).is_err(), "{bad}");
    }
    Ok(())
}
