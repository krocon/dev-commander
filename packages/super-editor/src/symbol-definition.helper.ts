import { EditorPosition, LanguageId } from './editor-backend.models';
import { EditorHoverCard, EditorPeekLocation, EditorPeekMode } from './editor-intelligence.models';
import {
  ParsedImportBinding,
  basenameOf,
  buildSnippet,
  escapeRegExp,
  extractLeadingDocComment,
  extractSymbolContext,
  findBlockEndLine,
  findEnclosingAngularComponent,
  parseClassMembers,
  parseFileImports,
  resolveRelativeModuleCandidates,
} from './symbol-definition-parser.helper';

export { resolveRelativeModuleCandidates };

export type FileTextReader = (path: string) => Promise<string | null>;

export interface ResolvedSymbolTarget extends EditorPeekLocation {
  readonly signature: string;
  readonly documentation?: string;
}

function findTemplateLocalVariable(
  lines: readonly string[],
  templateStartRow0: number,
  cursorLine1: number,
  symbol: string,
): ResolvedSymbolTarget | null {
  const esc = escapeRegExp(symbol);
  const asRe = new RegExp(`@if\\s*\\([^)]*;\\s*as\\s+(${esc})\\b`);
  const forRe = new RegExp(`@for\\s*\\(\\s*(${esc})\\s+of\\b`);
  const letRe = new RegExp(`@let\\s+(${esc})\\s*=`);
  const refRe = new RegExp(`#(${esc})(?![A-Za-z0-9_-])`);

  for (let ln = cursorLine1; ln >= templateStartRow0 + 1; ln -= 1) {
    const text = lines[ln - 1] ?? '';
    for (const re of [asRe, forRe, letRe, refRe]) {
      const m = re.exec(text);
      if (m?.[1]) {
        const col = m.index + m[0].lastIndexOf(m[1]) + 1;
        return {
          filePath: '',
          line: ln,
          column: col,
          symbolName: symbol,
          signature: text.trim(),
          documentation: `Template variable \`${symbol}\` declared on line ${ln}.`,
          snippetLines: buildSnippet(lines, ln),
        };
      }
    }
  }
  return null;
}

