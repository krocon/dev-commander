
use super::*;

fn sample_legend() -> SemanticTokenLegend {
    SemanticTokenLegend {
        token_types: vec![
            "namespace".to_owned(),
            "function".to_owned(),
            "parameter".to_owned(),
            "property".to_owned(),
            "variable".to_owned(),
        ],
        token_modifiers: vec![
            "declaration".to_owned(),
            "readonly".to_owned(),
            "deprecated".to_owned(),
            "async".to_owned(),
        ],
    }
}

#[test]
fn decodes_semantic_tokens_and_applies_deltas() {
    let legend = sample_legend();
    // Token 0: line 0, col 9, len 7, function (1), declaration|async (0b1001 = 9)
    // Token 1: line 0, col 17 (deltaStart 8), len 4, parameter (2), readonly (0b0010 = 2)
    // Token 2: line 2 (deltaLine 2), col 4, len 6, property (3), deprecated (0b0100 = 4)
    let raw = vec![0, 9, 7, 1, 9, 0, 8, 4, 2, 2, 2, 4, 6, 3, 4];
    let decoded = decode_semantic_tokens_data(&raw, &legend);

    assert_eq!(decoded.len(), 3);
    assert_eq!(decoded[0].line, 0);
    assert_eq!(decoded[0].start_col, 9);
    assert_eq!(decoded[0].length, 7);
    assert_eq!(decoded[0].token_type, SemanticTokenType::Function);
    assert_eq!(
        decoded[0].modifiers,
        vec![
            SemanticTokenModifier::Declaration,
            SemanticTokenModifier::Async
        ]
    );
    assert_eq!(decoded[1].line, 0);
    assert_eq!(decoded[1].start_col, 17);
    assert_eq!(decoded[1].token_type, SemanticTokenType::Parameter);
    assert_eq!(decoded[1].modifiers, vec![SemanticTokenModifier::Readonly]);
    assert_eq!(decoded[2].line, 2);
    assert_eq!(decoded[2].start_col, 4);
    assert_eq!(decoded[2].token_type, SemanticTokenType::Property);
    assert_eq!(
        decoded[2].modifiers,
        vec![SemanticTokenModifier::Deprecated]
    );

    // Apply delta replacing token 1 with a variable token
    let updated = apply_semantic_tokens_delta(
        &raw,
        &[SemanticTokensEdit {
            start: 5,
            delete_count: 5,
            data: vec![0, 10, 5, 4, 2],
        }],
    );
    let decoded_after = decode_semantic_tokens_data(&updated, &legend);
    assert_eq!(decoded_after.len(), 3);
    assert_eq!(decoded_after[1].start_col, 19);
    assert_eq!(decoded_after[1].token_type, SemanticTokenType::Variable);
}

#[test]
fn merges_semantic_tokens_over_syntax_spans_without_overlap() {
    let syntax = vec![
        HighlightSpan {
            start_col: 0,
            end_col: 5,
            token_kind: TokenKind::Keyword,
        },
        HighlightSpan {
            start_col: 6,
            end_col: 18,
            token_kind: TokenKind::Property,
        },
    ];
    let semantic = vec![SemanticTokenSpan {
        line: 0,
        start_col: 10,
        length: 5,
        token_type: SemanticTokenType::Parameter,
        modifiers: vec![SemanticTokenModifier::Readonly],
    }];

    let merged = merge_semantic_over_syntax(&syntax, &semantic, 0);
    assert_eq!(merged.len(), 4);
    assert_eq!(merged[0].start_col, 0);
    assert_eq!(merged[0].end_col, 5);
    assert_eq!(merged[0].semantic_type, None);

    assert_eq!(merged[1].start_col, 6);
    assert_eq!(merged[1].end_col, 10);
    assert_eq!(merged[1].syntax_kind, TokenKind::Property);
    assert_eq!(merged[1].semantic_type, None);

    assert_eq!(merged[2].start_col, 10);
    assert_eq!(merged[2].end_col, 15);
    assert_eq!(merged[2].semantic_type, Some(SemanticTokenType::Parameter));
    assert_eq!(merged[2].modifiers, vec![SemanticTokenModifier::Readonly]);

    assert_eq!(merged[3].start_col, 15);
    assert_eq!(merged[3].end_col, 18);
    assert_eq!(merged[3].semantic_type, None);

    // Verify strict non-overlapping ordering
    for pair in merged.windows(2) {
        assert!(pair[0].end_col <= pair[1].start_col);
    }
}

