//! Line-ending adaptation for exact-match text edits.
//!
//! Models write `\n`. A file checked out by Git for Windows with its default
//! `core.autocrlf=true` has `\r\n`, so a multi-line search text never matches it literally even
//! though it is the same text. Instead of failing the edit, search and replacement text are
//! converted to the file's own line endings - which also keeps an edit from leaving mixed line
//! endings behind.

use std::borrow::Cow;

/// Returns `old`/`new` as they should be applied to `content`.
///
/// `old` is only converted when it does not occur literally and does occur after conversion.
/// `new` follows the file's style whenever the file has a single one; files that already mix
/// line endings are left to the caller's literal text.
pub(crate) fn adapt_edit_to_file<'a>(
    content: &str,
    old: &'a str,
    new: &'a str,
) -> (Cow<'a, str>, Cow<'a, str>) {
    let Some(convert) = single_line_ending_style(content) else {
        return (Cow::Borrowed(old), Cow::Borrowed(new));
    };
    let old = if content.contains(old) {
        Cow::Borrowed(old)
    } else {
        let converted = convert(old);
        if content.contains(converted.as_str()) {
            Cow::Owned(converted)
        } else {
            Cow::Borrowed(old)
        }
    };
    let converted_new = convert(new);
    let new = if converted_new == new {
        Cow::Borrowed(new)
    } else {
        Cow::Owned(converted_new)
    };
    (old, new)
}

/// The converter for the one line-ending style `content` uses, if it uses exactly one.
fn single_line_ending_style(content: &str) -> Option<fn(&str) -> String> {
    let line_feeds = content.matches('\n').count();
    let crlf_pairs = content.matches("\r\n").count();
    if line_feeds == 0 {
        None
    } else if crlf_pairs == line_feeds {
        Some(to_crlf)
    } else if crlf_pairs == 0 {
        Some(to_lf)
    } else {
        None
    }
}

fn to_lf(text: &str) -> String {
    text.replace("\r\n", "\n")
}

fn to_crlf(text: &str) -> String {
    // Through LF first, so pairs that are already CRLF are not doubled.
    to_lf(text).replace('\n', "\r\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::{AgentApprovalPolicy, AgentSessionEngine};
    use crate::agent_tools::prepare_edit_file;
    use serde_json::json;
    use std::collections::BTreeMap;

    #[test]
    fn lf_search_text_is_converted_for_a_crlf_file() {
        let content = "fn a() {\r\n    1\r\n}\r\n";
        let (old, new) = adapt_edit_to_file(content, "fn a() {\n    1\n}", "fn a() {\n    2\n}");
        assert_eq!(old, "fn a() {\r\n    1\r\n}");
        assert_eq!(new, "fn a() {\r\n    2\r\n}");
    }

    #[test]
    fn crlf_search_text_is_converted_for_an_lf_file() {
        let (old, new) = adapt_edit_to_file("a\nb\n", "a\r\nb", "a\r\nc");
        assert_eq!(old, "a\nb");
        assert_eq!(new, "a\nc");
    }

    #[test]
    fn replacement_follows_the_file_even_when_the_search_text_matches_literally() {
        let (old, new) = adapt_edit_to_file("a\r\nb\r\n", "b", "b\nc");
        assert_eq!(old, "b");
        assert_eq!(new, "b\r\nc");
    }

    #[test]
    fn text_is_left_alone_when_nothing_would_match_or_the_file_mixes_styles() {
        let (old, new) = adapt_edit_to_file("a\r\nb\r\n", "x\ny", "z");
        assert_eq!((old.as_ref(), new.as_ref()), ("x\ny", "z"));

        let mixed = "a\r\nb\nc\n";
        let (old, new) = adapt_edit_to_file(mixed, "b\nc", "b\nd");
        assert_eq!((old.as_ref(), new.as_ref()), ("b\nc", "b\nd"));

        let single_line = "no line break";
        let (old, new) = adapt_edit_to_file(single_line, "line", "row\nbreak");
        assert_eq!((old.as_ref(), new.as_ref()), ("line", "row\nbreak"));
    }

    /// The case from a Windows checkout: the model sends `\n`, the file on disk has `\r\n`.
    #[test]
    fn edit_file_applies_an_lf_edit_to_a_crlf_file_and_keeps_its_line_endings() {
        let ws = tempfile::tempdir().expect("workspace tempdir");
        let history = tempfile::tempdir().expect("history tempdir");
        std::fs::write(
            ws.path().join("math.ts"),
            "export function add() {\r\n  return 1;\r\n}\r\n",
        )
        .expect("write fixture");
        let engine = AgentSessionEngine::new(
            ws.path(),
            history.path(),
            true,
            AgentApprovalPolicy::default(),
        )
        .expect("engine");

        let prepared = prepare_edit_file(
            &engine,
            &BTreeMap::new(),
            &json!({
                "file_path": "math.ts",
                "old_string": "export function add() {\n  return 1;\n}",
                "new_string": "export function add() {\n  return 1;\n}\n\nexport function sub() {\n  return 2;\n}",
            }),
        )
        .expect("an LF search text must match the CRLF file");

        assert_eq!(
            prepared.patch.proposed_content,
            "export function add() {\r\n  return 1;\r\n}\r\n\r\nexport function sub() {\r\n  return 2;\r\n}\r\n"
        );
    }
}
