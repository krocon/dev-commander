import {
  Component,
  ElementRef,
  computed,
  effect,
  input,
  model,
  signal,
  viewChild,
} from '@angular/core';
import { DataGridComponent, SplitPaneComponent } from '@dev-commander/ui-kit';
import {
  CreateBufferOptions,
  EDITOR_BACKEND_API,
  InMemoryEditorBackend,
  LanguageId,
  ViewportFrame,
} from './editor-backend.api';
import { mountSanitizedHtml } from './safe-html';
import { SuperEditorComponent } from './super-editor.component';
import {
  ColumnDef,
  TableApi,
  TableFactory,
  TableModelIf,
  TableOptions,
  px160,
  px80,
} from '@guiexpert/table';
import {
  HtmlViewportPreset,
  JsonFormatMode,
  JsonSchemaHint,
  StructuredMode,
  StructuredViewLayout,
  XmlNode,
  analyzeHtmlTagTree,
  buildSafeHtmlPreview,
  decodeXmlEntities,
  encodeXmlEntities,
  expandEmmet,
  extractJsonTable,
  flattenJsonTree,
  formatJsonText,
  formatXmlText,
  getJsonSchemaHints,
  parseXmlTree,
  queryJsonPath,
  queryXPath,
  renderMarkdownGfm,
  validateJsonc,
  validateXml,
} from './structured-modes';

interface FlattenedXmlRow {
  readonly key: string;
  readonly depth: number;
  readonly tag: string;
  readonly attrSummary: string;
  readonly textPreview: string;
  readonly line: number;
}

function flattenXmlNodeTree(root: XmlNode | null, maxNodes = 2000): FlattenedXmlRow[] {
  if (!root) {
    return [];
  }
  const rows: FlattenedXmlRow[] = [];
  let counter = 0;

  const visit = (node: XmlNode, depth: number): void => {
    if (rows.length >= maxNodes) {
      return;
    }
    const attrSummary = node.attributes.map((a) => `${a.name}="${a.value}"`).join(' ');
    rows.push({
      key: `${node.line}-${counter++}-${node.tag}`,
      depth,
      tag: node.tag,
      attrSummary,
      textPreview: node.text.length > 80 ? `${node.text.slice(0, 77)}...` : node.text,
      line: node.line,
    });
    for (const child of node.children) {
      if (rows.length >= maxNodes) {
        break;
      }
      visit(child, depth + 1);
    }
  };

  visit(root, 0);
  return rows;
}

