use super::*;

pub(super) fn tokenize_code(
    language: LanguageId,
    line: &str,
    mut state: LexState,
) -> (Vec<HighlightSpan>, LexState) {
    let chars: Vec<char> = line.chars().collect();
    let len = chars.len();
    let mut spans = Vec::new();
    let mut i = 0;

    while i < len {
        if state == LexState::BlockComment {
            let start = i;
            while i < len {
                if i + 1 < len && chars[i] == '*' && chars[i + 1] == '/' {
                    i += 2;
                    state = LexState::Normal;
                    break;
                }
                i += 1;
            }
            push_span(&mut spans, start, i, TokenKind::Comment);
            continue;
        }

        if state == LexState::TemplateString {
            let start = i;
            while i < len {
                if chars[i] == '\\' && i + 1 < len {
                    i += 2;
                    continue;
                }
                if chars[i] == '`' {
                    i += 1;
                    state = LexState::Normal;
                    break;
                }
                i += 1;
            }
            push_span(&mut spans, start, i, TokenKind::String);
            continue;
        }

        if state == LexState::TextBlock {
            let start = i;
            while i < len {
                if chars[i] == '\\' && i + 1 < len {
                    i += 2;
                    continue;
                }
                if i + 2 < len && chars[i] == '"' && chars[i + 1] == '"' && chars[i + 2] == '"' {
                    i += 3;
                    state = LexState::Normal;
                    break;
                }
                i += 1;
            }
            push_span(&mut spans, start, i, TokenKind::String);
            continue;
        }

        let ch = chars[i];

        if ch.is_whitespace() {
            i += 1;
            continue;
        }

        // Line comment `//`
        if ch == '/' && i + 1 < len && chars[i + 1] == '/' {
            push_span(&mut spans, i, len, TokenKind::Comment);
            break;
        }

        // Block comment `/*`
        if ch == '/' && i + 1 < len && chars[i + 1] == '*' {
            let start = i;
            i += 2;
            state = LexState::BlockComment;
            while i < len {
                if i + 1 < len && chars[i] == '*' && chars[i + 1] == '/' {
                    i += 2;
                    state = LexState::Normal;
                    break;
                }
                i += 1;
            }
            push_span(&mut spans, start, i, TokenKind::Comment);
            continue;
        }

        // Template string in JS/TS
        if ch == '`' && matches!(language, LanguageId::JavaScript | LanguageId::TypeScript) {
            let start = i;
            i += 1;
            state = LexState::TemplateString;
            while i < len {
                if chars[i] == '\\' && i + 1 < len {
                    i += 2;
                    continue;
                }
                if chars[i] == '`' {
                    i += 1;
                    state = LexState::Normal;
                    break;
                }
                i += 1;
            }
            push_span(&mut spans, start, i, TokenKind::String);
            continue;
        }

        // Java 15+ multiline text block `"""..."""`
        if language == LanguageId::Java
            && ch == '"'
            && i + 2 < len
            && chars[i + 1] == '"'
            && chars[i + 2] == '"'
        {
            let start = i;
            i += 3;
            state = LexState::TextBlock;
            while i < len {
                if chars[i] == '\\' && i + 1 < len {
                    i += 2;
                    continue;
                }
                if i + 2 < len && chars[i] == '"' && chars[i + 1] == '"' && chars[i + 2] == '"' {
                    i += 3;
                    state = LexState::Normal;
                    break;
                }
                i += 1;
            }
            push_span(&mut spans, start, i, TokenKind::String);
            continue;
        }

        // Java annotations `@Override`, `@SuppressWarnings`, etc.
        if language == LanguageId::Java && ch == '@' && i + 1 < len && is_ident_start(chars[i + 1])
        {
            let start = i;
            i += 1;
            while i < len && (is_ident_continue(chars[i]) || chars[i] == '.') {
                i += 1;
            }
            push_span(&mut spans, start, i, TokenKind::Type);
            continue;
        }

        // Quoted strings (skip Rust lifetimes like `'a`)
        if ch == '"'
            || (ch == '\'' && (language != LanguageId::Rust || is_rust_char_literal(&chars, i)))
        {
            let quote = ch;
            let start = i;
            i += 1;
            while i < len {
                if chars[i] == '\\' && i + 1 < len {
                    i += 2;
                    continue;
                }
                if chars[i] == quote {
                    i += 1;
                    break;
                }
                i += 1;
            }
            push_span(&mut spans, start, i, TokenKind::String);
            continue;
        }

        // Numbers
        if ch.is_ascii_digit() {
            let start = i;
            i += 1;
            while i < len
                && (chars[i].is_ascii_alphanumeric() || chars[i] == '_' || chars[i] == '.')
            {
                i += 1;
            }
            push_span(&mut spans, start, i, TokenKind::Number);
            continue;
        }

        // Identifiers / keywords / types / functions / properties
        if is_ident_start(ch) {
            let start = i;
            let prev_is_dot = start > 0 && chars[start - 1] == '.';
            i += 1;
            while i < len && is_ident_continue(chars[i]) {
                i += 1;
            }
            let word: String = chars[start..i].iter().collect();
            let mut look = i;
            while look < len && chars[look] == ' ' {
                look += 1;
            }
            let followed_by_paren = look < len && (chars[look] == '(' || chars[look] == '!');

            let kind = if is_code_keyword(language, &word) {
                TokenKind::Keyword
            } else if is_code_builtin_type(language, &word)
                || word.chars().next().is_some_and(|c| c.is_ascii_uppercase())
            {
                TokenKind::Type
            } else if followed_by_paren {
                TokenKind::Function
            } else if prev_is_dot {
                TokenKind::Property
            } else {
                TokenKind::Plain
            };
            push_span(&mut spans, start, i, kind);
            continue;
        }

        // Operators
        if matches!(
            ch,
            '+' | '-' | '*' | '/' | '%' | '=' | '!' | '<' | '>' | '&' | '|' | '^' | '~' | '?' | ':'
        ) {
            push_span(&mut spans, i, i + 1, TokenKind::Operator);
        }
        i += 1;
    }

    (spans, state)
}

