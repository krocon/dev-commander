//! Stateful Unicode-scalar-accurate Angular HTML template and template-expression tokenizer.

use crate::highlight::{HighlightSpan, TokenKind};

/// Cross-line lexer state for Angular HTML templates.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AngularTemplateState {
    #[default]
    Text,
    HtmlComment,
    OpenTag {
        pending_expr_attr: bool,
        pending_structural: bool,
    },
    AttrQuotedString {
        quote: char,
    },
    AttrBoundExpr {
        quote: char,
        structural: bool,
    },
    Interpolation,
    ControlFlowHeader {
        paren_depth: u16,
    },
    LetStatement,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ControlFlowKind {
    WithHeader,
    Else,
    Bare,
    Let,
}

/// Tokenizes a single Angular template line slice starting in `state`, offsetting all returned
/// span columns by `col_offset`.
#[must_use]
pub fn tokenize_angular_template_line(
    line: &str,
    mut state: AngularTemplateState,
    col_offset: usize,
) -> (Vec<HighlightSpan>, AngularTemplateState) {
    let chars: Vec<char> = line.chars().collect();
    let len = chars.len();
    let mut spans = Vec::new();
    let mut i = 0_usize;

    while i < len {
        match state {
            AngularTemplateState::HtmlComment => {
                let start = i;
                while i < len {
                    if i + 2 < len && chars[i] == '-' && chars[i + 1] == '-' && chars[i + 2] == '>'
                    {
                        i += 3;
                        state = AngularTemplateState::Text;
                        break;
                    }
                    i += 1;
                }
                push_span(
                    &mut spans,
                    start + col_offset,
                    i + col_offset,
                    TokenKind::Comment,
                );
            }
            AngularTemplateState::Interpolation => {
                let expr_start = i;
                let closed = scan_until_double_brace_close(&chars, &mut i);
                let expr_end = if closed { i.saturating_sub(2) } else { i };
                if expr_end > expr_start {
                    tokenize_angular_expr(
                        &chars, expr_start, expr_end, col_offset, false, false, &mut spans,
                    );
                }
                if closed {
                    push_span(
                        &mut spans,
                        expr_end + col_offset,
                        i + col_offset,
                        TokenKind::Operator,
                    );
                    state = AngularTemplateState::Text;
                }
            }
            AngularTemplateState::ControlFlowHeader { mut paren_depth } => {
                let expr_start = i;
                let mut closed = false;
                while i < len {
                    let ch = chars[i];
                    if ch == '\'' || ch == '"' {
                        skip_quoted_expr_string(&chars, &mut i, ch);
                        continue;
                    }
                    if ch == '(' {
                        paren_depth = paren_depth.saturating_add(1);
                    } else if ch == ')' {
                        paren_depth = paren_depth.saturating_sub(1);
                        if paren_depth == 0 {
                            if i > expr_start {
                                tokenize_angular_expr(
                                    &chars, expr_start, i, col_offset, true, false, &mut spans,
                                );
                            }
                            push_span(
                                &mut spans,
                                i + col_offset,
                                i + 1 + col_offset,
                                TokenKind::Operator,
                            );
                            i += 1;
                            state = AngularTemplateState::Text;
                            closed = true;
                            break;
                        }
                    }
                    i += 1;
                }
                if !closed {
                    if i > expr_start {
                        tokenize_angular_expr(
                            &chars, expr_start, i, col_offset, true, false, &mut spans,
                        );
                    }
                    state = AngularTemplateState::ControlFlowHeader { paren_depth };
                }
            }
            AngularTemplateState::LetStatement => {
                let expr_start = i;
                let mut closed = false;
                while i < len {
                    let ch = chars[i];
                    if ch == '\'' || ch == '"' {
                        skip_quoted_expr_string(&chars, &mut i, ch);
                        continue;
                    }
                    if ch == ';' {
                        if i > expr_start {
                            tokenize_angular_expr(
                                &chars, expr_start, i, col_offset, true, false, &mut spans,
                            );
                        }
                        push_span(
                            &mut spans,
                            i + col_offset,
                            i + 1 + col_offset,
                            TokenKind::Operator,
                        );
                        i += 1;
                        state = AngularTemplateState::Text;
                        closed = true;
                        break;
                    }
                    i += 1;
                }
                if !closed && i > expr_start {
                    tokenize_angular_expr(
                        &chars, expr_start, i, col_offset, true, false, &mut spans,
                    );
                }
            }
            AngularTemplateState::AttrQuotedString { quote } => {
                if tokenize_attr_string_segment(&chars, &mut i, quote, col_offset, &mut spans) {
                    state = AngularTemplateState::OpenTag {
                        pending_expr_attr: false,
                        pending_structural: false,
                    };
                }
            }
            AngularTemplateState::AttrBoundExpr { quote, structural } => {
                let expr_start = i;
                let mut closed = false;
                while i < len {
                    let ch = chars[i];
                    if ch == '\\' && i + 1 < len {
                        i += 2;
                        continue;
                    }
                    if ch == quote {
                        if i > expr_start {
                            tokenize_angular_expr(
                                &chars, expr_start, i, col_offset, false, structural, &mut spans,
                            );
                        }
                        push_span(
                            &mut spans,
                            i + col_offset,
                            i + 1 + col_offset,
                            TokenKind::Operator,
                        );
                        i += 1;
                        state = AngularTemplateState::OpenTag {
                            pending_expr_attr: false,
                            pending_structural: false,
                        };
                        closed = true;
                        break;
                    }
                    if (ch == '\'' || ch == '"') && ch != quote {
                        skip_quoted_expr_string(&chars, &mut i, ch);
                        continue;
                    }
                    i += 1;
                }
                if !closed && i > expr_start {
                    tokenize_angular_expr(
                        &chars, expr_start, i, col_offset, false, structural, &mut spans,
                    );
                }
            }
            AngularTemplateState::OpenTag {
                mut pending_expr_attr,
                mut pending_structural,
            } => {
                while i < len {
                    let ch = chars[i];
                    if ch.is_whitespace() {
                        i += 1;
                        continue;
                    }
                    if ch == '>' {
                        push_span(
                            &mut spans,
                            i + col_offset,
                            i + 1 + col_offset,
                            TokenKind::Keyword,
                        );
                        i += 1;
                        state = AngularTemplateState::Text;
                        break;
                    }
                    if (ch == '/' || ch == '?') && i + 1 < len && chars[i + 1] == '>' {
                        push_span(
                            &mut spans,
                            i + col_offset,
                            i + 2 + col_offset,
                            TokenKind::Keyword,
                        );
                        i += 2;
                        state = AngularTemplateState::Text;
                        break;
                    }
                    if ch == '=' {
                        push_span(
                            &mut spans,
                            i + col_offset,
                            i + 1 + col_offset,
                            TokenKind::Operator,
                        );
                        i += 1;
                        continue;
                    }
                    if ch == '"' || ch == '\'' {
                        let quote = ch;
                        if pending_expr_attr {
                            push_span(
                                &mut spans,
                                i + col_offset,
                                i + 1 + col_offset,
                                TokenKind::Operator,
                            );
                            i += 1;
                            state = AngularTemplateState::AttrBoundExpr {
                                quote,
                                structural: pending_structural,
                            };
                        } else {
                            push_span(
                                &mut spans,
                                i + col_offset,
                                i + 1 + col_offset,
                                TokenKind::String,
                            );
                            i += 1;
                            state = AngularTemplateState::AttrQuotedString { quote };
                        }
                        break;
                    }

                    let attr_start = i;
                    while i < len
                        && !chars[i].is_whitespace()
                        && !matches!(chars[i], '=' | '>' | '/' | '?' | '"' | '\'')
                    {
                        i += 1;
                    }
                    if i == attr_start {
                        i += 1;
                        continue;
                    }
                    let (is_expr, is_struct) =
                        emit_angular_attr_name(&chars, attr_start, i, col_offset, &mut spans);
                    pending_expr_attr = is_expr;
                    pending_structural = is_struct;
                    state = AngularTemplateState::OpenTag {
                        pending_expr_attr,
                        pending_structural,
                    };
                }
            }
            AngularTemplateState::Text => {
                state = tokenize_text_step(&chars, &mut i, col_offset, &mut spans);
            }
        }
    }

    (spans, state)
}