@Component({
  selector: 'dc-structured-editor',
  imports: [DataGridComponent, SplitPaneComponent, SuperEditorComponent],
  providers: [
    {
      provide: EDITOR_BACKEND_API,
      useFactory: () => new InMemoryEditorBackend(),
    },
  ],
  host: {
    class: 'dc-structured-editor-host',
  },
  template: `
    <section class="se-struct-shell" aria-label="Structured Editor">
      <!-- Unified Mode Header Bar -->
      <header class="se-struct-header">
        <div class="se-struct-group" role="tablist" aria-label="Structured format">
          @for (item of formatTabs; track item.id) {
            <button
              type="button"
              role="tab"
              class="se-chip-btn"
              [class.active]="mode() === item.id"
              [attr.aria-selected]="mode() === item.id"
              (click)="mode.set(item.id)"
            >
              {{ item.label }}
            </button>
          }
        </div>

        <div class="se-struct-actions">
          @switch (mode()) {
            @case ('json') {
              <button type="button" class="se-action-btn" (click)="applyJsonFormat('pretty')">
                Pretty
              </button>
              <button type="button" class="se-action-btn" (click)="applyJsonFormat('minify')">
                Minify
              </button>
              <button type="button" class="se-action-btn" (click)="applyJsonFormat('sortKeys')">
                Sort Keys
              </button>
            }
            @case ('xml') {
              <button type="button" class="se-action-btn" (click)="applyXmlFormat()">
                Format XML
              </button>
              <button type="button" class="se-action-btn" (click)="applyXmlEncode()">
                Encode Entities
              </button>
              <button type="button" class="se-action-btn" (click)="applyXmlDecode()">
                Decode Entities
              </button>
            }
            @case ('html') {
              <div class="se-viewport-group" role="group" aria-label="Preview viewport width">
                @for (preset of viewportPresets; track preset) {
                  <button
                    type="button"
                    class="se-chip-btn"
                    [class.active]="htmlViewport() === preset"
                    [attr.aria-pressed]="htmlViewport() === preset"
                    (click)="htmlViewport.set(preset)"
                  >
                    {{ preset }}
                  </button>
                }
              </div>
              <button
                type="button"
                class="se-chip-btn"
                [class.active]="allowInlineScripts()"
                [attr.aria-pressed]="allowInlineScripts()"
                [title]="
                  allowInlineScripts()
                    ? 'Warning: Inline scripts are enabled in the sandboxed HTML preview'
                    : 'Scripts are blocked in HTML preview (safe default). Click to opt in.'
                "
                (click)="allowInlineScripts.set(!allowInlineScripts())"
              >
                {{ allowInlineScripts() ? 'Scripts: ON (Unsafe)' : 'Scripts: Blocked' }}
              </button>
            }
            @case ('markdown') {
              <span class="se-meta-pill"> {{ markdownResult().toc.length }} headings </span>
              @if (markdownResult().taskTotal > 0) {
                <span class="se-meta-pill">
                  {{ markdownResult().taskCompleted }}/{{ markdownResult().taskTotal }} tasks
                </span>
              }
              @if (markdownResult().mermaidBlocks.length > 0) {
                <span class="se-meta-pill">
                  {{ markdownResult().mermaidBlocks.length }} Mermaid
                </span>
              }
            }
          }
        </div>

        <div class="se-struct-group" role="tablist" aria-label="Editor view layout">
          <button
            type="button"
            role="tab"
            class="se-chip-btn"
            [class.active]="layout() === 'source'"
            [attr.aria-selected]="layout() === 'source'"
            (click)="layout.set('source')"
          >
            Source
          </button>
          <button
            type="button"
            role="tab"
            class="se-chip-btn"
            [class.active]="layout() === 'split'"
            [attr.aria-selected]="layout() === 'split'"
            (click)="layout.set('split')"
          >
            Split
          </button>
          <button
            type="button"
            role="tab"
            class="se-chip-btn"
            [class.active]="layout() === 'preview'"
            [attr.aria-selected]="layout() === 'preview'"
            (click)="layout.set('preview')"
          >
            Preview / Tree
          </button>
        </div>
      </header>

      <!-- Mode-Specific Status & Quick-Query Strip -->
      @switch (mode()) {
        @case ('json') {
          <div class="se-subbar">
            <div
              class="se-status-badge"
              [class.valid]="jsonValidation().valid"
              [class.invalid]="!jsonValidation().valid"
              role="status"
            >
              @if (jsonValidation().valid) {
                Valid JSON / JSONC
              } @else if (jsonValidation().errors[0]; as err) {
                Line {{ err.line }}, Col {{ err.column }}: {{ err.message }}
              }
            </div>

            <div class="se-query-box">
              <label class="se-query-label" for="dc-jsonpath-input">JSONPath</label>
              <input
                id="dc-jsonpath-input"
                type="text"
                class="se-query-input"
                placeholder="$.items[*].name"
                [value]="jsonPathQuery()"
                (input)="onJsonPathInput($event)"
              />
              @if (jsonPathQuery().trim()) {
                <span class="se-query-count">
                  @if (jsonPathResult().error) {
                    Error
                  } @else {
                    {{ jsonPathResult().matches.length }} match(es)
                  }
                </span>
              }
            </div>
          </div>

          @if (schemaHints().length > 0) {
            <div class="se-hints-bar" role="region" aria-label="Schema completion hints">
              <span class="se-hints-title">Schema ({{ fileName() }}):</span>
              @for (item of schemaHints(); track item.key) {
                <button
                  type="button"
                  class="se-hint-chip"
                  [title]="item.description + ' (' + item.valueType + ')'"
                  (click)="insertSchemaHint(item)"
                >
                  {{ item.key }}
                </button>
              }
            </div>
          }
        }

        @case ('xml') {
          <div class="se-subbar">
            <div
              class="se-status-badge"
              [class.valid]="xmlValidation().valid"
              [class.invalid]="!xmlValidation().valid"
              role="status"
            >
              @if (xmlValidation().valid && xmlParsed().root) {
                Well-formed XML (&lt;{{ xmlParsed().root?.tag }}&gt;)
              } @else if (xmlValidation().errors[0]; as err) {
                Line {{ err.line }}, Col {{ err.column }}: {{ err.message }}
              }
            </div>

            <div class="se-query-box">
              <label class="se-query-label" for="dc-xpath-input">XPath</label>
              <input
                id="dc-xpath-input"
                type="text"
                class="se-query-input"
                placeholder='//item[@id="1"]/@name'
                [value]="xpathQuery()"
                (input)="onXPathInput($event)"
              />
              @if (xpathQuery().trim()) {
                <span class="se-query-count">
                  @if (xpathResult().error) {
                    Error
                  } @else {
                    {{ xpathResult().matches.length }} match(es)
                  }
                </span>
              }
            </div>
          </div>
        }

        @case ('html') {
          <div class="se-subbar">
            <div class="se-query-box se-emmet-box">
              <label class="se-query-label" for="dc-emmet-input">Emmet</label>
              <input
                id="dc-emmet-input"
                type="text"
                class="se-query-input"
                placeholder="div.card#hero>ul>li*3"
                [value]="emmetInput()"
                (input)="onEmmetInput($event)"
                (keydown.enter)="applyEmmetExpand()"
              />
              <button type="button" class="se-action-btn" (click)="applyEmmetExpand()">
                Expand
              </button>
              @if (emmetError(); as err) {
                <span class="se-error-inline">{{ err }}</span>
              }
            </div>
            <span class="se-meta-pill">
              {{ htmlTagSpans().length }} tag spans (depth max {{ maxHtmlDepth() }}/6)
            </span>
          </div>
        }

        @case ('markdown') {
          @if (markdownResult().toc.length > 0) {
            <nav class="se-hints-bar" aria-label="Markdown table of contents">
              <span class="se-hints-title">TOC:</span>
              @for (heading of markdownResult().toc; track heading.slug) {
                <button
                  type="button"
                  class="se-hint-chip"
                  (click)="scrollToMarkdownHeading(heading.slug)"
                >
                  H{{ heading.level }} {{ heading.text }}
                </button>
              }
            </nav>
          }
        }
      }

      <!-- Main Workspace Area: Source | Split | Preview -->
      <div class="se-struct-body">
        @switch (layout()) {
          @case ('source') {
            <div class="se-source-pane">
              <dc-super-editor
                #sourceSuperEditor
                class="se-source-super"
                [initialBuffers]="initialEditorBuffers()"
                [showStatusBar]="false"
                [minimapEnabled]="false"
                (activeFrameChange)="onSuperEditorFrame($event)"
              />
            </div>
          }

          @case ('preview') {
            <div class="se-preview-pane">
              @switch (mode()) {
                @case ('json') {
                  <div class="se-json-inspector">
                    <div class="se-json-subtabs" role="tablist" aria-label="JSON preview mode">
                      <button
                        type="button"
                        role="tab"
                        class="se-chip-btn"
                        [class.active]="jsonPreviewTab() === 'tree'"
                        [attr.aria-selected]="jsonPreviewTab() === 'tree'"
                        (click)="jsonPreviewTab.set('tree')"
                      >
                        Tree ({{ jsonTreeNodes().length }})
                      </button>
                      <button
                        type="button"
                        role="tab"
                        class="se-chip-btn"
                        [class.active]="jsonPreviewTab() === 'table'"
                        [attr.aria-selected]="jsonPreviewTab() === 'table'"
                        [disabled]="!jsonTableData()"
                        (click)="jsonPreviewTab.set('table')"
                      >
                        Table
                        @if (jsonTableData(); as tbl) {
                          ({{ tbl.totalRows }})
                        }
                      </button>
                    </div>

                    @if (jsonPathQuery().trim()) {
                      <div class="se-query-results" aria-label="JSONPath query results">
                        @if (jsonPathResult().error; as err) {
                          <div class="se-error-inline">{{ err }}</div>
                        } @else {
                          @for (match of jsonPathResult().matches; track match.path) {
                            <div class="se-match-row">
                              <span class="se-match-path">{{ match.path }}</span>
                              <span class="se-match-val">{{ match.valuePreview }}</span>
                            </div>
                          }
                        }
                      </div>
                    }

                    @if (jsonPreviewTab() === 'table' && jsonTableModel(); as tblModel) {
                      <div class="se-grid-wrap">
                        <dc-data-grid
                          ariaLabel="JSON array table view"
                          [tableModel]="tblModel"
                          [tableOptions]="jsonTableOptions"
                          [(tableApi)]="jsonTableApi"
                        />
                      </div>
                    } @else {
                      <div class="se-tree-list" role="tree" aria-label="JSON structure tree">
                        @for (node of jsonTreeNodes(); track node.path) {
                          <div
                            class="se-tree-row"
                            role="treeitem"
                            aria-selected="false"
                            [style.paddingLeft.px]="10 + node.depth * 14"
                          >
                            <span class="se-tree-key">{{ node.key }}</span>
                            <span class="se-tree-kind">{{ node.kind }}</span>
                            <span class="se-tree-val">{{ node.valuePreview }}</span>
                          </div>
                        }
                      </div>
                    }
                  </div>
                }

                @case ('xml') {
                  <div class="se-xml-inspector">
                    @if (xpathQuery().trim()) {
                      <div class="se-query-results" aria-label="XPath query results">
                        @if (xpathResult().error; as err) {
                          <div class="se-error-inline">{{ err }}</div>
                        } @else {
                          @for (
                            match of xpathResult().matches;
                            track match.path + ':' + match.line
                          ) {
                            <div class="se-match-row">
                              <span class="se-match-path">{{ match.path }}</span>
                              <span class="se-match-val">{{ match.value || match.name }}</span>
                            </div>
                          }
                        }
                      </div>
                    }
                    <div class="se-tree-list" role="tree" aria-label="XML element tree">
                      @for (row of xmlTreeRows(); track row.key) {
                        <div
                          class="se-tree-row"
                          role="treeitem"
                          aria-selected="false"
                          [style.paddingLeft.px]="10 + row.depth * 14"
                        >
                          <span class="se-tree-key">&lt;{{ row.tag }}&gt;</span>
                          @if (row.attrSummary) {
                            <span class="se-tree-kind">{{ row.attrSummary }}</span>
                          }
                          @if (row.textPreview) {
                            <span class="se-tree-val">{{ row.textPreview }}</span>
                          }
                          <span class="se-tree-line">L{{ row.line }}</span>
                        </div>
                      }
                    </div>
                  </div>
                }

                @case ('html') {
                  <div class="se-html-stage">
                    <iframe
                      #htmlPreviewFrame
                      class="se-html-frame"
                      sandbox="allow-scripts"
                      title="Sandboxed HTML live preview"
                      [style.width]="htmlViewport()"
                    ></iframe>
                  </div>
                }

                @case ('markdown') {
                  <article
                    #markdownPreview
                    class="se-md-preview"
                    aria-label="Markdown live preview"
                    (scroll)="onPreviewScroll()"
                  ></article>
                }
              }
            </div>
          }

          @case ('split') {
            <dc-split-pane
              direction="horizontal"
              [ratio]="splitRatio()"
              (ratioChange)="splitRatio.set($event)"
            >
              <div dcSplitFirst class="se-source-pane">
                <dc-super-editor
                  #sourceSuperEditor
                  class="se-source-super"
                  [initialBuffers]="initialEditorBuffers()"
                  [showStatusBar]="false"
                  [minimapEnabled]="false"
                  (activeFrameChange)="onSuperEditorFrame($event)"
                />
              </div>

              <div dcSplitSecond class="se-preview-pane">
                @switch (mode()) {
                  @case ('json') {
                    <div class="se-json-inspector">
                      <div class="se-json-subtabs" role="tablist" aria-label="JSON preview mode">
                        <button
                          type="button"
                          role="tab"
                          class="se-chip-btn"
                          [class.active]="jsonPreviewTab() === 'tree'"
                          [attr.aria-selected]="jsonPreviewTab() === 'tree'"
                          (click)="jsonPreviewTab.set('tree')"
                        >
                          Tree ({{ jsonTreeNodes().length }})
                        </button>
                        <button
                          type="button"
                          role="tab"
                          class="se-chip-btn"
                          [class.active]="jsonPreviewTab() === 'table'"
                          [attr.aria-selected]="jsonPreviewTab() === 'table'"
                          [disabled]="!jsonTableData()"
                          (click)="jsonPreviewTab.set('table')"
                        >
                          Table
                          @if (jsonTableData(); as tbl) {
                            ({{ tbl.totalRows }})
                          }
                        </button>
                      </div>

                      @if (jsonPathQuery().trim()) {
                        <div class="se-query-results" aria-label="JSONPath query results">
                          @if (jsonPathResult().error; as err) {
                            <div class="se-error-inline">{{ err }}</div>
                          } @else {
                            @for (match of jsonPathResult().matches; track match.path) {
                              <div class="se-match-row">
                                <span class="se-match-path">{{ match.path }}</span>
                                <span class="se-match-val">{{ match.valuePreview }}</span>
                              </div>
                            }
                          }
                        </div>
                      }

                      @if (jsonPreviewTab() === 'table' && jsonTableModel(); as tblModel) {
                        <div class="se-grid-wrap">
                          <dc-data-grid
                            ariaLabel="JSON array table view"
                            [tableModel]="tblModel"
                            [tableOptions]="jsonTableOptions"
                            [(tableApi)]="jsonTableApi"
                          />
                        </div>
                      } @else {
                        <div class="se-tree-list" role="tree" aria-label="JSON structure tree">
                          @for (node of jsonTreeNodes(); track node.path) {
                            <div
                              class="se-tree-row"
                              role="treeitem"
                              aria-selected="false"
                              [style.paddingLeft.px]="10 + node.depth * 14"
                            >
                              <span class="se-tree-key">{{ node.key }}</span>
                              <span class="se-tree-kind">{{ node.kind }}</span>
                              <span class="se-tree-val">{{ node.valuePreview }}</span>
                            </div>
                          }
                        </div>
                      }
                    </div>
                  }

                  @case ('xml') {
                    <div class="se-xml-inspector">
                      @if (xpathQuery().trim()) {
                        <div class="se-query-results" aria-label="XPath query results">
                          @if (xpathResult().error; as err) {
                            <div class="se-error-inline">{{ err }}</div>
                          } @else {
                            @for (
                              match of xpathResult().matches;
                              track match.path + ':' + match.line
                            ) {
                              <div class="se-match-row">
                                <span class="se-match-path">{{ match.path }}</span>
                                <span class="se-match-val">{{ match.value || match.name }}</span>
                              </div>
                            }
                          }
                        </div>
                      }
                      <div class="se-tree-list" role="tree" aria-label="XML element tree">
                        @for (row of xmlTreeRows(); track row.key) {
                          <div
                            class="se-tree-row"
                            role="treeitem"
                            aria-selected="false"
                            [style.paddingLeft.px]="10 + row.depth * 14"
                          >
                            <span class="se-tree-key">&lt;{{ row.tag }}&gt;</span>
                            @if (row.attrSummary) {
                              <span class="se-tree-kind">{{ row.attrSummary }}</span>
                            }
                            @if (row.textPreview) {
                              <span class="se-tree-val">{{ row.textPreview }}</span>
                            }
                            <span class="se-tree-line">L{{ row.line }}</span>
                          </div>
                        }
                      </div>
                    </div>
                  }

                  @case ('html') {
                    <div class="se-html-stage">
                      <iframe
                        #htmlPreviewFrame
                        class="se-html-frame"
                        sandbox="allow-scripts"
                        title="Sandboxed HTML live preview"
                        [style.width]="htmlViewport()"
                      ></iframe>
                    </div>
                  }

                  @case ('markdown') {
                    <article
                      #markdownPreview
                      class="se-md-preview"
                      aria-label="Markdown live preview"
                      (scroll)="onPreviewScroll()"
                    ></article>
                  }
                }
              </div>
            </dc-split-pane>
          }
        }
      </div>
    </section>
  `,
  styles: `
    :host {
      display: flex;
      flex-direction: column;
      width: 100%;
      height: 100%;
      min-height: 0;
      background: var(--ed-bg);
      color: var(--ed-text);
      font-family: var(--dc-font-ui);
    }

    .se-struct-shell {
      display: flex;
      flex-direction: column;
      width: 100%;
      height: 100%;
      min-height: 0;
      overflow: hidden;
    }

    .se-struct-header,
    .se-subbar,
    .se-hints-bar {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 8px;
      padding: 6px 10px;
      background: var(--dc-bg-header);
      border-bottom: 1px solid var(--dc-border-subtle);
      flex-shrink: 0;
      flex-wrap: wrap;
    }

    .se-hints-bar {
      justify-content: flex-start;
      background: var(--dc-bg-surface-alt);
      padding: 4px 10px;
    }

    .se-struct-group,
    .se-struct-actions,
    .se-viewport-group {
      display: flex;
      align-items: center;
      gap: 4px;
    }

    .se-chip-btn,
    .se-action-btn,
    .se-hint-chip {
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      border-radius: var(--dc-radius-sm);
      padding: 3px 8px;
      font-size: 12px;
      font-family: var(--dc-font-ui);
      cursor: pointer;
    }

    .se-chip-btn:hover,
    .se-action-btn:hover,
    .se-hint-chip:hover {
      background: var(--dc-bg-hover);
    }

    .se-chip-btn.active {
      background: var(--dc-accent);
      color: var(--dc-accent-fg);
      border-color: var(--dc-accent);
    }

    .se-chip-btn:disabled {
      opacity: 0.5;
      cursor: not-allowed;
    }

    .se-chip-btn:focus-visible,
    .se-action-btn:focus-visible,
    .se-hint-chip:focus-visible,
    .se-query-input:focus-visible {
      outline: none;
      box-shadow: var(--dc-focus-ring);
    }

    .se-meta-pill {
      font-size: 11px;
      color: var(--dc-text-muted);
      padding: 2px 6px;
      border-radius: var(--dc-radius-sm);
      background: var(--dc-bg-surface-alt);
      border: 1px solid var(--dc-border-subtle);
    }

    .se-status-badge {
      font-size: 12px;
      font-weight: 500;
      padding: 2px 8px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border-subtle);
    }

    .se-status-badge.valid {
      color: var(--dc-success);
      background: var(--dc-bg-surface);
    }

    .se-status-badge.invalid {
      color: var(--dc-danger);
      background: var(--dc-bg-surface);
    }

    .se-query-box {
      display: flex;
      align-items: center;
      gap: 6px;
      flex: 1 1 240px;
      max-width: 480px;
    }

    .se-emmet-box {
      max-width: 560px;
    }

    .se-query-label,
    .se-hints-title {
      font-size: 11px;
      font-weight: 600;
      color: var(--dc-text-muted);
      white-space: nowrap;
    }

    .se-query-input {
      flex: 1;
      min-width: 120px;
      padding: 4px 8px;
      border: 1px solid var(--dc-border);
      border-radius: var(--dc-radius-sm);
      background: var(--ed-bg);
      color: var(--ed-text);
      font-family: var(--dc-font-mono);
      font-size: 12px;
    }

    .se-query-count {
      font-size: 11px;
      color: var(--dc-text-muted);
      white-space: nowrap;
    }

    .se-error-inline {
      font-size: 12px;
      color: var(--dc-danger);
    }

    .se-struct-body {
      flex: 1 1 0;
      min-height: 0;
      display: flex;
      overflow: hidden;
    }

    .se-source-pane,
    .se-preview-pane {
      display: flex;
      flex-direction: column;
      flex: 1 1 0;
      width: 100%;
      height: 100%;
      min-width: 0;
      min-height: 0;
      overflow: hidden;
    }

    .se-source-super {
      flex: 1 1 0;
      display: block;
      width: 100%;
      height: 100%;
      min-width: 0;
      min-height: 0;
    }

    .se-md-preview code {
      font-family: var(--dc-font-mono);
      font-size: 0.88em;
      padding: 2px 6px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border-subtle);
      background: var(--dc-bg-control);
      color: var(--dc-text);
    }

    .se-md-preview pre code {
      padding: 0;
      border: none;
      background: transparent;
    }

    .se-json-inspector,
    .se-xml-inspector {
      display: flex;
      flex-direction: column;
      height: 100%;
      min-height: 0;
      background: var(--dc-bg-surface);
    }

    .se-json-subtabs {
      display: flex;
      align-items: center;
      gap: 6px;
      padding: 6px 10px;
      border-bottom: 1px solid var(--dc-border-subtle);
      background: var(--dc-bg-surface-alt);
      flex-shrink: 0;
    }

    .se-query-results {
      max-height: 150px;
      overflow: auto;
      padding: 6px 10px;
      border-bottom: 1px solid var(--dc-border-subtle);
      background: var(--dc-bg-surface-alt);
      font-family: var(--dc-font-mono);
      font-size: 12px;
    }

    .se-match-row {
      display: flex;
      gap: 10px;
      padding: 2px 0;
    }

    .se-match-path {
      color: var(--syn-property);
      font-weight: 600;
    }

    .se-match-val {
      color: var(--ed-text);
      overflow: hidden;
      text-overflow: ellipsis;
      white-space: nowrap;
    }

    .se-grid-wrap {
      flex: 1 1 0;
      min-height: 160px;
      width: 100%;
    }

    .se-tree-list {
      flex: 1 1 0;
      overflow: auto;
      padding: 6px 0;
      font-family: var(--dc-font-mono);
      font-size: 12px;
    }

    .se-tree-row {
      display: flex;
      align-items: baseline;
      gap: 8px;
      padding-top: 2px;
      padding-bottom: 2px;
      padding-right: 10px;
    }

    .se-tree-row:hover {
      background: var(--dc-bg-hover);
    }

    .se-tree-key {
      color: var(--syn-keyword);
      font-weight: 600;
    }

    .se-tree-kind {
      color: var(--syn-type);
      font-size: 11px;
    }

    .se-tree-val {
      color: var(--syn-string);
      overflow: hidden;
      text-overflow: ellipsis;
      white-space: nowrap;
    }

    .se-tree-line {
      margin-left: auto;
      color: var(--ed-gutter-fg);
      font-size: 11px;
    }

    .se-html-stage {
      flex: 1 1 0;
      display: flex;
      justify-content: center;
      align-items: stretch;
      overflow: auto;
      background: var(--dc-bg-canvas);
      padding: 8px;
    }

    .se-html-frame {
      height: 100%;
      min-height: 240px;
      border: 1px solid var(--dc-border);
      border-radius: var(--dc-radius-sm);
      background: var(--dc-bg-surface);
    }

    .se-md-preview {
      flex: 1 1 0;
      overflow: auto;
      padding: 16px 20px;
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      line-height: 1.6;
    }

    .se-md-preview :where(h1, h2, h3, h4) {
      margin-top: 16px;
      margin-bottom: 8px;
      color: var(--dc-text);
      border-bottom: 1px solid var(--dc-border-subtle);
      padding-bottom: 4px;
    }

    .se-md-preview :where(code) {
      font-family: var(--dc-font-mono);
      background: var(--dc-bg-surface-alt);
      padding: 1px 4px;
      border-radius: var(--dc-radius-sm);
      font-size: 12px;
    }

    .se-md-preview :where(pre.dc-md-pre) {
      background: var(--ed-bg);
      color: var(--ed-text);
      border: 1px solid var(--dc-border);
      border-radius: var(--dc-radius-sm);
      padding: 10px;
      overflow-x: auto;
    }

    .se-md-preview :where(pre.dc-md-pre code) {
      background: transparent;
      padding: 0;
    }

    .se-md-preview :where(table) {
      border-collapse: collapse;
      width: 100%;
      margin: 10px 0;
    }

    .se-md-preview :where(th, td) {
      border: 1px solid var(--dc-border);
      padding: 6px 10px;
    }

    .se-md-preview :where(th) {
      background: var(--dc-bg-header);
    }

    .se-md-preview :where(blockquote) {
      margin: 8px 0;
      padding: 4px 12px;
      border-left: 3px solid var(--dc-accent);
      color: var(--dc-text-muted);
      background: var(--dc-bg-surface-alt);
    }

    .se-md-preview :where(.dc-md-task-list) {
      list-style: none;
      padding-left: 4px;
    }

    .se-md-preview :where(.dc-mermaid-block) {
      border: 1px solid var(--dc-accent);
      border-radius: var(--dc-radius-sm);
      background: var(--dc-bg-surface-alt);
      margin: 10px 0;
      overflow: hidden;
    }

    .se-md-preview :where(.dc-mermaid-header) {
      padding: 4px 10px;
      font-size: 11px;
      font-weight: 600;
      background: var(--dc-bg-header);
      color: var(--dc-accent);
      border-bottom: 1px solid var(--dc-border-subtle);
    }

    .se-md-preview :where(.dc-mermaid-source) {
      margin: 0;
      padding: 10px;
      font-family: var(--dc-font-mono);
      font-size: 12px;
      overflow-x: auto;
    }
  `,
})
export class StructuredEditorComponent {
  readonly mode = model<StructuredMode>('json');
  readonly layout = model<StructuredViewLayout>('split');
  readonly content = model<string>('');
  readonly fileName = input<string>('untitled.json');
  readonly darkMode = input<boolean>(false);

