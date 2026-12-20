use super::*;

/// Supported structural syntax conversion code actions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SyntaxConvertKind {
    PromiseThenToAsyncAwait,
    AsyncAwaitToPromiseThen,
    ForLoopToMapFilter,
    ConcatToTemplateLiteral,
    IfElseToTernary,
    RequireToEsImport,
    AddOptionalChaining,
}

/// Output of a successful [`convert_syntax`] refactoring action.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyntaxConversionResult {
    pub kind: SyntaxConvertKind,
    pub title: String,
    pub converted: String,
}

/// Applies the requested syntax refactoring to `code`, returning `None` if `code`
/// does not match an eligible pattern for `kind`.
#[must_use]
pub fn convert_syntax(code: &str, kind: SyntaxConvertKind) -> Option<SyntaxConversionResult> {
    let trimmed = code.trim();
    if trimmed.is_empty() {
        return None;
    }

    let (title, converted) = match kind {
        SyntaxConvertKind::PromiseThenToAsyncAwait => (
            "Convert Promise .then() to async/await",
            convert_promise_then_to_async_await(trimmed)?,
        ),
        SyntaxConvertKind::AsyncAwaitToPromiseThen => (
            "Convert async/await to Promise .then()",
            convert_async_await_to_promise_then(trimmed)?,
        ),
        SyntaxConvertKind::ForLoopToMapFilter => (
            "Convert for-loop to .map()/.filter()",
            convert_for_loop_to_map_filter(trimmed)?,
        ),
        SyntaxConvertKind::ConcatToTemplateLiteral => (
            "Convert string concatenation to template literal",
            convert_concat_to_template_literal(trimmed)?,
        ),
        SyntaxConvertKind::IfElseToTernary => (
            "Convert if/else to ternary expression",
            convert_if_else_to_ternary(trimmed)?,
        ),
        SyntaxConvertKind::RequireToEsImport => (
            "Convert CommonJS require() to ES Module import",
            convert_require_to_es_import(trimmed)?,
        ),
        SyntaxConvertKind::AddOptionalChaining => (
            "Add optional chaining (?.)",
            convert_add_optional_chaining(trimmed)?,
        ),
    };

    Some(SyntaxConversionResult {
        kind,
        title: title.to_owned(),
        converted,
    })
}

pub(super) fn find_matching_delim(
    s: &str,
    open_idx: usize,
    open_ch: char,
    close_ch: char,
) -> Option<usize> {
    let mut depth = 0_usize;
    let mut quote: Option<char> = None;
    let mut escaped = false;

    for (rel_idx, ch) in s[open_idx..].char_indices() {
        if let Some(q) = quote {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == q {
                quote = None;
            }
            continue;
        }
        if matches!(ch, '"' | '\'' | '`') {
            quote = Some(ch);
            continue;
        }
        if ch == open_ch {
            depth += 1;
        } else if ch == close_ch {
            depth = depth.saturating_sub(1);
            if depth == 0 {
                return Some(open_idx + rel_idx);
            }
        }
    }
    None
}

pub(super) fn parse_arrow_fn(callback: &str) -> Option<(String, String, bool)> {
    let trimmed = callback.trim();
    let arrow_pos = trimmed.find("=>")?;
    let raw_param = trimmed[..arrow_pos].trim();
    let param = raw_param
        .strip_prefix('(')
        .and_then(|s| s.strip_suffix(')'))
        .unwrap_or(raw_param)
        .trim()
        .to_owned();
    if param.is_empty() {
        return None;
    }

    let raw_body = trimmed[arrow_pos + 2..].trim();
    if let Some(inner) = raw_body.strip_prefix('{').and_then(|s| s.strip_suffix('}')) {
        Some((param, inner.trim().to_owned(), true))
    } else {
        Some((param, raw_body.to_owned(), false))
    }
}

