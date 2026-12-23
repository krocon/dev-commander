use super::{MOCK_DEFAULT_PROGRAM, MockDapServer, MockTraceStep, MockVarEntry};
use std::collections::BTreeMap;

impl MockDapServer {
    /// Creates a new [`MockDapServer`] preloaded with the default multi-frame checkout trace.
    pub fn new() -> Self {
        let user_var = MockVarEntry {
            name: "user".to_owned(),
            value: "{ id: 42, name: \"Ada\", role: \"admin\" }".to_owned(),
            var_type: "User".to_owned(),
            variables_reference: 201,
            evaluate_name: "user".to_owned(),
        };
        let items_var = MockVarEntry {
            name: "items".to_owned(),
            value: "[10, 20, 30]".to_owned(),
            var_type: "Array(3)".to_owned(),
            variables_reference: 202,
            evaluate_name: "items".to_owned(),
        };

        let make_num = |name: &str, value: &str| MockVarEntry {
            name: name.to_owned(),
            value: value.to_owned(),
            var_type: "number".to_owned(),
            variables_reference: 0,
            evaluate_name: name.to_owned(),
        };

        let steps = vec![
            MockTraceStep {
                line: 7,
                depth: 0,
                function_name: "calculateTotal".to_owned(),
                caller_line: None,
                locals: vec![
                    make_num("subtotal", "0"),
                    user_var.clone(),
                    items_var.clone(),
                ],
            },
            MockTraceStep {
                line: 8,
                depth: 0,
                function_name: "calculateTotal".to_owned(),
                caller_line: None,
                locals: vec![
                    make_num("subtotal", "60"),
                    user_var.clone(),
                    items_var.clone(),
                ],
            },
            MockTraceStep {
                line: 9,
                depth: 0,
                function_name: "calculateTotal".to_owned(),
                caller_line: None,
                locals: vec![
                    make_num("subtotal", "60"),
                    user_var.clone(),
                    items_var.clone(),
                ],
            },
            MockTraceStep {
                line: 2,
                depth: 1,
                function_name: "applyDiscount".to_owned(),
                caller_line: Some(9),
                locals: vec![
                    make_num("amount", "60"),
                    make_num("rate", "0.1"),
                    make_num("saved", "6"),
                ],
            },
            MockTraceStep {
                line: 3,
                depth: 1,
                function_name: "applyDiscount".to_owned(),
                caller_line: Some(9),
                locals: vec![
                    make_num("amount", "60"),
                    make_num("rate", "0.1"),
                    make_num("saved", "6"),
                ],
            },
            MockTraceStep {
                line: 10,
                depth: 0,
                function_name: "calculateTotal".to_owned(),
                caller_line: None,
                locals: vec![
                    make_num("subtotal", "60"),
                    make_num("discounted", "54"),
                    make_num("tax", "10.8"),
                    user_var.clone(),
                    items_var.clone(),
                ],
            },
            MockTraceStep {
                line: 11,
                depth: 0,
                function_name: "calculateTotal".to_owned(),
                caller_line: None,
                locals: vec![
                    make_num("subtotal", "60"),
                    make_num("discounted", "54"),
                    make_num("tax", "10.8"),
                    make_num("total", "64.8"),
                    user_var.clone(),
                    items_var.clone(),
                ],
            },
            MockTraceStep {
                line: 12,
                depth: 0,
                function_name: "calculateTotal".to_owned(),
                caller_line: None,
                locals: vec![
                    make_num("subtotal", "60"),
                    make_num("discounted", "54"),
                    make_num("tax", "10.8"),
                    make_num("total", "64.8"),
                    user_var,
                    items_var,
                ],
            },
        ];

        let mut children = BTreeMap::new();
        children.insert(
            201,
            vec![
                MockVarEntry {
                    name: "id".to_owned(),
                    value: "42".to_owned(),
                    var_type: "number".to_owned(),
                    variables_reference: 0,
                    evaluate_name: "user.id".to_owned(),
                },
                MockVarEntry {
                    name: "name".to_owned(),
                    value: "Ada".to_owned(),
                    var_type: "string".to_owned(),
                    variables_reference: 0,
                    evaluate_name: "user.name".to_owned(),
                },
                MockVarEntry {
                    name: "role".to_owned(),
                    value: "admin".to_owned(),
                    var_type: "string".to_owned(),
                    variables_reference: 0,
                    evaluate_name: "user.role".to_owned(),
                },
            ],
        );
        children.insert(
            202,
            vec![
                MockVarEntry {
                    name: "0".to_owned(),
                    value: "10".to_owned(),
                    var_type: "number".to_owned(),
                    variables_reference: 0,
                    evaluate_name: "items[0]".to_owned(),
                },
                MockVarEntry {
                    name: "1".to_owned(),
                    value: "20".to_owned(),
                    var_type: "number".to_owned(),
                    variables_reference: 0,
                    evaluate_name: "items[1]".to_owned(),
                },
                MockVarEntry {
                    name: "2".to_owned(),
                    value: "30".to_owned(),
                    var_type: "number".to_owned(),
                    variables_reference: 0,
                    evaluate_name: "items[2]".to_owned(),
                },
            ],
        );

        let closure_vars = vec![MockVarEntry {
            name: "currency".to_owned(),
            value: "EUR".to_owned(),
            var_type: "string".to_owned(),
            variables_reference: 0,
            evaluate_name: "currency".to_owned(),
        }];
        let global_vars = vec![MockVarEntry {
            name: "NODE_ENV".to_owned(),
            value: "development".to_owned(),
            var_type: "string".to_owned(),
            variables_reference: 0,
            evaluate_name: "NODE_ENV".to_owned(),
        }];

        Self {
            seq: 1,
            program_path: MOCK_DEFAULT_PROGRAM.to_owned(),
            stop_on_entry: false,
            steps,
            current_step: 0,
            started: false,
            terminated: false,
            next_bp_id: 1,
            breakpoints: BTreeMap::new(),
            exception_filters: Vec::new(),
            children,
            closure_vars,
            global_vars,
        }
    }
}