  readonly splitRatio = signal<number>(0.5);
  readonly jsonPathQuery = signal<string>('');
  readonly jsonPreviewTab = signal<'tree' | 'table'>('tree');
  readonly jsonTableApi = signal<TableApi | undefined>(undefined);
  readonly xpathQuery = signal<string>('');
  readonly emmetInput = signal<string>('');
  readonly emmetError = signal<string | null>(null);
  readonly htmlViewport = signal<HtmlViewportPreset>('100%');

  private readonly sourceEditorRef = viewChild<SuperEditorComponent>('sourceSuperEditor');
  private readonly previewRef = viewChild<ElementRef<HTMLElement>>('markdownPreview');
  private readonly htmlFrameRef = viewChild<ElementRef<HTMLIFrameElement>>('htmlPreviewFrame');
  private syncingScroll = false;
  private lastSyncedText = '';

  readonly editorLanguage = computed<LanguageId>(() => {
    switch (this.mode()) {
      case 'json':
        return 'json';
      case 'xml':
        return 'xml';
      case 'html':
        return 'html';
      case 'markdown':
        return 'markdown';
    }
  });

  readonly initialEditorBuffers = computed<readonly CreateBufferOptions[]>(() => [
    {
      id: 'structured-source',
      title: this.fileName(),
      path: this.fileName(),
      text: this.content(),
      language: this.editorLanguage(),
    },
  ]);

