use super::*;

#[test]
fn detects_typescript_typed_declaration_return_call_and_condition() {
    let decl_src = "const user: UserProfile = ";
    let decl_hint = analyze_expected_type(
        decl_src,
        LanguageId::TypeScript,
        EditorPosition::new(1, decl_src.len() + 1),
    );
    assert_eq!(decl_hint.type_name.as_deref(), Some("UserProfile"));
    assert_eq!(decl_hint.context_kind, ExpectedTypeContextKind::Declaration);
    assert_eq!(decl_hint.category, ExpectedTypeCategory::Custom);

    let ret_src = "function loadOrder(): Promise<Order> {\n  return \n}";
    let ret_hint =
        analyze_expected_type(ret_src, LanguageId::TypeScript, EditorPosition::new(2, 10));
    assert_eq!(ret_hint.type_name.as_deref(), Some("Promise<Order>"));
    assert_eq!(ret_hint.context_kind, ExpectedTypeContextKind::Return);
    assert_eq!(ret_hint.category, ExpectedTypeCategory::Promise);

    let call_src = "saveOrder(orderId, ";
    let call_hint = analyze_expected_type(
        call_src,
        LanguageId::TypeScript,
        EditorPosition::new(1, call_src.len() + 1),
    );
    assert_eq!(
        call_hint.context_kind,
        ExpectedTypeContextKind::CallArgument
    );
    assert_eq!(call_hint.arg_index, Some(1));

    let cond_src = "if (";
    let cond_hint =
        analyze_expected_type(cond_src, LanguageId::TypeScript, EditorPosition::new(1, 5));
    assert!(cond_hint.is_boolean_context);
    assert_eq!(cond_hint.category, ExpectedTypeCategory::Boolean);
}

#[test]
fn detects_rust_typed_let_return_and_condition() {
    let let_src = "fn demo() {\n    let cfg: AppConfig = \n}";
    let let_hint = analyze_expected_type(let_src, LanguageId::Rust, EditorPosition::new(2, 26));
    assert_eq!(let_hint.type_name.as_deref(), Some("AppConfig"));
    assert_eq!(let_hint.context_kind, ExpectedTypeContextKind::Declaration);

    let ret_src = "fn load_user() -> Result<User, DcError> {\n    return \n}";
    let ret_hint = analyze_expected_type(ret_src, LanguageId::Rust, EditorPosition::new(2, 12));
    assert_eq!(ret_hint.type_name.as_deref(), Some("Result<User, DcError>"));
    assert_eq!(ret_hint.category, ExpectedTypeCategory::Result);

    let cond_src = "fn check() {\n    if \n}";
    let cond_hint = analyze_expected_type(cond_src, LanguageId::Rust, EditorPosition::new(2, 8));
    assert!(cond_hint.is_boolean_context);
    assert_eq!(cond_hint.type_name.as_deref(), Some("bool"));
}

#[test]
fn matches_compatible_types_across_wrappers_and_signatures() {
    let promise_order = hint_from_type(
        "Promise<Order>".to_owned(),
        ExpectedTypeContextKind::Return,
        0.95,
    );
    assert!(types_are_compatible(
        &promise_order,
        "(method) fetchOrder(id: string): Promise<Order>",
        Some("method")
    ));
    assert!(types_are_compatible(
        &promise_order,
        "Order | undefined",
        Some("variable")
    ));
    assert!(!types_are_compatible(
        &promise_order,
        "(property) count: number",
        Some("property")
    ));

    let rust_result = hint_from_type(
        "Result<User, DcError>".to_owned(),
        ExpectedTypeContextKind::Return,
        0.95,
    );
    assert!(types_are_compatible(
        &rust_result,
        "fn() -> Option<User>",
        Some("function")
    ));

    let bool_hint = boolean_condition_hint("boolean", 0.9);
    assert!(types_are_compatible(
        &bool_hint,
        "(method) isReady(): boolean",
        Some("method")
    ));
    assert!(types_are_compatible(
        &bool_hint,
        "fn(&self) -> bool",
        Some("method")
    ));
}

#[test]
fn infers_python_pep484_and_java_static_expected_types() {
    let py_src = "def load_user(uid: int) -> UserProfile:\n    return ";
    let py_ret = analyze_expected_type(py_src, LanguageId::Python, EditorPosition::new(2, 12));
    assert_eq!(py_ret.type_name.as_deref(), Some("UserProfile"));
    assert_eq!(py_ret.context_kind, ExpectedTypeContextKind::Return);

    let py_ann = "active_order: Order = ";
    let py_decl = analyze_expected_type(py_ann, LanguageId::Python, EditorPosition::new(1, 23));
    assert_eq!(py_decl.type_name.as_deref(), Some("Order"));

    let java_src =
        "class Service {\n    public Order findOrder(long id) {\n        return \n    }\n}";
    let java_ret = analyze_expected_type(java_src, LanguageId::Java, EditorPosition::new(3, 16));
    assert_eq!(java_ret.type_name.as_deref(), Some("Order"));
    assert_eq!(java_ret.context_kind, ExpectedTypeContextKind::Return);

    let java_decl_src =
        "class Service {\n    void run() {\n        UserAccount account = \n    }\n}";
    let java_decl =
        analyze_expected_type(java_decl_src, LanguageId::Java, EditorPosition::new(3, 31));
    assert_eq!(java_decl.type_name.as_deref(), Some("UserAccount"));
}
