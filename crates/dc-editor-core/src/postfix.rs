//! WebStorm-style Postfix Completion templates (JS/TS and Rust) and
//! Language Injection detection (Angular `@Component`, tagged templates, and `/* language=... */`).

use crate::highlight::LanguageId;
use serde::{Deserialize, Serialize};

/// Expansion result returned by `expand_postfix` / `expand_postfix_with_ast`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PostfixExpansion {
    /// 0-based Unicode scalar column on the current line where replacement begins.
    pub replace_start_col: usize,
    /// Plain expanded replacement code replacing `line_prefix[replace_start_col..]`.
    pub replacement: String,
    /// LSP/TextMate snippet body with real `$1`/`$0` tabstops for interactive snippet sessions.
    #[serde(default)]
    pub snippet_body: String,
    /// Character offset inside `replacement` where the caret should be placed.
    pub caret_offset: usize,
    /// Human-readable description shown in completion popups.
    pub description: String,
}

/// Detected embedded/injected language range inside a host source file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InjectedLanguageSpan {
    pub language: LanguageId,
    /// 1-based inclusive start line of the injected content.
    pub start_line: usize,
    /// 1-based inclusive end line of the injected content.
    pub end_line: usize,
    /// 0-based Unicode scalar start column on `start_line` (after opening delimiter).
    pub start_col: usize,
    /// 0-based exclusive Unicode scalar end column on `end_line` (before closing delimiter).
    pub end_col: usize,
}

/// Expands a postfix completion trigger at the end of `line_prefix` for `lang`.
///
/// Supported triggers:
/// - JS/TS: `.log`, `.if`, `.else`, `.not`, `.for`, `.fori`, `.await`, `.return`,
///   `.const`, `.let`, `.try`, `.typeof`, `.par`.
/// - Rust: `.dbg`, `.println`, `.if`, `.let`, `.letm`, `.match`, `.some`, `.ok`,
///   `.err`, `.ref`, `.box`, `.await`.
pub fn expand_postfix(line_prefix: &str, lang: LanguageId) -> Option<PostfixExpansion> {
    let dot_byte = line_prefix.rfind('.')?;
    let trigger = &line_prefix[dot_byte + 1..];
    if trigger.is_empty() || !trigger.chars().all(|c| c.is_ascii_alphabetic()) {
        return None;
    }

    let before_dot = &line_prefix[..dot_byte];
    let (replace_start_col, expr) = extract_postfix_expr(before_dot)?;
    if expr.is_empty() {
        return None;
    }

    let indent: String = line_prefix
        .chars()
        .take_while(|c| *c == ' ' || *c == '\t')
        .collect();

    let (replacement, snippet_body, caret_offset, description) = match lang {
        LanguageId::JavaScript | LanguageId::TypeScript => {
            expand_js_ts_postfix(expr, trigger, &indent)?
        }
        LanguageId::Java => expand_java_postfix(expr, trigger, &indent)?,
        LanguageId::Rust => expand_rust_postfix(expr, trigger, &indent)?,
        LanguageId::Python => expand_python_postfix(expr, trigger, &indent)?,
        _ => return None,
    };

    Some(PostfixExpansion {
        replace_start_col,
        replacement,
        snippet_body,
        caret_offset,
        description: description.to_owned(),
    })
}

/// Tree-sitter AST-backed postfix expansion that accurately resolves chained calls
/// (`a.b(1, 2).c.log`), generics/turbofish (`vec::<i32>().len().dbg`), and parenthesized
/// expressions before `.trigger`, falling back to the lexical scanner if AST parsing is
/// unavailable for `lang`.
pub fn expand_postfix_with_ast(
    full_source: &str,
    line_1based: usize,
    col_1based: usize,
    lang: LanguageId,
) -> Option<PostfixExpansion> {
    let line_text = full_source.split('\n').nth(line_1based.saturating_sub(1))?;
    let line_chars: Vec<(usize, char)> = line_text.char_indices().collect();
    let end_char = col_1based.saturating_sub(1).min(line_chars.len());
    let end_byte = if end_char < line_chars.len() {
        line_chars[end_char].0
    } else {
        line_text.len()
    };
    let line_prefix = &line_text[..end_byte];
    let dot_byte = line_prefix.rfind('.')?;
    let trigger = &line_prefix[dot_byte + 1..];
    if trigger.is_empty() || !trigger.chars().all(|c| c.is_ascii_alphabetic()) {
        return None;
    }

    let before_dot = &line_prefix[..dot_byte];
    let (replace_start_col, expr) = extract_postfix_expr_with_treesitter(before_dot, lang)
        .or_else(|| extract_postfix_expr(before_dot))?;
    if expr.is_empty() {
        return None;
    }

    let indent: String = line_prefix
        .chars()
        .take_while(|c| *c == ' ' || *c == '\t')
        .collect();

    let (replacement, snippet_body, caret_offset, description) = match lang {
        LanguageId::JavaScript | LanguageId::TypeScript => {
            expand_js_ts_postfix(expr, trigger, &indent)?
        }
        LanguageId::Java => expand_java_postfix(expr, trigger, &indent)?,
        LanguageId::Rust => expand_rust_postfix(expr, trigger, &indent)?,
        LanguageId::Python => expand_python_postfix(expr, trigger, &indent)?,
        _ => return None,
    };

    Some(PostfixExpansion {
        replace_start_col,
        replacement,
        snippet_body,
        caret_offset,
        description: description.to_owned(),
    })
}

fn extract_postfix_expr_with_treesitter(
    before_dot: &str,
    lang: LanguageId,
) -> Option<(usize, &str)> {
    let ts_lang = crate::treesitter::ts_language_for(lang)?;
    let mut parser = tree_sitter::Parser::new();
    parser.set_language(&ts_lang).ok()?;

    // Parse the line slice up to the dot so Tree-sitter produces clean expression nodes
    // even for incomplete lines. Java requires a class/method wrapper around statements.
    let (probe, offset_bias) = if lang == LanguageId::Java {
        let prefix = "class _ { void _() { ";
        (format!("{prefix}{before_dot}; }}"), prefix.len())
    } else {
        (format!("{before_dot};"), 0)
    };
    let tree = parser.parse(&probe, None)?;
    let root = tree.root_node();
    let trimmed_len = before_dot.trim_end().len();
    let target_byte = offset_bias + trimmed_len.checked_sub(1)?;
    let mut node = root.descendant_for_byte_range(target_byte, target_byte)?;

    let mut best_start = node.start_byte().saturating_sub(offset_bias);
    let end_byte = trimmed_len;
    let probe_end_byte = offset_bias + end_byte;

    loop {
        if node.end_byte() == probe_end_byte
            && node.start_byte() >= offset_bias
            && is_postfix_expr_node_kind(node.kind())
        {
            best_start = node.start_byte() - offset_bias;
        }
        let Some(parent) = node.parent() else {
            break;
        };
        if parent.start_byte() < offset_bias {
            break;
        }
        if parent.end_byte() > probe_end_byte {
            // Do not climb into a statement/assignment that extends past the expression
            // (except when the extra byte is only our synthetic trailing `;`).
            let trailing_only_semi =
                parent.end_byte() == probe_end_byte + 1 && is_postfix_expr_node_kind(parent.kind());
            if !trailing_only_semi {
                break;
            }
        }
        if is_postfix_boundary_node_kind(parent.kind()) {
            break;
        }
        node = parent;
    }

    if best_start >= end_byte || !before_dot.is_char_boundary(best_start) {
        return None;
    }
    let expr = before_dot[best_start..end_byte].trim();
    if expr.is_empty() {
        return None;
    }
    let replace_start_col = before_dot[..best_start].chars().count();
    Some((replace_start_col, expr))
}

