import {
  Component,
  ElementRef,
  computed,
  effect,
  inject,
  input,
  output,
  signal,
  viewChild,
} from '@angular/core';
import { DataGridComponent, DcIconComponent, onGlobalPointerDown } from '@dev-commander/ui-kit';
import {
  ColumnDef,
  SelectionModel,
  TableFactory,
  TableModelIf,
  TableOptions,
  px100,
  px180,
  px220,
  px70,
  px80,
  px90,
} from '@guiexpert/table';
import {
  CodeSnippetLanguage,
  HttpApiKeyPlacement,
  HttpAuthKind,
  HttpBodyMode,
  HttpCompareResponsesEvent,
  HttpHistoryEntry,
  HttpMethod,
  HttpRequestTabId,
  HttpResponseTabId,
} from './http-client.models';
import {
  HttpClientService,
  HttpPresetId,
  formatHttpBytes,
  formatJsonIfValid,
} from './http-client.service';

interface TimingSegmentView {
  readonly id: 'dns' | 'connect' | 'tls' | 'ttfb' | 'transfer';
  readonly label: string;
  readonly ms: number;
  readonly offsetPct: number;
  readonly widthPct: number;
}

const HTTP_METHODS: readonly HttpMethod[] = [
  'GET',
  'POST',
  'PUT',
  'PATCH',
  'DELETE',
  'GRAPHQL',
  'HEAD',
  'OPTIONS',
];

const REQUEST_TABS: readonly { readonly id: HttpRequestTabId; readonly label: string }[] = [
  { id: 'headers', label: 'Headers' },
  { id: 'body', label: 'Body' },
  { id: 'auth', label: 'Auth' },
  { id: 'assertions', label: 'Assertions' },
];

const RESPONSE_TABS: readonly { readonly id: HttpResponseTabId; readonly label: string }[] = [
  { id: 'body', label: 'Body' },
  { id: 'headers', label: 'Headers' },
  { id: 'timing', label: 'Timing' },
  { id: 'assertions', label: 'Assertions' },
  { id: 'history', label: 'History' },
];

const SNIPPET_OPTIONS: readonly {
  readonly language: CodeSnippetLanguage;
  readonly label: string;
}[] = [
  { language: 'curl', label: 'cURL' },
  { language: 'fetch', label: 'fetch (TS/JS)' },
  { language: 'angularHttpClient', label: 'Angular HttpClient' },
  { language: 'rustReqwest', label: 'Rust reqwest' },
];

const BODY_MODES: readonly { readonly mode: HttpBodyMode; readonly label: string }[] = [
  { mode: 'none', label: 'None' },
  { mode: 'json', label: 'JSON' },
  { mode: 'graphql', label: 'GraphQL' },
  { mode: 'form', label: 'Form' },
  { mode: 'raw', label: 'Raw' },
];

const QUICK_ASSERTIONS: readonly string[] = [
  'status == 200',
  'timing.totalMs < 500',
  'header.Content-Type contains application/json',
  'body.items.length > 0',
];

