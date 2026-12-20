use super::*;

/// Line-aware recovery analyzer for incomplete expressions where Tree-sitter wraps the line in `ERROR`.
pub(super) fn analyze_line_fallback(
    text: &str,
    language: LanguageId,
    pos: EditorPosition,
    line_before: &str,
) -> ExpectedTypeHint {
    let trimmed = line_before.trim_start();

    // 1. Typed declaration / assignment: `const x: Foo = ...`, `let mut x: Vec<Bar> = ...`
    if let Some(eq_idx) = find_top_level_assignment_eq(trimmed) {
        let lhs = trimmed[..eq_idx].trim();
        if let Some(colon_idx) = find_type_annotation_colon(lhs) {
            let raw_ty = lhs[colon_idx + 1..].trim();
            if let Some(clean_ty) = extract_clean_type_annotation(raw_ty) {
                return hint_from_type(clean_ty, ExpectedTypeContextKind::Declaration, 0.9);
            }
        }
        if language == LanguageId::Java {
            let tokens: Vec<&str> = lhs
                .split_whitespace()
                .filter(|t| !matches!(*t, "final" | "private" | "public" | "protected" | "static"))
                .collect();
            if tokens.len() >= 2 {
                let raw_ty = tokens[tokens.len() - 2];
                if raw_ty != "var"
                    && let Some(clean_ty) = extract_clean_type_annotation(raw_ty)
                {
                    return hint_from_type(clean_ty, ExpectedTypeContextKind::Declaration, 0.9);
                }
            }
        }
    }

    // 2. Return statement fallback: scan upward for enclosing function signature
    if trimmed.starts_with("return ") || trimmed == "return" {
        if let Some(ret_ty) = scan_enclosing_return_type_lines(text, language, pos.line) {
            return hint_from_type(ret_ty, ExpectedTypeContextKind::Return, 0.85);
        }
        return ExpectedTypeHint {
            context_kind: ExpectedTypeContextKind::Return,
            confidence: 0.3,
            ..ExpectedTypeHint::default()
        };
    }

    // 3. Boolean condition: `if (`, `while (`, `else if (`, Rust `if `, `while `
    let bool_name = if language == LanguageId::Rust {
        "bool"
    } else {
        "boolean"
    };
    if is_boolean_condition_prefix(trimmed, language) {
        return boolean_condition_hint(bool_name, 0.85);
    }

    // 4. Open call argument: `foo(a, |`
    if let Some(arg_index) = find_open_call_arg_index(trimmed) {
        return ExpectedTypeHint {
            type_name: None,
            category: ExpectedTypeCategory::Unknown,
            context_kind: ExpectedTypeContextKind::CallArgument,
            is_boolean_context: false,
            is_numeric_context: false,
            confidence: 0.8,
            arg_index: Some(arg_index),
            property_name: None,
        };
    }

    // 5. Object / struct field value: `{ field: |` or `Config { timeout: |`
    if let Some(prop) = extract_trailing_property_name(trimmed) {
        return ExpectedTypeHint {
            type_name: None,
            category: ExpectedTypeCategory::Unknown,
            context_kind: ExpectedTypeContextKind::PropertyValue,
            is_boolean_context: false,
            is_numeric_context: false,
            confidence: 0.75,
            arg_index: None,
            property_name: Some(prop),
        };
    }

    // 6. Boolean / numeric binary operator right before caret
    let without_trailing_ident = trimmed
        .trim_end_matches(|c: char| is_ident_char(c))
        .trim_end();
    if without_trailing_ident.ends_with("&&")
        || without_trailing_ident.ends_with("||")
        || without_trailing_ident.ends_with('!')
    {
        return boolean_condition_hint(bool_name, 0.75);
    }
    if let Some(last_op) = without_trailing_ident.chars().last()
        && matches!(last_op, '-' | '*' | '/' | '%' | '<' | '>')
        && !without_trailing_ident.ends_with("=>")
        && !without_trailing_ident.ends_with("->")
    {
        let num_name = if language == LanguageId::Rust {
            "i32"
        } else {
            "number"
        };
        return numeric_context_hint(num_name, 0.7);
    }

    ExpectedTypeHint::default()
}