fn tokenize_text_step(
    chars: &[char],
    i: &mut usize,
    col_offset: usize,
    spans: &mut Vec<HighlightSpan>,
) -> AngularTemplateState {
    let len = chars.len();
    let ch = chars[*i];

    // HTML comment `<!--`
    if *i + 3 < len
        && ch == '<'
        && chars[*i + 1] == '!'
        && chars[*i + 2] == '-'
        && chars[*i + 3] == '-'
    {
        let start = *i;
        *i += 4;
        let mut next_state = AngularTemplateState::HtmlComment;
        while *i < len {
            if *i + 2 < len && chars[*i] == '-' && chars[*i + 1] == '-' && chars[*i + 2] == '>' {
                *i += 3;
                next_state = AngularTemplateState::Text;
                break;
            }
            *i += 1;
        }
        push_span(
            spans,
            start + col_offset,
            *i + col_offset,
            TokenKind::Comment,
        );
        return next_state;
    }

    // Angular interpolation `{{ ... }}`
    if ch == '{' && *i + 1 < len && chars[*i + 1] == '{' {
        push_span(
            spans,
            *i + col_offset,
            *i + 2 + col_offset,
            TokenKind::Operator,
        );
        *i += 2;
        return AngularTemplateState::Interpolation;
    }

    // Angular control flow `@if`, `@else`, `@for`, `@empty`, `@switch`, `@case`,
    // `@default`, `@defer`, `@placeholder`, `@loading`, `@error`, `@let`
    if ch == '@'
        && (*i == 0 || !is_ident_continue(chars[*i - 1]))
        && let Some((kw_end, kind)) = match_angular_control_flow(chars, *i)
    {
        push_span(
            spans,
            *i + col_offset,
            kw_end + col_offset,
            TokenKind::Keyword,
        );
        *i = kw_end;
        return advance_after_control_flow(chars, i, kind, col_offset, spans);
    }

    // Control-flow block braces `{` / `}`
    if ch == '{' || ch == '}' {
        push_span(
            spans,
            *i + col_offset,
            *i + 1 + col_offset,
            TokenKind::Operator,
        );
        *i += 1;
        return AngularTemplateState::Text;
    }

    // HTML tag `<tag`, `</tag`, `<!doctype`
    if ch == '<' {
        let open_start = *i;
        let mut p = *i + 1;
        let is_closing = p < len && chars[p] == '/';
        let is_decl = p < len && (chars[p] == '!' || chars[p] == '?');
        if is_closing || is_decl {
            p += 1;
        }
        let name_start = p;
        if p < len && (chars[p].is_ascii_alphabetic() || chars[p] == '_') {
            while p < len
                && (chars[p].is_ascii_alphanumeric() || matches!(chars[p], '-' | ':' | '_'))
            {
                p += 1;
            }
        }
        if p > name_start {
            push_span(
                spans,
                open_start + col_offset,
                p + col_offset,
                TokenKind::Keyword,
            );
            *i = p;
            return AngularTemplateState::OpenTag {
                pending_expr_attr: false,
                pending_structural: false,
            };
        }
    }

    // HTML entities `&lt;`, `&gt;`, `&amp;`, `&#123;`, `&#x1F;`
    if ch == '&' {
        let mut p = *i + 1;
        if p < len && chars[p] == '#' {
            p += 1;
            if p < len && (chars[p] == 'x' || chars[p] == 'X') {
                p += 1;
                while p < len && chars[p].is_ascii_hexdigit() {
                    p += 1;
                }
            } else {
                while p < len && chars[p].is_ascii_digit() {
                    p += 1;
                }
            }
        } else {
            while p < len && chars[p].is_ascii_alphanumeric() {
                p += 1;
            }
        }
        if p > *i + 1 && p < len && chars[p] == ';' {
            push_span(spans, *i + col_offset, p + 1 + col_offset, TokenKind::Type);
            *i = p + 1;
            return AngularTemplateState::Text;
        }
    }

    *i += 1;
    AngularTemplateState::Text
}