fn is_postfix_expr_node_kind(kind: &str) -> bool {
    matches!(
        kind,
        "identifier"
            | "property_identifier"
            | "field_identifier"
            | "member_expression"
            | "subscript_expression"
            | "call_expression"
            | "new_expression"
            | "parenthesized_expression"
            | "await_expression"
            | "unary_expression"
            | "non_null_expression"
            | "as_expression"
            | "type_assertion"
            | "this"
            | "super"
            | "string"
            | "template_string"
            | "number"
            | "true"
            | "false"
            | "array"
            | "object"
            // Rust AST expression kinds
            | "field_expression"
            | "index_expression"
            | "scoped_identifier"
            | "generic_function"
            | "macro_invocation"
            | "reference_expression"
            | "dereference_expression"
            | "try_expression"
            | "tuple_expression"
            | "array_expression"
            | "struct_expression"
            | "self"
            | "string_literal"
            | "integer_literal"
            | "float_literal"
            | "boolean_literal"
            // Python AST expression kinds
            | "attribute"
            | "call"
            | "subscript"
            | "list"
            | "dictionary"
            | "tuple"
            | "set"
            | "integer"
            | "float"
            | "none"
            | "not_operator"
            | "await"
            // Java AST expression kinds
            | "method_invocation"
            | "field_access"
            | "array_access"
            | "object_creation_expression"
            | "cast_expression"
            | "character_literal"
            | "decimal_integer_literal"
            | "decimal_floating_point_literal"
            | "null_literal"
            | "class_literal"
            | "lambda_expression"
    )
}

fn is_postfix_boundary_node_kind(kind: &str) -> bool {
    matches!(
        kind,
        "program"
            | "source_file"
            | "module"
            | "expression_statement"
            | "lexical_declaration"
            | "local_variable_declaration"
            | "variable_declarator"
            | "assignment_expression"
            | "assignment"
            | "binary_expression"
            | "return_statement"
            | "let_declaration"
            | "block"
            | "statement_block"
            | "method_declaration"
            | "constructor_declaration"
            | "class_body"
            | "ERROR"
    )
}

fn expand_js_ts_postfix(
    expr: &str,
    trigger: &str,
    indent: &str,
) -> Option<(String, String, usize, &'static str)> {
    match trigger {
        "log" => {
            let out = format!("console.log({expr})");
            let snippet = format!("console.log({expr})$0");
            let caret = out.chars().count();
            Some((out, snippet, caret, "Wrap expression in console.log(...)"))
        }
        "if" => {
            let prefix = format!("if ({expr}) {{\n{indent}  ");
            let caret = prefix.chars().count();
            let out = format!("{prefix}\n{indent}}}");
            let snippet = format!("if ({expr}) {{\n  $0\n}}");
            Some((out, snippet, caret, "Wrap expression in if (...) block"))
        }
        "else" => {
            let negated = negate_expr(expr);
            let prefix = format!("if ({negated}) {{\n{indent}  ");
            let caret = prefix.chars().count();
            let out = format!("{prefix}\n{indent}}}");
            let snippet = format!("if ({negated}) {{\n  $0\n}}");
            Some((
                out,
                snippet,
                caret,
                "Wrap negated expression in if (!...) block",
            ))
        }
        "not" => {
            let out = negate_expr(expr);
            let snippet = format!("{out}$0");
            let caret = out.chars().count();
            Some((out, snippet, caret, "Negate boolean expression"))
        }
        "for" => {
            let prefix = format!("for (const item of {expr}) {{\n{indent}  ");
            let caret = prefix.chars().count();
            let out = format!("{prefix}\n{indent}}}");
            let snippet = format!("for (const ${{1:item}} of {expr}) {{\n  $0\n}}");
            Some((out, snippet, caret, "Iterate over expression with for..of"))
        }
        "fori" => {
            let prefix = format!("for (let i = 0; i < {expr}.length; i++) {{\n{indent}  ");
            let caret = prefix.chars().count();
            let out = format!("{prefix}\n{indent}}}");
            let snippet = format!("for (let ${{1:i}} = 0; $1 < {expr}.length; $1++) {{\n  $0\n}}");
            Some((out, snippet, caret, "Iterate with indexed for loop"))
        }
        "await" => {
            let out = format!("await {expr}");
            let snippet = format!("await {expr}$0");
            let caret = out.chars().count();
            Some((out, snippet, caret, "Await promise expression"))
        }
        "return" => {
            let out = format!("return {expr};");
            let snippet = format!("return {expr};$0");
            let caret = out.chars().count();
            Some((out, snippet, caret, "Return expression from function"))
        }
        "const" => {
            let out = format!("const name = {expr};");
            let snippet = format!("const ${{1:value}} = {expr};$0");
            Some((out, snippet, 6, "Introduce const variable"))
        }
        "let" => {
            let out = format!("let name = {expr};");
            let snippet = format!("let ${{1:value}} = {expr};$0");
            Some((out, snippet, 4, "Introduce let variable"))
        }
        "try" => {
            let prefix = format!("try {{\n{indent}  {expr}\n{indent}}} catch (err) {{\n{indent}  ");
            let caret = prefix.chars().count();
            let out = format!("{prefix}\n{indent}}}");
            let snippet = format!("try {{\n  {expr}\n}} catch (${{1:err}}) {{\n  $0\n}}");
            Some((out, snippet, caret, "Wrap expression in try / catch"))
        }
        "typeof" => {
            let out = format!("typeof {expr}");
            let snippet = format!("typeof {expr}$0");
            let caret = out.chars().count();
            Some((out, snippet, caret, "Apply typeof operator"))
        }
        "par" => {
            let out = format!("({expr})");
            let snippet = format!("({expr})$0");
            let caret = out.chars().count();
            Some((out, snippet, caret, "Parenthesize expression"))
        }
        _ => None,
    }
}