pub(super) fn hint_from_type(
    type_name: String,
    context_kind: ExpectedTypeContextKind,
    confidence: f64,
) -> ExpectedTypeHint {
    let category = classify_type_name(&type_name);
    ExpectedTypeHint {
        type_name: Some(type_name),
        category,
        context_kind,
        is_boolean_context: category == ExpectedTypeCategory::Boolean,
        is_numeric_context: category == ExpectedTypeCategory::Number,
        confidence,
        arg_index: None,
        property_name: None,
    }
}

pub(super) fn boolean_condition_hint(type_name: &str, confidence: f64) -> ExpectedTypeHint {
    ExpectedTypeHint {
        type_name: Some(type_name.to_owned()),
        category: ExpectedTypeCategory::Boolean,
        context_kind: ExpectedTypeContextKind::Condition,
        is_boolean_context: true,
        is_numeric_context: false,
        confidence,
        arg_index: None,
        property_name: None,
    }
}

pub(super) fn numeric_context_hint(type_name: &str, confidence: f64) -> ExpectedTypeHint {
    ExpectedTypeHint {
        type_name: Some(type_name.to_owned()),
        category: ExpectedTypeCategory::Number,
        context_kind: ExpectedTypeContextKind::Unknown,
        is_boolean_context: false,
        is_numeric_context: true,
        confidence,
        arg_index: None,
        property_name: None,
    }
}

/// Checks whether a completion candidate's reported type/signature (`detail` / `labelDetails.detail`)
/// is compatible with `expected`, unwrapping `Promise<T>`, `Option<T>`, `Result<T, E>`,
/// `readonly T[]`, nullable unions `T | null | undefined`, and function return signatures.
#[must_use]
pub fn types_are_compatible(
    expected: &ExpectedTypeHint,
    candidate_type: &str,
    candidate_kind: Option<&str>,
) -> bool {
    let cand_trimmed = candidate_type.trim();
    if cand_trimmed.is_empty() {
        return false;
    }

    // Extract return type when candidate is a function/method signature.
    let effective_cand = extract_signature_return_type(cand_trimmed).unwrap_or(cand_trimmed);

    // Boolean context matching
    if expected.is_boolean_context {
        let cand_cat = classify_type_name(effective_cand);
        if cand_cat == ExpectedTypeCategory::Boolean {
            return true;
        }
    }

    // Numeric context matching
    if expected.is_numeric_context {
        let cand_cat = classify_type_name(effective_cand);
        if cand_cat == ExpectedTypeCategory::Number {
            return true;
        }
    }

    let Some(expected_raw) = expected.type_name.as_deref() else {
        return false;
    };

    let exp_core = unwrap_type_wrappers(expected_raw);
    let cand_core = unwrap_type_wrappers(effective_cand);
    if exp_core.is_empty() || cand_core.is_empty() {
        return false;
    }

    // Exact normalized match (case-sensitive for custom types, case-insensitive for primitives)
    if exp_core == cand_core {
        return true;
    }

    // Compatible primitive families (e.g. `boolean` vs `bool`, numeric types)
    let exp_cat = classify_type_name(&exp_core);
    let cand_cat = classify_type_name(&cand_core);
    if matches!(
        exp_cat,
        ExpectedTypeCategory::Boolean | ExpectedTypeCategory::Number | ExpectedTypeCategory::String
    ) && exp_cat == cand_cat
    {
        return true;
    }

    // Strip generic parameters for outer-container compatibility (e.g. `Array<User>` vs `readonly User[]`)
    let exp_base = strip_generic_args(&exp_core);
    let cand_base = strip_generic_args(&cand_core);
    if !exp_base.is_empty() && exp_base == cand_base {
        return true;
    }

    // Enum member compatibility: e.g. expected `Status`, candidate detail `Status.Active` or `Status::Active`
    if candidate_kind == Some("enumMember")
        && (cand_core.starts_with(&format!("{exp_base}."))
            || cand_core.starts_with(&format!("{exp_base}::")))
    {
        return true;
    }

    // Union compatibility on candidate side (e.g. `User | undefined` assignable when `User` expected)
    if effective_cand.contains('|') {
        for arm in effective_cand.split('|') {
            let arm_trimmed = arm.trim();
            if matches!(arm_trimmed, "null" | "undefined" | "never") {
                continue;
            }
            if unwrap_type_wrappers(arm_trimmed) == exp_core {
                return true;
            }
        }
    }

    false
}