fn advance_after_control_flow(
    chars: &[char],
    i: &mut usize,
    kind: ControlFlowKind,
    col_offset: usize,
    spans: &mut Vec<HighlightSpan>,
) -> AngularTemplateState {
    let len = chars.len();
    match kind {
        ControlFlowKind::Bare => AngularTemplateState::Text,
        ControlFlowKind::Let => AngularTemplateState::LetStatement,
        ControlFlowKind::Else => {
            let mut look = *i;
            while look < len && chars[look] == ' ' {
                look += 1;
            }
            if look + 2 <= len
                && chars[look] == 'i'
                && chars[look + 1] == 'f'
                && (look + 2 == len || !is_ident_continue(chars[look + 2]))
            {
                push_span(
                    spans,
                    look + col_offset,
                    look + 2 + col_offset,
                    TokenKind::Keyword,
                );
                *i = look + 2;
                return try_enter_header_parens(chars, i, col_offset, spans);
            }
            AngularTemplateState::Text
        }
        ControlFlowKind::WithHeader => try_enter_header_parens(chars, i, col_offset, spans),
    }
}

fn try_enter_header_parens(
    chars: &[char],
    i: &mut usize,
    col_offset: usize,
    spans: &mut Vec<HighlightSpan>,
) -> AngularTemplateState {
    let mut p = *i;
    while p < chars.len() && chars[p] == ' ' {
        p += 1;
    }
    if p < chars.len() && chars[p] == '(' {
        push_span(
            spans,
            p + col_offset,
            p + 1 + col_offset,
            TokenKind::Operator,
        );
        *i = p + 1;
        return AngularTemplateState::ControlFlowHeader { paren_depth: 1 };
    }
    AngularTemplateState::Text
}