pub(super) fn convert_promise_then_to_async_await(code: &str) -> Option<String> {
    let (had_return, without_return) = if let Some(rest) = code.strip_prefix("return ") {
        (true, rest.trim())
    } else {
        (false, code)
    };
    let clean = without_return.trim_end_matches(';').trim();
    let then_pos = clean.find(".then(")?;
    let promise_expr = clean[..then_pos].trim();
    if promise_expr.is_empty() {
        return None;
    }

    let then_open = then_pos + 5; // index of '('
    let then_close = find_matching_delim(clean, then_open, '(', ')')?;
    let then_arg = &clean[then_open + 1..then_close];
    let (param, then_body, is_block) = parse_arrow_fn(then_arg)?;

    let body_stmt = if is_block {
        then_body
    } else if had_return {
        format!("return {then_body};")
    } else {
        format!("{then_body};")
    };

    let trailing = clean[then_close + 1..].trim();
    if let Some(after_catch) = trailing.strip_prefix(".catch(") {
        let catch_open_str = format!("({after_catch}");
        let catch_close = find_matching_delim(&catch_open_str, 0, '(', ')')?;
        let catch_arg = &catch_open_str[1..catch_close];
        let (err_param, catch_body, catch_is_block) = parse_arrow_fn(catch_arg)?;
        let catch_stmt = if catch_is_block {
            catch_body
        } else {
            format!("{catch_body};")
        };
        return Some(format!(
            "try {{\n  const {param} = await {promise_expr};\n  {body_stmt}\n}} catch ({err_param}) {{\n  {catch_stmt}\n}}"
        ));
    }

    Some(format!(
        "const {param} = await {promise_expr};\n{body_stmt}"
    ))
}

pub(super) fn convert_async_await_to_promise_then(code: &str) -> Option<String> {
    let lines: Vec<&str> = code
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    let first = *lines.first()?;

    // Case 1: `const x = await expr;` followed by body lines
    for kw in ["const ", "let ", "var "] {
        if let Some(rest) = first.strip_prefix(kw)
            && let Some((lhs, rhs)) = rest.split_once('=')
            && let Some(awaited) = rhs.trim().strip_prefix("await ")
        {
            let var_name = lhs.trim();
            let promise_expr = awaited.trim().trim_end_matches(';').trim();
            if var_name.is_empty() || promise_expr.is_empty() {
                return None;
            }
            if lines.len() == 1 {
                return Some(format!("{promise_expr}.then(({var_name}) => {var_name});"));
            }
            if lines.len() == 2
                && let Some(ret_expr) = lines[1].strip_prefix("return ")
            {
                let expr = ret_expr.trim().trim_end_matches(';').trim();
                return Some(format!(
                    "return {promise_expr}.then(({var_name}) => {expr});"
                ));
            }
            let body = lines[1..]
                .iter()
                .map(|l| format!("  {l}"))
                .collect::<Vec<_>>()
                .join("\n");
            return Some(format!(
                "{promise_expr}.then(({var_name}) => {{\n{body}\n}});"
            ));
        }
    }

    // Case 2: `return await expr;`
    if let Some(rest) = first.strip_prefix("return ")
        && let Some(awaited) = rest.trim().strip_prefix("await ")
    {
        let promise_expr = awaited.trim().trim_end_matches(';').trim();
        if !promise_expr.is_empty() {
            return Some(format!("return {promise_expr}.then((result) => result);"));
        }
    }

    None
}

pub(super) fn convert_for_loop_to_map_filter(code: &str) -> Option<String> {
    let for_pos = code.find("for")?;
    let paren_open = code[for_pos..].find('(')? + for_pos;
    let paren_close = find_matching_delim(code, paren_open, '(', ')')?;
    let header = code[paren_open + 1..paren_close].trim();

    let of_pos = header.find(" of ")?;
    let raw_var = header[..of_pos].trim();
    let item_var = raw_var
        .strip_prefix("const ")
        .or_else(|| raw_var.strip_prefix("let "))
        .or_else(|| raw_var.strip_prefix("var "))
        .unwrap_or(raw_var)
        .trim();
    let collection = header[of_pos + 4..].trim();
    if item_var.is_empty() || collection.is_empty() {
        return None;
    }

    let body_open = code[paren_close..].find('{')? + paren_close;
    let body_close = find_matching_delim(code, body_open, '{', '}')?;
    let body = code[body_open + 1..body_close].trim();

    // Optional `if (cond) { target.push(expr); }`
    let (filter_cond, push_stmt) = if let Some(after_if) = body.strip_prefix("if")
        && after_if
            .chars()
            .next()
            .is_some_and(|c| c.is_whitespace() || c == '(')
    {
        let cond_open = body.find('(')?;
        let cond_close = find_matching_delim(body, cond_open, '(', ')')?;
        let cond = body[cond_open + 1..cond_close].trim().to_owned();
        let after_cond = body[cond_close + 1..].trim();
        let inner = if let Some(b_open) = after_cond.find('{') {
            let b_close = find_matching_delim(after_cond, b_open, '{', '}')?;
            after_cond[b_open + 1..b_close].trim()
        } else {
            after_cond
        };
        (Some(cond), inner)
    } else {
        (None, body)
    };

    let push_idx = push_stmt.find(".push(")?;
    let target = push_stmt[..push_idx].trim();
    let push_open = push_idx + 5;
    let push_close = find_matching_delim(push_stmt, push_open, '(', ')')?;
    let pushed_expr = push_stmt[push_open + 1..push_close].trim();
    if target.is_empty() || pushed_expr.is_empty() {
        return None;
    }

    let mut chain = collection.to_owned();
    if let Some(cond) = filter_cond {
        chain.push_str(&format!(".filter(({item_var}) => {cond})"));
    }
    if pushed_expr != item_var || !chain.contains(".filter(") {
        chain.push_str(&format!(".map(({item_var}) => {pushed_expr})"));
    }

    Some(format!("const {target} = {chain};"))
}