pub(super) fn is_rust_char_literal(chars: &[char], idx: usize) -> bool {
    if idx + 2 < chars.len() && chars[idx + 1] != '\\' && chars[idx + 2] == '\'' {
        return true;
    }
    if idx + 3 < chars.len() && chars[idx + 1] == '\\' && chars[idx + 3] == '\'' {
        return true;
    }
    false
}

pub(super) fn is_code_keyword(language: LanguageId, word: &str) -> bool {
    match language {
        LanguageId::Rust => matches!(
            word,
            "as" | "async"
                | "await"
                | "break"
                | "const"
                | "continue"
                | "crate"
                | "dyn"
                | "else"
                | "enum"
                | "extern"
                | "false"
                | "fn"
                | "for"
                | "if"
                | "impl"
                | "in"
                | "let"
                | "loop"
                | "match"
                | "mod"
                | "move"
                | "mut"
                | "pub"
                | "ref"
                | "return"
                | "self"
                | "Self"
                | "static"
                | "struct"
                | "super"
                | "trait"
                | "true"
                | "type"
                | "unsafe"
                | "use"
                | "where"
                | "while"
        ),
        LanguageId::JavaScript | LanguageId::TypeScript => matches!(
            word,
            "abstract"
                | "as"
                | "async"
                | "await"
                | "break"
                | "case"
                | "catch"
                | "class"
                | "const"
                | "continue"
                | "debugger"
                | "declare"
                | "default"
                | "delete"
                | "do"
                | "else"
                | "enum"
                | "export"
                | "extends"
                | "false"
                | "finally"
                | "for"
                | "from"
                | "function"
                | "if"
                | "implements"
                | "import"
                | "in"
                | "instanceof"
                | "interface"
                | "keyof"
                | "let"
                | "namespace"
                | "new"
                | "null"
                | "of"
                | "override"
                | "private"
                | "protected"
                | "public"
                | "readonly"
                | "return"
                | "satisfies"
                | "static"
                | "super"
                | "switch"
                | "this"
                | "throw"
                | "true"
                | "try"
                | "type"
                | "typeof"
                | "undefined"
                | "var"
                | "void"
                | "while"
                | "yield"
        ),
        LanguageId::Java => matches!(
            word,
            "abstract"
                | "assert"
                | "break"
                | "case"
                | "catch"
                | "class"
                | "const"
                | "continue"
                | "default"
                | "do"
                | "else"
                | "enum"
                | "extends"
                | "false"
                | "final"
                | "finally"
                | "for"
                | "goto"
                | "if"
                | "implements"
                | "import"
                | "instanceof"
                | "interface"
                | "native"
                | "new"
                | "null"
                | "package"
                | "permits"
                | "private"
                | "protected"
                | "public"
                | "record"
                | "return"
                | "sealed"
                | "static"
                | "strictfp"
                | "super"
                | "switch"
                | "synchronized"
                | "this"
                | "throw"
                | "throws"
                | "transient"
                | "true"
                | "try"
                | "var"
                | "void"
                | "volatile"
                | "when"
                | "while"
                | "yield"
        ),
        _ => false,
    }
}

