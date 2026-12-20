use super::*;

#[test]
fn validates_jsonc_with_comments_and_trailing_commas() {
    let jsonc = r#"{
  // Single line comment with http://example.com
  "compilerOptions": {
    /* Multi-line
       block comment */
    "strict": true,
    "url": "https://example.com//keep",
  },
}"#;
    let result = validate_json(jsonc, true);
    assert!(result.valid);
    assert!(result.errors.is_empty());

    let strict_result = validate_json(jsonc, false);
    assert!(!strict_result.valid);
    assert_eq!(strict_result.errors[0].line, 2);
}

#[test]
fn reports_exact_line_and_column_after_comments() {
    let broken = "{\n  // comment line 2\n  \"ok\": 1,\n  \"bad\": }\n}";
    let result = validate_json(broken, true);
    assert!(!result.valid);
    assert_eq!(result.errors.len(), 1);
    assert_eq!(result.errors[0].line, 4);
    assert!(result.errors[0].column >= 9);
}

#[test]
fn formats_pretty_minify_and_sort_keys() {
    let input = r#"{"z": 1, "a": {"d": 4, "b": 2}}"#;
    let minified = format_json(input, JsonFormatMode::Minify, 2, true).unwrap();
    assert!(!minified.contains('\n'));
    assert!(!minified.contains(": "));
    assert!(minified.contains("\"z\":1"));

    let pretty = format_json(input, JsonFormatMode::Pretty, 4, true).unwrap();
    assert!(pretty.contains("\n    "));

    let sorted = format_json(input, JsonFormatMode::SortKeys, 2, true).unwrap();
    let a_idx = sorted.find("\"a\"").unwrap();
    let z_idx = sorted.find("\"z\"").unwrap();
    let b_idx = sorted.find("\"b\"").unwrap();
    let d_idx = sorted.find("\"d\"").unwrap();
    assert!(a_idx < z_idx);
    assert!(b_idx < d_idx);
}

#[test]
fn queries_json_path_root_key_index_wildcard_and_recursive() {
    let sample = r#"{
          "project": "Dev Commander",
          "items": [
            { "id": 1, "name": "Editor", "meta": { "tag": "core" } },
            { "id": 2, "name": "Diff", "meta": { "tag": "vcs" } }
          ]
        }"#;

    let root = query_json_path(sample, "$").unwrap();
    assert_eq!(root.len(), 1);

    let first = query_json_path(sample, "$.items[0].name").unwrap();
    assert_eq!(first.len(), 1);
    assert_eq!(first[0].value, Value::String("Editor".to_string()));

    let all_names = query_json_path(sample, "$.items[*].name").unwrap();
    assert_eq!(all_names.len(), 2);
    assert_eq!(all_names[1].path, "$.items[1].name");
    assert_eq!(all_names[1].value, Value::String("Diff".to_string()));

    let tags = query_json_path(sample, "$..tag").unwrap();
    assert_eq!(tags.len(), 2);
    assert_eq!(tags[0].value, Value::String("core".to_string()));
    assert_eq!(tags[1].value, Value::String("vcs".to_string()));
}

#[test]
fn flattens_tree_and_extracts_table_for_large_arrays() {
    let sample = r#"{
          "records": [
            { "id": 1, "name": "Alpha", "active": true },
            { "id": 2, "name": "Beta", "role": "admin" },
            { "id": 3, "name": "Gamma", "active": false }
          ]
        }"#;

    let tree = flatten_json_tree(sample, 100).unwrap();
    assert!(!tree.is_empty());
    assert_eq!(tree[0].path, "$");

    let table = extract_json_table(sample, None, 2).unwrap().unwrap();
    assert_eq!(table.source_path, "$.records");
    assert_eq!(table.total_rows, 3);
    assert!(table.truncated);
    assert_eq!(table.rows.len(), 2);
    assert_eq!(table.columns.len(), 4);
    assert!(table.columns.contains(&"id".to_string()));
    assert!(table.columns.contains(&"name".to_string()));
    assert!(table.columns.contains(&"active".to_string()));
    assert!(table.columns.contains(&"role".to_string()));
    let name_col = table.columns.iter().position(|c| c == "name").unwrap();
    let role_col = table.columns.iter().position(|c| c == "role").unwrap();
    assert_eq!(table.rows[0][name_col], "Alpha");
    assert_eq!(table.rows[0][role_col], "");
    assert_eq!(table.rows[1][name_col], "Beta");
    assert_eq!(table.rows[1][role_col], "admin");
}

#[test]
fn provides_schema_hints_for_known_config_files() {
    let pkg = json_schema_hints("apps/ide/package.json", "$");
    assert!(pkg.iter().any(|h| h.key == "scripts"));

    let tsc = json_schema_hints("tsconfig.json", "$.compilerOptions");
    assert!(tsc.iter().any(|h| h.key == "strict"));

    let tauri = json_schema_hints("src-tauri/tauri.conf.json", "$");
    assert!(tauri.iter().any(|h| h.key == "identifier"));
}