@Component({
  selector: 'dc-http-client-panel',
  imports: [DataGridComponent, DcIconComponent],
  host: {
    class: 'dc-http-client-panel-host',
    '(document:keydown.escape)': 'onGlobalEscape($event)',
  },
  template: `
    <section class="dc-http-panel" aria-label="HTTP, REST and GraphQL Client">
      <header class="dc-http-header">
        <div class="dc-http-title-row">
          <span class="dc-http-title">
            <dc-icon name="globe" [size]="15" tone="accent" />
            <span>HTTP Client</span>
          </span>

          <div class="dc-preset-strip" role="group" aria-label="Sample request presets">
            <button type="button" class="dc-chip-btn" (click)="applyPreset('login')">
              POST Login
            </button>
            <button type="button" class="dc-chip-btn" (click)="applyPreset('projects')">
              GET Projects
            </button>
            <button type="button" class="dc-chip-btn" (click)="applyPreset('graphql')">
              GraphQL
            </button>
          </div>
        </div>

        <div class="dc-env-row">
          <label class="dc-sr-only" for="dc-http-env-select">Active HTTP environment</label>
          <span class="dc-env-label">Env</span>
          <select
            id="dc-http-env-select"
            name="httpEnvironment"
            class="dc-select"
            [value]="http.activeEnvironmentName()"
            (change)="onEnvironmentChange($event)"
          >
            @for (env of http.environments(); track env.name) {
              <option [value]="env.name">{{ env.name }}</option>
            }
          </select>

          <label class="dc-sr-only" for="dc-http-req-name"
            >Request name for response chaining</label
          >
          <input
            id="dc-http-req-name"
            name="requestName"
            type="text"
            class="dc-input dc-name-input"
            placeholder="# @name (chaining)"
            [value]="http.draft().name ?? ''"
            (input)="onRequestNameInput($event)"
          />
        </div>
      </header>

      <div class="dc-request-bar" role="toolbar" aria-label="HTTP request controls">
        <label class="dc-sr-only" for="dc-http-method">HTTP method</label>
        <select
          id="dc-http-method"
          name="httpMethod"
          class="dc-select dc-method-select"
          [attr.data-method]="http.draft().method"
          [value]="http.draft().method"
          (change)="onMethodChange($event)"
        >
          @for (method of methods; track method) {
            <option [value]="method">{{ method }}</option>
          }
        </select>

        <label class="dc-sr-only" for="dc-http-url">Request URL</label>
        <input
          id="dc-http-url"
          name="httpUrl"
          type="text"
          class="dc-input dc-url-input"
          placeholder="https://api.example.com/v1/items or {{ '{{baseUrl}}' }}/projects"
          autocorrect="off"
          autocapitalize="none"
          spellcheck="false"
          [value]="http.draft().url"
          (input)="onUrlInput($event)"
          (keydown.enter)="sendCurrentRequest()"
        />

        <button
          type="button"
          class="dc-btn-primary dc-send-btn"
          [disabled]="http.sending()"
          (click)="sendCurrentRequest()"
        >
          @if (http.sending()) {
            <dc-icon name="spinner" [size]="14" [spin]="true" />
            <span>Sending</span>
          } @else {
            <dc-icon name="send" [size]="14" />
            <span>Send</span>
          }
        </button>

        <button
          type="button"
          class="dc-btn"
          [class.active]="curlDrawerOpen()"
          [attr.aria-expanded]="curlDrawerOpen()"
          aria-controls="dc-http-curl-drawer"
          (click)="toggleCurlDrawer()"
        >
          <dc-icon name="paste" [size]="13" />
          <span>Paste cURL</span>
        </button>

        <div #snippetMenuWrap class="dc-snippet-menu-wrap">
          <button
            type="button"
            class="dc-btn"
            [class.active]="snippetMenuOpen()"
            [attr.aria-expanded]="snippetMenuOpen()"
            aria-haspopup="menu"
            aria-controls="dc-http-snippet-menu"
            (click)="toggleSnippetMenu()"
          >
            <dc-icon name="copy" [size]="13" />
            <span>Copy Snippet</span>
            <dc-icon name="chevron-down" [size]="12" />
          </button>

          @if (snippetMenuOpen()) {
            <div
              id="dc-http-snippet-menu"
              class="dc-snippet-dropdown"
              role="menu"
              aria-label="Copy code snippet language"
            >
              @for (opt of snippetOptions; track opt.language) {
                <button
                  type="button"
                  class="dc-dropdown-item"
                  role="menuitem"
                  (click)="copySnippetAs(opt.language)"
                >
                  <dc-icon name="code" [size]="13" tone="muted" />
                  <span>{{ opt.label }}</span>
                </button>
              }
            </div>
          }
        </div>
      </div>

      @if (http.hasTemplateVariablesInUrl()) {
        <div class="dc-resolved-url-strip" title="Resolved URL using active environment variables">
          <span class="dc-muted-tag">Resolved:</span>
          <code class="dc-mono-truncate">{{ http.resolvedUrlPreview() }}</code>
        </div>
      }

      @if (http.errorMessage(); as err) {
        <div class="dc-error-banner" role="alert">{{ err }}</div>
      }

      @if (curlDrawerOpen()) {
        <div id="dc-http-curl-drawer" class="dc-inline-drawer" aria-label="Paste cURL command">
          <div class="dc-drawer-head">
            <span class="dc-drawer-title">Import cURL Command</span>
            <button
              type="button"
              class="dc-icon-btn"
              aria-label="Close cURL importer"
              (click)="curlDrawerOpen.set(false)"
            >
              <dc-icon name="close" [size]="13" />
            </button>
          </div>
          <label class="dc-sr-only" for="dc-curl-textarea">cURL command text</label>
          <textarea
            id="dc-curl-textarea"
            rows="3"
            class="dc-code-textarea"
            placeholder="curl -X POST 'https://api.example.com/items' -H 'Authorization: Bearer token' -d '{&quot;name&quot;:&quot;demo&quot;}'"
            [value]="curlInput()"
            (input)="onCurlInput($event)"
          ></textarea>
          <div class="dc-drawer-actions">
            <button type="button" class="dc-btn-subtle" (click)="fillSampleCurl()">
              Load Sample cURL
            </button>
            <button
              type="button"
              class="dc-btn-primary"
              [disabled]="!curlInput().trim()"
              (click)="importPastedCurl()"
            >
              Import into Request
            </button>
          </div>
        </div>
      }

      @if (http.lastSnippet(); as snippetText) {
        <div class="dc-inline-drawer" role="status" aria-label="Generated code snippet">
          <div class="dc-drawer-head">
            <span class="dc-drawer-title">
              Snippet ({{ snippetLanguageLabel(http.lastSnippetLanguage()) }})
              @if (copiedNotice()) {
                <span class="dc-copied-pill">
                  <dc-icon name="check" [size]="11" tone="success" />
                  <span>Copied</span>
                </span>
              }
            </span>
            <button
              type="button"
              class="dc-icon-btn"
              aria-label="Dismiss snippet preview"
              (click)="http.clearSnippetPreview()"
            >
              <dc-icon name="close" [size]="13" />
            </button>
          </div>
          <pre class="dc-snippet-pre">{{ snippetText }}</pre>
        </div>
      }

      <div class="dc-http-split">
        <section class="dc-pane dc-request-pane" aria-label="Request editor">
          <div class="dc-tabbar" role="tablist" aria-label="Request sections">
            @for (tab of requestTabs; track tab.id) {
              <button
                type="button"
                role="tab"
                class="dc-tab-btn"
                [id]="'dc-req-tab-' + tab.id"
                [class.active]="activeRequestTab() === tab.id"
                [attr.aria-selected]="activeRequestTab() === tab.id"
                [attr.aria-controls]="'dc-req-panel-' + tab.id"
                (click)="activeRequestTab.set(tab.id)"
              >
                <span>{{ tab.label }}</span>
                @if (requestTabBadge(tab.id); as badge) {
                  <span class="dc-tab-badge">{{ badge }}</span>
                }
              </button>
            }
          </div>

          <div
            class="dc-pane-body"
            role="tabpanel"
            [id]="'dc-req-panel-' + activeRequestTab()"
            [attr.aria-labelledby]="'dc-req-tab-' + activeRequestTab()"
          >
            @switch (activeRequestTab()) {
              @case ('headers') {
                <div class="dc-kv-list">
                  @for (header of http.draft().headers; track $index) {
                    <div class="dc-kv-row">
                      <input
                        type="checkbox"
                        class="dc-checkbox"
                        [attr.aria-label]="'Enable header ' + (header.name || $index + 1)"
                        [checked]="header.enabled"
                        (change)="onHeaderEnabledChange($index, $event)"
                      />
                      <input
                        type="text"
                        class="dc-input dc-kv-key"
                        placeholder="Header name"
                        [attr.aria-label]="'Header name ' + ($index + 1)"
                        [value]="header.name"
                        (input)="onHeaderNameInput($index, $event)"
                      />
                      <input
                        type="text"
                        class="dc-input dc-kv-val"
                        placeholder="Value or {{ '{{var}}' }}"
                        [attr.aria-label]="'Header value ' + ($index + 1)"
                        [value]="header.value"
                        (input)="onHeaderValueInput($index, $event)"
                      />
                      <button
                        type="button"
                        class="dc-icon-btn"
                        [attr.aria-label]="'Remove header ' + (header.name || $index + 1)"
                        (click)="http.removeHeader($index)"
                      >
                        <dc-icon name="trash" [size]="13" />
                      </button>
                    </div>
                  }
                  <div class="dc-kv-footer">
                    <button type="button" class="dc-btn-subtle" (click)="http.addHeader()">
                      <dc-icon name="plus" [size]="12" />
                      <span>Add Header</span>
                    </button>
                  </div>
                </div>
              }

              @case ('body') {
                <div class="dc-body-editor">
                  <div class="dc-subbar">
                    <div class="dc-mode-pills" role="group" aria-label="Request body format">
                      @for (m of bodyModes; track m.mode) {
                        <button
                          type="button"
                          class="dc-chip-btn"
                          [class.active]="http.draft().bodyMode === m.mode"
                          (click)="http.setBodyMode(m.mode)"
                        >
                          {{ m.label }}
                        </button>
                      }
                    </div>
                    @if (http.draft().bodyMode === 'json') {
                      <button type="button" class="dc-btn-subtle" (click)="http.formatBodyJson()">
                        Format JSON
                      </button>
                    }
                  </div>

                  @if (http.draft().bodyMode === 'none') {
                    <div class="dc-empty-state">
                      No request body configured. Choose JSON, GraphQL, Form, or Raw to attach a
                      payload.
                    </div>
                  } @else {
                    <label class="dc-sr-only" for="dc-http-body-input">Request body payload</label>
                    <textarea
                      id="dc-http-body-input"
                      rows="6"
                      class="dc-code-textarea dc-grow-textarea"
                      spellcheck="false"
                      [placeholder]="
                        http.draft().bodyMode === 'graphql'
                          ? 'query { workspace { name } }'
                          : '{ &quot;key&quot;: &quot;value&quot; }'
                      "
                      [value]="http.draft().body"
                      (input)="onBodyInput($event)"
                    ></textarea>

                    @if (http.draft().bodyMode === 'graphql' || http.draft().method === 'GRAPHQL') {
                      <label class="dc-field-label" for="dc-http-gql-vars">
                        GraphQL Variables (JSON)
                      </label>
                      <textarea
                        id="dc-http-gql-vars"
                        rows="3"
                        class="dc-code-textarea"
                        spellcheck="false"
                        placeholder='{ "includeCrates": true }'
                        [value]="http.draft().graphqlVariables"
                        (input)="onGraphqlVariablesInput($event)"
                      ></textarea>
                    }
                  }
                </div>
              }

              @case ('auth') {
                <div class="dc-auth-form">
                  <div class="dc-field">
                    <label class="dc-field-label" for="dc-http-auth-kind"
                      >Authentication Type</label
                    >
                    <select
                      id="dc-http-auth-kind"
                      class="dc-select"
                      [value]="http.draft().auth.kind"
                      (change)="onAuthKindChange($event)"
                    >
                      <option value="none">None</option>
                      <option value="bearer">Bearer Token</option>
                      <option value="basic">Basic Auth</option>
                      <option value="apiKey">API Key</option>
                    </select>
                  </div>

                  @switch (http.draft().auth.kind) {
                    @case ('bearer') {
                      <div class="dc-field">
                        <label class="dc-field-label" for="dc-http-bearer">
                          Token (supports response chaining e.g.
                          {{ '{{login.response.body.token}}' }})
                        </label>
                        <input
                          id="dc-http-bearer"
                          type="text"
                          class="dc-input dc-mono-input"
                          placeholder="{{ '{{login.response.body.token}}' }}"
                          [value]="http.draft().auth.bearerToken"
                          (input)="onBearerTokenInput($event)"
                        />
                      </div>
                    }
                    @case ('basic') {
                      <div class="dc-two-col">
                        <div class="dc-field">
                          <label class="dc-field-label" for="dc-http-basic-user">Username</label>
                          <input
                            id="dc-http-basic-user"
                            type="text"
                            class="dc-input"
                            [value]="http.draft().auth.username"
                            (input)="onBasicUserInput($event)"
                          />
                        </div>
                        <div class="dc-field">
                          <label class="dc-field-label" for="dc-http-basic-pass">Password</label>
                          <input
                            id="dc-http-basic-pass"
                            type="password"
                            class="dc-input"
                            [value]="http.draft().auth.password"
                            (input)="onBasicPassInput($event)"
                          />
                        </div>
                      </div>
                    }
                    @case ('apiKey') {
                      <div class="dc-three-col">
                        <div class="dc-field">
                          <label class="dc-field-label" for="dc-http-apikey-name">Key Name</label>
                          <input
                            id="dc-http-apikey-name"
                            type="text"
                            class="dc-input"
                            [value]="http.draft().auth.apiKeyName"
                            (input)="onApiKeyNameInput($event)"
                          />
                        </div>
                        <div class="dc-field">
                          <label class="dc-field-label" for="dc-http-apikey-val">Key Value</label>
                          <input
                            id="dc-http-apikey-val"
                            type="text"
                            class="dc-input dc-mono-input"
                            placeholder="{{ '{{apiKey}}' }}"
                            [value]="http.draft().auth.apiKeyValue"
                            (input)="onApiKeyValueInput($event)"
                          />
                        </div>
                        <div class="dc-field">
                          <label class="dc-field-label" for="dc-http-apikey-in">Add To</label>
                          <select
                            id="dc-http-apikey-in"
                            class="dc-select"
                            [value]="http.draft().auth.apiKeyIn"
                            (change)="onApiKeyPlacementChange($event)"
                          >
                            <option value="header">Header</option>
                            <option value="query">Query Param</option>
                          </select>
                        </div>
                      </div>
                    }
                    @case ('none') {
                      <div class="dc-auth-hint">
                        <dc-icon name="lock" [size]="13" tone="muted" />
                        <span>
                          Sensitive auth headers are automatically redacted before saving to
                          History.
                        </span>
                      </div>
                    }
                  }
                </div>
              }

              @case ('assertions') {
                <div class="dc-kv-list">
                  @for (expr of http.draft().assertions; track $index) {
                    <div class="dc-kv-row">
                      <input
                        type="text"
                        class="dc-input dc-mono-input dc-kv-val"
                        placeholder="status == 200"
                        [attr.aria-label]="'Assertion ' + ($index + 1)"
                        [value]="expr"
                        (input)="onAssertionInput($index, $event)"
                      />
                      <button
                        type="button"
                        class="dc-icon-btn"
                        [attr.aria-label]="'Remove assertion ' + ($index + 1)"
                        (click)="http.removeAssertion($index)"
                      >
                        <dc-icon name="trash" [size]="13" />
                      </button>
                    </div>
                  }
                  <div class="dc-kv-footer">
                    <button type="button" class="dc-btn-subtle" (click)="http.addAssertion()">
                      <dc-icon name="plus" [size]="12" />
                      <span>Add Assertion</span>
                    </button>
                    @for (sample of quickAssertions; track sample) {
                      <button type="button" class="dc-chip-btn" (click)="http.addAssertion(sample)">
                        + {{ sample }}
                      </button>
                    }
                  </div>
                </div>
              }
            }
          </div>
        </section>

        <section class="dc-pane dc-response-pane" aria-label="Response inspector">
          <div class="dc-response-summary">
            @if (http.response(); as res) {
              <span class="dc-status-badge" [attr.data-bucket]="statusBucket(res.status)">
                {{ res.status }} {{ res.statusText }}
              </span>
              <span class="dc-metric-pill">
                <dc-icon name="clock" [size]="12" tone="muted" />
                <span>{{ res.timing.totalMs }} ms</span>
              </span>
              <span class="dc-metric-pill">{{ formatBytes(res.totalSizeBytes) }}</span>
              <span class="dc-metric-pill">{{ res.httpVersion }}</span>
              @if (res.assertions.length > 0) {
                <span
                  class="dc-metric-pill"
                  [attr.data-tone]="http.failedAssertionsCount() > 0 ? 'danger' : 'success'"
                >
                  {{ http.passedAssertionsCount() }}/{{ res.assertions.length }} assertions
                </span>
              }
            } @else {
              <span class="dc-muted-tag">No response yet - click Send to execute request</span>
            }
          </div>

          <div class="dc-tabbar" role="tablist" aria-label="Response sections">
            @for (tab of responseTabs; track tab.id) {
              <button
                type="button"
                role="tab"
                class="dc-tab-btn"
                [id]="'dc-res-tab-' + tab.id"
                [class.active]="activeResponseTab() === tab.id"
                [attr.aria-selected]="activeResponseTab() === tab.id"
                [attr.aria-controls]="'dc-res-panel-' + tab.id"
                (click)="activeResponseTab.set(tab.id)"
              >
                <span>{{ tab.label }}</span>
                @if (responseTabBadge(tab.id); as badge) {
                  <span class="dc-tab-badge">{{ badge }}</span>
                }
              </button>
            }
          </div>

          <div
            class="dc-pane-body"
            role="tabpanel"
            [id]="'dc-res-panel-' + activeResponseTab()"
            [attr.aria-labelledby]="'dc-res-tab-' + activeResponseTab()"
          >
            @switch (activeResponseTab()) {
              @case ('body') {
                @if (http.response(); as res) {
                  <div class="dc-subbar">
                    <div class="dc-mode-pills" role="group" aria-label="Response body view mode">
                      <button
                        type="button"
                        class="dc-chip-btn"
                        [class.active]="responseBodyMode() === 'pretty'"
                        (click)="responseBodyMode.set('pretty')"
                      >
                        Pretty
                      </button>
                      <button
                        type="button"
                        class="dc-chip-btn"
                        [class.active]="responseBodyMode() === 'raw'"
                        (click)="responseBodyMode.set('raw')"
                      >
                        Raw
                      </button>
                    </div>
                    <span class="dc-muted-tag">{{ res.contentType ?? 'text/plain' }}</span>
                  </div>
                  <pre class="dc-response-body-pre">{{ displayedResponseBody() }}</pre>
                } @else {
                  <div class="dc-empty-state">
                    Send a request to inspect formatted JSON, headers, timing waterfall, and
                    assertions.
                  </div>
                }
              }

              @case ('headers') {
                @if (http.response(); as res) {
                  @if (res.cookies.length > 0) {
                    <div class="dc-subbar">
                      <span class="dc-muted-tag">
                        Cookies received: {{ res.cookies.length }} ({{ res.cookies[0]?.name }})
                      </span>
                    </div>
                  }
                  <div class="dc-grid-wrapper">
                    <dc-data-grid
                      ariaLabel="HTTP response headers"
                      [tableModel]="responseHeadersTableModel()"
                    />
                  </div>
                } @else {
                  <div class="dc-empty-state">No response headers available yet.</div>
                }
              }

              @case ('timing') {
                @if (http.response(); as res) {
                  <div class="dc-timing-panel">
                    @for (seg of timingSegments(); track seg.id) {
                      <div class="dc-timing-row">
                        <span class="dc-timing-label">{{ seg.label }}</span>
                        <div class="dc-timing-track">
                          <div
                            class="dc-timing-bar"
                            [attr.data-phase]="seg.id"
                            [style.margin-left.%]="seg.offsetPct"
                            [style.width.%]="seg.widthPct"
                          ></div>
                        </div>
                        <span class="dc-timing-ms">{{ seg.ms }} ms</span>
                      </div>
                    }
                    <div class="dc-timing-total">
                      <span>Total Duration</span>
                      <strong>{{ res.timing.totalMs }} ms</strong>
                    </div>
                  </div>
                } @else {
                  <div class="dc-empty-state">Send a request to inspect phase-by-phase timing.</div>
                }
              }

              @case ('assertions') {
                @if (http.response(); as res) {
                  @if (res.assertions.length === 0) {
                    <div class="dc-empty-state">
                      No assertions were attached to this request. Add checks in the Assertions tab.
                    </div>
                  } @else {
                    <div class="dc-assertions-list">
                      @for (item of res.assertions; track $index) {
                        <div
                          class="dc-assertion-card"
                          [attr.data-passed]="item.passed ? 'true' : 'false'"
                        >
                          <dc-icon
                            [name]="item.passed ? 'test-pass' : 'test-fail'"
                            [size]="15"
                            [tone]="item.passed ? 'success' : 'danger'"
                          />
                          <div class="dc-assertion-copy">
                            <code class="dc-assertion-expr">{{ item.expression }}</code>
                            <span class="dc-assertion-msg">{{ item.message }}</span>
                          </div>
                        </div>
                      }
                    </div>
                  }
                } @else {
                  <div class="dc-empty-state">
                    Send a request to evaluate post-response assertions.
                  </div>
                }
              }

              @case ('history') {
                <div class="dc-history-bar">
                  <div class="dc-search-wrap">
                    <dc-icon name="search" [size]="13" tone="muted" />
                    <label class="dc-sr-only" for="dc-http-history-filter">Filter history</label>
                    <input
                      id="dc-http-history-filter"
                      type="text"
                      class="dc-input dc-history-search"
                      placeholder="Filter history by URL, method, status..."
                      [value]="historyQuery()"
                      (input)="onHistoryFilterInput($event)"
                    />
                  </div>

                  <div class="dc-compare-controls">
                    <label class="dc-sr-only" for="dc-compare-left">Left response to compare</label>
                    <select
                      id="dc-compare-left"
                      class="dc-select dc-compare-select"
                      [value]="http.compareLeftId() ?? ''"
                      (change)="onCompareLeftChange($event)"
                    >
                      @for (entry of http.history(); track entry.id) {
                        <option [value]="entry.id">{{ formatHistoryLabel(entry) }}</option>
                      }
                    </select>

                    <label class="dc-sr-only" for="dc-compare-right"
                      >Right response to compare</label
                    >
                    <select
                      id="dc-compare-right"
                      class="dc-select dc-compare-select"
                      [value]="http.compareRightId() ?? ''"
                      (change)="onCompareRightChange($event)"
                    >
                      @for (entry of http.history(); track entry.id) {
                        <option [value]="entry.id">{{ formatHistoryLabel(entry) }}</option>
                      }
                    </select>

                    <button
                      type="button"
                      class="dc-btn-primary"
                      [disabled]="!http.selectedComparePair()"
                      (click)="emitCompareTwoResponses()"
                    >
                      <dc-icon name="git-diff" [size]="13" />
                      <span>Compare Two Responses</span>
                    </button>

                    @if (selectedHistoryEntry(); as selected) {
                      <button
                        type="button"
                        class="dc-btn-subtle"
                        (click)="replayHistoryEntry(selected)"
                      >
                        <dc-icon name="play" [size]="12" />
                        <span>Load</span>
                      </button>
                    }

                    <button
                      type="button"
                      class="dc-btn-subtle"
                      [disabled]="http.history().length === 0"
                      (click)="http.clearHistory()"
                    >
                      Clear
                    </button>
                  </div>
                </div>

                @if (filteredHistory().length === 0) {
                  <div class="dc-empty-state">No matching HTTP history entries.</div>
                } @else {
                  <div class="dc-grid-wrapper">
                    <dc-data-grid
                      ariaLabel="HTTP request history"
                      [tableModel]="historyTableModel()"
                      [tableOptions]="historyTableOptions"
                    />
                  </div>
                }
              }
            }
          </div>
        </section>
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
      overflow: hidden;
      background: var(--dc-bg-toolwindow);
      color: var(--dc-text);
      font-family: var(--dc-font-ui);
      font-size: var(--dc-font-size-ui);
    }

    .dc-http-panel {
      display: flex;
      flex-direction: column;
      flex: 1;
      min-height: 0;
      overflow: hidden;
      container-type: inline-size;
    }

    .dc-http-header {
      display: flex;
      flex-wrap: wrap;
      align-items: center;
      justify-content: space-between;
      gap: 4px 6px;
      padding: 4px 8px;
      background: var(--dc-bg-header);
      border-bottom: 1px solid var(--dc-border);
      flex-shrink: 0;
    }

    .dc-http-title-row,
    .dc-env-row,
    .dc-preset-strip,
    .dc-mode-pills,
    .dc-drawer-actions,
    .dc-kv-footer {
      display: flex;
      align-items: center;
      gap: 6px;
      flex-wrap: wrap;
    }

    .dc-http-title {
      display: inline-flex;
      align-items: center;
      gap: 5px;
      font-weight: 600;
      font-size: 12px;
    }

    .dc-env-label,
    .dc-muted-tag,
    .dc-field-label {
      font-size: 11px;
      color: var(--dc-text-muted);
    }

    .dc-request-bar {
      display: flex;
      flex-wrap: wrap;
      align-items: center;
      gap: 5px;
      padding: 4px 8px;
      background: var(--dc-bg-surface);
      border-bottom: 1px solid var(--dc-border-subtle);
      flex-shrink: 0;
    }

    .dc-select,
    .dc-input {
      height: 26px;
      padding: 0 7px;
      border: 1px solid var(--dc-border);
      border-radius: var(--dc-radius-sm);
      background: var(--dc-bg-surface-alt);
      color: var(--dc-text);
      font-size: 12px;
      min-width: 0;
    }

    .dc-select:focus-visible,
    .dc-input:focus-visible,
    .dc-btn:focus-visible,
    .dc-btn-primary:focus-visible,
    .dc-btn-subtle:focus-visible,
    .dc-chip-btn:focus-visible,
    .dc-tab-btn:focus-visible,
    .dc-icon-btn:focus-visible,
    .dc-code-textarea:focus-visible {
      outline: none;
      box-shadow: var(--dc-focus-ring);
    }

    .dc-method-select {
      width: 96px;
      font-family: var(--dc-font-mono);
      font-weight: 700;
      font-size: 11px;
    }

    .dc-method-select[data-method='GET'] {
      color: var(--dc-success);
    }

    .dc-method-select[data-method='POST'],
    .dc-method-select[data-method='PUT'] {
      color: var(--dc-accent);
    }

    .dc-method-select[data-method='PATCH'] {
      color: var(--dc-warning);
    }

    .dc-method-select[data-method='DELETE'] {
      color: var(--dc-danger);
    }

    .dc-method-select[data-method='GRAPHQL'] {
      color: var(--syn-keyword);
    }

    .dc-url-input {
      flex: 1 1 120px;
      min-width: 80px;
      font-family: var(--dc-font-mono);
      font-size: 12px;
    }

    .dc-name-input {
      width: 132px;
      height: 24px;
      font-family: var(--dc-font-mono);
      font-size: 11px;
    }

    .dc-btn,
    .dc-btn-primary,
    .dc-btn-subtle,
    .dc-chip-btn,
    .dc-icon-btn {
      display: inline-flex;
      align-items: center;
      justify-content: center;
      gap: 4px;
      height: 26px;
      padding: 0 8px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface-alt);
      color: var(--dc-text);
      font-size: 11px;
      font-weight: 500;
      cursor: pointer;
      white-space: nowrap;
    }

    .dc-btn:hover:not(:disabled),
    .dc-btn-subtle:hover:not(:disabled),
    .dc-chip-btn:hover:not(:disabled),
    .dc-icon-btn:hover:not(:disabled) {
      background: var(--dc-bg-hover);
    }

    .dc-btn.active,
    .dc-chip-btn.active {
      background: var(--dc-bg-selected);
      border-color: var(--dc-accent);
    }

    .dc-btn-primary {
      background: var(--dc-accent);
      border-color: var(--dc-accent);
      color: var(--dc-accent-fg);
      font-weight: 600;
    }

    .dc-btn-primary:disabled,
    .dc-btn:disabled,
    .dc-btn-subtle:disabled {
      opacity: 0.55;
      cursor: not-allowed;
    }

    .dc-chip-btn {
      height: 22px;
      padding: 0 7px;
      font-size: 11px;
    }

    .dc-icon-btn {
      width: 24px;
      height: 24px;
      padding: 0;
      border-color: transparent;
      background: transparent;
    }

    .dc-snippet-menu-wrap {
      position: relative;
    }

    .dc-snippet-dropdown {
      position: absolute;
      right: 0;
      top: calc(100% + 4px);
      z-index: 20;
      min-width: 164px;
      padding: 4px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface);
      box-shadow: var(--dc-shadow);
      display: flex;
      flex-direction: column;
      gap: 2px;
    }

    .dc-dropdown-item {
      display: flex;
      align-items: center;
      gap: 6px;
      width: 100%;
      padding: 5px 8px;
      border: none;
      border-radius: var(--dc-radius-sm);
      background: transparent;
      color: var(--dc-text);
      font-size: 12px;
      text-align: left;
      cursor: pointer;
    }

    .dc-dropdown-item:hover {
      background: var(--dc-bg-hover);
    }

    .dc-resolved-url-strip {
      display: flex;
      align-items: center;
      gap: 6px;
      padding: 3px 10px;
      background: var(--dc-bg-surface-alt);
      border-bottom: 1px solid var(--dc-border-subtle);
      font-size: 11px;
      flex-shrink: 0;
    }

    .dc-mono-truncate {
      font-family: var(--dc-font-mono);
      overflow: hidden;
      text-overflow: ellipsis;
      white-space: nowrap;
    }

    .dc-error-banner {
      padding: 6px 10px;
      background: var(--ed-diff-removed);
      border-bottom: 1px solid var(--dc-danger);
      color: var(--dc-danger);
      font-size: 12px;
      flex-shrink: 0;
    }

    .dc-inline-drawer {
      display: flex;
      flex-direction: column;
      gap: 6px;
      padding: 8px 10px;
      background: var(--dc-bg-surface-alt);
      border-bottom: 1px solid var(--dc-border);
      flex-shrink: 0;
    }

    .dc-drawer-head {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 8px;
    }

    .dc-drawer-title {
      display: inline-flex;
      align-items: center;
      gap: 6px;
      font-size: 11px;
      font-weight: 600;
    }

    .dc-copied-pill {
      display: inline-flex;
      align-items: center;
      gap: 3px;
      color: var(--dc-success);
      font-weight: 500;
    }

    .dc-code-textarea,
    .dc-snippet-pre,
    .dc-response-body-pre {
      margin: 0;
      padding: 8px;
      border: 1px solid var(--dc-border);
      border-radius: var(--dc-radius-sm);
      background: var(--ed-bg);
      color: var(--ed-text);
      font-family: var(--dc-font-mono);
      font-size: 12px;
      line-height: 1.45;
    }

    .dc-code-textarea {
      width: 100%;
      box-sizing: border-box;
      resize: vertical;
    }

    .dc-snippet-pre {
      max-height: 140px;
      overflow: auto;
      white-space: pre-wrap;
      word-break: break-word;
    }

    .dc-http-split {
      display: grid;
      grid-template-rows: minmax(0, 44%) minmax(0, 1fr);
      flex: 1;
      min-height: 0;
      overflow: hidden;
    }

    .dc-pane {
      display: flex;
      flex-direction: column;
      min-height: 0;
      overflow: hidden;
    }

    .dc-request-pane {
      border-bottom: 2px solid var(--dc-border);
    }

    .dc-tabbar {
      display: flex;
      align-items: center;
      gap: 1px;
      padding: 0 4px;
      background: var(--dc-bg-header);
      border-bottom: 1px solid var(--dc-border-subtle);
      flex-shrink: 0;
      overflow-x: auto;
      scrollbar-width: none;
    }

    .dc-tabbar::-webkit-scrollbar {
      display: none;
    }

    .dc-tab-btn {
      display: inline-flex;
      align-items: center;
      gap: 4px;
      padding: 5px 7px;
      border: none;
      border-bottom: 2px solid transparent;
      background: transparent;
      color: var(--dc-text-muted);
      font-size: 11px;
      font-weight: 600;
      cursor: pointer;
      white-space: nowrap;
      flex-shrink: 0;
    }

    @container (max-width: 340px) {
      .dc-tab-btn {
        padding: 5px 4px;
        gap: 2px;
        font-size: 10px;
      }

      .dc-tab-badge {
        padding: 0 3px;
        font-size: 9px;
      }
    }

    .dc-tab-btn.active {
      color: var(--dc-text);
      border-bottom-color: var(--dc-accent);
    }

    .dc-tab-badge {
      padding: 0 5px;
      border-radius: 999px;
      background: var(--dc-bg-hover);
      color: var(--dc-text-muted);
      font-size: 10px;
      font-family: var(--dc-font-mono);
    }

    .dc-pane-body {
      display: flex;
      flex-direction: column;
      flex: 1;
      min-height: 0;
      overflow: hidden;
      padding: 6px 8px;
      gap: 6px;
      background: var(--dc-bg-surface);
    }

    .dc-kv-list,
    .dc-auth-form,
    .dc-timing-panel,
    .dc-assertions-list {
      display: flex;
      flex-direction: column;
      gap: 6px;
      min-height: 0;
      flex: 1;
      overflow-y: auto;
    }

    .dc-body-editor {
      display: flex;
      flex-direction: column;
      gap: 6px;
      min-height: 0;
      flex: 1;
      overflow: hidden;
    }

    .dc-kv-row {
      display: flex;
      align-items: center;
      gap: 6px;
    }

    .dc-kv-key {
      flex: 0 1 170px;
      font-family: var(--dc-font-mono);
    }

    .dc-kv-val {
      flex: 1 1 auto;
      font-family: var(--dc-font-mono);
    }

    .dc-mono-input {
      font-family: var(--dc-font-mono);
    }

    .dc-subbar,
    .dc-response-summary,
    .dc-history-bar {
      display: flex;
      flex-wrap: wrap;
      align-items: center;
      justify-content: space-between;
      gap: 6px;
      flex-shrink: 0;
    }

    .dc-response-summary {
      justify-content: flex-start;
      padding: 5px 8px;
      background: var(--dc-bg-surface-alt);
      border-bottom: 1px solid var(--dc-border-subtle);
    }

    .dc-status-badge {
      padding: 2px 7px;
      border-radius: var(--dc-radius-sm);
      font-family: var(--dc-font-mono);
      font-size: 11px;
      font-weight: 700;
      background: var(--dc-bg-hover);
      color: var(--dc-text);
    }

    .dc-status-badge[data-bucket='2xx'] {
      background: var(--ed-diff-added);
      color: var(--dc-success);
    }

    .dc-status-badge[data-bucket='3xx'] {
      background: var(--dc-bg-selected);
      color: var(--dc-accent);
    }

    .dc-status-badge[data-bucket='4xx'] {
      background: var(--dc-bg-hover);
      color: var(--dc-warning);
    }

    .dc-status-badge[data-bucket='5xx'] {
      background: var(--ed-diff-removed);
      color: var(--dc-danger);
    }

    .dc-metric-pill {
      display: inline-flex;
      align-items: center;
      gap: 4px;
      padding: 2px 6px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border-subtle);
      background: var(--dc-bg-surface);
      font-size: 11px;
      font-family: var(--dc-font-mono);
      color: var(--dc-text-muted);
    }

    .dc-metric-pill[data-tone='success'] {
      color: var(--dc-success);
    }

    .dc-metric-pill[data-tone='danger'] {
      color: var(--dc-danger);
    }

    .dc-grow-textarea,
    .dc-response-body-pre {
      flex: 1;
      min-height: 0;
      overflow: auto;
      resize: none;
    }

    .dc-field {
      display: flex;
      flex-direction: column;
      gap: 3px;
    }

    .dc-two-col {
      display: grid;
      grid-template-columns: repeat(2, minmax(0, 1fr));
      gap: 8px;
    }

    .dc-three-col {
      display: grid;
      grid-template-columns: repeat(3, minmax(0, 1fr));
      gap: 8px;
    }

    .dc-auth-hint {
      display: flex;
      align-items: center;
      gap: 6px;
      font-size: 11px;
      color: var(--dc-text-muted);
    }

    .dc-timing-row {
      display: grid;
      grid-template-columns: 78px 1fr 56px;
      align-items: center;
      gap: 8px;
      font-size: 11px;
    }

    .dc-timing-label {
      color: var(--dc-text-muted);
      font-weight: 500;
    }

    .dc-timing-track {
      height: 12px;
      border-radius: var(--dc-radius-sm);
      background: var(--dc-bg-surface-alt);
      border: 1px solid var(--dc-border-subtle);
      overflow: hidden;
    }

    .dc-timing-bar {
      height: 100%;
      min-width: 3px;
      border-radius: var(--dc-radius-sm);
      background: var(--dc-accent);
    }

    .dc-timing-bar[data-phase='dns'] {
      background: var(--syn-type);
    }

    .dc-timing-bar[data-phase='connect'] {
      background: var(--dc-warning);
    }

    .dc-timing-bar[data-phase='tls'] {
      background: var(--syn-keyword);
    }

    .dc-timing-bar[data-phase='ttfb'] {
      background: var(--dc-accent);
    }

    .dc-timing-bar[data-phase='transfer'] {
      background: var(--dc-success);
    }

    .dc-timing-ms {
      text-align: right;
      font-family: var(--dc-font-mono);
    }

    .dc-timing-total {
      display: flex;
      justify-content: space-between;
      padding-top: 6px;
      border-top: 1px solid var(--dc-border-subtle);
      font-size: 12px;
    }

    .dc-assertion-card {
      display: flex;
      align-items: flex-start;
      gap: 8px;
      padding: 6px 8px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border-subtle);
      background: var(--dc-bg-surface-alt);
    }

    .dc-assertion-card[data-passed='false'] {
      border-color: var(--dc-danger);
      background: var(--ed-diff-removed);
    }

    .dc-assertion-copy {
      display: flex;
      flex-direction: column;
      gap: 2px;
      min-width: 0;
    }

    .dc-assertion-expr {
      font-family: var(--dc-font-mono);
      font-size: 11px;
      font-weight: 600;
    }

    .dc-assertion-msg {
      font-size: 11px;
      color: var(--dc-text-muted);
    }

    .dc-search-wrap,
    .dc-compare-controls {
      display: flex;
      align-items: center;
      gap: 6px;
      flex-wrap: wrap;
    }

    .dc-history-search {
      flex: 1 1 120px;
      min-width: 80px;
      max-width: 210px;
      height: 24px;
    }

    .dc-compare-select {
      max-width: 170px;
      height: 24px;
      font-size: 11px;
    }

    .dc-grid-wrapper {
      flex: 1;
      min-height: 0;
      position: relative;
      overflow: hidden;
      border: 1px solid var(--dc-border-subtle);
      border-radius: var(--dc-radius-sm);
    }

    .dc-empty-state {
      padding: 18px 12px;
      text-align: center;
      color: var(--dc-text-muted);
      font-size: 12px;
    }

    .dc-sr-only {
      position: absolute;
      width: 1px;
      height: 1px;
      padding: 0;
      margin: -1px;
      overflow: hidden;
      clip: rect(0, 0, 0, 0);
      white-space: nowrap;
      border: 0;
    }
  `,
})
export class HttpClientPanelComponent {
  readonly http = inject(HttpClientService);