fn match_angular_control_flow(chars: &[char], at_idx: usize) -> Option<(usize, ControlFlowKind)> {
    let mut end = at_idx + 1;
    while end < chars.len() && chars[end].is_ascii_alphabetic() {
        end += 1;
    }
    if end == at_idx + 1 || (end < chars.len() && is_ident_continue(chars[end])) {
        return None;
    }
    let word: String = chars[at_idx + 1..end].iter().collect();
    let kind = match word.as_str() {
        "if" | "for" | "switch" | "case" | "defer" | "placeholder" | "loading" => {
            ControlFlowKind::WithHeader
        }
        "else" => ControlFlowKind::Else,
        "empty" | "default" | "error" => ControlFlowKind::Bare,
        "let" => ControlFlowKind::Let,
        _ => return None,
    };
    Some((end, kind))
}

fn emit_angular_attr_name(
    chars: &[char],
    start: usize,
    end: usize,
    col_offset: usize,
    spans: &mut Vec<HighlightSpan>,
) -> (bool, bool) {
    let len = end - start;
    if len >= 4
        && chars[start] == '['
        && chars[start + 1] == '('
        && chars[end - 2] == ')'
        && chars[end - 1] == ']'
    {
        push_span(
            spans,
            start + col_offset,
            start + 2 + col_offset,
            TokenKind::Operator,
        );
        push_span(
            spans,
            start + 2 + col_offset,
            end - 2 + col_offset,
            TokenKind::Property,
        );
        push_span(
            spans,
            end - 2 + col_offset,
            end + col_offset,
            TokenKind::Operator,
        );
        return (true, false);
    }
    if len >= 2
        && ((chars[start] == '[' && chars[end - 1] == ']')
            || (chars[start] == '(' && chars[end - 1] == ')'))
    {
        push_span(
            spans,
            start + col_offset,
            start + 1 + col_offset,
            TokenKind::Operator,
        );
        if end - 1 > start + 1 {
            push_span(
                spans,
                start + 1 + col_offset,
                end - 1 + col_offset,
                TokenKind::Property,
            );
        }
        push_span(
            spans,
            end - 1 + col_offset,
            end + col_offset,
            TokenKind::Operator,
        );
        return (true, false);
    }
    if len >= 2 && chars[start] == '*' {
        push_span(
            spans,
            start + col_offset,
            start + 1 + col_offset,
            TokenKind::Operator,
        );
        push_span(
            spans,
            start + 1 + col_offset,
            end + col_offset,
            TokenKind::Property,
        );
        return (true, true);
    }
    if len >= 2 && chars[start] == '#' {
        push_span(
            spans,
            start + col_offset,
            start + 1 + col_offset,
            TokenKind::Operator,
        );
        push_span(
            spans,
            start + 1 + col_offset,
            end + col_offset,
            TokenKind::Property,
        );
        return (false, false);
    }
    if len >= 2 && chars[start] == '@' {
        push_span(
            spans,
            start + col_offset,
            end + col_offset,
            TokenKind::Property,
        );
        return (true, false);
    }

    let name: String = chars[start..end].iter().collect();
    if name.starts_with("bind-") || name.starts_with("on-") || name.starts_with("bindon-") {
        push_span(
            spans,
            start + col_offset,
            end + col_offset,
            TokenKind::Property,
        );
        return (true, false);
    }
    if name.eq_ignore_ascii_case("html") && start > 0 {
        let before: String = chars[..start].iter().collect();
        if before.to_ascii_lowercase().contains("<!doctype") {
            push_span(
                spans,
                start + col_offset,
                end + col_offset,
                TokenKind::Keyword,
            );
            return (false, false);
        }
    }

    // Standard HTML attributes (`id`, `class`, `aria-label`, `href`, `target`, `routerLink`).
    push_span(
        spans,
        start + col_offset,
        end + col_offset,
        TokenKind::Number,
    );
    (false, false)
}