#[test]
fn completion_frecency_scorer_promotes_recent_exact_and_camelcase_matches() {
    let mut scorer = CompletionFrecencyScorer::new();
    scorer.record_selection("typescript", "computeSemanticScore");
    scorer.record_selection("typescript", "computeSemanticScore");

    let candidates = vec![
        CompletionCandidate {
            label: "calculateSum".to_owned(),
            filter_text: None,
            sort_text: Some("0001".to_owned()),
            kind: Some("function".to_owned()),
            scope_distance: Some(2),
            matches_expected_type: false,
            preselect: false,
            deprecated: false,
        },
        CompletionCandidate {
            label: "computeSemanticScore".to_owned(),
            filter_text: None,
            sort_text: Some("0005".to_owned()),
            kind: Some("function".to_owned()),
            scope_distance: Some(0),
            matches_expected_type: true,
            preselect: false,
            deprecated: false,
        },
        CompletionCandidate::new("createSession"),
    ];

    let ranked = scorer.rank_candidates("typescript", "cSS", &candidates);
    assert_eq!(ranked[0].candidate.label, "computeSemanticScore");
    assert!(ranked[0].score > ranked[1].score);
    assert_eq!(ranked[0].match_indices, vec![0, 7, 15]);
}

#[test]
fn completion_scorer_enforces_case_sensitivity_match_indices_and_disk_persistence() {
    let dir = tempfile::TempDir::new().expect("tempdir");
    let mut scorer = CompletionFrecencyScorer::new();
    scorer.record_selection("typescript", "UserService");
    scorer.record_selection("typescript", "UserService");
    scorer.save_to_dir(dir.path()).expect("save frecency");

    let reloaded = CompletionFrecencyScorer::load_from_dir(dir.path());
    assert_eq!(
        reloaded.entry("typescript", "UserService").map(|e| e.count),
        Some(2)
    );

    let candidates = vec![
        CompletionCandidate::new("userService"),
        CompletionCandidate::new("UserService"),
        CompletionCandidate::new("get_user_service"),
    ];

    // FirstLetter: 'Us' matches 'UserService' (capital U), rejects 'userService'
    let first_letter = reloaded.rank_candidates_with_options(
        "typescript",
        "Us",
        &candidates,
        CompletionCaseSensitivity::FirstLetter,
        true,
    );
    assert_eq!(first_letter.len(), 1);
    assert_eq!(first_letter[0].candidate.label, "UserService");
    assert_eq!(first_letter[0].match_indices, vec![0, 1]);

    // All: 'uS' requires exact case on every char
    let all_case = reloaded.rank_candidates_with_options(
        "typescript",
        "uS",
        &candidates,
        CompletionCaseSensitivity::All,
        true,
    );
    assert_eq!(all_case.len(), 1);
    assert_eq!(all_case[0].candidate.label, "userService");
    assert_eq!(all_case[0].match_indices, vec![0, 4]);

    // None: matches all three including snake_case middle/acronym
    let none_case = reloaded.rank_candidates_with_options(
        "typescript",
        "us",
        &candidates,
        CompletionCaseSensitivity::None,
        true,
    );
    assert_eq!(none_case.len(), 3);
    assert_eq!(none_case[0].candidate.label, "UserService");
}