fn expand_java_postfix(
    expr: &str,
    trigger: &str,
    indent: &str,
) -> Option<(String, String, usize, &'static str)> {
    match trigger {
        "sout" => {
            let out = format!("System.out.println({expr});");
            let snippet = format!("System.out.println({expr});$0");
            let caret = out.chars().count();
            Some((
                out,
                snippet,
                caret,
                "Print expression with System.out.println",
            ))
        }
        "soutv" => {
            let escaped = expr.replace('\\', "\\\\").replace('"', "\\\"");
            let out = format!("System.out.println(\"{escaped} = \" + {expr});");
            let snippet = format!("System.out.println(\"{escaped} = \" + {expr});$0");
            let caret = out.chars().count();
            Some((
                out,
                snippet,
                caret,
                "Print expression name and value with System.out.println",
            ))
        }
        "souf" => {
            let out = format!("System.out.printf(\"%s%n\", {expr});");
            let snippet = format!("System.out.printf(\"${{1:%s}}%n\", {expr});$0");
            let caret = out.chars().count();
            Some((
                out,
                snippet,
                caret,
                "Format expression with System.out.printf",
            ))
        }
        "serr" => {
            let out = format!("System.err.println({expr});");
            let snippet = format!("System.err.println({expr});$0");
            let caret = out.chars().count();
            Some((
                out,
                snippet,
                caret,
                "Print expression to stderr with System.err.println",
            ))
        }
        "var" => {
            let out = format!("var value = {expr};");
            let snippet = format!("var ${{1:value}} = {expr};$0");
            Some((out, snippet, 4, "Introduce local var variable"))
        }
        "field" => {
            let out = format!("this.field = {expr};");
            let snippet = format!("this.${{1:field}} = {expr};$0");
            Some((out, snippet, 5, "Assign expression to instance field"))
        }
        "if" => {
            let prefix = format!("if ({expr}) {{\n{indent}    ");
            let caret = prefix.chars().count();
            let out = format!("{prefix}\n{indent}}}");
            let snippet = format!("if ({expr}) {{\n    $0\n}}");
            Some((out, snippet, caret, "Wrap expression in if (...) block"))
        }
        "else" => {
            let negated = negate_expr(expr);
            let prefix = format!("if ({negated}) {{\n{indent}    ");
            let caret = prefix.chars().count();
            let out = format!("{prefix}\n{indent}}}");
            let snippet = format!("if ({negated}) {{\n    $0\n}}");
            Some((
                out,
                snippet,
                caret,
                "Wrap negated expression in if (!...) block",
            ))
        }
        "not" => {
            let out = negate_expr(expr);
            let snippet = format!("{out}$0");
            let caret = out.chars().count();
            Some((out, snippet, caret, "Negate boolean expression"))
        }
        "null" => {
            let prefix = format!("if ({expr} == null) {{\n{indent}    ");
            let caret = prefix.chars().count();
            let out = format!("{prefix}\n{indent}}}");
            let snippet = format!("if ({expr} == null) {{\n    $0\n}}");
            Some((out, snippet, caret, "Check if expression is null"))
        }
        "nn" => {
            let prefix = format!("if ({expr} != null) {{\n{indent}    ");
            let caret = prefix.chars().count();
            let out = format!("{prefix}\n{indent}}}");
            let snippet = format!("if ({expr} != null) {{\n    $0\n}}");
            Some((out, snippet, caret, "Check if expression is non-null"))
        }
        "for" => {
            let prefix = format!("for (var item : {expr}) {{\n{indent}    ");
            let caret = prefix.chars().count();
            let out = format!("{prefix}\n{indent}}}");
            let snippet = format!("for (${{1:var}} ${{2:item}} : {expr}) {{\n    $0\n}}");
            Some((out, snippet, caret, "Iterate with enhanced for-each loop"))
        }
        "fori" => {
            let prefix = format!("for (int i = 0; i < {expr}.size(); i++) {{\n{indent}    ");
            let caret = prefix.chars().count();
            let out = format!("{prefix}\n{indent}}}");
            let snippet =
                format!("for (int ${{1:i}} = 0; $1 < {expr}.size(); $1++) {{\n    $0\n}}");
            Some((out, snippet, caret, "Iterate with indexed for loop"))
        }
        "forr" => {
            let prefix = format!("for (int i = {expr}.size() - 1; i >= 0; i--) {{\n{indent}    ");
            let caret = prefix.chars().count();
            let out = format!("{prefix}\n{indent}}}");
            let snippet =
                format!("for (int ${{1:i}} = {expr}.size() - 1; $1 >= 0; $1--) {{\n    $0\n}}");
            Some((
                out,
                snippet,
                caret,
                "Iterate in reverse with indexed for loop",
            ))
        }
        "return" => {
            let out = format!("return {expr};");
            let snippet = format!("return {expr};$0");
            let caret = out.chars().count();
            Some((out, snippet, caret, "Return expression from method"))
        }
        "try" => {
            let prefix = format!(
                "try {{\n{indent}    {expr}\n{indent}}} catch (Exception e) {{\n{indent}    "
            );
            let caret = prefix.chars().count();
            let out = format!("{prefix}\n{indent}}}");
            let snippet =
                format!("try {{\n    {expr}\n}} catch (${{1:Exception}} ${{2:e}}) {{\n    $0\n}}");
            Some((out, snippet, caret, "Wrap expression in try / catch"))
        }
        "opt" => {
            let out = format!("Optional.ofNullable({expr})");
            let snippet = format!("Optional.ofNullable({expr})$0");
            let caret = out.chars().count();
            Some((
                out,
                snippet,
                caret,
                "Wrap expression in Optional.ofNullable(...)",
            ))
        }
        "cast" => {
            let out = format!("((Type) {expr})");
            let snippet = format!("((${{1:Type}}) {expr})$0");
            Some((out, snippet, 2, "Cast expression to a target type"))
        }
        "inst" => {
            let prefix = format!("if ({expr} instanceof Type value) {{\n{indent}    ");
            let caret = prefix.chars().count();
            let out = format!("{prefix}\n{indent}}}");
            let snippet = format!("if ({expr} instanceof ${{1:Type}} ${{2:value}}) {{\n    $0\n}}");
            Some((
                out,
                snippet,
                caret,
                "Pattern-match expression with instanceof",
            ))
        }
        "synchronized" => {
            let prefix = format!("synchronized ({expr}) {{\n{indent}    ");
            let caret = prefix.chars().count();
            let out = format!("{prefix}\n{indent}}}");
            let snippet = format!("synchronized ({expr}) {{\n    $0\n}}");
            Some((out, snippet, caret, "Wrap expression in synchronized block"))
        }
        "switch" => {
            let prefix = format!("switch ({expr}) {{\n{indent}    case ");
            let caret = prefix.chars().count();
            let out = format!(
                "{prefix}value -> {{}}\n{indent}    default -> throw new IllegalStateException(\"Unexpected value: \" + {expr});\n{indent}}}"
            );
            let snippet = format!(
                "switch ({expr}) {{\n    case ${{1:value}} -> $0;\n    default -> throw new IllegalStateException(\"Unexpected value: \" + {expr});\n}}"
            );
            Some((out, snippet, caret, "Expand Java 21 switch expression"))
        }
        "lambda" => {
            let out = format!("() -> {expr}");
            let snippet = format!("(${{1:item}}) -> {expr}$0");
            let caret = out.chars().count();
            Some((out, snippet, caret, "Wrap expression in lambda"))
        }
        _ => None,
    }
}