fn tokenize_attr_string_segment(
    chars: &[char],
    i: &mut usize,
    quote: char,
    col_offset: usize,
    spans: &mut Vec<HighlightSpan>,
) -> bool {
    let len = chars.len();
    let mut seg_start = *i;

    while *i < len {
        let ch = chars[*i];
        if ch == quote {
            *i += 1;
            push_span(
                spans,
                seg_start + col_offset,
                *i + col_offset,
                TokenKind::String,
            );
            return true;
        }
        if ch == '{' && *i + 1 < len && chars[*i + 1] == '{' {
            if *i > seg_start {
                push_span(
                    spans,
                    seg_start + col_offset,
                    *i + col_offset,
                    TokenKind::String,
                );
            }
            push_span(
                spans,
                *i + col_offset,
                *i + 2 + col_offset,
                TokenKind::Operator,
            );
            *i += 2;
            let expr_start = *i;
            let closed = scan_until_double_brace_close(chars, i);
            let expr_end = if closed { (*i).saturating_sub(2) } else { *i };
            if expr_end > expr_start {
                tokenize_angular_expr(chars, expr_start, expr_end, col_offset, false, false, spans);
            }
            if closed {
                push_span(
                    spans,
                    expr_end + col_offset,
                    *i + col_offset,
                    TokenKind::Operator,
                );
            }
            seg_start = *i;
            continue;
        }
        *i += 1;
    }

    if *i > seg_start {
        push_span(
            spans,
            seg_start + col_offset,
            *i + col_offset,
            TokenKind::String,
        );
    }
    false
}

fn scan_until_double_brace_close(chars: &[char], i: &mut usize) -> bool {
    let len = chars.len();
    while *i < len {
        let ch = chars[*i];
        if ch == '\'' || ch == '"' {
            skip_quoted_expr_string(chars, i, ch);
            continue;
        }
        if ch == '}' && *i + 1 < len && chars[*i + 1] == '}' {
            *i += 2;
            return true;
        }
        *i += 1;
    }
    false
}

fn skip_quoted_expr_string(chars: &[char], i: &mut usize, quote: char) {
    let len = chars.len();
    *i += 1;
    while *i < len {
        if chars[*i] == '\\' && *i + 1 < len {
            *i += 2;
            continue;
        }
        if chars[*i] == quote {
            *i += 1;
            break;
        }
        *i += 1;
    }
}

