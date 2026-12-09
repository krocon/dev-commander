import type { LanguageId } from './editor-backend.models';
import type { EditorCompletionItem } from './editor-intelligence.models';

/**
 * Expands a postfix trigger (e.g. `user.name.log` -> `console.log(user.name)`) on `lineBeforeCaret`.
 */
export function buildPostfixCompletionItems(
  lineBeforeCaret: string,
  language: LanguageId,
): EditorCompletionItem[] {
  const dotIdx = lineBeforeCaret.lastIndexOf('.');
  if (dotIdx <= 0) {
    return [];
  }
  const suffix = lineBeforeCaret.slice(dotIdx);
  if (!/^\.[A-Za-z]*$/.test(suffix)) {
    return [];
  }
  const exprSlice = lineBeforeCaret.slice(0, dotIdx);
  const exprMatch = /([A-Za-z0-9_$.()[\]]+)$/.exec(exprSlice);
  const target = exprMatch?.[1]?.trim();
  if (!target) {
    return [];
  }
  const replaceStartCol = dotIdx - target.length + 1;

  const escapedTarget = target.replace(/\\/g, '\\\\').replace(/"/g, '\\"');
  const negatedTarget = target.startsWith('!') ? target.slice(1) : `!${target}`;

  const templates =
    language === 'python'
      ? [
          {
            label: '.print',
            detail: `print(${target})`,
            doc: 'Wrap expression in print(...)',
            insertText: `print(${target})$0`,
          },
          {
            label: '.if',
            detail: `if ${target}:`,
            doc: 'Wrap expression in if block',
            insertText: `if ${target}:\n    $0`,
          },
          {
            label: '.not',
            detail: target.startsWith('not ') ? target.slice(4) : `not ${target}`,
            doc: 'Negate boolean expression with not',
            insertText: `${target.startsWith('not ') ? target.slice(4) : `not ${target}`}$0`,
          },
          {
            label: '.for',
            detail: `for item in ${target}:`,
            doc: 'Iterate over expression with for..in',
            insertText: `for \${1:item} in ${target}:\n    $0`,
          },
          {
            label: '.fori',
            detail: `for i, item in enumerate(${target}):`,
            doc: 'Iterate with enumerate(...) index loop',
            insertText: `for \${1:i}, \${2:item} in enumerate(${target}):\n    $0`,
          },
          {
            label: '.len',
            detail: `len(${target})`,
            doc: 'Wrap expression in len(...)',
            insertText: `len(${target})$0`,
          },
          {
            label: '.none',
            detail: `if ${target} is None:`,
            doc: 'Check if expression is None',
            insertText: `if ${target} is None:\n    $0`,
          },
          {
            label: '.notnull',
            detail: `if ${target} is not None:`,
            doc: 'Check if expression is not None',
            insertText: `if ${target} is not None:\n    $0`,
          },
          {
            label: '.return',
            detail: `return ${target}`,
            doc: 'Return expression from function',
            insertText: `return ${target}$0`,
          },
          {
            label: '.var',
            detail: `value = ${target}`,
            doc: 'Assign expression to local variable',
            insertText: `\${1:value} = ${target}$0`,
          },
          {
            label: '.await',
            detail: `await ${target}`,
            doc: 'Await coroutine expression',
            insertText: `await ${target}$0`,
          },
          {
            label: '.try',
            detail: `try: ${target} except Exception as err:`,
            doc: 'Wrap expression in try / except',
            insertText: `try:\n    ${target}\nexcept \${1:Exception} as \${2:err}:\n    $0`,
          },
          {
            label: '.with',
            detail: `with ${target} as ctx:`,
            doc: 'Wrap context manager in with statement',
            insertText: `with ${target} as \${1:ctx}:\n    $0`,
          },
          {
            label: '.list',
            detail: `list(${target})`,
            doc: 'Convert iterable to list(...)',
            insertText: `list(${target})$0`,
          },
        ]
      : language === 'java'
        ? [
            {
              label: '.sout',
              detail: `System.out.println(${target});`,
              doc: 'Print expression with System.out.println',
              insertText: `System.out.println(${target});$0`,
            },
            {
              label: '.soutv',
              detail: `System.out.println("${escapedTarget} = " + ${target});`,
              doc: 'Print expression name and value',
              insertText: `System.out.println("${escapedTarget} = " + ${target});$0`,
            },
            {
              label: '.souf',
              detail: `System.out.printf("%s%n", ${target});`,
              doc: 'Format expression with System.out.printf',
              insertText: `System.out.printf("\${1:%s}%n", ${target});$0`,
            },
            {
              label: '.serr',
              detail: `System.err.println(${target});`,
              doc: 'Print expression to stderr',
              insertText: `System.err.println(${target});$0`,
            },
            {
              label: '.var',
              detail: `var value = ${target};`,
              doc: 'Introduce local var variable',
              insertText: `var \${1:value} = ${target};$0`,
            },
            {
              label: '.field',
              detail: `this.field = ${target};`,
              doc: 'Assign expression to instance field',
              insertText: `this.\${1:field} = ${target};$0`,
            },
            {
              label: '.if',
              detail: `if (${target}) { ... }`,
              doc: 'Wrap expression in if block',
              insertText: `if (${target}) {\n    $0\n}`,
            },
            {
              label: '.else',
              detail: `if (${negatedTarget}) { ... }`,
              doc: 'Wrap negated expression in if (!...) block',
              insertText: `if (${negatedTarget}) {\n    $0\n}`,
            },
            {
              label: '.not',
              detail: negatedTarget,
              doc: 'Negate boolean expression',
              insertText: `${negatedTarget}$0`,
            },
            {
              label: '.null',
              detail: `if (${target} == null) { ... }`,
              doc: 'Check if expression is null',
              insertText: `if (${target} == null) {\n    $0\n}`,
            },
            {
              label: '.nn',
              detail: `if (${target} != null) { ... }`,
              doc: 'Check if expression is non-null',
              insertText: `if (${target} != null) {\n    $0\n}`,
            },
            {
              label: '.for',
              detail: `for (var item : ${target}) { ... }`,
              doc: 'Iterate with enhanced for-each loop',
              insertText: `for (\${1:var} \${2:item} : ${target}) {\n    $0\n}`,
            },
            {
              label: '.fori',
              detail: `for (int i = 0; i < ${target}.size(); i++)`,
              doc: 'Iterate with indexed for loop',
              insertText: `for (int \${1:i} = 0; $1 < ${target}.size(); $1++) {\n    $0\n}`,
            },
            {
              label: '.forr',
              detail: `for (int i = ${target}.size() - 1; i >= 0; i--)`,
              doc: 'Iterate in reverse with indexed for loop',
              insertText: `for (int \${1:i} = ${target}.size() - 1; $1 >= 0; $1--) {\n    $0\n}`,
            },
            {
              label: '.return',
              detail: `return ${target};`,
              doc: 'Return expression from method',
              insertText: `return ${target};$0`,
            },
            {
              label: '.try',
              detail: `try { ${target} } catch (Exception e) { ... }`,
              doc: 'Wrap expression in try / catch',
              insertText: `try {\n    ${target}\n} catch (\${1:Exception} \${2:e}) {\n    $0\n}`,
            },
            {
              label: '.opt',
              detail: `Optional.ofNullable(${target})`,
              doc: 'Wrap expression in Optional.ofNullable(...)',
              insertText: `Optional.ofNullable(${target})$0`,
            },
            {
              label: '.cast',
              detail: `((Type) ${target})`,
              doc: 'Cast expression to target type',
              insertText: `((\${1:Type}) ${target})$0`,
            },
            {
              label: '.inst',
              detail: `if (${target} instanceof Type value) { ... }`,
              doc: 'Pattern-match expression with instanceof',
              insertText: `if (${target} instanceof \${1:Type} \${2:value}) {\n    $0\n}`,
            },
            {
              label: '.synchronized',
              detail: `synchronized (${target}) { ... }`,
              doc: 'Wrap expression in synchronized block',
              insertText: `synchronized (${target}) {\n    $0\n}`,
            },
            {
              label: '.switch',
              detail: `switch (${target}) { case ... -> ... }`,
              doc: 'Expand Java 21 switch expression',
              insertText: `switch (${target}) {\n    case \${1:value} -> $0;\n    default -> throw new IllegalStateException("Unexpected value: " + ${target});\n}`,
            },
            {
              label: '.lambda',
              detail: `(item) -> ${target}`,
              doc: 'Wrap expression in lambda',
              insertText: `(\${1:item}) -> ${target}$0`,
            },
          ]
        : language === 'rust'
          ? [
              {
                label: '.dbg',
                detail: `dbg!(${target})`,
                doc: 'Wrap expression in dbg!()',
                insertText: `dbg!(${target})$0`,
              },
              {
                label: '.println',
                detail: `println!("{:?}", ${target});`,
                doc: 'Print debug representation',
                insertText: `println!("{:?}", ${target});$0`,
              },
              {
                label: '.some',
                detail: `Some(${target})`,
                doc: 'Wrap expression in Option::Some',
                insertText: `Some(${target})$0`,
              },
              {
                label: '.ok',
                detail: `Ok(${target})`,
                doc: 'Wrap expression in Result::Ok',
                insertText: `Ok(${target})`,
              },
              {
                label: '.let',
                detail: `let value = ${target};`,
                doc: 'Bind expression to immutable variable',
                insertText: `let \${1:value} = ${target};$0`,
              },
              {
                label: '.letm',
                detail: `let mut value = ${target};`,
                doc: 'Bind expression to mutable variable',
                insertText: `let mut \${1:value} = ${target};$0`,
              },
              {
                label: '.if',
                detail: `if ${target} { ... }`,
                doc: 'Wrap expression in if block',
                insertText: `if ${target} {\n    $0\n}`,
              },
              {
                label: '.match',
                detail: `match ${target} { ... }`,
                doc: 'Expand match block',
                insertText: `match ${target} {\n    \${1:pattern} => $0,\n    _ => todo!(),\n}`,
              },
            ]
          : [
              {
                label: '.log',
                detail: `console.log(${target})`,
                doc: 'Log expression to console',
                insertText: `console.log(${target})`,
              },
              {
                label: '.if',
                detail: `if (${target}) { ... }`,
                doc: 'Wrap expression in if block',
                insertText: `if (${target}) {\n  $0\n}`,
              },
              {
                label: '.for',
                detail: `for (const item of ${target})`,
                doc: 'Iterate over collection',
                insertText: `for (const \${1:item} of ${target}) {\n  $0\n}`,
              },
              {
                label: '.fori',
                detail: `for (let i = 0; i < ${target}.length; i++)`,
                doc: 'Iterate with indexed for loop',
                insertText: `for (let \${1:i} = 0; $1 < ${target}.length; $1++) {\n  $0\n}`,
              },
              {
                label: '.await',
                detail: `await ${target}`,
                doc: 'Await promise expression',
                insertText: `await ${target}$0`,
              },
              {
                label: '.return',
                detail: `return ${target};`,
                doc: 'Return expression',
                insertText: `return ${target};$0`,
              },
              {
                label: '.const',
                detail: `const value = ${target};`,
                doc: 'Extract const variable',
                insertText: `const \${1:value} = ${target};$0`,
              },
              {
                label: '.let',
                detail: `let value = ${target};`,
                doc: 'Extract let variable',
                insertText: `let \${1:value} = ${target};$0`,
              },
              {
                label: '.try',
                detail: `try { ${target} } catch (err) { ... }`,
                doc: 'Wrap expression in try / catch',
                insertText: `try {\n  ${target}\n} catch (\${1:err}) {\n  $0\n}`,
              },
            ];

  return templates
    .filter((tpl) => tpl.label.startsWith(suffix))
    .map((tpl) => ({
      label: tpl.label,
      kind: 'snippet',
      detail: `Postfix: ${tpl.detail}`,
      documentation: tpl.doc,
      insertText: tpl.insertText,
      isSnippet: true,
      replaceStartCol,
    }));
}