fn expand_rust_postfix(
    expr: &str,
    trigger: &str,
    indent: &str,
) -> Option<(String, String, usize, &'static str)> {
    match trigger {
        "dbg" => {
            let out = format!("dbg!({expr})");
            let snippet = format!("dbg!({expr})$0");
            let caret = out.chars().count();
            Some((out, snippet, caret, "Wrap expression in dbg!(...)"))
        }
        "println" => {
            let out = format!("println!(\"{{:?}}\", {expr});");
            let snippet = format!("println!(\"{{:?}}\", {expr});$0");
            let caret = out.chars().count();
            Some((out, snippet, caret, "Print expression with println!"))
        }
        "if" => {
            let prefix = format!("if {expr} {{\n{indent}    ");
            let caret = prefix.chars().count();
            let out = format!("{prefix}\n{indent}}}");
            let snippet = format!("if {expr} {{\n    $0\n}}");
            Some((out, snippet, caret, "Wrap expression in if block"))
        }
        "let" => {
            let out = format!("let name = {expr};");
            let snippet = format!("let ${{1:value}} = {expr};$0");
            Some((out, snippet, 4, "Bind expression to immutable variable"))
        }
        "letm" => {
            let out = format!("let mut name = {expr};");
            let snippet = format!("let mut ${{1:value}} = {expr};$0");
            Some((out, snippet, 8, "Bind expression to mutable variable"))
        }
        "match" => {
            let prefix = format!("match {expr} {{\n{indent}    ");
            let caret = prefix.chars().count();
            let out = format!("{prefix}_ => todo!(),\n{indent}}}");
            let snippet =
                format!("match {expr} {{\n    ${{1:pattern}} => $0,\n    _ => todo!(),\n}}");
            Some((out, snippet, caret, "Match on expression"))
        }
        "some" => {
            let out = format!("Some({expr})");
            let snippet = format!("Some({expr})$0");
            let caret = out.chars().count();
            Some((out, snippet, caret, "Wrap expression in Some(...)"))
        }
        "ok" => {
            let out = format!("Ok({expr})");
            let snippet = format!("Ok({expr})$0");
            let caret = out.chars().count();
            Some((out, snippet, caret, "Wrap expression in Ok(...)"))
        }
        "err" => {
            let out = format!("Err({expr})");
            let snippet = format!("Err({expr})$0");
            let caret = out.chars().count();
            Some((out, snippet, caret, "Wrap expression in Err(...)"))
        }
        "ref" => {
            let out = format!("&{expr}");
            let snippet = format!("&{expr}$0");
            let caret = out.chars().count();
            Some((out, snippet, caret, "Borrow expression with &"))
        }
        "box" => {
            let out = format!("Box::new({expr})");
            let snippet = format!("Box::new({expr})$0");
            let caret = out.chars().count();
            Some((out, snippet, caret, "Allocate expression in Box::new(...)"))
        }
        "await" => {
            let out = format!("{expr}.await");
            let snippet = format!("{expr}.await$0");
            let caret = out.chars().count();
            Some((out, snippet, caret, "Await future expression"))
        }
        _ => None,
    }
}

fn expand_python_postfix(
    expr: &str,
    trigger: &str,
    indent: &str,
) -> Option<(String, String, usize, &'static str)> {
    match trigger {
        "print" => {
            let out = format!("print({expr})");
            let snippet = format!("print({expr})$0");
            let caret = out.chars().count();
            Some((out, snippet, caret, "Wrap expression in print(...)"))
        }
        "if" => {
            let out = format!("if {expr}:\n{indent}    ");
            let snippet = format!("if {expr}:\n    $0");
            let caret = out.chars().count();
            Some((out, snippet, caret, "Wrap expression in if block"))
        }
        "not" => {
            let out = if let Some(rest) = expr.strip_prefix("not ") {
                rest.to_owned()
            } else {
                format!("not {expr}")
            };
            let snippet = format!("{out}$0");
            let caret = out.chars().count();
            Some((out, snippet, caret, "Negate boolean expression with not"))
        }
        "for" => {
            let out = format!("for item in {expr}:\n{indent}    ");
            let snippet = format!("for ${{1:item}} in {expr}:\n    $0");
            let caret = out.chars().count();
            Some((out, snippet, caret, "Iterate over expression with for..in"))
        }
        "fori" => {
            let out = format!("for i, item in enumerate({expr}):\n{indent}    ");
            let snippet = format!("for ${{1:i}}, ${{2:item}} in enumerate({expr}):\n    $0");
            let caret = out.chars().count();
            Some((
                out,
                snippet,
                caret,
                "Iterate with enumerate(...) index loop",
            ))
        }
        "len" => {
            let out = format!("len({expr})");
            let snippet = format!("len({expr})$0");
            let caret = out.chars().count();
            Some((out, snippet, caret, "Wrap expression in len(...)"))
        }
        "none" | "isnone" => {
            let out = format!("if {expr} is None:\n{indent}    ");
            let snippet = format!("if {expr} is None:\n    $0");
            let caret = out.chars().count();
            Some((out, snippet, caret, "Check if expression is None"))
        }
        "notnull" => {
            let out = format!("if {expr} is not None:\n{indent}    ");
            let snippet = format!("if {expr} is not None:\n    $0");
            let caret = out.chars().count();
            Some((out, snippet, caret, "Check if expression is not None"))
        }
        "return" => {
            let out = format!("return {expr}");
            let snippet = format!("return {expr}$0");
            let caret = out.chars().count();
            Some((out, snippet, caret, "Return expression from function"))
        }
        "var" => {
            let out = format!("value = {expr}");
            let snippet = format!("${{1:value}} = {expr}$0");
            Some((out, snippet, 0, "Assign expression to local variable"))
        }
        "await" => {
            let out = format!("await {expr}");
            let snippet = format!("await {expr}$0");
            let caret = out.chars().count();
            Some((out, snippet, caret, "Await coroutine expression"))
        }
        "try" => {
            let out =
                format!("try:\n{indent}    {expr}\n{indent}except Exception as err:\n{indent}    ");
            let snippet =
                format!("try:\n    {expr}\nexcept ${{1:Exception}} as ${{2:err}}:\n    $0");
            let caret = out.chars().count();
            Some((out, snippet, caret, "Wrap expression in try / except"))
        }
        "with" => {
            let out = format!("with {expr} as ctx:\n{indent}    ");
            let snippet = format!("with {expr} as ${{1:ctx}}:\n    $0");
            let caret = out.chars().count();
            Some((
                out,
                snippet,
                caret,
                "Wrap context manager in with statement",
            ))
        }
        "list" => {
            let out = format!("list({expr})");
            let snippet = format!("list({expr})$0");
            let caret = out.chars().count();
            Some((out, snippet, caret, "Convert iterable to list(...)"))
        }
        "dict" => {
            let out = format!("dict({expr})");
            let snippet = format!("dict({expr})$0");
            let caret = out.chars().count();
            Some((out, snippet, caret, "Convert mapping to dict(...)"))
        }
        _ => None,
    }
}

