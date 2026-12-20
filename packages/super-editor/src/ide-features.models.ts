export type AstNodeKind =
  | 'document'
  | 'module'
  | 'class'
  | 'interface'
  | 'struct'
  | 'enum'
  | 'trait'
  | 'impl'
  | 'function'
  | 'method'
  | 'property'
  | 'variable'
  | 'constant'
  | 'importGroup'
  | 'block'
  | 'statement'
  | 'ruleSet'
  | 'atRule'
  | 'sqlStatement'
  | 'jsonObject'
  | 'jsonArray'
  | 'jsonPair'
  | 'tag'
  | 'heading'
  | 'codeFence'
  | 'comment';

export type SymbolKind =
  | 'module'
  | 'class'
  | 'interface'
  | 'struct'
  | 'enum'
  | 'trait'
  | 'impl'
  | 'function'
  | 'method'
  | 'property'
  | 'field'
  | 'constant'
  | 'variable'
  | 'selector'
  | 'table'
  | 'query'
  | 'tag'
  | 'key'
  | 'heading';

export interface StructureSymbol {
  readonly kind: SymbolKind;
  readonly name: string;
  readonly signature?: string | null;
  /** 1-based inclusive start line. */
  readonly startLine: number;
  /** 1-based inclusive end line. */
  readonly endLine: number;
  readonly children: readonly StructureSymbol[];
}

export type FoldKind =
  | 'block'
  | 'class'
  | 'function'
  | 'imports'
  | 'comment'
  | 'region'
  | 'jsonContainer'
  | 'markupTag'
  | 'markdownHeading';

export interface FoldRange {
  /** 1-based start line. */
  readonly startLine: number;
  /** 1-based inclusive end line. */
  readonly endLine: number;
  readonly kind: FoldKind;
  readonly label: string;
  readonly collapsed: boolean;
}

export interface StickyLine {
  /** 1-based line number of the pinned scope header. */
  readonly lineNumber: number;
  readonly text: string;
  readonly kind: AstNodeKind;
  /** 0-based nesting depth among returned sticky lines. */
  readonly depth: number;
}

export type LineNumberMode = 'absolute' | 'relative' | 'hybrid';

export type GutterIconKind =
  | 'foldExpanded'
  | 'foldCollapsed'
  | 'vcsAdded'
  | 'vcsModified'
  | 'vcsDeleted'
  | 'cssColor'
  | 'intentionBulb'
  | 'runPlay';

export interface GutterMarker {
  /** 1-based line number. */
  readonly lineNumber: number;
  readonly kind: GutterIconKind;
  readonly label: string;
  readonly payload?: string | null;
}

export type OverviewStripeKind =
  | 'error'
  | 'warning'
  | 'info'
  | 'searchHit'
  | 'bookmark'
  | 'vcsAdded'
  | 'vcsModified'
  | 'vcsDeleted';

export interface ScrollbarStripe {
  /** 1-based line number. */
  readonly lineNumber: number;
  /** Normalized vertical ratio in [0.0, 1.0]. */
  readonly positionRatio: number;
  readonly kind: OverviewStripeKind;
  readonly tooltip?: string | null;
}

export interface TagDepthSpan {
  readonly tagName: string;
  /** 1-based nesting depth (1..=6). */
  readonly depth: number;
  readonly startLine: number;
  readonly endLine: number;
  readonly startCol: number;
  readonly endCol: number;
}

export interface OccurrenceSpan {
  readonly line: number;
  readonly startCol: number;
  readonly endCol: number;
  readonly text: string;
}