  readonly workspaceRoot = input<string>('');
  readonly autoInitialize = input<boolean>(true);
  private readonly snippetMenuWrapRef = viewChild<ElementRef<HTMLElement>>('snippetMenuWrap');
  readonly compareResponsesRequested = output<HttpCompareResponsesEvent>();
  readonly snippetCopied = output<{
    readonly language: CodeSnippetLanguage;
    readonly snippet: string;
  }>();

  readonly methods = HTTP_METHODS;
  readonly requestTabs = REQUEST_TABS;
  readonly responseTabs = RESPONSE_TABS;
  readonly snippetOptions = SNIPPET_OPTIONS;
  readonly bodyModes = BODY_MODES;
  readonly quickAssertions = QUICK_ASSERTIONS;

  readonly activeRequestTab = signal<HttpRequestTabId>('headers');
  readonly activeResponseTab = signal<HttpResponseTabId>('body');
  readonly responseBodyMode = signal<'pretty' | 'raw'>('pretty');
  readonly curlDrawerOpen = signal<boolean>(false);
  readonly curlInput = signal<string>('');
  readonly snippetMenuOpen = signal<boolean>(false);
  readonly copiedNotice = signal<boolean>(false);
  readonly historyQuery = signal<string>('');
  readonly selectedHistoryId = signal<string | null>(null);