/// Unwraps common wrapper types (`Promise<T>`, `Option<T>`, `Result<T, E>`, `readonly T[]`,
/// `&T`, `&mut T`, nullable `T | null | undefined`) into the core inner type name.
#[must_use]
pub fn unwrap_type_wrappers(raw: &str) -> String {
    let mut current = raw.trim().to_owned();
    // Strip leading `readonly ` or `&mut ` or `&`
    for _ in 0..4 {
        let trimmed = current.trim();
        let next = if let Some(rest) = trimmed.strip_prefix("readonly ") {
            rest.trim().to_owned()
        } else if let Some(rest) = trimmed.strip_prefix("&mut ") {
            rest.trim().to_owned()
        } else if let Some(rest) = trimmed.strip_prefix('&') {
            rest.trim().to_owned()
        } else if trimmed.starts_with('(') && trimmed.ends_with(')') && trimmed.len() > 2 {
            trimmed[1..trimmed.len() - 1].trim().to_owned()
        } else if let Some(inner) = strip_wrapper_generic(trimmed, "Promise")
            .or_else(|| strip_wrapper_generic(trimmed, "Option"))
            .or_else(|| strip_wrapper_generic(trimmed, "Box"))
            .or_else(|| strip_wrapper_generic(trimmed, "Arc"))
            .or_else(|| strip_wrapper_generic(trimmed, "Rc"))
        {
            inner
        } else if let Some(inner) = strip_first_generic_arg(trimmed, "Result") {
            inner
        } else if trimmed.contains('|') {
            // Strip `| null | undefined` from nullable unions
            let non_null: Vec<&str> = trimmed
                .split('|')
                .map(str::trim)
                .filter(|p| !p.is_empty() && !matches!(*p, "null" | "undefined"))
                .collect();
            if non_null.len() == 1 {
                non_null[0].to_owned()
            } else {
                break;
            }
        } else {
            break;
        };
        if next == current {
            break;
        }
        current = next;
    }
    current.trim().to_owned()
}

pub(super) fn strip_wrapper_generic(text: &str, wrapper: &str) -> Option<String> {
    let rest = text.strip_prefix(wrapper)?.trim_start();
    let inner = rest.strip_prefix('<')?.strip_suffix('>')?.trim();
    if inner.is_empty() {
        None
    } else {
        Some(inner.to_owned())
    }
}

pub(super) fn strip_first_generic_arg(text: &str, wrapper: &str) -> Option<String> {
    let inner = strip_wrapper_generic(text, wrapper)?;
    let mut depth = 0_usize;
    for (idx, ch) in inner.char_indices() {
        match ch {
            '<' | '(' | '[' => depth += 1,
            '>' | ')' | ']' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => {
                let first = inner[..idx].trim();
                return (!first.is_empty()).then(|| first.to_owned());
            }
            _ => {}
        }
    }
    Some(inner)
}

pub(super) fn strip_generic_args(ty: &str) -> &str {
    ty.split('<').next().unwrap_or(ty).trim()
}

pub(super) fn extract_signature_return_type(detail: &str) -> Option<&str> {
    // Rust style: `fn(...) -> RetType` or `pub fn foo(...) -> RetType`
    if let Some(arrow_idx) = detail.rfind("->") {
        let ret = detail[arrow_idx + 2..].trim();
        if !ret.is_empty() {
            return Some(ret);
        }
    }
    // TS arrow style: `(x: number) => RetType`
    if let Some(fat_idx) = detail.rfind("=>") {
        let ret = detail[fat_idx + 2..].trim();
        if !ret.is_empty() {
            return Some(ret);
        }
    }
    // TS method/property detail: `(method) UserService.getUser(id: string): User`
    // or `(property) Config.timeout: number` or `const user: User`
    if let Some(close_paren) = detail.rfind(')') {
        let after = detail[close_paren + 1..].trim();
        if let Some(rest) = after.strip_prefix(':') {
            let ret = rest.trim();
            if !ret.is_empty() {
                return Some(ret);
            }
        }
    }
    if !detail.contains('(')
        && let Some(colon_idx) = detail.rfind(':')
    {
        let ty = detail[colon_idx + 1..].trim();
        if !ty.is_empty() {
            return Some(ty);
        }
    }
    None
}

pub(super) fn extract_clean_type_annotation(raw: &str) -> Option<String> {
    let trimmed = raw
        .trim()
        .trim_start_matches(':')
        .trim_start_matches("->")
        .trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_owned())
    }
}

pub(super) fn node_text<'a>(source: &'a str, node: Node<'_>) -> &'a str {
    let start = node.start_byte().min(source.len());
    let end = node.end_byte().min(source.len());
    source.get(start..end).unwrap_or("")
}

