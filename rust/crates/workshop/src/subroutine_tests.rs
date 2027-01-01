use crate::{WorkshopValue, WorkshopVm, WorkshopWorldSnapshot, parse_workshop};

fn run(source: &str, ticks: u32) -> WorkshopVm {
    let program = parse_workshop(source).expect("parse");
    assert_eq!(program.unknown_summary_line(), None);
    let mut vm = WorkshopVm::new(program);
    for tick in 1..=ticks {
        let _ = vm.step_tick(&WorkshopWorldSnapshot {
            tick,
            ..WorkshopWorldSnapshot::default()
        });
    }
    vm
}

fn number(vm: &WorkshopVm, name: &str) -> Option<f64> {
    vm.global_var(name).map(WorkshopValue::as_f64)
}

const SUBROUTINES: &str = r#"
subroutines { 0: AddTen 1: Slow 2: Again }
rule("caller")
{
    event { Ongoing - Global; }
    actions
    {
        Global.A = 1;
        Call Subroutine(AddTen);
        Global.B = Global.A;
        If(True);
            Call Subroutine(Slow);
            Global.C = Global.A;
        End;
        Start Rule(Slow, Restart Rule);
        Global.D = 1;
        Call Subroutine(Again);
        Global.E = 1;
    }
}
rule("ten")
{
    event
    {
        Subroutine;
        AddTen;
    }
    actions
    {
        Global.A += 10;
        Abort;
        Global.A = 999;
    }
}
rule("slow")
{
    event
    {
        Subroutine;
        Slow;
    }
    actions
    {
        Wait(0.160, Ignore Condition);
        Global.A += 100;
    }
}
rule("again")
{
    event
    {
        Subroutine;
        Again;
    }
    actions
    {
        Global.F += 1;
        Call Subroutine(Again);
    }
}
"#;

#[test]
fn a_caller_resumes_after_its_subroutine_even_across_a_wait() {
    let vm = run(SUBROUTINES, 5);
    assert_eq!(number(&vm, "b"), Some(11.0));
    assert_eq!(number(&vm, "c"), None);
    let vm = run(SUBROUTINES, 12);
    assert_eq!(number(&vm, "c"), Some(111.0));
    assert_eq!(number(&vm, "d"), Some(1.0));
    assert_eq!(number(&vm, "a"), Some(111.0));
    // Endless recursion stops and the caller still finishes.
    assert_eq!(number(&vm, "e"), Some(1.0));
    // The started rule ran beside the caller.
    let vm = run(SUBROUTINES, 40);
    assert_eq!(number(&vm, "a"), Some(211.0));
}

#[test]
fn array_elements_are_stored_grown_and_modified() {
    let vm = run(
        r#"
rule("arrays")
{
    event { Ongoing - Global; }
    actions
    {
        Set Global Variable At Index(A, 2, 5);
        Modify Global Variable At Index(A, 2, Add, 4);
        Global.A[0] = 7;
        Global.A[0] *= 3;
        Set Global Variable At Index(A, -1, 99);
    }
}
"#,
        1,
    );
    assert_eq!(
        vm.global_var("a"),
        Some(&WorkshopValue::Array(vec![
            WorkshopValue::Number(21.0),
            WorkshopValue::Number(0.0),
            WorkshopValue::Number(9.0),
        ]))
    );
}