  readonly displayedResponseBody = computed<string>(() => {
    const res = this.http.response();
    if (!res) {
      return '';
    }
    if (this.responseBodyMode() === 'raw') {
      return res.body;
    }
    return formatJsonIfValid(res.body).formatted;
  });

  readonly timingSegments = computed<readonly TimingSegmentView[]>(() => {
    const timing = this.http.response()?.timing;
    if (!timing) {
      return [];
    }
    const denom = Math.max(timing.totalMs, 1);
    const phases: readonly {
      readonly id: TimingSegmentView['id'];
      readonly label: string;
      readonly ms: number;
    }[] = [
      { id: 'dns', label: 'DNS', ms: timing.dnsMs },
      { id: 'connect', label: 'Connect', ms: timing.connectMs },
      { id: 'tls', label: 'TLS', ms: timing.tlsMs },
      { id: 'ttfb', label: 'TTFB', ms: timing.ttfbMs },
      { id: 'transfer', label: 'Transfer', ms: timing.transferMs },
    ];

    let cursorMs = 0;
    return phases.map((phase) => {
      const offsetPct = Math.min(100, (cursorMs / denom) * 100);
      const widthPct = phase.ms > 0 ? Math.max(3, (phase.ms / denom) * 100) : 0;
      cursorMs += phase.ms;
      return {
        id: phase.id,
        label: phase.label,
        ms: phase.ms,
        offsetPct,
        widthPct,
      };
    });
  });