pub(super) fn position_to_byte_offset(text: &str, pos: EditorPosition) -> usize {
    let target_line = pos.line.max(1);
    let target_col = pos.column.max(1);
    let mut cur_line = 1_usize;
    let mut line_start_byte = 0_usize;

    for (idx, b) in text.bytes().enumerate() {
        if cur_line == target_line {
            break;
        }
        if b == b'\n' {
            cur_line += 1;
            line_start_byte = idx + 1;
        }
    }

    let line_slice = &text[line_start_byte..];
    let line_end = line_slice.find('\n').unwrap_or(line_slice.len());
    let line_str = &line_slice[..line_end];

    for (chars_seen, (byte_i, _)) in line_str.char_indices().enumerate() {
        if chars_seen + 1 >= target_col {
            return line_start_byte + byte_i;
        }
    }
    line_start_byte + line_str.len()
}

pub(super) fn line_prefix_at(text: &str, pos: EditorPosition) -> &str {
    let line_idx = pos.line.saturating_sub(1);
    let Some(line) = text.split('\n').nth(line_idx) else {
        return "";
    };
    let line = line.strip_suffix('\r').unwrap_or(line);
    let col_idx = pos.column.saturating_sub(1);
    let byte_end = line
        .char_indices()
        .nth(col_idx)
        .map(|(i, _)| i)
        .unwrap_or(line.len());
    &line[..byte_end]
}

pub(super) fn count_commas_before(text: &str, start_byte: usize, end_byte: usize) -> usize {
    let slice = text
        .get(start_byte.min(text.len())..end_byte.min(text.len()))
        .unwrap_or("");
    let mut depth = 0_usize;
    let mut commas = 0_usize;
    let mut in_quote: Option<char> = None;
    let mut prev_escape = false;

    for (idx, ch) in slice.char_indices() {
        if idx == 0 && ch == '(' {
            continue;
        }
        if let Some(q) = in_quote {
            if prev_escape {
                prev_escape = false;
            } else if ch == '\\' {
                prev_escape = true;
            } else if ch == q {
                in_quote = None;
            }
            continue;
        }
        match ch {
            '"' | '\'' | '`' => in_quote = Some(ch),
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => commas += 1,
            _ => {}
        }
    }
    commas
}

pub(super) fn find_top_level_assignment_eq(line: &str) -> Option<usize> {
    let bytes = line.as_bytes();
    let mut depth = 0_usize;
    let mut angle_depth = 0_usize;
    let mut i = 0_usize;
    while i < bytes.len() {
        let b = bytes[i];
        match b {
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => depth = depth.saturating_sub(1),
            b'<' => angle_depth += 1,
            b'>' => angle_depth = angle_depth.saturating_sub(1),
            b'=' if depth == 0 && angle_depth == 0 => {
                let prev = if i > 0 { bytes[i - 1] } else { 0 };
                let next = bytes.get(i + 1).copied().unwrap_or(0);
                if !matches!(prev, b'=' | b'!' | b'<' | b'>') && !matches!(next, b'=' | b'>') {
                    return Some(i);
                }
            }
            _ => {}
        }
        i += 1;
    }
    None
}

pub(super) fn find_type_annotation_colon(lhs: &str) -> Option<usize> {
    let bytes = lhs.as_bytes();
    for i in 0..bytes.len() {
        if bytes[i] == b':' {
            let prev = if i > 0 { bytes[i - 1] } else { 0 };
            let next = bytes.get(i + 1).copied().unwrap_or(0);
            if prev != b':' && next != b':' {
                return Some(i);
            }
        }
    }
    None
}

pub(super) fn is_boolean_condition_prefix(trimmed: &str, language: LanguageId) -> bool {
    if trimmed.starts_with("if (")
        || trimmed.starts_with("if(")
        || trimmed.starts_with("else if (")
        || trimmed.starts_with("else if(")
        || trimmed.starts_with("while (")
        || trimmed.starts_with("while(")
    {
        return !trimmed.contains('{');
    }
    if language == LanguageId::Rust
        && (trimmed.starts_with("if ")
            || trimmed.starts_with("else if ")
            || trimmed.starts_with("while "))
    {
        return !trimmed.contains('{');
    }
    false
}