fn tokenize_angular_expr(
    chars: &[char],
    start: usize,
    end: usize,
    col_offset: usize,
    is_control_flow_header: bool,
    is_structural: bool,
    spans: &mut Vec<HighlightSpan>,
) {
    let mut i = start;
    let mut after_single_pipe = false;

    while i < end {
        let ch = chars[i];
        if ch.is_whitespace() {
            i += 1;
            continue;
        }

        if ch == '\'' || ch == '"' || ch == '`' {
            after_single_pipe = false;
            let quote = ch;
            let s = i;
            i += 1;
            while i < end {
                if chars[i] == '\\' && i + 1 < end {
                    i += 2;
                    continue;
                }
                if chars[i] == quote {
                    i += 1;
                    break;
                }
                i += 1;
            }
            push_span(spans, s + col_offset, i + col_offset, TokenKind::String);
            continue;
        }

        if ch.is_ascii_digit() {
            after_single_pipe = false;
            let s = i;
            i += 1;
            while i < end
                && (chars[i].is_ascii_alphanumeric() || chars[i] == '_' || chars[i] == '.')
            {
                i += 1;
            }
            push_span(spans, s + col_offset, i + col_offset, TokenKind::Number);
            continue;
        }

        if is_ident_start(ch) {
            let s = i;
            let prev_non_ws = prev_non_ws_char(chars, start, s);
            let prev_is_dot = prev_non_ws == Some('.');
            i += 1;
            while i < end && is_ident_continue(chars[i]) {
                i += 1;
            }
            let word: String = chars[s..i].iter().collect();
            let mut look = i;
            while look < end && chars[look] == ' ' {
                look += 1;
            }
            let followed_by_paren = look < end && chars[look] == '(';
            let followed_by_colon =
                look < end && chars[look] == ':' && matches!(prev_non_ws, Some('{') | Some(','));

            let kind = if after_single_pipe {
                after_single_pipe = false;
                TokenKind::Function
            } else if prev_is_dot {
                if followed_by_paren {
                    TokenKind::Function
                } else {
                    TokenKind::Property
                }
            } else if is_angular_expr_keyword(&word, is_control_flow_header, is_structural) {
                TokenKind::Keyword
            } else if word.starts_with('$') {
                if followed_by_paren {
                    TokenKind::Function
                } else {
                    TokenKind::Property
                }
            } else if followed_by_paren {
                TokenKind::Function
            } else if followed_by_colon {
                TokenKind::Property
            } else if word.chars().next().is_some_and(|c| c.is_ascii_uppercase()) {
                TokenKind::Type
            } else {
                TokenKind::Plain
            };
            push_span(spans, s + col_offset, i + col_offset, kind);
            continue;
        }

        if ch == '|' {
            if i + 1 < end && chars[i + 1] == '|' {
                after_single_pipe = false;
                push_span(
                    spans,
                    i + col_offset,
                    i + 2 + col_offset,
                    TokenKind::Operator,
                );
                i += 2;
            } else {
                after_single_pipe = true;
                push_span(
                    spans,
                    i + col_offset,
                    i + 1 + col_offset,
                    TokenKind::Operator,
                );
                i += 1;
            }
            continue;
        }

        after_single_pipe = false;
        if matches!(
            ch,
            '+' | '-' | '*' | '/' | '%' | '=' | '!' | '<' | '>' | '&' | '^' | '~' | '?' | ':'
        ) {
            push_span(
                spans,
                i + col_offset,
                i + 1 + col_offset,
                TokenKind::Operator,
            );
        }
        i += 1;
    }
}

fn prev_non_ws_char(chars: &[char], min_idx: usize, idx: usize) -> Option<char> {
    let mut k = idx;
    while k > min_idx {
        k -= 1;
        if !chars[k].is_whitespace() {
            return Some(chars[k]);
        }
    }
    None
}

fn is_angular_expr_keyword(word: &str, is_control_flow_header: bool, is_structural: bool) -> bool {
    if matches!(
        word,
        "true"
            | "false"
            | "null"
            | "undefined"
            | "typeof"
            | "instanceof"
            | "in"
            | "new"
            | "void"
            | "this"
            | "as"
    ) {
        return true;
    }
    if is_control_flow_header
        && matches!(
            word,
            "of" | "track"
                | "let"
                | "empty"
                | "when"
                | "on"
                | "prefetch"
                | "hydrate"
                | "after"
                | "minimum"
                | "if"
                | "else"
        )
    {
        return true;
    }
    is_structural && matches!(word, "let" | "of" | "as")
}

fn is_ident_start(ch: char) -> bool {
    ch.is_ascii_alphabetic() || ch == '_' || ch == '$'
}

fn is_ident_continue(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || ch == '_' || ch == '$'
}

pub(super) fn push_span(
    spans: &mut Vec<HighlightSpan>,
    start_col: usize,
    end_col: usize,
    kind: TokenKind,
) {
    if start_col >= end_col || kind == TokenKind::Plain {
        return;
    }
    if let Some(last) = spans.last_mut() {
        if last.end_col > start_col {
            return;
        }
        if last.token_kind == kind && last.end_col == start_col {
            last.end_col = end_col;
            return;
        }
    }
    spans.push(HighlightSpan {
        start_col,
        end_col,
        token_kind: kind,
    });
}
