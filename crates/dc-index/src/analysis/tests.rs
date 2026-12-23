use super::{
    analyze_file_metrics, analyze_workspace_metrics, detect_code_clones, detect_dead_code,
};
use crate::models::DeadCodeIssueKind;
use tempfile::TempDir;

#[test]
fn analyzes_ts_complexity_metrics_and_maintainability() {
    let source = r#"
// Leading comment
export class OrderProcessor {
    /* block
       comment */
    processOrder(items: number[], vip: boolean, coupon?: string): number {
        let total = 0;
        for (const item of items) {
            if (item > 0 && (vip || coupon)) {
                total += item > 100 ? item * 0.9 : item;
            } else {
                total += item;
            }
        }
        return total;
    }

    simple(x: number): number {
        return x + 1;
    }
}
"#;
    let summary = analyze_file_metrics("src/orders.ts", source);
    assert_eq!(summary.language, "typescript");
    assert_eq!(summary.class_count, 1);
    assert_eq!(summary.function_count, 2);
    assert_eq!(
        summary.total_lines,
        summary.sloc + summary.comment_lines + summary.blank_lines
    );
    assert!(summary.comment_lines >= 3);
    assert!(summary.maintainability_index > 0.0 && summary.maintainability_index <= 100.0);

    let complex = &summary.functions[0];
    assert_eq!(complex.name, "processOrder");
    assert_eq!(complex.param_count, 3);
    assert!(complex.max_nesting >= 2);
    // Base 1 + for + if + && + || + ternary ? = 6
    assert!(complex.cyclomatic_complexity >= 6);
    assert!(complex.cognitive_complexity > complex.cyclomatic_complexity);

    let simple = &summary.functions[1];
    assert_eq!(simple.name, "simple");
    assert_eq!(simple.param_count, 1);
    assert_eq!(simple.cyclomatic_complexity, 1);
    assert_eq!(simple.cognitive_complexity, 0);
    assert_eq!(simple.max_nesting, 0);
}

#[test]
fn analyzes_rust_and_sql_metrics() {
    let rust_src = r#"
pub struct Evaluator;

pub fn evaluate<'a>(input: &'a str, strict: bool) -> usize {
    let mut score = 0;
    for ch in input.chars() {
        match ch {
            'a' => {
                if strict {
                    score += 2;
                }
            }
            'b' => score += 1,
            _ => {}
        }
    }
    score
}
"#;
    let rs_metrics = analyze_file_metrics("crates/demo/src/eval.rs", rust_src);
    assert_eq!(rs_metrics.language, "rust");
    assert_eq!(rs_metrics.class_count, 1);
    assert_eq!(rs_metrics.function_count, 1);
    let f = &rs_metrics.functions[0];
    assert_eq!(f.name, "evaluate");
    assert_eq!(f.param_count, 2);
    assert!(f.cyclomatic_complexity >= 5);
    assert!(f.cognitive_complexity >= 4);

    let sql_src = r#"
-- SQL discount function
CREATE OR REPLACE FUNCTION calc_discount(amount NUMERIC, tier INT) RETURNS NUMERIC AS $$
BEGIN
    IF amount > 100 AND tier > 1 THEN
        RETURN amount * 0.85;
    ELSIF amount > 50 THEN
        RETURN amount * 0.95;
    END IF;
    RETURN amount;
END;
$$ LANGUAGE plpgsql;
"#;
    let sql_metrics = analyze_file_metrics("db/discount.sql", sql_src);
    assert_eq!(sql_metrics.language, "sql");
    assert_eq!(sql_metrics.function_count, 1);
    assert!(sql_metrics.functions[0].cyclomatic_complexity >= 4);
}

#[test]
fn analyzes_workspace_metrics_in_tempdir() {
    let dir = TempDir::new().expect("create tempdir");
    std::fs::create_dir_all(dir.path().join("src")).expect("mkdir src");
    std::fs::write(
        dir.path().join("src/a.ts"),
        "export function add(a: number, b: number) { return a + b; }\n",
    )
    .expect("write a.ts");
    std::fs::write(
        dir.path().join("src/b.rs"),
        "pub fn mul(a: i32, b: i32) -> i32 { a * b }\n",
    )
    .expect("write b.rs");

    let summaries = analyze_workspace_metrics(dir.path()).expect("workspace metrics");
    assert_eq!(summaries.len(), 2);
    assert_eq!(summaries[0].rel_path, "src/a.ts");
    assert_eq!(summaries[1].rel_path, "src/b.rs");
}

#[test]
fn detects_type1_and_type2_code_clones_ignoring_comments() {
    let file_a = r#"
// Calculate subtotal for cart
export function computeCartSubtotal(entries: number[], taxRate: number): number {
    let sum = 0;
    for (const entry of entries) {
        if (entry > 0) {
            sum += entry;
        }
    }
    return sum * (1 + taxRate);
}
"#;
    let file_b_exact = r#"
/* Exact copy with different comment */
export function computeCartSubtotal(entries: number[], taxRate: number): number {
    let sum = 0;
    for (const entry of entries) {
        if (entry > 0) {
            sum += entry;
        }
    }
    return sum * (1 + taxRate);
}
"#;
    let file_c_type2 = r#"
export function computeInvoiceTotal(lines: number[], vat: number): number {
    let acc = 0;
    for (const line of lines) {
        if (line > 10) {
            acc += line;
        }
    }
    return acc * (2 + vat);
}
"#;

    let exact_clones = detect_code_clones(
        &[
            ("src/a.ts".to_string(), file_a.to_string()),
            ("src/b.ts".to_string(), file_b_exact.to_string()),
        ],
        25,
    );
    assert!(!exact_clones.is_empty());
    assert_eq!(exact_clones[0].clone_type, "type1");
    assert!((exact_clones[0].similarity - 1.0).abs() < f64::EPSILON);
    assert_eq!(exact_clones[0].instances.len(), 2);

    let param_clones = detect_code_clones(
        &[
            ("src/a.ts".to_string(), file_a.to_string()),
            ("src/c.ts".to_string(), file_c_type2.to_string()),
        ],
        25,
    );
    assert!(!param_clones.is_empty());
    assert_eq!(param_clones[0].clone_type, "type2");
    assert!(param_clones[0].similarity < 1.0);
    assert_eq!(param_clones[0].instances.len(), 2);
}