  readonly responseHeadersTableModel = computed<TableModelIf>(() => {
    const headers = this.http.response()?.headers ?? [];
    const rows = headers.map((h) => ({
      name: h.name,
      value: h.value,
    }));
    return TableFactory.createTableModel({
      rows,
      columnDefs: [
        ColumnDef.create({ property: 'name', headerLabel: 'Header', width: px180 }),
        ColumnDef.create({ property: 'value', headerLabel: 'Value', width: px220 }),
      ],
    });
  });

  readonly filteredHistory = computed<readonly HttpHistoryEntry[]>(() => {
    const query = this.historyQuery().trim().toLowerCase();
    const entries = this.http.history();
    if (!query) {
      return entries;
    }
    return entries.filter(
      (e) =>
        e.url.toLowerCase().includes(query) ||
        e.method.toLowerCase().includes(query) ||
        String(e.status).includes(query) ||
        (e.environment ?? '').toLowerCase().includes(query) ||
        (e.requestName ?? '').toLowerCase().includes(query),
    );
  });

  readonly selectedHistoryEntry = computed<HttpHistoryEntry | null>(() => {
    const id = this.selectedHistoryId();
    const list = this.filteredHistory();
    return list.find((e) => e.id === id) ?? list[0] ?? null;
  });

  readonly historyTableModel = computed<TableModelIf>(() => {
    const rows = this.filteredHistory().map((e) => ({
      time: e.timestamp.slice(11, 19),
      method: e.method,
      status: `${e.status}`,
      url: e.url,
      duration: `${e.durationMs} ms`,
      size: formatHttpBytes(e.responseSizeBytes),
      env: e.environment ?? '-',
    }));
    return TableFactory.createTableModel({
      rows,
      columnDefs: [
        ColumnDef.create({ property: 'time', headerLabel: 'Time', width: px80 }),
        ColumnDef.create({ property: 'method', headerLabel: 'Method', width: px80 }),
        ColumnDef.create({ property: 'status', headerLabel: 'Status', width: px70 }),
        ColumnDef.create({ property: 'url', headerLabel: 'URL', width: px220 }),
        ColumnDef.create({ property: 'duration', headerLabel: 'Duration', width: px90 }),
        ColumnDef.create({ property: 'size', headerLabel: 'Size', width: px90 }),
        ColumnDef.create({ property: 'env', headerLabel: 'Env', width: px100 }),
      ],
    });
  });