pub(super) fn find_open_call_arg_index(line: &str) -> Option<usize> {
    let mut paren_stack: Vec<usize> = Vec::new();
    let mut in_quote: Option<char> = None;
    let mut prev_escape = false;

    for (idx, ch) in line.char_indices() {
        if let Some(q) = in_quote {
            if prev_escape {
                prev_escape = false;
            } else if ch == '\\' {
                prev_escape = true;
            } else if ch == q {
                in_quote = None;
            }
            continue;
        }
        match ch {
            '"' | '\'' | '`' => in_quote = Some(ch),
            '(' => paren_stack.push(idx),
            ')' => {
                paren_stack.pop();
            }
            _ => {}
        }
    }

    let open_idx = *paren_stack.last()?;
    let before_open = line[..open_idx].trim_end();
    let ident_start = before_open
        .rfind(|c: char| !is_ident_char(c))
        .map(|i| i + 1)
        .unwrap_or(0);
    let callee = &before_open[ident_start..];
    if callee.is_empty()
        || matches!(
            callee,
            "if" | "while" | "for" | "switch" | "catch" | "return" | "function"
        )
    {
        return None;
    }
    Some(count_commas_before(line, open_idx, line.len()))
}

pub(super) fn extract_trailing_property_name(trimmed: &str) -> Option<String> {
    let open_brace = trimmed.rfind('{')?;
    let inside = &trimmed[open_brace + 1..];
    let segment = inside.rsplit(',').next().unwrap_or(inside).trim();
    let colon_idx = segment.find(':')?;
    // Ignore `::`
    if segment.as_bytes().get(colon_idx + 1) == Some(&b':') {
        return None;
    }
    let key = segment[..colon_idx]
        .trim()
        .trim_matches(|c| c == '"' || c == '\'');
    if !key.is_empty() && key.chars().all(is_ident_char) {
        Some(key.to_owned())
    } else {
        None
    }
}

pub(super) fn scan_enclosing_return_type_lines(
    text: &str,
    language: LanguageId,
    caret_line_1based: usize,
) -> Option<String> {
    let lines: Vec<&str> = text.lines().collect();
    let start_idx = caret_line_1based
        .saturating_sub(1)
        .min(lines.len().saturating_sub(1));
    for idx in (0..=start_idx).rev() {
        let line = lines.get(idx)?.trim();
        match language {
            LanguageId::Rust => {
                if line.contains("fn ")
                    && let Some(arrow_idx) = line.rfind("->")
                {
                    let rest = line[arrow_idx + 2..]
                        .trim()
                        .trim_end_matches('{')
                        .trim_end_matches("where")
                        .trim();
                    if !rest.is_empty() {
                        return Some(rest.to_owned());
                    }
                }
            }
            LanguageId::Python => {
                if line.contains("def ")
                    && let Some(arrow_idx) = line.rfind("->")
                {
                    let rest = line[arrow_idx + 2..].trim().trim_end_matches(':').trim();
                    if !rest.is_empty() && rest != "None" {
                        return Some(rest.to_owned());
                    }
                }
            }
            LanguageId::Java => {
                if let Some(paren_idx) = line.find('(')
                    && line.ends_with('{')
                {
                    let tokens: Vec<&str> = line[..paren_idx]
                        .split_whitespace()
                        .filter(|t| {
                            !matches!(
                                *t,
                                "public"
                                    | "private"
                                    | "protected"
                                    | "static"
                                    | "final"
                                    | "abstract"
                                    | "synchronized"
                                    | "default"
                            )
                        })
                        .collect();
                    if tokens.len() >= 2 {
                        let raw_ty = tokens[tokens.len() - 2];
                        if raw_ty != "void"
                            && !matches!(raw_ty, "if" | "for" | "while" | "switch" | "catch")
                        {
                            return Some(raw_ty.to_owned());
                        }
                    }
                }
            }
            LanguageId::TypeScript | LanguageId::JavaScript => {
                if (line.contains("function ") || line.contains("=>") || line.contains("):"))
                    && let Some(close_paren) = line.rfind(')')
                {
                    let after = line[close_paren + 1..].trim();
                    if let Some(rest) = after.strip_prefix(':') {
                        let ty = rest
                            .split('{')
                            .next()
                            .unwrap_or(rest)
                            .split("=>")
                            .next()
                            .unwrap_or(rest)
                            .trim();
                        if !ty.is_empty() {
                            return Some(ty.to_owned());
                        }
                    }
                }
            }
            _ => {}
        }
    }
    None
}

pub(super) fn is_ident_char(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_' || ch == '$'
}
