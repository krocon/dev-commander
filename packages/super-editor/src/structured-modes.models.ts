/**
 * Pure TypeScript structured-mode helpers mirroring `crates/dc-editor-core/src/structured/`
 * for browser/standalone execution and Vitest without requiring a Tauri runtime.
 */

export type StructuredMode = 'json' | 'xml' | 'html' | 'markdown';
export type StructuredViewLayout = 'source' | 'split' | 'preview';
export type JsonFormatMode = 'pretty' | 'minify' | 'sortKeys';
export type JsonValueKind = 'object' | 'array' | 'string' | 'number' | 'boolean' | 'null';
export type HtmlViewportPreset = '375px' | '768px' | '100%';

export interface JsonValidationError {
  readonly line: number;
  readonly column: number;
  readonly message: string;
}

export interface JsonValidationResult {
  readonly valid: boolean;
  readonly errors: readonly JsonValidationError[];
}

export interface JsonTreeNode {
  readonly path: string;
  readonly key: string;
  readonly depth: number;
  readonly kind: JsonValueKind;
  readonly valuePreview: string;
  readonly childCount: number;
}

export interface JsonTableData {
  readonly sourcePath: string;
  readonly columns: readonly string[];
  readonly rows: readonly (readonly string[])[];
  readonly totalRows: number;
  readonly truncated: boolean;
}

export interface JsonPathMatch {
  readonly path: string;
  readonly valuePreview: string;
  readonly valueKind: JsonValueKind;
  readonly value: unknown;
}

export interface JsonSchemaHint {
  readonly key: string;
  readonly valueType: string;
  readonly description: string;
  readonly insertSnippet: string;
}

export interface XmlError {
  readonly line: number;
  readonly column: number;
  readonly message: string;
}

export interface XmlValidationResult {
  readonly valid: boolean;
  readonly errors: readonly XmlError[];
}

export interface XmlAttribute {
  readonly name: string;
  readonly value: string;
}

export interface XmlNode {
  readonly tag: string;
  readonly attributes: readonly XmlAttribute[];
  readonly text: string;
  readonly children: readonly XmlNode[];
  readonly line: number;
  readonly endLine: number;
}

export interface XPathMatch {
  readonly path: string;
  readonly nodeKind: 'element' | 'attribute' | 'text';
  readonly name: string;
  readonly value: string;
  readonly line: number;
}

export { analyzeHtmlTagTree } from './html-tag-tree.helper';
export type { HtmlTagDepthSpan } from './html-tag-tree.helper';

export interface HtmlPreviewOptions {
  readonly darkMode: boolean;
  readonly viewportWidth?: number | null;
  readonly allowInlineScripts: boolean;
}

export interface MarkdownHeading {
  readonly level: number;
  readonly text: string;
  readonly slug: string;
  readonly line: number;
}

export interface MarkdownRenderResult {
  readonly html: string;
  readonly toc: readonly MarkdownHeading[];
  readonly mermaidBlocks: readonly string[];
  readonly taskTotal: number;
  readonly taskCompleted: number;
}

export function detectStructuredMode(fileName: string): StructuredMode | null {
  const lower = fileName.trim().toLowerCase();
  if (lower.endsWith('.json') || lower.endsWith('.jsonc') || lower.endsWith('.json5')) {
    return 'json';
  }
  if (
    lower.endsWith('.xml') ||
    lower.endsWith('.svg') ||
    lower.endsWith('.plist') ||
    lower.endsWith('.csproj') ||
    lower.endsWith('.xsd')
  ) {
    return 'xml';
  }
  if (lower.endsWith('.html') || lower.endsWith('.htm')) {
    return 'html';
  }
  if (lower.endsWith('.md') || lower.endsWith('.markdown') || lower.endsWith('.mdx')) {
    return 'markdown';
  }
  return null;
}