  readonly formatTabs: readonly { readonly id: StructuredMode; readonly label: string }[] = [
    { id: 'json', label: 'JSON' },
    { id: 'xml', label: 'XML' },
    { id: 'html', label: 'HTML' },
    { id: 'markdown', label: 'Markdown' },
  ];

  readonly viewportPresets: readonly HtmlViewportPreset[] = ['375px', '768px', '100%'];

  readonly jsonTableOptions: Partial<TableOptions> = {
    hoverRowVisible: true,
    hoverColumnVisible: false,
  };

  // JSON computed signals
  readonly jsonValidation = computed(() => validateJsonc(this.content(), true));
  readonly jsonTreeNodes = computed(() =>
    this.mode() === 'json' ? flattenJsonTree(this.content(), 2000) : [],
  );
  readonly jsonPathResult = computed(() => {
    const expr = this.jsonPathQuery().trim();
    if (this.mode() !== 'json' || !expr) {
      return { matches: [], error: null };
    }
    return queryJsonPath(this.content(), expr);
  });
  readonly jsonTableData = computed(() =>
    this.mode() === 'json' ? extractJsonTable(this.content(), undefined, 5000) : null,
  );
  readonly jsonTableModel = computed<TableModelIf | null>(() => {
    const data = this.jsonTableData();
    if (!data || data.columns.length === 0) {
      return null;
    }
    const rows = data.rows.map((cells, rowIdx) => {
      const record: Record<string, string> = { _rowIndex: String(rowIdx + 1) };
      data.columns.forEach((col, colIdx) => {
        record[`c_${colIdx}`] = cells[colIdx] ?? '';
      });
      return record;
    });
    const columnDefs = [
      ColumnDef.create({ property: '_rowIndex', headerLabel: '#', width: px80 }),
      ...data.columns.map((col, colIdx) =>
        ColumnDef.create({ property: `c_${colIdx}`, headerLabel: col, width: px160 }),
      ),
    ];
    return TableFactory.createTableModel({ rows, columnDefs });
  });
  readonly schemaHints = computed(() =>
    this.mode() === 'json' ? getJsonSchemaHints(this.fileName(), '$') : [],
  );

