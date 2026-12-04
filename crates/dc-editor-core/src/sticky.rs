//! Sticky Lines calculation for pinning enclosing AST scopes at the top of the editor viewport.

use crate::ast::{AstNode, AstNodeKind, SyntaxTree};
use serde::{Deserialize, Serialize};

/// A single pinned scope header rendered at the top of the viewport.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StickyLine {
    /// 1-based line number of the scope header in the document.
    pub line_number: usize,
    /// Display text of the header line (trimmed of trailing whitespace).
    pub text: String,
    pub kind: AstNodeKind,
    /// 0-based nesting depth among the returned sticky lines.
    pub depth: usize,
}

/// Computes up to `max_sticky` enclosing scope headers pinned above 1-based `top_visible_line`.
///
/// Only multi-line scope-bearing AST nodes that start strictly above `top_visible_line` and
/// extend to or past `top_visible_line` are returned, ordered outermost-to-innermost.
pub fn compute_sticky_lines(
    tree: &SyntaxTree,
    top_visible_line: usize,
    max_sticky: usize,
) -> Vec<StickyLine> {
    if top_visible_line <= 1 || max_sticky == 0 {
        return Vec::new();
    }

    let mut enclosing: Vec<&AstNode> = Vec::new();
    collect_enclosing_scopes(&tree.root.children, top_visible_line, &mut enclosing);

    // Deduplicate by `start_line` (keep the outermost scope when multiple nodes share a header line)
    // and cap to `max_sticky`.
    let mut sticky = Vec::with_capacity(enclosing.len().min(max_sticky));
    let mut last_line = 0_usize;

    for node in enclosing {
        if node.start_line == last_line {
            continue;
        }
        let text = tree
            .line_text(node.start_line)
            .map(|s| s.trim_end().to_owned())
            .or_else(|| node.name.clone())
            .unwrap_or_default();
        let depth = sticky.len();
        sticky.push(StickyLine {
            line_number: node.start_line,
            text,
            kind: node.kind,
            depth,
        });
        last_line = node.start_line;
        if sticky.len() >= max_sticky {
            break;
        }
    }

    sticky
}

fn collect_enclosing_scopes<'a>(
    nodes: &'a [AstNode],
    top_visible_line: usize,
    out: &mut Vec<&'a AstNode>,
) {
    for node in nodes {
        if top_visible_line < node.start_line || top_visible_line > node.end_line {
            continue;
        }
        if is_sticky_scope_kind(node.kind)
            && node.end_line > node.start_line
            && node.start_line < top_visible_line
        {
            out.push(node);
        }
        collect_enclosing_scopes(&node.children, top_visible_line, out);
    }
}

fn is_sticky_scope_kind(kind: AstNodeKind) -> bool {
    matches!(
        kind,
        AstNodeKind::Module
            | AstNodeKind::Class
            | AstNodeKind::Interface
            | AstNodeKind::Struct
            | AstNodeKind::Enum
            | AstNodeKind::Trait
            | AstNodeKind::Impl
            | AstNodeKind::Function
            | AstNodeKind::Method
            | AstNodeKind::Heading
            | AstNodeKind::AtRule
            | AstNodeKind::RuleSet
            | AstNodeKind::Tag
            | AstNodeKind::JsonPair
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ast::parse_syntax_tree;
    use crate::highlight::LanguageId;

    #[test]
    fn computes_nested_class_and_method_sticky_scopes() {
        let src = r#"export class WorkspaceService {
  private readonly items: string[] = [];

  loadProject(path: string): string[] {
    const normalized = path.trim();
    const list = [normalized];
    return list;
  }
}"#;
        let tree = parse_syntax_tree(src, LanguageId::TypeScript);

        // At line 1 nothing is scrolled past yet.
        assert!(compute_sticky_lines(&tree, 1, 5).is_empty());

        // Inside `loadProject` body (line 6): class (line 1) -> method (line 4).
        let sticky = compute_sticky_lines(&tree, 6, 5);
        assert_eq!(sticky.len(), 2);
        assert_eq!(sticky[0].line_number, 1);
        assert_eq!(sticky[0].kind, AstNodeKind::Class);
        assert_eq!(sticky[0].depth, 0);
        assert!(sticky[0].text.contains("class WorkspaceService"));

        assert_eq!(sticky[1].line_number, 4);
        assert_eq!(sticky[1].kind, AstNodeKind::Method);
        assert_eq!(sticky[1].depth, 1);
        assert!(sticky[1].text.contains("loadProject"));

        // Capped by max_sticky = 1
        let capped = compute_sticky_lines(&tree, 6, 1);
        assert_eq!(capped.len(), 1);
        assert_eq!(capped[0].line_number, 1);
    }

    #[test]
    fn computes_nested_rust_impl_and_fn_sticky_scopes() {
        let src = r#"impl EditorEngine {
    pub fn render(&self) {
        let a = 1;
        let b = a + 2;
        println!("{b}");
    }
}"#;
        let tree = parse_syntax_tree(src, LanguageId::Rust);
        let sticky = compute_sticky_lines(&tree, 5, 5);
        assert_eq!(sticky.len(), 2);
        assert_eq!(sticky[0].kind, AstNodeKind::Impl);
        assert_eq!(sticky[0].line_number, 1);
        assert_eq!(sticky[1].kind, AstNodeKind::Method);
        assert_eq!(sticky[1].line_number, 2);
    }

    #[test]
    fn computes_nested_markdown_h1_h2_sticky_scopes() {
        let src = r#"# Dev Commander Guide

Overview paragraph.

## Super-Editor

Details about sticky lines.
More lines here.

### Keyboard Shortcuts

Cmd+K Cmd+0 folds all."#;
        let tree = parse_syntax_tree(src, LanguageId::Markdown);

        let inside_h2 = compute_sticky_lines(&tree, 8, 5);
        assert_eq!(inside_h2.len(), 2);
        assert_eq!(inside_h2[0].line_number, 1);
        assert_eq!(inside_h2[0].text, "# Dev Commander Guide");
        assert_eq!(inside_h2[0].depth, 0);
        assert_eq!(inside_h2[1].line_number, 5);
        assert_eq!(inside_h2[1].text, "## Super-Editor");
        assert_eq!(inside_h2[1].depth, 1);

        let inside_h3 = compute_sticky_lines(&tree, 12, 5);
        assert_eq!(inside_h3.len(), 3);
        assert_eq!(inside_h3[2].line_number, 10);
        assert_eq!(inside_h3[2].text, "### Keyboard Shortcuts");
        assert_eq!(inside_h3[2].depth, 2);
    }
}