#[test]
fn converts_all_seven_syntax_refactoring_kinds() {
    let r1 = convert_syntax(
        "return fetchUser(id).then((user) => user.name);",
        SyntaxConvertKind::PromiseThenToAsyncAwait,
    )
    .expect("promise to async/await");
    assert!(r1.converted.contains("const user = await fetchUser(id);"));
    assert!(r1.converted.contains("return user.name;"));

    let r2 = convert_syntax(
        "const user = await fetchUser(id);\nreturn user.name;",
        SyntaxConvertKind::AsyncAwaitToPromiseThen,
    )
    .expect("async/await to promise");
    assert_eq!(
        r2.converted,
        "return fetchUser(id).then((user) => user.name);"
    );

    let r3 = convert_syntax(
        "for (const item of items) {\n  if (item.active) {\n    names.push(item.name);\n  }\n}",
        SyntaxConvertKind::ForLoopToMapFilter,
    )
    .expect("for loop to map/filter");
    assert_eq!(
        r3.converted,
        "const names = items.filter((item) => item.active).map((item) => item.name);"
    );

    let r4 = convert_syntax(
        r#"const msg = "Hello, " + user.name + "!";"#,
        SyntaxConvertKind::ConcatToTemplateLiteral,
    )
    .expect("concat to template literal");
    assert_eq!(r4.converted, "const msg = `Hello, ${user.name}!`;");

    let r5 = convert_syntax(
        "if (isAdmin) { return 'full'; } else { return 'limited'; }",
        SyntaxConvertKind::IfElseToTernary,
    )
    .expect("if/else to ternary");
    assert_eq!(r5.converted, "return isAdmin ? 'full' : 'limited';");

    let r6 = convert_syntax(
        "const { readFile, writeFile: save } = require('node:fs');",
        SyntaxConvertKind::RequireToEsImport,
    )
    .expect("require to es import");
    assert_eq!(
        r6.converted,
        "import { readFile, writeFile as save } from 'node:fs';"
    );

    let r7 = convert_syntax(
        "user && user.profile && user.profile.email",
        SyntaxConvertKind::AddOptionalChaining,
    )
    .expect("optional chaining");
    assert_eq!(r7.converted, "user?.profile?.email");
}

#[test]
fn plans_move_symbol_for_typescript_and_rust_updating_importers() {
    let source_ts = r#"export function helperA() {
  return 1;
}

function formatPrice(cents: number): string {
  return `$${(cents / 100).toFixed(2)}`;
}
"#;
    let importer_a =
        "import { helperA, formatPrice } from './utils';\nconsole.log(formatPrice(500));\n";
    let importer_b =
        "import { formatPrice } from '../utils';\nexport const p = formatPrice(100);\n";

    let plan = plan_move_symbol(
        "src/utils.ts",
        source_ts,
        "formatPrice",
        "src/money/format.ts",
        &[
            ("src/app.ts".to_owned(), importer_a.to_owned()),
            ("src/views/cart.ts".to_owned(), importer_b.to_owned()),
        ],
    )
    .expect("ts move plan");

    assert!(
        plan.extracted_snippet
            .starts_with("export function formatPrice")
    );
    assert!(!plan.updated_source_text.contains("function formatPrice"));
    assert_eq!(plan.importer_updates.len(), 2);
    assert!(
        plan.importer_updates[0]
            .updated_text
            .contains("import { helperA } from './utils';")
    );
    assert!(
        plan.importer_updates[0]
            .updated_text
            .contains("import { formatPrice } from './money/format';")
    );
    assert!(
        plan.importer_updates[1]
            .updated_text
            .contains("import { formatPrice } from '../money/format';")
    );

    // Rust move symbol test
    let source_rs =
        "fn compute_tax(amount: u64) -> u64 {\n    amount / 10\n}\n\npub fn keep_me() {}\n";
    let importer_rs = "use crate::billing::{keep_me, compute_tax};\n";
    let rust_plan = plan_move_symbol(
        "src/billing.rs",
        source_rs,
        "compute_tax",
        "src/tax.rs",
        &[("src/main.rs".to_owned(), importer_rs.to_owned())],
    )
    .expect("rust move plan");

    assert!(
        rust_plan
            .extracted_snippet
            .starts_with("pub fn compute_tax")
    );
    assert_eq!(rust_plan.importer_updates.len(), 1);
    assert!(
        rust_plan.importer_updates[0]
            .updated_text
            .contains("use crate::billing::{keep_me};")
    );
    assert!(
        rust_plan.importer_updates[0]
            .updated_text
            .contains("use crate::tax::compute_tax;")
    );
}