function findTopLevelDeclaration(
  lines: readonly string[],
  filePath: string,
  symbol: string,
): ResolvedSymbolTarget | null {
  const esc = escapeRegExp(symbol);
  const declPatterns: readonly RegExp[] = [
    new RegExp(
      `^\\s*(?:export\\s+)?(?:default\\s+)?(?:declare\\s+)?(?:async\\s+)?function\\*?\\s+(${esc})\\b`,
    ),
    new RegExp(
      `^\\s*(?:export\\s+)?(?:default\\s+)?(?:declare\\s+)?(?:abstract\\s+)?(?:class|interface|type|enum)\\s+(${esc})\\b`,
    ),
    new RegExp(`^\\s*(?:export\\s+)?(?:declare\\s+)?(?:const|let|var)\\s+(${esc})\\b`),
    new RegExp(
      `^\\s*(?:pub(?:\\([^)]*\\))?\\s+)?(?:async\\s+)?(?:fn|struct|enum|trait|type|const|static)\\s+(${esc})\\b`,
    ),
    new RegExp(`^\\s*(?:async\\s+)?(?:def|class)\\s+(${esc})\\b`),
  ];

  for (let i = 0; i < lines.length; i += 1) {
    const line = lines[i] ?? '';
    for (const re of declPatterns) {
      const m = re.exec(line);
      if (m?.[1]) {
        const col = m.index + m[0].lastIndexOf(m[1]) + 1;
        return {
          filePath,
          line: i + 1,
          column: col,
          symbolName: symbol,
          signature: line.trim().replace(/\s*\{\s*$/, ''),
          documentation: extractLeadingDocComment(lines, i + 1),
          snippetLines: buildSnippet(lines, i + 1),
        };
      }
    }
  }
  return null;
}

function findDefaultExportDeclaration(
  lines: readonly string[],
  filePath: string,
  symbol: string,
): ResolvedSymbolTarget | null {
  for (let i = 0; i < lines.length; i += 1) {
    const line = lines[i] ?? '';
    const m =
      /^\s*export\s+default\s+(?:abstract\s+)?(?:async\s+)?(?:class|function)?\s*([A-Za-z_$][A-Za-z0-9_$]*)?/.exec(
        line,
      );
    if (m) {
      const ident = m[1];
      if (ident && /^\s*export\s+default\s+[A-Za-z_$][A-Za-z0-9_$]*\s*;?\s*$/.test(line)) {
        const resolved = findTopLevelDeclaration(lines, filePath, ident);
        if (resolved) return resolved;
      }
      const col = ident ? line.indexOf(ident) + 1 : line.indexOf('default') + 1;
      return {
        filePath,
        line: i + 1,
        column: Math.max(1, col),
        symbolName: ident || symbol,
        signature: line.trim().replace(/\s*\{\s*$/, ''),
        documentation: extractLeadingDocComment(lines, i + 1),
        snippetLines: buildSnippet(lines, i + 1),
      };
    }
  }
  return null;
}

async function readModuleFile(
  fromFilePath: string,
  specifier: string,
  readFile: FileTextReader,
): Promise<{ readonly path: string; readonly text: string } | null> {
  const candidates = resolveRelativeModuleCandidates(fromFilePath, specifier);
  for (const candidate of candidates) {
    const content = await readFile(candidate);
    if (content !== null) {
      return { path: candidate, text: content };
    }
  }
  return null;
}

async function resolveExportInModule(
  fromFilePath: string,
  specifier: string,
  exportName: string,
  readFile: FileTextReader,
  depth = 0,
): Promise<ResolvedSymbolTarget | null> {
  if (depth > 3) return null;
  const loaded = await readModuleFile(fromFilePath, specifier, readFile);
  if (!loaded) return null;
  const modLines = loaded.text.split('\n');

  if (exportName === '*') {
    return {
      filePath: loaded.path,
      line: 1,
      column: 1,
      symbolName: basenameOf(loaded.path),
      signature: `module '${specifier}'`,
      snippetLines: buildSnippet(modLines, 1),
    };
  }
  if (exportName === 'default') {
    const defDecl = findDefaultExportDeclaration(modLines, loaded.path, exportName);
    if (defDecl) return defDecl;
  }

  const direct = findTopLevelDeclaration(modLines, loaded.path, exportName);
  if (direct) return direct;

  const reExportNamed = /export\s+(?:type\s+)?\{([^}]+)\}\s+from\s+['"]([^'"]+)['"]/g;
  let nm = reExportNamed.exec(loaded.text);
  while (nm) {
    const list = nm[1] ?? '';
    const nextSpec = nm[2] ?? '';
    for (const item of list.split(',')) {
      const part = item.replace(/^\s*type\s+/, '').trim();
      const asMatch = /^([A-Za-z_$][A-Za-z0-9_$]*)\s+as\s+([A-Za-z_$][A-Za-z0-9_$]*)$/.exec(part);
      const orig = asMatch?.[1] ?? part;
      const exported = asMatch?.[2] ?? part;
      if (exported === exportName) {
        const target = await resolveExportInModule(
          loaded.path,
          nextSpec,
          orig,
          readFile,
          depth + 1,
        );
        if (target) return target;
      }
    }
    nm = reExportNamed.exec(loaded.text);
  }

  const reExportStar = /export\s+\*\s+from\s+['"]([^'"]+)['"]/g;
  let sm = reExportStar.exec(loaded.text);
  while (sm) {
    const nextSpec = sm[1] ?? '';
    const target = await resolveExportInModule(
      loaded.path,
      nextSpec,
      exportName,
      readFile,
      depth + 1,
    );
    if (target) return target;
    sm = reExportStar.exec(loaded.text);
  }

  return null;
}

async function resolveMemberOnType(
  typeName: string,
  memberName: string,
  currentLines: readonly string[],
  currentFilePath: string,
  imports: readonly ParsedImportBinding[],
  readFile?: FileTextReader,
): Promise<ResolvedSymbolTarget | null> {
  const findMemberInClass = (
    lines: readonly string[],
    targetPath: string,
    clsName: string,
  ): ResolvedSymbolTarget | null => {
    const clsRe = new RegExp(`\\b(?:class|interface)\\s+${escapeRegExp(clsName)}\\b`);
    for (let i = 0; i < lines.length; i += 1) {
      if (clsRe.test(lines[i] ?? '')) {
        const endLine = findBlockEndLine(lines, i);
        const members = parseClassMembers(lines, i + 1, endLine);
        const hit = members.find((m) => m.name === memberName);
        if (hit) {
          return {
            filePath: targetPath,
            line: hit.line,
            column: hit.column,
            symbolName: memberName,
            signature: hit.signature,
            documentation: hit.documentation,
            snippetLines: buildSnippet(lines, hit.line),
          };
        }
      }
    }
    return null;
  };

  const localHit = findMemberInClass(currentLines, currentFilePath, typeName);
  if (localHit) return localHit;

  const imp = imports.find((b) => b.localName === typeName);
  if (imp && readFile) {
    const typeTarget = await resolveExportInModule(
      currentFilePath,
      imp.moduleSpecifier,
      imp.importedName,
      readFile,
    );
    if (typeTarget) {
      const loadedText = await readFile(typeTarget.filePath);
      if (loadedText !== null) {
        const extHit = findMemberInClass(
          loadedText.split('\n'),
          typeTarget.filePath,
          typeTarget.symbolName,
        );
        if (extHit) return extHit;
      }
    }
  }
  return null;
}

async function resolveAngularDecoratorTarget(
  kind: 'pipe' | 'component',
  nameOrSelector: string,
  componentImports: readonly string[],
  fileImports: readonly ParsedImportBinding[],
  filePath: string,
  readFile: FileTextReader,
): Promise<ResolvedSymbolTarget | null> {
  const candidateBindings = fileImports.filter(
    (b) => componentImports.length === 0 || componentImports.includes(b.localName),
  );
  const selectorPattern =
    kind === 'pipe'
      ? new RegExp(`@Pipe\\s*\\([\\s\\S]*?\\bname\\s*:\\s*['"]${escapeRegExp(nameOrSelector)}['"]`)
      : new RegExp(
          `@Component\\s*\\([\\s\\S]*?\\bselector\\s*:\\s*['"][^'"]*\\b${escapeRegExp(nameOrSelector)}\\b`,
        );

  for (const imp of candidateBindings) {
    if (!imp.moduleSpecifier.startsWith('.')) continue;
    const loaded = await readModuleFile(filePath, imp.moduleSpecifier, readFile);
    if (!loaded || !selectorPattern.test(loaded.text)) continue;
    const decl = findTopLevelDeclaration(loaded.text.split('\n'), loaded.path, imp.importedName);
    if (decl) return decl;
  }
  return null;
}

function findEnclosingClassBounds(
  lines: readonly string[],
  cursorLine1: number,
): { readonly startLine: number; readonly endLine: number } | null {
  for (let r = cursorLine1 - 1; r >= 0; r -= 1) {
    if (/\bclass\s+[A-Za-z_$][A-Za-z0-9_$]*/.test(lines[r] ?? '')) {
      const endLine = findBlockEndLine(lines, r);
      if (cursorLine1 >= r + 1 && cursorLine1 <= endLine) {
        return { startLine: r + 1, endLine };
      }
    }
  }
  return null;
}

async function resolveIdentifierAcrossImports(
  symbol: string,
  lines: readonly string[],
  filePath: string,
  imports: readonly ParsedImportBinding[],
  readFile?: FileTextReader,
): Promise<ResolvedSymbolTarget | null> {
  const topDecl = findTopLevelDeclaration(lines, filePath, symbol);
  if (topDecl) return topDecl;

  const imp = imports.find((b) => b.localName === symbol);
  if (!imp) return null;
  if (readFile) {
    const resolved = await resolveExportInModule(
      filePath,
      imp.moduleSpecifier,
      imp.importedName,
      readFile,
    );
    if (resolved) return resolved;
  }
  return {
    filePath,
    line: imp.line,
    column: imp.column,
    symbolName: symbol,
    signature: (lines[imp.line - 1] ?? '').trim(),
    documentation: `Imported from '${imp.moduleSpecifier}'.`,
    snippetLines: buildSnippet(lines, imp.line),
  };
}

function findLocalDeclaration(
  lines: readonly string[],
  filePath: string,
  symbol: string,
  cursorLine1: number,
): ResolvedSymbolTarget | null {
  const esc = escapeRegExp(symbol);
  const localRe = new RegExp(`\\b(?:const|let|var)\\s+(${esc})\\b`);
  for (let ln = cursorLine1; ln >= 1; ln -= 1) {
    const line = lines[ln - 1] ?? '';
    const m = localRe.exec(line);
    if (m?.[1]) {
      const col = m.index + m[0].lastIndexOf(m[1]) + 1;
      return {
        filePath,
        line: ln,
        column: col,
        symbolName: symbol,
        signature: line.trim(),
        snippetLines: buildSnippet(lines, ln),
      };
    }
  }
  return null;
}

export function collectWordOccurrences(
  lines: readonly string[],
  filePath: string,
  symbol: string,
): readonly ResolvedSymbolTarget[] {
  const locations: ResolvedSymbolTarget[] = [];
  const wordRe = new RegExp(`\\b${escapeRegExp(symbol)}\\b`);
  for (let i = 0; i < lines.length; i += 1) {
    const line = lines[i] ?? '';
    const m = wordRe.exec(line);
    if (m) {
      locations.push({
        filePath,
        line: i + 1,
        column: m.index + 1,
        symbolName: symbol,
        signature: line.trim(),
        snippetLines: buildSnippet(lines, i + 1),
      });
    }
  }
  return locations;
}

/**
 * Resolves symbol definitions/declarations for Angular inline templates, TypeScript/JavaScript
 * classes, imports, pass-through aliases (`readonly tr = tr;`), member accesses, pipes, and
 * generic languages without requiring an external LSP server.
 */
export async function resolveSymbolDefinitions(
  text: string,
  filePath: string,
  pos: EditorPosition,
  options: {
    readonly mode?: EditorPeekMode;
    readonly readFile?: FileTextReader;
  } = {},
): Promise<readonly ResolvedSymbolTarget[]> {
  const lines = text.split('\n');
  const ctx = extractSymbolContext(lines, pos);
  if (!ctx) return [];

  const mode = options.mode ?? 'definition';
  const readFile = options.readFile;

  if (mode === 'references') {
    return collectWordOccurrences(lines, filePath, ctx.symbol);
  }

  const imports = parseFileImports(lines);
  const angularCtx = findEnclosingAngularComponent(lines, pos);

  if (angularCtx) {
    if (ctx.isTagName && ctx.tagName && readFile) {
      const compTarget = await resolveAngularDecoratorTarget(
        'component',
        ctx.tagName,
        angularCtx.importedIdentifiers,
        imports,
        filePath,
        readFile,
      );
      if (compTarget) return [compTarget];
    }

    if (ctx.isPipeUsage && readFile) {
      const pipeTarget = await resolveAngularDecoratorTarget(
        'pipe',
        ctx.symbol,
        angularCtx.importedIdentifiers,
        imports,
        filePath,
        readFile,
      );
      if (pipeTarget) return [pipeTarget];
    }

    const members = parseClassMembers(lines, angularCtx.classStartLine, angularCtx.classEndLine);

    if (ctx.receiverChain.length > 0) {
      const rootReceiver =
        ctx.receiverChain[0] === 'this' ? ctx.receiverChain[1] : ctx.receiverChain[0];
      if (rootReceiver) {
        const field = members.find((m) => m.name === rootReceiver);
        if (field?.inferredType) {
          const target = await resolveMemberOnType(
            field.inferredType,
            ctx.symbol,
            lines,
            filePath,
            imports,
            readFile,
          );
          if (target) return [target];
        }
      }
      return [];
    }

    const tplVar = findTemplateLocalVariable(
      lines,
      angularCtx.templateRegion.contentStartRow,
      pos.line,
      ctx.symbol,
    );
    if (tplVar) {
      return [{ ...tplVar, filePath }];
    }

    const member = members.find((m) => m.name === ctx.symbol);
    if (member) {
      if (member.aliasTarget) {
        const unwrapped = await resolveIdentifierAcrossImports(
          member.aliasTarget,
          lines,
          filePath,
          imports,
          readFile,
        );
        if (unwrapped && (unwrapped.filePath !== filePath || unwrapped.line !== member.line)) {
          return [unwrapped];
        }
      }
      return [
        {
          filePath,
          line: member.line,
          column: member.column,
          symbolName: member.name,
          signature: member.signature,
          documentation: member.documentation,
          snippetLines: buildSnippet(lines, member.line),
        },
      ];
    }

    const fallbackImported = await resolveIdentifierAcrossImports(
      ctx.symbol,
      lines,
      filePath,
      imports,
      readFile,
    );
    if (fallbackImported) return [fallbackImported];
    return [];
  }

  const importAtCursor = imports.find(
    (b) => b.localName === ctx.symbol && pos.line >= b.stmtStartLine && pos.line <= b.stmtEndLine,
  );
  if (importAtCursor && readFile) {
    const resolved = await resolveExportInModule(
      filePath,
      importAtCursor.moduleSpecifier,
      importAtCursor.importedName,
      readFile,
    );
    if (resolved) return [resolved];
  }

  const enclosingClass = findEnclosingClassBounds(lines, pos.line);
  const classMembers = enclosingClass
    ? parseClassMembers(lines, enclosingClass.startLine, enclosingClass.endLine)
    : [];

  const memberOnLine = classMembers.find((m) => m.line === pos.line);
  if (
    memberOnLine?.aliasTarget &&
    (ctx.symbol === memberOnLine.name || ctx.symbol === memberOnLine.aliasTarget)
  ) {
    const resolvedAlias = await resolveIdentifierAcrossImports(
      memberOnLine.aliasTarget,
      lines,
      filePath,
      imports,
      readFile,
    );
    if (resolvedAlias && (resolvedAlias.filePath !== filePath || resolvedAlias.line !== pos.line)) {
      return [resolvedAlias];
    }
  }

  if (ctx.receiverChain.length > 0) {
    const first = ctx.receiverChain[0];
    if (first === 'this' && ctx.receiverChain.length === 1) {
      const m = classMembers.find((mem) => mem.name === ctx.symbol);
      if (m) {
        return [
          {
            filePath,
            line: m.line,
            column: m.column,
            symbolName: m.name,
            signature: m.signature,
            documentation: m.documentation,
            snippetLines: buildSnippet(lines, m.line),
          },
        ];
      }
    } else if (first) {
      const nsImp = imports.find((b) => b.localName === first && b.importedName === '*');
      if (nsImp && readFile) {
        const resolved = await resolveExportInModule(
          filePath,
          nsImp.moduleSpecifier,
          ctx.symbol,
          readFile,
        );
        if (resolved) return [resolved];
      }
      const fieldName = first === 'this' ? ctx.receiverChain[1] : first;
      const field = fieldName ? classMembers.find((mem) => mem.name === fieldName) : undefined;
      if (field?.inferredType) {
        const target = await resolveMemberOnType(
          field.inferredType,
          ctx.symbol,
          lines,
          filePath,
          imports,
          readFile,
        );
        if (target) return [target];
      }
    }
  }

  const directOrImported = await resolveIdentifierAcrossImports(
    ctx.symbol,
    lines,
    filePath,
    imports,
    readFile,
  );
  if (directOrImported) return [directOrImported];

  const localDecl = findLocalDeclaration(lines, filePath, ctx.symbol, pos.line);
  if (localDecl) return [localDecl];

  const memberMatch = classMembers.find((m) => m.name === ctx.symbol);
  if (memberMatch) {
    return [
      {
        filePath,
        line: memberMatch.line,
        column: memberMatch.column,
        symbolName: memberMatch.name,
        signature: memberMatch.signature,
        documentation: memberMatch.documentation,
        snippetLines: buildSnippet(lines, memberMatch.line),
      },
    ];
  }

  return [];
}

/**
 * Resolves a rich hover card using declaration & cross-file import lookup (including JSDoc).
 */
export async function resolveSymbolHover(
  text: string,
  language: LanguageId,
  filePath: string | undefined,
  pos: EditorPosition,
  options: { readonly readFile?: FileTextReader } = {},
): Promise<EditorHoverCard | null> {
  const lines = text.split('\n');
  const ctx = extractSymbolContext(lines, pos);
  if (!ctx) return null;

  const targets = await resolveSymbolDefinitions(text, filePath ?? '', pos, {
    mode: 'definition',
    readFile: options.readFile,
  });
  const primary = targets[0];
  if (primary) {
    const sameFile =
      !primary.filePath ||
      !filePath ||
      primary.filePath.replace(/\\/g, '/') === filePath.replace(/\\/g, '/');
    const locLabel = sameFile
      ? `line ${primary.line}`
      : `${basenameOf(primary.filePath)}:${primary.line}`;
    const docParts: string[] = [];
    if (primary.documentation) {
      docParts.push(primary.documentation);
    }
    docParts.push(`Declared at ${locLabel}. Press Cmd+B or Ctrl+Click to navigate.`);
    return {
      symbol: ctx.symbol,
      signature: primary.signature,
      documentation: docParts.join('\n\n'),
      lineNumber: pos.line,
      column: ctx.startCol,
    };
  }

  return {
    symbol: ctx.symbol,
    signature: `${language}: ${ctx.symbol}`,
    documentation: `Symbol \`${ctx.symbol}\` (${language}).`,
    lineNumber: pos.line,
    column: ctx.startCol,
  };
}