pub(super) fn is_code_builtin_type(language: LanguageId, word: &str) -> bool {
    match language {
        LanguageId::Java => matches!(
            word,
            "boolean"
                | "byte"
                | "short"
                | "int"
                | "long"
                | "char"
                | "float"
                | "double"
                | "String"
                | "Object"
                | "Integer"
                | "Long"
                | "Double"
                | "Boolean"
                | "Character"
                | "Byte"
                | "Short"
                | "Float"
                | "Void"
                | "List"
                | "Map"
                | "Set"
                | "Optional"
                | "Stream"
                | "Collection"
                | "Iterable"
                | "Comparable"
                | "Runnable"
                | "Throwable"
                | "Exception"
                | "RuntimeException"
        ),
        LanguageId::Rust => matches!(
            word,
            "bool"
                | "char"
                | "str"
                | "u8"
                | "u16"
                | "u32"
                | "u64"
                | "u128"
                | "usize"
                | "i8"
                | "i16"
                | "i32"
                | "i64"
                | "i128"
                | "isize"
                | "f32"
                | "f64"
                | "String"
                | "Vec"
                | "Option"
                | "Result"
                | "Box"
        ),
        LanguageId::TypeScript | LanguageId::JavaScript => matches!(
            word,
            "string"
                | "number"
                | "boolean"
                | "unknown"
                | "never"
                | "any"
                | "object"
                | "bigint"
                | "symbol"
                | "Promise"
                | "Array"
                | "Record"
                | "Map"
                | "Set"
        ),
        _ => false,
    }
}

pub(super) fn is_python_string_prefix(chars: &[char], idx: usize) -> Option<usize> {
    let len = chars.len();
    let is_prefix_char = |c: char| matches!(c, 'f' | 'F' | 'r' | 'R' | 'b' | 'B' | 'u' | 'U');
    if idx + 1 < len && is_prefix_char(chars[idx]) && matches!(chars[idx + 1], '"' | '\'') {
        return Some(1);
    }
    if idx + 2 < len
        && is_prefix_char(chars[idx])
        && is_prefix_char(chars[idx + 1])
        && matches!(chars[idx + 2], '"' | '\'')
    {
        return Some(2);
    }
    None
}

pub(super) fn is_python_keyword(word: &str) -> bool {
    matches!(
        word,
        "False"
            | "None"
            | "True"
            | "and"
            | "as"
            | "assert"
            | "async"
            | "await"
            | "break"
            | "case"
            | "class"
            | "continue"
            | "def"
            | "del"
            | "elif"
            | "else"
            | "except"
            | "finally"
            | "for"
            | "from"
            | "global"
            | "if"
            | "import"
            | "in"
            | "is"
            | "lambda"
            | "match"
            | "nonlocal"
            | "not"
            | "or"
            | "pass"
            | "raise"
            | "return"
            | "try"
            | "while"
            | "with"
            | "yield"
    )
}

pub(super) fn is_python_builtin_type(word: &str) -> bool {
    matches!(
        word,
        "int"
            | "float"
            | "str"
            | "bool"
            | "bytes"
            | "bytearray"
            | "list"
            | "dict"
            | "set"
            | "frozenset"
            | "tuple"
            | "object"
            | "type"
            | "Any"
            | "Optional"
            | "Union"
            | "Sequence"
            | "Mapping"
            | "Iterable"
            | "Iterator"
            | "Callable"
            | "Literal"
            | "Final"
            | "ClassVar"
            | "Protocol"
            | "Self"
            | "Never"
            | "TypeVar"
            | "Generic"
            | "Exception"
            | "BaseException"
            | "ValueError"
            | "TypeError"
            | "KeyError"
            | "RuntimeError"
    )
}