  readonly historyTableOptions: Partial<TableOptions> = this.createHistorySelectionOptions();

  constructor() {
    onGlobalPointerDown((event) => this.onDocumentPointerDown(event));
    effect(() => {
      const root = this.workspaceRoot().trim();
      if (this.autoInitialize()) {
        void this.http.initialize(root || null);
      }
    });
  }

  onGlobalEscape(event: Event): void {
    if (!this.snippetMenuOpen()) {
      return;
    }
    event.preventDefault();
    event.stopPropagation();
    this.snippetMenuOpen.set(false);
  }

  onDocumentPointerDown(event: Event): void {
    if (!this.snippetMenuOpen()) {
      return;
    }
    const target = event.target;
    const wrap = this.snippetMenuWrapRef()?.nativeElement;
    if (target instanceof Node && wrap?.contains(target)) {
      return;
    }
    this.snippetMenuOpen.set(false);
  }

  formatBytes(bytes: number): string {
    return formatHttpBytes(bytes);
  }

  statusBucket(status: number): '2xx' | '3xx' | '4xx' | '5xx' {
    if (status >= 500) {
      return '5xx';
    }
    if (status >= 400) {
      return '4xx';
    }
    if (status >= 300) {
      return '3xx';
    }
    return '2xx';
  }

  requestTabBadge(tabId: HttpRequestTabId): string | null {
    const draft = this.http.draft();
    switch (tabId) {
      case 'headers': {
        const count = draft.headers.filter((h) => h.enabled && h.name.trim().length > 0).length;
        return count > 0 ? String(count) : null;
      }
      case 'body':
        return draft.bodyMode !== 'none' ? draft.bodyMode.toUpperCase() : null;
      case 'auth':
        return draft.auth.kind !== 'none' ? draft.auth.kind : null;
      case 'assertions':
        return draft.assertions.length > 0 ? String(draft.assertions.length) : null;
    }
  }