  // XML computed signals
  readonly xmlValidation = computed(() =>
    this.mode() === 'xml' ? validateXml(this.content()) : { valid: true, errors: [] },
  );
  readonly xmlParsed = computed(() =>
    this.mode() === 'xml' ? parseXmlTree(this.content()) : { root: null, error: null },
  );
  readonly xmlTreeRows = computed(() => flattenXmlNodeTree(this.xmlParsed().root));
  readonly xpathResult = computed(() => {
    const expr = this.xpathQuery().trim();
    if (this.mode() !== 'xml' || !expr) {
      return { matches: [], error: null };
    }
    return queryXPath(this.content(), expr);
  });

  // HTML computed signals
  readonly htmlTagSpans = computed(() =>
    this.mode() === 'html' ? analyzeHtmlTagTree(this.content(), 6) : [],
  );
  readonly maxHtmlDepth = computed(() => {
    let max = 0;
    for (const span of this.htmlTagSpans()) {
      if (span.depth > max) {
        max = span.depth;
      }
    }
    return max;
  });
  readonly allowInlineScripts = signal<boolean>(false);

  readonly safeHtmlSrcdoc = computed<string>(() => {
    const widthVal =
      this.htmlViewport() === '375px' ? 375 : this.htmlViewport() === '768px' ? 768 : null;
    return buildSafeHtmlPreview(this.content(), {
      darkMode: this.darkMode(),
      viewportWidth: widthVal,
      allowInlineScripts: this.allowInlineScripts(),
    });
  });

