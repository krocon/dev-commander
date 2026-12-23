use super::inline_values::MAX_INLINE_VALUE_CHARS;
use super::{
    BreakpointManager, BreakpointUpdate, ToggleBreakpointResult, extract_inline_values,
    interpolate_logpoint, matches_hit_condition,
};
use crate::models::{BreakpointSpec, DebugVariable};
use std::collections::BTreeMap;

#[test]
fn toggles_updates_and_groups_breakpoints() {
    let mut mgr = BreakpointManager::new();

    let ToggleBreakpointResult::Added { breakpoint: bp1 } = mgr.toggle("/src/app.ts", 10) else {
        panic!("expected added breakpoint");
    };
    assert_eq!(bp1.line, 10);
    assert_eq!(mgr.for_file("/src/app.ts").len(), 1);

    mgr.create_group("Auth Flow", Some("Login and JWT checks".to_owned()))
        .expect("create group");
    mgr.assign_to_group(&bp1.id, Some("Auth Flow".to_owned()))
        .expect("assign group");
    mgr.update(
        &bp1.id,
        BreakpointUpdate {
            condition: Some(Some("user.id === 42".to_owned())),
            ..BreakpointUpdate::default()
        },
    )
    .expect("update condition");

    assert_eq!(mgr.active_for_file("/src/app.ts").len(), 1);

    // Disabling the group deactivates all member breakpoints.
    let affected = mgr
        .set_group_enabled("Auth Flow", false)
        .expect("disable group");
    assert_eq!(affected, 1);
    assert!(mgr.active_for_file("/src/app.ts").is_empty());

    let summaries = mgr.list_groups();
    assert_eq!(summaries.len(), 1);
    assert_eq!(summaries[0].total_count, 1);
    assert_eq!(summaries[0].active_count, 0);

    // Re-enable group, then mute all globally.
    mgr.set_group_enabled("Auth Flow", true)
        .expect("enable group");
    assert_eq!(mgr.active_for_file("/src/app.ts").len(), 1);

    assert!(mgr.toggle_muted());
    assert!(mgr.active_for_file("/src/app.ts").is_empty());
    assert!(mgr.enabled_exception_filter_ids().is_empty());

    mgr.set_muted(false);
    assert_eq!(mgr.enabled_exception_filter_ids(), vec!["uncaught"]);

    // Toggling same file + line removes the breakpoint.
    let ToggleBreakpointResult::Removed {
        breakpoint: removed,
    } = mgr.toggle("/src/app.ts", 10)
    else {
        panic!("expected removed breakpoint");
    };
    assert_eq!(removed.id, bp1.id);
    assert!(mgr.for_file("/src/app.ts").is_empty());
}

#[test]
fn evaluates_hit_count_conditions() {
    assert!(matches_hit_condition("3", 3));
    assert!(!matches_hit_condition("3", 2));
    assert!(matches_hit_condition(">= 10", 10));
    assert!(matches_hit_condition(">= 10", 15));
    assert!(!matches_hit_condition(">= 10", 9));
    assert!(matches_hit_condition("% 5", 10));
    assert!(!matches_hit_condition("% 5", 7));
    assert!(!matches_hit_condition("% 5", 0));
    assert!(matches_hit_condition("!= 2", 3));
    assert!(matches_hit_condition("< 4", 3));
    assert!(matches_hit_condition("<= 4", 4));
}

#[test]
fn interpolates_logpoint_messages_with_dotted_paths_json_and_escapes() {
    let vars = BTreeMap::from([
        ("user.name".to_owned(), "Ada".to_owned()),
        ("count".to_owned(), "3".to_owned()),
        (
            "order".to_owned(),
            r#"{"id":99,"items":["book","pen"]}"#.to_owned(),
        ),
    ]);

    assert_eq!(
        interpolate_logpoint("User {user.name} has { count } items", &vars),
        "User Ada has 3 items"
    );
    assert_eq!(
        interpolate_logpoint("Order #{order.id} first={order.items.0}", &vars),
        "Order #99 first=book"
    );
    assert_eq!(
        interpolate_logpoint("Literal {{braces}} and {unknown}", &vars),
        "Literal {braces} and {unknown}"
    );
}