  responseTabBadge(tabId: HttpResponseTabId): string | null {
    const res = this.http.response();
    switch (tabId) {
      case 'body':
        return res?.isJson ? 'JSON' : null;
      case 'headers':
        return res ? String(res.headers.length) : null;
      case 'timing':
        return res ? `${res.timing.totalMs}ms` : null;
      case 'assertions':
        return res && res.assertions.length > 0
          ? `${this.http.passedAssertionsCount()}/${res.assertions.length}`
          : null;
      case 'history':
        return this.http.history().length > 0 ? String(this.http.history().length) : null;
    }
  }

  snippetLanguageLabel(lang: CodeSnippetLanguage): string {
    return SNIPPET_OPTIONS.find((o) => o.language === lang)?.label ?? lang;
  }

  formatHistoryLabel(entry: HttpHistoryEntry): string {
    const shortUrl = entry.url.replace(/^https?:\/\/[^/]+/, '') || entry.url;
    return `${entry.method} ${entry.status} ${shortUrl}`;
  }

  applyPreset(preset: HttpPresetId): void {
    this.http.loadPreset(preset);
    if (preset === 'graphql' || preset === 'login') {
      this.activeRequestTab.set('body');
    } else {
      this.activeRequestTab.set('headers');
    }
  }

  async sendCurrentRequest(): Promise<void> {
    const res = await this.http.sendRequest();
    if (res && this.activeResponseTab() === 'history') {
      this.activeResponseTab.set('body');
    }
  }