fn negate_expr(expr: &str) -> String {
    if let Some(stripped) = expr.strip_prefix('!') {
        stripped.to_owned()
    } else {
        format!("!{expr}")
    }
}

fn extract_postfix_expr(before_dot: &str) -> Option<(usize, &str)> {
    let indexed: Vec<(usize, char)> = before_dot.char_indices().collect();
    if indexed.is_empty() {
        return None;
    }

    let mut i = indexed.len();
    let mut paren = 0_usize;
    let mut bracket = 0_usize;
    let mut brace = 0_usize;
    let mut angle = 0_usize;
    let mut in_quote: Option<char> = None;

    while i > 0 {
        let (_, ch) = indexed[i - 1];

        if let Some(q) = in_quote {
            if ch == q && !is_escaped_in_indexed(&indexed, i - 1) {
                in_quote = None;
            }
            i -= 1;
            continue;
        }

        if paren > 0 || bracket > 0 || brace > 0 || angle > 0 {
            match ch {
                '"' | '\'' | '`' => in_quote = Some(ch),
                ')' => paren += 1,
                ']' => bracket += 1,
                '}' => brace += 1,
                '>' if angle > 0 => angle += 1,
                '(' => paren = paren.saturating_sub(1),
                '[' => bracket = bracket.saturating_sub(1),
                '{' => brace = brace.saturating_sub(1),
                '<' if angle > 0 => angle = angle.saturating_sub(1),
                _ => {}
            }
            i -= 1;
            continue;
        }

        match ch {
            ')' => {
                paren += 1;
                i -= 1;
            }
            ']' => {
                bracket += 1;
                i -= 1;
            }
            '}' => {
                brace += 1;
                i -= 1;
            }
            '>' => {
                // Allow Rust turbofish / TS generic arguments like `vec::<i32>()` or `Array<T>`
                let has_matching_open = indexed[..i - 1].iter().any(|(_, c)| *c == '<');
                if has_matching_open {
                    angle += 1;
                    i -= 1;
                } else {
                    break;
                }
            }
            '"' | '\'' | '`' => {
                in_quote = Some(ch);
                i -= 1;
            }
            c if c.is_alphanumeric() || matches!(c, '_' | '$' | '.' | '?') => {
                i -= 1;
            }
            ':' => {
                // Allow Rust path separator `::`
                if i >= 2 && indexed[i - 2].1 == ':' {
                    i -= 2;
                } else {
                    break;
                }
            }
            '!' | '&' | '*' => {
                // Allow unary prefix only when not part of a binary operator (`&&`, `!=`, `a * b`).
                let prev = if i >= 2 { Some(indexed[i - 2].1) } else { None };
                let is_unary_boundary = prev.is_none_or(|p| {
                    p.is_whitespace()
                        || matches!(p, '(' | '[' | '{' | ',' | ';' | '=' | '!' | '&' | '*')
                });
                let is_doubled = prev == Some(ch) && ch == '&';
                if is_unary_boundary && !is_doubled {
                    i -= 1;
                } else {
                    break;
                }
            }
            _ => break,
        }
    }

    if paren != 0
        || bracket != 0
        || brace != 0
        || angle != 0
        || in_quote.is_some()
        || i >= indexed.len()
    {
        return None;
    }

    let start_byte = indexed[i].0;
    let expr = &before_dot[start_byte..];
    if expr.is_empty() {
        return None;
    }
    Some((i, expr))
}

fn is_escaped_in_indexed(indexed: &[(usize, char)], pos: usize) -> bool {
    let mut backslashes = 0_usize;
    let mut k = pos;
    while k > 0 && indexed[k - 1].1 == '\\' {
        backslashes += 1;
        k -= 1;
    }
    backslashes % 2 == 1
}