  // Markdown computed signals
  readonly markdownResult = computed(() =>
    this.mode() === 'markdown'
      ? renderMarkdownGfm(this.content())
      : { html: '', toc: [], mermaidBlocks: [], taskTotal: 0, taskCompleted: 0 },
  );

  constructor() {
    effect(() => {
      const frameEl = this.htmlFrameRef()?.nativeElement;
      if (frameEl && this.mode() === 'html') {
        frameEl.srcdoc = this.safeHtmlSrcdoc();
      }
    });

    effect(() => {
      const previewEl = this.previewRef()?.nativeElement;
      if (previewEl && this.mode() === 'markdown') {
        mountSanitizedHtml(previewEl, this.markdownResult().html);
      }
    });

    effect(() => {
      const ed = this.sourceEditorRef();
      const nextText = this.content();
      if (!ed || nextText === this.lastSyncedText) {
        return;
      }
      this.lastSyncedText = nextText;
      const activeId = ed.activeBufferId();
      if (activeId) {
        void ed.replaceActiveBufferContent(nextText);
      }
    });

    effect(() => {
      const ed = this.sourceEditorRef();
      const lang = this.editorLanguage();
      const activeId = ed?.activeBufferId();
      if (ed && activeId) {
        void ed.applyFileTypeOverride(activeId, lang);
      }
    });
  }