#[test]
fn extracts_inline_values_with_changed_highlighting() {
    let source = [
        "function checkout(items) {",
        "  let subtotal = 0;",
        "  const tax = subtotal * 0.2; // subtotal comment",
        "  const label = \"subtotal\";",
        "  const total = subtotal + tax;",
        "  return total;",
        "}",
    ];
    let vars = vec![
        DebugVariable {
            name: "subtotal".to_owned(),
            value: "42".to_owned(),
            var_type: Some("number".to_owned()),
            variables_reference: 0,
            evaluate_name: Some("subtotal".to_owned()),
            named_variables: None,
            indexed_variables: None,
            changed: false,
            pinned: false,
            memory_reference: None,
        },
        DebugVariable {
            name: "tax".to_owned(),
            value: "8.4".to_owned(),
            var_type: Some("number".to_owned()),
            variables_reference: 0,
            evaluate_name: Some("tax".to_owned()),
            named_variables: None,
            indexed_variables: None,
            changed: false,
            pinned: false,
            memory_reference: None,
        },
        DebugVariable {
            name: "total".to_owned(),
            value: "50.4".to_owned(),
            var_type: Some("number".to_owned()),
            variables_reference: 0,
            evaluate_name: Some("total".to_owned()),
            named_variables: None,
            indexed_variables: None,
            changed: false,
            pinned: false,
            memory_reference: None,
        },
    ];
    let prev = BTreeMap::from([
        ("subtotal".to_owned(), "42".to_owned()),
        ("tax".to_owned(), "0".to_owned()),
    ]);

    let inline = extract_inline_values("/src/checkout.ts", &source, 5, &vars, &prev);
    assert_eq!(inline.len(), 3);
    // All three appear on line 5 (`const total = subtotal + tax;`), ignoring string on line 4!
    assert_eq!(inline[0].name, "subtotal");
    assert_eq!(inline[0].line, 5);
    assert!(!inline[0].changed);

    assert_eq!(inline[1].name, "tax");
    assert_eq!(inline[1].line, 5);
    assert!(inline[1].changed);

    assert_eq!(inline[2].name, "total");
    assert_eq!(inline[2].line, 5);
    assert!(!inline[2].changed);
}

#[test]
fn delete_group_detaches_or_removes_members_and_handles_unicode_truncation() {
    let mut mgr = BreakpointManager::new();
    mgr.create_group("KeepBps", None).expect("group 1");
    mgr.create_group("DropBps", None).expect("group 2");

    let bp1 = mgr.add(BreakpointSpec::new("", "/src/a.ts", 4));
    let bp2 = mgr.add(BreakpointSpec::new("", "/src/a.ts", 8));
    mgr.assign_to_group(&bp1.id, Some("KeepBps".to_owned()))
        .expect("assign 1");
    mgr.assign_to_group(&bp2.id, Some("DropBps".to_owned()))
        .expect("assign 2");

    assert!(mgr.delete_group("KeepBps", false));
    assert_eq!(mgr.get(&bp1.id).and_then(|b| b.group.as_deref()), None);

    assert!(mgr.delete_group("DropBps", true));
    assert!(mgr.get(&bp2.id).is_none());

    // Unclosed brace and empty template in interpolate_logpoint
    let vars = BTreeMap::from([("x".to_owned(), "1".to_owned())]);
    assert_eq!(interpolate_logpoint("", &vars), "");
    assert_eq!(
        interpolate_logpoint("prefix {unclosed", &vars),
        "prefix {unclosed"
    );

    // Multi-byte Unicode truncation > 80 chars does not panic
    let long_unicode = "\u{00e4}".repeat(100);
    let source = ["let msg = \"hi\";"];
    let dbg_vars = vec![DebugVariable {
        name: "msg".to_owned(),
        value: long_unicode,
        var_type: Some("string".to_owned()),
        variables_reference: 0,
        evaluate_name: Some("msg".to_owned()),
        named_variables: None,
        indexed_variables: None,
        changed: false,
        pinned: false,
        memory_reference: None,
    }];
    let inline = extract_inline_values("/src/u.ts", &source, 1, &dbg_vars, &BTreeMap::new());
    assert_eq!(inline.len(), 1);
    assert!(inline[0].value.ends_with("..."));
    assert_eq!(inline[0].value.chars().count(), MAX_INLINE_VALUE_CHARS);
}

#[test]
fn extract_inline_values_ignores_block_comments_raw_strings_and_closed_inner_blocks() {
    let source = [
        "function compute() {",
        "  const total = 10;",
        "  /* multi-line block comment mentioning total",
        "     total = 999;",
        "  */",
        "  if (true) {",
        "    const total = 42; // shadowed in closed inner block",
        "  }",
        "  const label = `total`;",
        "  return total;",
        "}",
    ];
    let vars = vec![DebugVariable {
        name: "total".to_owned(),
        value: "10".to_owned(),
        var_type: Some("number".to_owned()),
        variables_reference: 0,
        evaluate_name: Some("total".to_owned()),
        named_variables: None,
        indexed_variables: None,
        changed: false,
        pinned: false,
        memory_reference: None,
    }];
    // At line 9 (`const label = \`total\`;`), line 7 is in a closed inner block and line 4 is
    // inside a block comment, so `total` must anchor to outer line 2!
    let inline = extract_inline_values("/src/scope.ts", &source, 9, &vars, &BTreeMap::new());
    assert_eq!(inline.len(), 1);
    assert_eq!(inline[0].line, 2);
}