/// Detects injected language spans in `text` for `host_lang`:
/// - Angular `@Component({ template: \`...\`, styles: \`...\` / [\`...\`] })`
/// - Tagged template literals: `` sql`...` ``, `` html`...` ``, `` css`...` ``, etc.
/// - Explicit comment directives: `/* language=SQL */` and `// language=SQL`.
pub fn detect_injected_languages(text: &str, host_lang: LanguageId) -> Vec<InjectedLanguageSpan> {
    let chars: Vec<char> = text.chars().collect();
    let len = chars.len();
    let mut spans = Vec::new();
    let mut pos = CursorTracker::new();

    let is_js_ts = matches!(host_lang, LanguageId::JavaScript | LanguageId::TypeScript);
    let is_rust = host_lang == LanguageId::Rust;

    let mut pending_comment_lang: Option<LanguageId> = None;
    let mut brace_depth = 0_usize;

    // Angular `@Component({ ... })` tracking
    let mut awaiting_component_open_brace = false;
    let mut component_obj_depth: Option<usize> = None;
    let mut component_prop_lang: Option<LanguageId> = None;
    let mut component_styles_array_depth: Option<usize> = None;
    let mut bracket_depth = 0_usize;

    while pos.idx < len {
        let ch = chars[pos.idx];

        // 1. Line comment `// ...`
        if ch == '/' && pos.idx + 1 < len && chars[pos.idx + 1] == '/' {
            let comment_start = pos.idx + 2;
            pos.advance(&chars, 2);
            while pos.idx < len && chars[pos.idx] != '\n' {
                pos.advance(&chars, 1);
            }
            let comment_text: String = chars[comment_start..pos.idx].iter().collect();
            if let Some(lang) = parse_language_comment_directive(&comment_text) {
                pending_comment_lang = Some(lang);
            }
            continue;
        }

        // 2. Block comment `/* ... */`
        if ch == '/' && pos.idx + 1 < len && chars[pos.idx + 1] == '*' {
            let comment_start = pos.idx + 2;
            pos.advance(&chars, 2);
            while pos.idx < len {
                if pos.idx + 1 < len && chars[pos.idx] == '*' && chars[pos.idx + 1] == '/' {
                    let comment_text: String = chars[comment_start..pos.idx].iter().collect();
                    if let Some(lang) = parse_language_comment_directive(&comment_text) {
                        pending_comment_lang = Some(lang);
                    }
                    pos.advance(&chars, 2);
                    break;
                }
                pos.advance(&chars, 1);
            }
            continue;
        }

        // 3. Angular `@Component` decorator
        if is_js_ts && ch == '@' {
            pos.advance(&chars, 1);
            let ident_start = pos.idx;
            while pos.idx < len && (chars[pos.idx].is_ascii_alphanumeric() || chars[pos.idx] == '_')
            {
                pos.advance(&chars, 1);
            }
            let name: String = chars[ident_start..pos.idx].iter().collect();
            if name == "Component" {
                awaiting_component_open_brace = true;
            }
            continue;
        }

        // 4. Rust raw string literals (`r"..."`, `r#"..."#`) when comment directive is pending
        if is_rust
            && ch == 'r'
            && let Some(raw_lang) = pending_comment_lang
            && let Some(span) = try_consume_rust_raw_string(&chars, &mut pos, raw_lang)
        {
            spans.push(span);
            pending_comment_lang = None;
            continue;
        }

        // 5. Identifiers: check tagged templates (`sql\`...\``) & Angular `template:` / `styles:`
        if ch.is_ascii_alphabetic() || ch == '_' || ch == '$' {
            let ident_start = pos.idx;
            while pos.idx < len
                && (chars[pos.idx].is_ascii_alphanumeric()
                    || chars[pos.idx] == '_'
                    || chars[pos.idx] == '$')
            {
                pos.advance(&chars, 1);
            }
            let ident: String = chars[ident_start..pos.idx].iter().collect();

            // Tagged template literal: `sql\`...\``, `html\`...\``, `css\`...\``
            if is_js_ts
                && pos.idx < len
                && chars[pos.idx] == '`'
                && let Some(tag_lang) = tagged_template_language(&ident)
            {
                let span = consume_quoted_literal(&chars, &mut pos, '`', tag_lang);
                spans.push(span);
                pending_comment_lang = None;
                continue;
            }

            // Inside Angular `@Component({ ... })` top-level object properties
            if is_js_ts
                && component_obj_depth == Some(brace_depth)
                && component_styles_array_depth.is_none()
            {
                let mut look = pos.idx;
                while look < len && chars[look].is_whitespace() {
                    look += 1;
                }
                if look < len && chars[look] == ':' {
                    if ident == "template" {
                        component_prop_lang = Some(LanguageId::Html);
                    } else if ident == "styles" {
                        component_prop_lang = Some(LanguageId::Css);
                    }
                }
            }
            continue;
        }

        // 6. Quoted string / template literals
        if ch == '`'
            || ch == '"'
            || (ch == '\'' && (!is_rust || is_char_lit_start(&chars, pos.idx)))
        {
            let active_lang = pending_comment_lang.take().or_else(|| {
                if component_styles_array_depth.is_some() {
                    Some(LanguageId::Css)
                } else {
                    component_prop_lang.take()
                }
            });
            let span = consume_quoted_literal(
                &chars,
                &mut pos,
                ch,
                active_lang.unwrap_or(LanguageId::PlainText),
            );
            if active_lang.is_some() {
                spans.push(span);
            }
            continue;
        }

        // 7. Structural delimiters
        match ch {
            '{' => {
                brace_depth += 1;
                if awaiting_component_open_brace {
                    component_obj_depth = Some(brace_depth);
                    awaiting_component_open_brace = false;
                }
                pending_comment_lang = None;
            }
            '}' => {
                if component_obj_depth == Some(brace_depth) {
                    component_obj_depth = None;
                    component_prop_lang = None;
                    component_styles_array_depth = None;
                }
                brace_depth = brace_depth.saturating_sub(1);
                pending_comment_lang = None;
            }
            '[' => {
                bracket_depth += 1;
                if component_prop_lang == Some(LanguageId::Css) {
                    component_styles_array_depth = Some(bracket_depth);
                    component_prop_lang = None;
                }
            }
            ']' => {
                if component_styles_array_depth == Some(bracket_depth) {
                    component_styles_array_depth = None;
                }
                bracket_depth = bracket_depth.saturating_sub(1);
            }
            ',' => {
                if component_styles_array_depth.is_none() {
                    component_prop_lang = None;
                }
            }
            ';' => {
                pending_comment_lang = None;
                awaiting_component_open_brace = false;
                component_prop_lang = None;
            }
            _ => {}
        }

        pos.advance(&chars, 1);
    }

    spans.sort_by_key(|s| (s.start_line, s.start_col, s.end_line, s.end_col));
    spans
}

struct CursorTracker {
    idx: usize,
    line: usize,
    col: usize,
}

impl CursorTracker {
    fn new() -> Self {
        Self {
            idx: 0,
            line: 1,
            col: 0,
        }
    }

    fn advance(&mut self, chars: &[char], count: usize) {
        let target = (self.idx + count).min(chars.len());
        while self.idx < target {
            if chars[self.idx] == '\n' {
                self.line += 1;
                self.col = 0;
            } else {
                self.col += 1;
            }
            self.idx += 1;
        }
    }
}

fn consume_quoted_literal(
    chars: &[char],
    pos: &mut CursorTracker,
    quote: char,
    language: LanguageId,
) -> InjectedLanguageSpan {
    let len = chars.len();
    pos.advance(chars, 1); // skip opening quote
    let start_line = pos.line;
    let start_col = pos.col;

    let mut end_line = pos.line;
    let mut end_col = pos.col;

    while pos.idx < len {
        let ch = chars[pos.idx];
        if ch == '\\' && pos.idx + 1 < len {
            pos.advance(chars, 2);
            end_line = pos.line;
            end_col = pos.col;
            continue;
        }
        if ch == quote {
            end_line = pos.line;
            end_col = pos.col;
            pos.advance(chars, 1);
            break;
        }
        if ch == '\n' && quote != '`' {
            end_line = pos.line;
            end_col = pos.col;
            break;
        }
        pos.advance(chars, 1);
        end_line = pos.line;
        end_col = pos.col;
    }

    InjectedLanguageSpan {
        language,
        start_line,
        end_line,
        start_col,
        end_col,
    }
}

fn try_consume_rust_raw_string(
    chars: &[char],
    pos: &mut CursorTracker,
    language: LanguageId,
) -> Option<InjectedLanguageSpan> {
    let len = chars.len();
    let mut look = pos.idx + 1;
    let mut hashes = 0_usize;
    while look < len && chars[look] == '#' {
        hashes += 1;
        look += 1;
    }
    if look >= len || chars[look] != '"' {
        return None;
    }

    pos.advance(chars, (look - pos.idx) + 1); // advance past `r#*"`
    let start_line = pos.line;
    let start_col = pos.col;
    let mut end_line = start_line;
    let mut end_col = start_col;

    while pos.idx < len {
        if chars[pos.idx] == '"' && pos.idx + hashes < len {
            let mut matched = true;
            for offset in 1..=hashes {
                if chars[pos.idx + offset] != '#' {
                    matched = false;
                    break;
                }
            }
            if matched {
                end_line = pos.line;
                end_col = pos.col;
                pos.advance(chars, 1 + hashes);
                break;
            }
        }
        pos.advance(chars, 1);
        end_line = pos.line;
        end_col = pos.col;
    }

    Some(InjectedLanguageSpan {
        language,
        start_line,
        end_line,
        start_col,
        end_col,
    })
}

fn is_char_lit_start(chars: &[char], idx: usize) -> bool {
    let len = chars.len();
    (idx + 2 < len && chars[idx + 1] != '\\' && chars[idx + 2] == '\'')
        || (idx + 3 < len && chars[idx + 1] == '\\' && chars[idx + 3] == '\'')
}

fn tagged_template_language(tag: &str) -> Option<LanguageId> {
    match tag.to_ascii_lowercase().as_str() {
        "sql" => Some(LanguageId::Sql),
        "html" => Some(LanguageId::Html),
        "css" => Some(LanguageId::Css),
        "xml" | "svg" => Some(LanguageId::Xml),
        "json" => Some(LanguageId::Json),
        "md" | "markdown" => Some(LanguageId::Markdown),
        "http" => Some(LanguageId::Http),
        _ => None,
    }
}