  onSuperEditorFrame(frame: ViewportFrame | null): void {
    const ed = this.sourceEditorRef();
    if (!ed || !frame) {
      return;
    }
    void ed.getActiveBufferText().then((txt) => {
      if (txt !== this.content()) {
        this.lastSyncedText = txt;
        this.content.set(txt);
      }
    });
    if (this.mode() === 'markdown' && this.layout() === 'split' && !this.syncingScroll) {
      const prev = this.previewRef()?.nativeElement;
      if (prev && frame.totalLines > 1) {
        const ratio = Math.max(
          0,
          Math.min(1, (frame.firstLine - 1) / Math.max(1, frame.totalLines - 1)),
        );
        this.syncingScroll = true;
        prev.scrollTop = ratio * Math.max(0, prev.scrollHeight - prev.clientHeight);
        queueMicrotask(() => {
          this.syncingScroll = false;
        });
      }
    }
  }

  onJsonPathInput(event: Event): void {
    const target = event.target as HTMLInputElement;
    this.jsonPathQuery.set(target.value);
  }

  onXPathInput(event: Event): void {
    const target = event.target as HTMLInputElement;
    this.xpathQuery.set(target.value);
  }

  onEmmetInput(event: Event): void {
    const target = event.target as HTMLInputElement;
    this.emmetInput.set(target.value);
    this.emmetError.set(null);
  }