pub(super) fn split_top_level_plus(expr: &str) -> Vec<String> {
    let mut parts = Vec::new();
    let mut current = String::new();
    let mut quote: Option<char> = None;
    let mut escaped = false;
    let mut paren = 0_usize;
    let mut bracket = 0_usize;

    for ch in expr.chars() {
        if let Some(q) = quote {
            current.push(ch);
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == q {
                quote = None;
            }
            continue;
        }
        if matches!(ch, '"' | '\'' | '`') {
            quote = Some(ch);
            current.push(ch);
            continue;
        }
        match ch {
            '(' => paren += 1,
            ')' => paren = paren.saturating_sub(1),
            '[' => bracket += 1,
            ']' => bracket = bracket.saturating_sub(1),
            '+' if paren == 0 && bracket == 0 => {
                parts.push(current.trim().to_owned());
                current.clear();
                continue;
            }
            _ => {}
        }
        current.push(ch);
    }
    if !current.trim().is_empty() {
        parts.push(current.trim().to_owned());
    }
    parts
}

pub(super) fn strip_quoted_literal(token: &str) -> Option<&str> {
    if token.len() >= 2
        && ((token.starts_with('"') && token.ends_with('"'))
            || (token.starts_with('\'') && token.ends_with('\'')))
    {
        Some(&token[1..token.len() - 1])
    } else {
        None
    }
}

pub(super) fn convert_concat_to_template_literal(code: &str) -> Option<String> {
    let has_semi = code.ends_with(';');
    let body = code.trim_end_matches(';').trim();

    // Preserve optional `const x = ...` / `return ...` prefix.
    let (prefix, expr) = if let Some(rest) = body.strip_prefix("return ") {
        ("return ".to_owned(), rest.trim())
    } else if let Some(eq_idx) = body.find('=')
        && !body[..eq_idx].contains('"')
        && !body[..eq_idx].contains('\'')
        && !body[..eq_idx].contains('+')
        && !body[eq_idx..].starts_with("==")
    {
        (
            format!("{} = ", body[..eq_idx].trim()),
            body[eq_idx + 1..].trim(),
        )
    } else {
        (String::new(), body)
    };

    let parts = split_top_level_plus(expr);
    if parts.len() < 2 {
        return None;
    }

    let has_string_literal = parts.iter().any(|p| strip_quoted_literal(p).is_some());
    if !has_string_literal {
        return None;
    }

    let mut template = String::from("`");
    for part in parts {
        if let Some(lit) = strip_quoted_literal(&part) {
            template.push_str(&lit.replace('`', "\\`").replace("${", "\\${"));
        } else {
            template.push_str("${");
            template.push_str(&part);
            template.push('}');
        }
    }
    template.push('`');

    let suffix = if has_semi { ";" } else { "" };
    Some(format!("{prefix}{template}{suffix}"))
}

pub(super) fn convert_if_else_to_ternary(code: &str) -> Option<String> {
    if !code.starts_with("if") {
        return None;
    }
    let cond_open = code.find('(')?;
    let cond_close = find_matching_delim(code, cond_open, '(', ')')?;
    let cond = code[cond_open + 1..cond_close].trim();
    if cond.is_empty() {
        return None;
    }

    let then_rest = code[cond_close + 1..].trim();
    let then_open = then_rest.find('{')?;
    let then_close = find_matching_delim(then_rest, then_open, '{', '}')?;
    let then_body = then_rest[then_open + 1..then_close].trim();

    let after_then = then_rest[then_close + 1..].trim();
    let after_else = after_then.strip_prefix("else")?.trim();
    let else_open = after_else.find('{')?;
    let else_close = find_matching_delim(after_else, else_open, '{', '}')?;
    let else_body = after_else[else_open + 1..else_close].trim();

    // Pattern 1: return a; / return b;
    if let (Some(a), Some(b)) = (
        then_body.strip_prefix("return "),
        else_body.strip_prefix("return "),
    ) {
        let a_expr = a.trim().trim_end_matches(';').trim();
        let b_expr = b.trim().trim_end_matches(';').trim();
        return Some(format!("return {cond} ? {a_expr} : {b_expr};"));
    }

    // Pattern 2: lhs = a; / lhs = b;
    if let (Some((lhs_a, val_a)), Some((lhs_b, val_b))) =
        (then_body.split_once('='), else_body.split_once('='))
        && lhs_a.trim() == lhs_b.trim()
        && !lhs_a.trim().is_empty()
    {
        let lhs = lhs_a.trim();
        let a_expr = val_a.trim().trim_end_matches(';').trim();
        let b_expr = val_b.trim().trim_end_matches(';').trim();
        return Some(format!("{lhs} = {cond} ? {a_expr} : {b_expr};"));
    }

    None
}