fn parse_language_comment_directive(comment: &str) -> Option<LanguageId> {
    let lower = comment.to_ascii_lowercase();
    let idx = lower.find("language=")?;
    let after = &lower[idx + "language=".len()..];
    let name: String = after
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .collect();
    match name.as_str() {
        "sql" => Some(LanguageId::Sql),
        "html" | "htm" => Some(LanguageId::Html),
        "css" | "scss" | "less" => Some(LanguageId::Css),
        "json" | "jsonc" => Some(LanguageId::Json),
        "xml" | "svg" => Some(LanguageId::Xml),
        "js" | "javascript" => Some(LanguageId::JavaScript),
        "ts" | "typescript" => Some(LanguageId::TypeScript),
        "rs" | "rust" => Some(LanguageId::Rust),
        "py" | "python" => Some(LanguageId::Python),
        "md" | "markdown" => Some(LanguageId::Markdown),
        "yaml" | "yml" => Some(LanguageId::Yaml),
        "toml" => Some(LanguageId::Toml),
        "http" | "rest" => Some(LanguageId::Http),
        "dockerfile" => Some(LanguageId::Dockerfile),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expands_all_js_ts_postfix_templates() {
        let cases = [
            ("  user.name.log", 2, "console.log(user.name)"),
            ("  isReady.if", 2, "if (isReady) {\n    \n  }"),
            ("  isReady.else", 2, "if (!isReady) {\n    \n  }"),
            ("  flag.not", 2, "!flag"),
            ("  !flag.not", 2, "flag"),
            ("  items.for", 2, "for (const item of items) {\n    \n  }"),
            (
                "  items.fori",
                2,
                "for (let i = 0; i < items.length; i++) {\n    \n  }",
            ),
            ("  const r = fetch(url).await", 12, "await fetch(url)"),
            ("  total.return", 2, "return total;"),
            ("  compute(1, 2).const", 2, "const name = compute(1, 2);"),
            ("  items[0].let", 2, "let name = items[0];"),
            (
                "  risky().try",
                2,
                "try {\n    risky()\n  } catch (err) {\n    \n  }",
            ),
            ("  value.typeof", 2, "typeof value"),
            ("  a.par", 2, "(a)"),
        ];

        for (prefix, expected_col, expected_rep) in cases {
            let exp = expand_postfix(prefix, LanguageId::TypeScript)
                .unwrap_or_else(|| panic!("expected expansion for {prefix}"));
            assert_eq!(exp.replace_start_col, expected_col, "col for {prefix}");
            assert_eq!(exp.replacement, expected_rep, "rep for {prefix}");
            assert!(exp.caret_offset <= exp.replacement.chars().count());
            assert!(!exp.description.is_empty());
        }
    }

    #[test]
    fn expands_all_rust_postfix_templates() {
        let cases = [
            ("    value.dbg", 4, "dbg!(value)"),
            ("    value.println", 4, "println!(\"{:?}\", value);"),
            ("    ready.if", 4, "if ready {\n        \n    }"),
            (
                "    std::env::var(\"A\").let",
                4,
                "let name = std::env::var(\"A\");",
            ),
            ("    vec.letm", 4, "let mut name = vec;"),
            (
                "    res.match",
                4,
                "match res {\n        _ => todo!(),\n    }",
            ),
            ("    val.some", 4, "Some(val)"),
            ("    val.ok", 4, "Ok(val)"),
            ("    err.err", 4, "Err(err)"),
            ("    item.ref", 4, "&item"),
            ("    node.box", 4, "Box::new(node)"),
            ("    fut.await", 4, "fut.await"),
        ];

        for (prefix, expected_col, expected_rep) in cases {
            let exp = expand_postfix(prefix, LanguageId::Rust)
                .unwrap_or_else(|| panic!("expected expansion for {prefix}"));
            assert_eq!(exp.replace_start_col, expected_col, "col for {prefix}");
            assert_eq!(exp.replacement, expected_rep, "rep for {prefix}");
            assert!(exp.caret_offset <= exp.replacement.chars().count());
        }

        // Unknown triggers or unsupported languages return None
        assert!(expand_postfix("foo.unknown", LanguageId::Rust).is_none());
        assert!(expand_postfix("foo.log", LanguageId::PlainText).is_none());
    }

    #[test]
    fn detects_angular_component_tagged_templates_and_comment_language_injections() {
        let ts_src = r#"@Component({
  selector: 'app-demo',
  template: `
    <div class="card">Hello</div>
  `,
  styles: `
    .card { color: #2563eb; }
  `,
})
export class DemoComponent {
  q = sql`SELECT * FROM users WHERE id = 1`;
  view = html`<section>ok</section>`;
  style = css`.pill { padding: 4px; }`;
  raw = /* language=SQL */ "DELETE FROM sessions";
}"#;

        let spans = detect_injected_languages(ts_src, LanguageId::TypeScript);
        assert_eq!(spans.len(), 6);

        // Angular template (Html)
        assert_eq!(spans[0].language, LanguageId::Html);
        assert_eq!(spans[0].start_line, 3);
        assert_eq!(spans[0].end_line, 5);

        // Angular styles (Css)
        assert_eq!(spans[1].language, LanguageId::Css);
        assert_eq!(spans[1].start_line, 6);
        assert_eq!(spans[1].end_line, 8);

        // Tagged templates: sql, html, css
        assert_eq!(spans[2].language, LanguageId::Sql);
        assert_eq!(spans[2].start_line, 11);
        assert_eq!(spans[3].language, LanguageId::Html);
        assert_eq!(spans[3].start_line, 12);
        assert_eq!(spans[4].language, LanguageId::Css);
        assert_eq!(spans[4].start_line, 13);

        // Explicit `/* language=SQL */` comment injection
        assert_eq!(spans[5].language, LanguageId::Sql);
        assert_eq!(spans[5].start_line, 14);
        assert_eq!(spans[5].end_line, 14);
    }

    #[test]
    fn detects_angular_styles_array_and_rust_raw_string_injection() {
        let angular_arr =
            "@Component({\n  styles: [`.a { color: red; }`, `.b { color: blue; }`],\n})";
        let arr_spans = detect_injected_languages(angular_arr, LanguageId::TypeScript);
        assert_eq!(arr_spans.len(), 2);
        assert!(arr_spans.iter().all(|s| s.language == LanguageId::Css));

        let rust_src = "/* language=SQL */\nconst QUERY: &str = r#\"SELECT id FROM items\"#;";
        let rust_spans = detect_injected_languages(rust_src, LanguageId::Rust);
        assert_eq!(rust_spans.len(), 1);
        assert_eq!(rust_spans[0].language, LanguageId::Sql);
        assert_eq!(rust_spans[0].start_line, 2);
    }

    #[test]
    fn ast_postfix_handles_chains_call_args_generics_and_emits_snippet_tabstops() {
        let ts_line = "  const x = a.b(1, 2).c.log";
        let ts_exp = expand_postfix_with_ast(
            ts_line,
            1,
            ts_line.chars().count() + 1,
            LanguageId::TypeScript,
        )
        .expect("TS AST postfix");
        assert_eq!(ts_exp.replace_start_col, 12);
        assert_eq!(ts_exp.replacement, "console.log(a.b(1, 2).c)");
        assert_eq!(ts_exp.snippet_body, "console.log(a.b(1, 2).c)$0");

        let ts_const = "  items.filter((x) => x > 0).const";
        let ts_const_exp = expand_postfix_with_ast(
            ts_const,
            1,
            ts_const.chars().count() + 1,
            LanguageId::TypeScript,
        )
        .expect("TS const postfix");
        assert_eq!(ts_const_exp.replace_start_col, 2);
        assert_eq!(
            ts_const_exp.snippet_body,
            "const ${1:value} = items.filter((x) => x > 0);$0"
        );

        let rust_line = "    vec::<i32>().len().dbg";
        let rust_exp = expand_postfix_with_ast(
            rust_line,
            1,
            rust_line.chars().count() + 1,
            LanguageId::Rust,
        )
        .expect("Rust turbofish AST postfix");
        assert_eq!(rust_exp.replace_start_col, 4);
        assert_eq!(rust_exp.replacement, "dbg!(vec::<i32>().len())");
        assert_eq!(rust_exp.snippet_body, "dbg!(vec::<i32>().len())$0");
    }

    #[test]
    fn expands_all_14_python_postfix_templates_and_ast_chains() {
        let cases = [
            (
                "    user.name.print",
                4,
                "print(user.name)",
                "print(user.name)$0",
            ),
            (
                "    is_ready.if",
                4,
                "if is_ready:\n        ",
                "if is_ready:\n    $0",
            ),
            ("    flag.not", 4, "not flag", "not flag$0"),
            (
                "    items.for",
                4,
                "for item in items:\n        ",
                "for ${1:item} in items:\n    $0",
            ),
            (
                "    items.fori",
                4,
                "for i, item in enumerate(items):\n        ",
                "for ${1:i}, ${2:item} in enumerate(items):\n    $0",
            ),
            ("    items.len", 4, "len(items)", "len(items)$0"),
            (
                "    user.none",
                4,
                "if user is None:\n        ",
                "if user is None:\n    $0",
            ),
            (
                "    user.notnull",
                4,
                "if user is not None:\n        ",
                "if user is not None:\n    $0",
            ),
            ("    result.return", 4, "return result", "return result$0"),
            (
                "    compute().var",
                4,
                "value = compute()",
                "${1:value} = compute()$0",
            ),
            ("    fetch().await", 4, "await fetch()", "await fetch()$0"),
            (
                "    parse().try",
                4,
                "try:\n        parse()\n    except Exception as err:\n        ",
                "try:\n    parse()\nexcept ${1:Exception} as ${2:err}:\n    $0",
            ),
            (
                "    open(p).with",
                4,
                "with open(p) as ctx:\n        ",
                "with open(p) as ${1:ctx}:\n    $0",
            ),
            ("    gen.list", 4, "list(gen)", "list(gen)$0"),
        ];

        for (line, expected_col, expected_out, expected_snippet) in cases {
            let exp = expand_postfix(line, LanguageId::Python)
                .unwrap_or_else(|| panic!("expected Python postfix expansion for {line}"));
            assert_eq!(exp.replace_start_col, expected_col, "col for {line}");
            assert_eq!(exp.replacement, expected_out, "out for {line}");
            assert_eq!(exp.snippet_body, expected_snippet, "snippet for {line}");
        }

        // AST-backed extraction on chained Python call
        let chained = "    result = client.fetch(1, 2).items.print";
        let ast_exp =
            expand_postfix_with_ast(chained, 1, chained.chars().count() + 1, LanguageId::Python)
                .expect("Python AST postfix");
        assert_eq!(ast_exp.replace_start_col, 13);
        assert_eq!(ast_exp.replacement, "print(client.fetch(1, 2).items)");
        assert_eq!(ast_exp.snippet_body, "print(client.fetch(1, 2).items)$0");
    }

    #[test]
    fn expands_all_java_postfix_templates_with_snippets_and_ast() {
        let triggers = [
            ("user.sout", "System.out.println(user);", "$0"),
            (
                "user.soutv",
                "System.out.println(\"user = \" + user);",
                "$0",
            ),
            ("user.souf", "System.out.printf(\"%s%n\", user);", "${1:%s}"),
            ("err.serr", "System.err.println(err);", "$0"),
            ("compute().var", "var value = compute();", "${1:value}"),
            ("name.field", "this.field = name;", "${1:field}"),
            ("isValid.if", "if (isValid) {", "$0"),
            ("isValid.else", "if (!isValid) {", "$0"),
            ("isValid.not", "!isValid", "$0"),
            ("user.null", "if (user == null) {", "$0"),
            ("user.nn", "if (user != null) {", "$0"),
            ("users.for", "for (var item : users) {", "${1:var}"),
            (
                "users.fori",
                "for (int i = 0; i < users.size(); i++) {",
                "${1:i}",
            ),
            (
                "users.forr",
                "for (int i = users.size() - 1; i >= 0; i--) {",
                "${1:i}",
            ),
            ("result.return", "return result;", "$0"),
            ("load().try", "try {", "${1:Exception}"),
            ("maybe.opt", "Optional.ofNullable(maybe)", "$0"),
            ("obj.cast", "((Type) obj)", "${1:Type}"),
            ("obj.inst", "if (obj instanceof Type value) {", "${1:Type}"),
            ("lock.synchronized", "synchronized (lock) {", "$0"),
            ("state.switch", "switch (state) {", "${1:value}"),
            (
                "item.toString().lambda",
                "() -> item.toString()",
                "${1:item}",
            ),
        ];

        for (input, expected_prefix, expected_snippet_marker) in triggers {
            let line = format!("        {input}");
            let exp = expand_postfix(&line, LanguageId::Java)
                .unwrap_or_else(|| panic!("expected Java postfix expansion for {input}"));
            assert!(
                exp.replacement.starts_with(expected_prefix),
                "for {input}: got '{}', expected prefix '{expected_prefix}'",
                exp.replacement
            );
            assert!(
                exp.snippet_body.contains(expected_snippet_marker),
                "for {input}: snippet '{}' missing '{expected_snippet_marker}'",
                exp.snippet_body
            );
        }

        // Verify Tree-sitter AST postfix on chained Java call expression
        let java_chain = "        users.stream().toList().for";
        let ast_exp = expand_postfix_with_ast(
            java_chain,
            1,
            java_chain.chars().count() + 1,
            LanguageId::Java,
        )
        .expect("Java AST postfix");
        assert_eq!(ast_exp.replace_start_col, 8);
        assert!(ast_exp.snippet_body.contains("users.stream().toList()"));
        assert!(ast_exp.snippet_body.contains("${1:var} ${2:item}"));
    }
}