  applyJsonFormat(formatMode: JsonFormatMode): void {
    const res = formatJsonText(this.content(), formatMode, 2, true);
    if (!res.error) {
      this.content.set(res.text);
    }
  }

  insertSchemaHint(hint: JsonSchemaHint): void {
    const current = this.content().trim();
    if (!current || current === '{}') {
      this.content.set(`{\n  ${hint.insertSnippet}\n}`);
      return;
    }
    const lastBrace = current.lastIndexOf('}');
    if (lastBrace > 0) {
      const prefix = current.slice(0, lastBrace).trimEnd();
      const needsComma = !prefix.endsWith('{') && !prefix.endsWith(',');
      const separator = needsComma ? ',\n  ' : '\n  ';
      this.content.set(`${prefix}${separator}${hint.insertSnippet}\n}`);
    }
  }

  applyXmlFormat(): void {
    const res = formatXmlText(this.content(), 2);
    if (!res.error) {
      this.content.set(res.text);
    }
  }

  applyXmlEncode(): void {
    this.content.set(encodeXmlEntities(this.content()));
  }

  applyXmlDecode(): void {
    this.content.set(decodeXmlEntities(this.content()));
  }

  applyEmmetExpand(): void {
    const res = expandEmmet(this.emmetInput());
    if (res.error) {
      this.emmetError.set(res.error);
      return;
    }
    this.emmetError.set(null);
    const existing = this.content().trimEnd();
    this.content.set(existing ? `${existing}\n${res.html}` : res.html);
  }

  onPreviewScroll(): void {
    if (this.mode() !== 'markdown' || this.layout() !== 'split' || this.syncingScroll) {
      return;
    }
    const ed = this.sourceEditorRef();
    const prev = this.previewRef()?.nativeElement;
    if (!ed || !prev) {
      return;
    }
    const total = Math.max(1, ed.primaryFrame()?.totalLines ?? 1);
    const maxPrev = Math.max(1, prev.scrollHeight - prev.clientHeight);
    const ratio = prev.scrollTop / maxPrev;
    const targetLine = Math.max(1, Math.min(total, Math.round(ratio * (total - 1)) + 1));
    this.syncingScroll = true;
    void ed.scrollPrimaryToLine(targetLine).finally(() => {
      this.syncingScroll = false;
    });
  }

  scrollToMarkdownHeading(slug: string): void {
    const prev = this.previewRef()?.nativeElement;
    if (!prev) {
      return;
    }
    const target = prev.querySelector(`[id="${slug}"]`);
    if (target && typeof target.scrollIntoView === 'function') {
      target.scrollIntoView({ behavior: 'smooth', block: 'start' });
    }
  }
}
