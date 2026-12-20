pub(super) fn expand_js_ts_postfix(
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

pub(super) fn expand_java_postfix(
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

pub(super) fn expand_rust_postfix(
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

pub(super) fn expand_python_postfix(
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

pub(super) fn negate_expr(expr: &str) -> String {
    if let Some(stripped) = expr.strip_prefix('!') {
        stripped.to_owned()
    } else {
        format!("!{expr}")
    }
}

pub(super) fn extract_postfix_expr(before_dot: &str) -> Option<(usize, &str)> {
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

pub(super) fn is_escaped_in_indexed(indexed: &[(usize, char)], pos: usize) -> bool {
    let mut backslashes = 0_usize;
    let mut k = pos;
    while k > 0 && indexed[k - 1].1 == '\\' {
        backslashes += 1;
        k -= 1;
    }
    backslashes % 2 == 1
}