#[test]
fn detects_unreachable_unused_exports_orphans_and_unused_deps() {
    let files = vec![
        (
            "src/main.ts".to_string(),
            r#"
import { usedHelper } from './used';
import { reactive } from 'used-pkg';
export function bootstrap() {
    return reactive(usedHelper());
}
"#
            .to_string(),
        ),
        (
            "src/used.ts".to_string(),
            r#"
export function usedHelper(): number {
    return 42;
    const dead = 99;
}

export function unusedExportedHelper(): number {
    return 7;
}
"#
            .to_string(),
        ),
        (
            "src/orphan.ts".to_string(),
            r#"
export const lonelyValue = 123;
"#
            .to_string(),
        ),
        (
            "src/used.spec.ts".to_string(),
            r#"
export function testOnlyHelper() { return true; }
"#
            .to_string(),
        ),
    ];

    let pkg_json = r#"{
  "name": "demo-app",
  "dependencies": {
    "used-pkg": "^1.0.0",
    "ghost-pkg": "^2.3.4"
  }
}"#;

    let issues = detect_dead_code(&files, Some(pkg_json));

    assert!(
        issues.iter().any(|i| {
            i.kind == DeadCodeIssueKind::UnreachableCode && i.rel_path == "src/used.ts"
        })
    );
    assert!(issues.iter().any(|i| {
        i.kind == DeadCodeIssueKind::UnusedExport
            && i.rel_path == "src/used.ts"
            && i.symbol.as_deref() == Some("unusedExportedHelper")
    }));
    // Entry point `main.ts` and spec file `used.spec.ts` must NOT be reported as unused exports or orphans.
    assert!(!issues.iter().any(|i| i.rel_path == "src/main.ts"));
    assert!(!issues.iter().any(|i| i.rel_path == "src/used.spec.ts"));
    assert!(
        issues
            .iter()
            .any(|i| { i.kind == DeadCodeIssueKind::OrphanFile && i.rel_path == "src/orphan.ts" })
    );
    assert!(issues.iter().any(|i| {
        i.kind == DeadCodeIssueKind::UnusedDependency && i.symbol.as_deref() == Some("ghost-pkg")
    }));
    assert!(!issues.iter().any(|i| {
        i.kind == DeadCodeIssueKind::UnusedDependency && i.symbol.as_deref() == Some("used-pkg")
    }));
}

#[test]
fn handles_empty_unicode_crlf_and_rust_panic_unreachable_boundaries() {
    let empty = analyze_file_metrics("src/empty.ts", "");
    assert_eq!(empty.total_lines, 0);
    assert_eq!(empty.sloc, 0);
    assert!((empty.maintainability_index - 100.0).abs() < f64::EPSILON);

    let crlf_unicode = "export function gruss(name: string): string {\r\n    // Gruesse mit Umlauten: ae oe ue\r\n    return `Hallo ${name}!`;\r\n}\r\n";
    let m = analyze_file_metrics("src/gruss.ts", crlf_unicode);
    assert_eq!(m.total_lines, 4);
    assert_eq!(m.comment_lines, 1);
    assert_eq!(m.sloc, 3);
    assert_eq!(m.function_count, 1);

    assert!(detect_code_clones(&[], 20).is_empty());

    let rust_unreachable = vec![(
        "src/lib.rs".to_string(),
        r#"
pub fn crash_early(x: i32) -> i32 {
    if x < 0 {
        panic!("invalid negative input");
        let unreachable_var = x + 1;
    }
    x
}
"#
        .to_string(),
    )];
    let issues = detect_dead_code(&rust_unreachable, None);
    assert!(
        issues.iter().any(|i| {
            i.kind == DeadCodeIssueKind::UnreachableCode && i.rel_path == "src/lib.rs"
        })
    );
}

#[test]
fn detect_code_clones_handles_multibyte_utf8_punctuation_without_panicking() {
    // Regression test for UTF-8 char-boundary panic on `&code[i..i + 2]` when encountering
    // multi-byte symbols such as em-dash U+2014 (3 bytes), U+0275 (2 bytes), or 4-byte emoji.
    let body = "export function renderLabel(a: string) {\n\
        const sep = '\u{2014}';\n\
        const sym = \u{0275};\n\
        const escaped = \"\\\u{2014}\";\n\
        const rocket = '\u{1F680}';\n\
        return [a, sep, sym, escaped, rocket].join('\u{2014}');\n\
    }\n";
    let files = vec![
        ("src/a.ts".to_string(), body.to_string()),
        ("src/b.ts".to_string(), body.to_string()),
    ];
    let clones = detect_code_clones(&files, 10);
    assert!(!clones.is_empty());
}