pub(super) fn convert_require_to_es_import(code: &str) -> Option<String> {
    let clean = code.trim_end_matches(';').trim();
    let rest = clean
        .strip_prefix("const ")
        .or_else(|| clean.strip_prefix("let "))
        .or_else(|| clean.strip_prefix("var "))?;
    let (lhs, rhs) = rest.split_once('=')?;
    let binding = lhs.trim();
    let rhs = rhs.trim();
    let after_req = rhs.strip_prefix("require(")?;
    let module_spec = after_req.strip_suffix(')')?.trim();
    if !((module_spec.starts_with('\'') && module_spec.ends_with('\''))
        || (module_spec.starts_with('"') && module_spec.ends_with('"')))
    {
        return None;
    }

    if let Some(inner) = binding.strip_prefix('{').and_then(|s| s.strip_suffix('}')) {
        let specifiers: Vec<String> = inner
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|entry| {
                if let Some((orig, alias)) = entry.split_once(':') {
                    format!("{} as {}", orig.trim(), alias.trim())
                } else {
                    entry.to_owned()
                }
            })
            .collect();
        if specifiers.is_empty() {
            return None;
        }
        return Some(format!(
            "import {{ {} }} from {module_spec};",
            specifiers.join(", ")
        ));
    }

    if binding.is_empty() {
        return None;
    }
    Some(format!("import {binding} from {module_spec};"))
}

pub(super) fn convert_add_optional_chaining(code: &str) -> Option<String> {
    // Pattern 1: guard chain `a && a.b && a.b.c` -> `a?.b?.c`
    if code.contains("&&") {
        let has_semi = code.ends_with(';');
        let clean = code.trim_end_matches(';').trim();
        let parts: Vec<&str> = clean.split("&&").map(str::trim).collect();
        if parts.len() >= 2 {
            let mut valid_chain = true;
            for window in parts.windows(2) {
                let prev = window[0];
                let next = window[1];
                if !next.starts_with(prev)
                    || !next[prev.len()..].starts_with('.') && !next[prev.len()..].starts_with('[')
                {
                    valid_chain = false;
                    break;
                }
            }
            if valid_chain && let Some(&longest) = parts.last() {
                let chained = convert_dots_to_optional(longest);
                if chained != longest {
                    let suffix = if has_semi { ";" } else { "" };
                    return Some(format!("{chained}{suffix}"));
                }
            }
        }
    }

    // Pattern 2: plain member access chain `user.profile.email` -> `user?.profile?.email`
    let converted = convert_dots_to_optional(code);
    if converted != code {
        Some(converted)
    } else {
        None
    }
}

pub(super) fn convert_dots_to_optional(code: &str) -> String {
    let chars: Vec<char> = code.chars().collect();
    let len = chars.len();
    let mut out = String::with_capacity(code.len() + 8);
    let mut quote: Option<char> = None;
    let mut escaped = false;
    let mut i = 0_usize;

    while i < len {
        let ch = chars[i];
        if let Some(q) = quote {
            out.push(ch);
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == q {
                quote = None;
            }
            i += 1;
            continue;
        }
        if matches!(ch, '"' | '\'' | '`') {
            quote = Some(ch);
            out.push(ch);
            i += 1;
            continue;
        }
        if ch == '.'
            && i > 0
            && i + 1 < len
            && chars[i - 1] != '?'
            && chars[i - 1] != '.'
            && chars[i + 1] != '.'
            && (chars[i - 1].is_ascii_alphanumeric()
                || matches!(chars[i - 1], '_' | '$' | ')' | ']'))
            && (chars[i + 1].is_ascii_alphabetic() || matches!(chars[i + 1], '_' | '$'))
        {
            out.push('?');
            out.push('.');
            i += 1;
            continue;
        }
        out.push(ch);
        i += 1;
    }

    out
}

// ---------------------------------------------------------------------------
// 4. Move Symbol Refactoring Planner
// ---------------------------------------------------------------------------