  toggleCurlDrawer(): void {
    this.snippetMenuOpen.set(false);
    this.curlDrawerOpen.update((v) => !v);
  }

  toggleSnippetMenu(): void {
    this.snippetMenuOpen.update((v) => !v);
  }

  fillSampleCurl(): void {
    this.curlInput.set(
      "curl -X POST '{{baseUrl}}/items' -H 'Content-Type: application/json' -H 'Authorization: Bearer {{login.response.body.token}}' -d '{\"title\":\"Ship HTTP Client\"}'",
    );
  }

  async importPastedCurl(): Promise<void> {
    const ok = await this.http.importCurl(this.curlInput());
    if (ok) {
      this.curlDrawerOpen.set(false);
      this.curlInput.set('');
    }
  }

  async copySnippetAs(language: CodeSnippetLanguage): Promise<void> {
    this.snippetMenuOpen.set(false);
    const snippet = await this.http.generateSnippet(language);
    this.copiedNotice.set(true);
    if (typeof navigator !== 'undefined' && navigator.clipboard?.writeText) {
      try {
        await navigator.clipboard.writeText(snippet);
      } catch {
        // Clipboard permission unavailable in headless or non-secure contexts.
      }
    }
    this.snippetCopied.emit({ language, snippet });
  }

  emitCompareTwoResponses(): void {
    const pair = this.http.selectedComparePair();
    if (pair) {
      this.compareResponsesRequested.emit(pair);
    }
  }

  replayHistoryEntry(entry: HttpHistoryEntry): void {
    this.http.loadFromHistoryEntry(entry);
    this.activeRequestTab.set('headers');
  }

  onEnvironmentChange(event: Event): void {
    const value = (event.target as HTMLSelectElement).value;
    this.http.selectEnvironment(value);
  }

  onMethodChange(event: Event): void {
    const value = (event.target as HTMLSelectElement).value as HttpMethod;
    this.http.setMethod(value);
  }

  onUrlInput(event: Event): void {
    this.http.setUrl((event.target as HTMLInputElement).value);
  }

  onRequestNameInput(event: Event): void {
    this.http.setRequestName((event.target as HTMLInputElement).value);
  }

  onCurlInput(event: Event): void {
    this.curlInput.set((event.target as HTMLTextAreaElement).value);
  }

  onHeaderEnabledChange(index: number, event: Event): void {
    this.http.updateHeader(index, { enabled: (event.target as HTMLInputElement).checked });
  }

  onHeaderNameInput(index: number, event: Event): void {
    this.http.updateHeader(index, { name: (event.target as HTMLInputElement).value });
  }

  onHeaderValueInput(index: number, event: Event): void {
    this.http.updateHeader(index, { value: (event.target as HTMLInputElement).value });
  }

  onBodyInput(event: Event): void {
    this.http.setBody((event.target as HTMLTextAreaElement).value);
  }

  onGraphqlVariablesInput(event: Event): void {
    this.http.setGraphqlVariables((event.target as HTMLTextAreaElement).value);
  }

  onAuthKindChange(event: Event): void {
    const kind = (event.target as HTMLSelectElement).value as HttpAuthKind;
    this.http.setAuth({ kind });
  }

  onBearerTokenInput(event: Event): void {
    this.http.setAuth({ bearerToken: (event.target as HTMLInputElement).value });
  }

  onBasicUserInput(event: Event): void {
    this.http.setAuth({ username: (event.target as HTMLInputElement).value });
  }

  onBasicPassInput(event: Event): void {
    this.http.setAuth({ password: (event.target as HTMLInputElement).value });
  }

  onApiKeyNameInput(event: Event): void {
    this.http.setAuth({ apiKeyName: (event.target as HTMLInputElement).value });
  }

  onApiKeyValueInput(event: Event): void {
    this.http.setAuth({ apiKeyValue: (event.target as HTMLInputElement).value });
  }

  onApiKeyPlacementChange(event: Event): void {
    const apiKeyIn = (event.target as HTMLSelectElement).value as HttpApiKeyPlacement;
    this.http.setAuth({ apiKeyIn });
  }

  onAssertionInput(index: number, event: Event): void {
    this.http.updateAssertion(index, (event.target as HTMLInputElement).value);
  }

  onHistoryFilterInput(event: Event): void {
    this.historyQuery.set((event.target as HTMLInputElement).value);
  }

  onCompareLeftChange(event: Event): void {
    this.http.setCompareLeft((event.target as HTMLSelectElement).value || null);
  }

  onCompareRightChange(event: Event): void {
    this.http.setCompareRight((event.target as HTMLSelectElement).value || null);
  }

  private createHistorySelectionOptions(): Partial<TableOptions> {
    const selectionModel = new SelectionModel('row', 'single');
    selectionModel.addEventSelectionChangedListener({
      onSelectionChanged: () => {
        const indices = selectionModel.getMergedRowIndices();
        if (indices.length > 0) {
          const entry = this.filteredHistory()[indices[0]];
          if (entry) {
            this.selectedHistoryId.set(entry.id);
          }
        }
      },
    });
    return {
      getSelectionModel: () => selectionModel,
    };
  }
}
