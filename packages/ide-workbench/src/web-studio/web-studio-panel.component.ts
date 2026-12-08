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
import {
  DataGridComponent,
  DcIconComponent,
  DcIconName,
  DcIconTone,
  handleRovingTablistKeydown,
} from '@dev-commander/ui-kit';
import {
  ColumnDef,
  SelectionModel,
  TableFactory,
  TableModelIf,
  TableOptions,
  px140,
  px180,
  px70,
  px80,
  px90,
} from '@guiexpert/table';
import {
  ApiExplorerEndpoint,
  ApiExplorerProtocol,
  ComponentStoryProp,
  DevToolsBoxModelKey,
  DevToolsConsoleLevel,
  DevToolsNetworkRow,
  DevToolsSubTab,
  WebStudioHttpRequestEvent,
  WebStudioLocationEvent,
  WebStudioTab,
} from './web-studio.models';
import { WebStudioService } from './web-studio.service';

interface WebStudioTabDescriptor {
  readonly id: WebStudioTab;
  readonly label: string;
  readonly icon: DcIconName;
}

const STUDIO_TABS: readonly WebStudioTabDescriptor[] = [
  { id: 'preview', label: 'Live Preview', icon: 'globe' },
  { id: 'components', label: 'Components', icon: 'palette' },
  { id: 'devtools', label: 'DevTools', icon: 'code' },
  { id: 'apiExplorer', label: 'API Explorer', icon: 'braces' },
];

const DEVTOOLS_SUBTABS: readonly { readonly id: DevToolsSubTab; readonly label: string }[] = [
  { id: 'console', label: 'Console' },
  { id: 'network', label: 'Network' },
  { id: 'domCss', label: 'DOM & CSS' },
];

const CONSOLE_LEVELS: readonly ('all' | DevToolsConsoleLevel)[] = [
  'all',
  'log',
  'info',
  'warn',
  'error',
];

const API_PROTOCOLS: readonly {
  readonly id: 'all' | ApiExplorerProtocol;
  readonly label: string;
}[] = [
  { id: 'all', label: 'All' },
  { id: 'openapi3', label: 'OpenAPI 3' },
  { id: 'graphql', label: 'GraphQL' },
];

@Component({
  selector: 'dc-web-studio-panel',
  imports: [DataGridComponent, DcIconComponent],
  host: {
    class: 'dc-web-studio-panel-host',
  },
  template: `
    <section class="dc-ws-panel" aria-label="Frontend Web Studio">
      <header class="dc-ws-header">
        <div class="dc-ws-title-group">
          <dc-icon name="globe" [size]="14" tone="accent" />
          <span class="dc-ws-title">Web Studio</span>
          <span class="dc-ws-pill" [attr.data-live]="studio.cdpConnected() ? 'on' : 'off'">
            CDP: {{ studio.cdpConnected() ? 'Connected' : 'Offline' }}
          </span>
          <span
            class="dc-ws-demo-badge"
            [title]="
              studio.cdpConnected() || studio.staticServerRunning()
                ? 'Live loopback server / CDP session active'
                : 'Attach to Chrome/Dev Server or start the built-in static live-reload server'
            "
          >
            {{ studio.cdpConnected() || studio.staticServerRunning() ? 'Live' : 'Idle' }}
          </span>
        </div>

        <div class="dc-ws-tabs" role="tablist" aria-label="Web Studio sections">
          @for (tab of tabs; track tab.id) {
            <button
              type="button"
              role="tab"
              class="dc-ws-tab"
              [id]="'dc-ws-tab-' + tab.id"
              [attr.aria-selected]="activeTab() === tab.id"
              [attr.tabindex]="activeTab() === tab.id ? 0 : -1"
              (click)="activeTab.set(tab.id)"
              (keydown)="onTabsKeydown($event)"
            >
              <dc-icon [name]="tab.icon" [size]="12" />
              <span>{{ tab.label }}</span>
              <span class="dc-ws-badge">{{ tabBadge(tab.id) }}</span>
            </button>
          }
        </div>

        <div class="dc-ws-header-actions">
          <button
            type="button"
            class="dc-ws-chip"
            (click)="onDiscoverCdp()"
            title="Discover Chrome/Edge/Node CDP targets on 127.0.0.1:9222"
          >
            <dc-icon name="network" [size]="11" />
            <span>{{ studio.cdpConnected() ? 'CDP Active' : 'Attach CDP :9222' }}</span>
          </button>
          <button
            type="button"
            class="dc-ws-chip"
            [class.active]="studio.staticServerRunning()"
            [attr.aria-pressed]="studio.staticServerRunning()"
            (click)="studio.toggleStaticServer()"
          >
            <dc-icon [name]="studio.staticServerRunning() ? 'stop' : 'play'" [size]="11" />
            <span>{{ studio.staticServerRunning() ? 'Server On' : 'Static Server' }}</span>
          </button>
        </div>
      </header>

      <div class="dc-ws-body" role="tabpanel" [attr.aria-labelledby]="'dc-ws-tab-' + activeTab()">
        @switch (activeTab()) {
          @case ('preview') {
            <div class="dc-ws-toolbar">
              <label class="dc-ws-sr" for="dc-ws-target-select">Detected local server</label>
              <select
                id="dc-ws-target-select"
                class="dc-ws-select"
                [value]="activeTargetId()"
                (change)="onTargetSelect($event)"
              >
                @for (target of studio.previewTargets(); track target.id) {
                  <option [value]="target.id">
                    {{ target.label }} {{ target.running ? '' : '(stopped)' }}
                  </option>
                }
              </select>

              <label class="dc-ws-sr" for="dc-ws-url-input">Live preview URL</label>
              <input
                id="dc-ws-url-input"
                type="text"
                class="dc-ws-input dc-ws-mono"
                [value]="urlDraft()"
                (input)="onUrlInput($event)"
                (keydown.enter)="applyPreviewUrl()"
              />
              <button type="button" class="dc-ws-btn" (click)="applyPreviewUrl()">Go</button>
              <button
                type="button"
                class="dc-ws-btn"
                title="Reload preview"
                aria-label="Reload live preview"
                (click)="studio.reloadPreview()"
              >
                <dc-icon name="refresh" [size]="12" />
              </button>
            </div>

            <div class="dc-ws-toolbar">
              <div class="dc-ws-row" role="group" aria-label="Responsive device presets">
                @for (preset of studio.devicePresets; track preset.id) {
                  <button
                    type="button"
                    class="dc-ws-chip"
                    [class.active]="studio.selectedPresetId() === preset.id"
                    [attr.aria-pressed]="studio.selectedPresetId() === preset.id"
                    (click)="studio.selectDevicePreset(preset.id)"
                  >
                    {{ preset.name }}
                  </button>
                }
              </div>

              <div class="dc-ws-row dc-ws-push-right">
                <button
                  type="button"
                  class="dc-ws-chip"
                  [class.active]="studio.rotated()"
                  [attr.aria-pressed]="studio.rotated()"
                  (click)="studio.toggleRotate()"
                >
                  <dc-icon name="refresh" [size]="11" />
                  <span>Rotate</span>
                </button>
                <button
                  type="button"
                  class="dc-ws-btn"
                  aria-label="Zoom out preview"
                  (click)="studio.adjustZoom(-10)"
                >
                  <dc-icon name="zoom-out" [size]="12" />
                </button>
                <span class="dc-ws-mono">{{ studio.previewZoom() }}%</span>
                <button
                  type="button"
                  class="dc-ws-btn"
                  aria-label="Zoom in preview"
                  (click)="studio.adjustZoom(10)"
                >
                  <dc-icon name="zoom-in" [size]="12" />
                </button>
              </div>
            </div>

            <div class="dc-ws-stage-scroll">
              <div class="dc-ws-device-frame" [style.max-width.px]="scaledFrameWidth()">
                <div class="dc-ws-device-bar">
                  <span class="dc-ws-mono">{{ studio.activePreviewUrl() }}</span>
                  <span class="dc-ws-tag">
                    {{ studio.effectiveViewport().width }}x{{
                      studio.effectiveViewport().height
                    }}
                    @{{ studio.selectedDevicePreset().dpr }}x
                  </span>
                  <span class="dc-ws-tag">Reload #{{ studio.previewReloadCount() }}</span>
                </div>
                <div class="dc-ws-device-canvas">
                  @if (safePreviewIframeUrl()) {
                    <iframe
                      #previewFrame
                      class="dc-ws-live-iframe"
                      title="Dev Commander Live Web Preview"
                      [style.height.px]="scaledFrameHeight()"
                      sandbox="allow-scripts allow-forms allow-same-origin allow-popups"
                    ></iframe>
                  } @else {
                    <div class="dc-ws-mock-hero">
                      <span class="dc-ws-strong">
                        {{
                          studio.isDesktopBacked
                            ? 'Attach to Chrome / Dev Server or Start Live-Reload Server'
                            : 'Responsive Live Preview Surface'
                        }}
                      </span>
                      <p class="dc-ws-muted">
                        @if (studio.isDesktopBacked) {
                          Start the built-in loopback static server (SSE live reload) or enter a
                          local dev-server URL (<code>http://127.0.0.1:*</code> /
                          <code>http://localhost:*</code>). To stream live Console/Network/DOM,
                          launch Chrome with <code>--remote-debugging-port=9222</code> and click
                          Attach CDP.
                        } @else {
                          Device: {{ studio.selectedDevicePreset().name }}
                          {{ studio.rotated() ? '(Landscape)' : '(Portrait / Standard)' }}.
                        }
                      </p>
                      <div class="dc-ws-row">
                        <button
                          type="button"
                          class="dc-ws-btn dc-ws-btn-accent"
                          (click)="studio.toggleStaticServer()"
                        >
                          <dc-icon name="play" [size]="12" />
                          <span>Start Static Live-Reload Server</span>
                        </button>
                        <button type="button" class="dc-ws-btn" (click)="onDiscoverCdp()">
                          <dc-icon name="network" [size]="12" />
                          <span>Discover CDP :9222</span>
                        </button>
                        <button type="button" class="dc-ws-btn" (click)="openDomInspector()">
                          <dc-icon name="layers" [size]="12" />
                          <span>Inspect DOM &amp; CSS</span>
                        </button>
                      </div>
                      @if (studio.discoveredCdpTargets().length > 0) {
                        <div class="dc-ws-row">
                          @for (t of studio.discoveredCdpTargets(); track t.id) {
                            <button
                              type="button"
                              class="dc-ws-chip"
                              (click)="studio.connectCdp(t.webSocketDebuggerUrl)"
                            >
                              Attach: {{ t.title || t.url }}
                            </button>
                          }
                        </div>
                      }
                    </div>
                  }
                </div>
              </div>
            </div>
          }

          @case ('components') {
            <div class="dc-ws-toolbar">
              <label class="dc-ws-muted" for="dc-ws-theme-select">Preview Theme:</label>
              <select
                id="dc-ws-theme-select"
                class="dc-ws-select"
                [value]="studio.previewThemeId()"
                (change)="onPreviewThemeChange($event)"
              >
                @for (theme of studio.previewThemes; track theme.id) {
                  <option [value]="theme.id">{{ theme.label }}</option>
                }
              </select>

              <span class="dc-ws-tag">
                WCAG AA {{ studio.selectedStory().wcagContrastRatio }}:1
              </span>

              <button
                type="button"
                class="dc-ws-btn dc-ws-push-right"
                (click)="
                  emitLocation(
                    studio.selectedStory().filePath,
                    studio.selectedStory().line,
                    studio.selectedStory().componentName
                  )
                "
              >
                <dc-icon name="external-link" [size]="12" />
                <span>Open Source</span>
              </button>
            </div>

            <div class="dc-ws-split">
              <div class="dc-ws-sidebar" role="listbox" aria-label="Component stories">
                @for (story of studio.stories(); track story.id) {
                  <button
                    type="button"
                    role="option"
                    class="dc-ws-list-btn"
                    [class.selected]="studio.selectedStory().id === story.id"
                    [attr.aria-selected]="studio.selectedStory().id === story.id"
                    (click)="studio.selectStory(story.id)"
                  >
                    <span class="dc-ws-strong">{{ story.componentName }}</span>
                    <span class="dc-ws-muted">{{ story.framework }} - {{ story.relPath }}</span>
                  </button>
                }
              </div>

              <div class="dc-ws-detail">
                <div class="dc-ws-story-stage" [attr.data-preview-theme]="studio.previewThemeId()">
                  <div class="dc-ws-story-badge">
                    <span>{{ studio.selectedStory().componentName }}</span>
                    <span class="dc-ws-tag">{{ studio.previewThemeId() }}</span>
                  </div>
                  <p class="dc-ws-muted">{{ studio.selectedStory().description }}</p>
                  <div class="dc-ws-story-preview-box">
                    @for (prop of studio.selectedStory().props; track prop.name) {
                      <span class="dc-ws-tag">{{ prop.name }}={{ prop.value }}</span>
                    }
                  </div>
                </div>

                <div class="dc-ws-props-list">
                  <div class="dc-ws-pane-head">
                    <span class="dc-ws-strong">Interactive Props</span>
                  </div>
                  @for (prop of studio.selectedStory().props; track prop.name) {
                    <div class="dc-ws-prop-row">
                      <label class="dc-ws-mono" [attr.for]="'dc-ws-prop-' + prop.name">
                        {{ prop.name }}
                      </label>
                      @switch (prop.kind) {
                        @case ('boolean') {
                          <input
                            [id]="'dc-ws-prop-' + prop.name"
                            type="checkbox"
                            [checked]="isPropChecked(prop)"
                            (change)="onStoryBoolProp(prop.name, $event)"
                          />
                        }
                        @case ('number') {
                          <input
                            [id]="'dc-ws-prop-' + prop.name"
                            type="number"
                            class="dc-ws-input dc-ws-input-sm"
                            [value]="prop.value"
                            (input)="onStoryNumberProp(prop.name, $event)"
                          />
                        }
                        @case ('enum') {
                          <select
                            [id]="'dc-ws-prop-' + prop.name"
                            class="dc-ws-select"
                            [value]="prop.value"
                            (change)="onStoryStringProp(prop.name, $event)"
                          >
                            @for (opt of prop.options ?? []; track opt) {
                              <option [value]="opt">{{ opt }}</option>
                            }
                          </select>
                        }
                        @default {
                          <input
                            [id]="'dc-ws-prop-' + prop.name"
                            type="text"
                            class="dc-ws-input"
                            [value]="prop.value"
                            (input)="onStoryStringProp(prop.name, $event)"
                          />
                        }
                      }
                    </div>
                  }
                </div>
              </div>
            </div>
          }

          @case ('devtools') {
            <div class="dc-ws-subtabs" role="tablist" aria-label="Browser DevTools tabs">
              @for (sub of devToolsSubTabs; track sub.id) {
                <button
                  type="button"
                  role="tab"
                  class="dc-ws-chip"
                  [class.active]="activeDevToolsTab() === sub.id"
                  [attr.aria-selected]="activeDevToolsTab() === sub.id"
                  (click)="activeDevToolsTab.set(sub.id)"
                >
                  {{ sub.label }}
                </button>
              }
            </div>

            @switch (activeDevToolsTab()) {
              @case ('console') {
                <div class="dc-ws-toolbar">
                  <div class="dc-ws-row" role="group" aria-label="Console level filter">
                    @for (lvl of consoleLevels; track lvl) {
                      <button
                        type="button"
                        class="dc-ws-chip"
                        [class.active]="studio.consoleLevelFilter() === lvl"
                        [attr.aria-pressed]="studio.consoleLevelFilter() === lvl"
                        (click)="studio.setConsoleLevelFilter(lvl)"
                      >
                        {{ lvl === 'all' ? 'All' : lvl }}
                      </button>
                    }
                  </div>
                  <label class="dc-ws-sr" for="dc-ws-con-filter">Filter console output</label>
                  <input
                    id="dc-ws-con-filter"
                    type="search"
                    class="dc-ws-input"
                    placeholder="Filter console messages..."
                    [value]="studio.consoleSearchQuery()"
                    (input)="onConsoleSearch($event)"
                  />
                  <button type="button" class="dc-ws-btn" (click)="studio.clearConsole()">
                    <dc-icon name="trash" [size]="12" />
                    <span>Clear</span>
                  </button>
                </div>

                <div class="dc-ws-console-list" role="log" aria-label="Browser console output">
                  @for (row of studio.filteredConsoleRows(); track row.id) {
                    <div class="dc-ws-console-row" [attr.data-level]="row.level">
                      <dc-icon
                        [name]="consoleIcon(row.level)"
                        [size]="12"
                        [tone]="consoleTone(row.level)"
                      />
                      <span class="dc-ws-mono dc-ws-muted">{{ row.timestamp }}</span>
                      <div class="dc-ws-console-copy">
                        <span class="dc-ws-mono">{{ row.message }}</span>
                        @if (row.objectPreview) {
                          <code class="dc-ws-code-inline">{{ row.objectPreview }}</code>
                        }
                        @if (row.stackFrames.length > 0) {
                          <div class="dc-ws-row">
                            @for (frame of row.stackFrames; track $index) {
                              <button
                                type="button"
                                class="dc-ws-link-btn"
                                (click)="
                                  emitLocation(
                                    frame.filePath,
                                    frame.line,
                                    frame.functionName,
                                    frame.column
                                  )
                                "
                              >
                                {{ frame.functionName }} ({{ frame.relPath }}:{{ frame.line }})
                              </button>
                            }
                          </div>
                        }
                      </div>
                    </div>
                  }
                </div>

                <form class="dc-ws-toolbar" (submit)="submitRepl($event)">
                  <dc-icon name="terminal" [size]="12" tone="accent" />
                  <label class="dc-ws-sr" for="dc-ws-repl">JavaScript console REPL</label>
                  <input
                    id="dc-ws-repl"
                    type="text"
                    class="dc-ws-input dc-ws-mono"
                    placeholder="Evaluate JS in preview (e.g. location.href, window.innerWidth)..."
                    [value]="replDraft()"
                    (input)="onReplInput($event)"
                  />
                  <button type="submit" class="dc-ws-btn dc-ws-btn-accent">Eval</button>
                </form>
              }

              @case ('network') {
                <div class="dc-ws-toolbar">
                  <label class="dc-ws-sr" for="dc-ws-net-filter">Filter network requests</label>
                  <input
                    id="dc-ws-net-filter"
                    type="search"
                    class="dc-ws-input"
                    placeholder="Filter URL, method, status..."
                    [value]="studio.networkFilterQuery()"
                    (input)="onNetworkFilter($event)"
                  />
                  @if (!studio.isDesktopRuntime()) {
                    <button
                      type="button"
                      class="dc-ws-btn"
                      (click)="studio.simulateNetworkRequest()"
                    >
                      <dc-icon name="refresh" [size]="12" />
                      <span>Capture Ping</span>
                    </button>
                  }
                  @if (studio.selectedNetworkRow(); as netRow) {
                    <button
                      type="button"
                      class="dc-ws-btn dc-ws-btn-accent"
                      (click)="openNetworkInHttpClient(netRow)"
                    >
                      <dc-icon name="send" [size]="12" />
                      <span>Open in HTTP Client</span>
                    </button>
                    <button type="button" class="dc-ws-btn" (click)="copyNetworkAsCurl(netRow)">
                      <dc-icon name="copy" [size]="12" />
                      <span>Copy as cURL</span>
                    </button>
                  }
                  <button type="button" class="dc-ws-btn" (click)="studio.clearNetwork()">
                    <dc-icon name="trash" [size]="12" />
                  </button>
                </div>

                <div class="dc-ws-grid-split">
                  <div class="dc-ws-grid-wrap">
                    @if (studio.isDesktopRuntime() && studio.filteredNetworkRows().length === 0) {
                      <div class="dc-ws-empty-state">
                        No live network traffic captured yet. Attach to a Chrome/Node CDP target
                        (:9222) to inspect real requests.
                      </div>
                    } @else {
                      <dc-data-grid
                        [tableModel]="networkTableModel()"
                        [tableOptions]="networkTableOptions"
                        ariaLabel="DevTools Network Waterfall"
                      />
                    }
                  </div>

                  @if (studio.selectedNetworkRow(); as netRow) {
                    <div class="dc-ws-detail-box">
                      <div class="dc-ws-pane-head">
                        <span class="dc-ws-mono dc-ws-strong">
                          {{ netRow.method }} {{ netRow.url }}
                        </span>
                        <span class="dc-ws-tag">
                          {{ netRow.status }} {{ netRow.statusText }} - {{ netRow.durationMs }} ms
                        </span>
                      </div>
                      <pre class="dc-ws-pre">{{ lastCopiedCurl() ?? netRow.responsePreview }}</pre>
                    </div>
                  }
                </div>
              }

              @case ('domCss') {
                <div class="dc-ws-split">
                  <div class="dc-ws-sidebar" role="tree" aria-label="Live DOM tree">
                    <div class="dc-ws-pane-head">
                      <span class="dc-ws-strong">DOM Elements</span>
                    </div>
                    @for (node of studio.filteredDomNodes(); track node.id) {
                      <button
                        type="button"
                        role="treeitem"
                        class="dc-ws-list-btn dc-ws-mono"
                        [class.selected]="studio.selectedDomNode().id === node.id"
                        [attr.aria-selected]="studio.selectedDomNode().id === node.id"
                        [style.padding-left.px]="8 + node.depth * 14"
                        (click)="studio.selectDomNode(node.id)"
                      >
                        <span>
                          &lt;{{ node.tag }}{{ node.idAttr ? '#' + node.idAttr : ''
                          }}{{ node.classes.length ? '.' + node.classes.join('.') : '' }}&gt;
                        </span>
                      </button>
                    }
                  </div>

                  <div class="dc-ws-detail">
                    <div class="dc-ws-pane-head">
                      <span class="dc-ws-strong">Interactive Box Model</span>
                      <button
                        type="button"
                        class="dc-ws-link-btn"
                        (click)="
                          emitLocation(
                            studio.selectedDomNode().sourceFile,
                            studio.selectedDomNode().sourceLine,
                            studio.selectedDomNode().tag
                          )
                        "
                      >
                        {{ studio.selectedDomNode().relPath }}:{{
                          studio.selectedDomNode().sourceLine
                        }}
                      </button>
                    </div>

                    <div class="dc-ws-box-model" aria-label="CSS box model diagram">
                      <div class="dc-ws-bm-margin">
                        <span class="dc-ws-bm-label">margin</span>
                        <div class="dc-ws-bm-border">
                          <span class="dc-ws-bm-label">border</span>
                          <div class="dc-ws-bm-padding">
                            <span class="dc-ws-bm-label">padding</span>
                            <div class="dc-ws-bm-content">
                              {{ studio.selectedDomNode().boxModel.contentWidth }} x
                              {{ studio.selectedDomNode().boxModel.contentHeight }}
                            </div>
                          </div>
                        </div>
                      </div>
                      <div class="dc-ws-bm-inputs">
                        <label class="dc-ws-bm-field">
                          <span>Margin T</span>
                          <input
                            type="number"
                            class="dc-ws-input dc-ws-input-xs"
                            [value]="studio.selectedDomNode().boxModel.marginTop"
                            (input)="onBoxModelInput('marginTop', $event)"
                          />
                        </label>
                        <label class="dc-ws-bm-field">
                          <span>Border</span>
                          <input
                            type="number"
                            class="dc-ws-input dc-ws-input-xs"
                            [value]="studio.selectedDomNode().boxModel.borderTop"
                            (input)="onBoxModelInput('borderTop', $event)"
                          />
                        </label>
                        <label class="dc-ws-bm-field">
                          <span>Padding</span>
                          <input
                            type="number"
                            class="dc-ws-input dc-ws-input-xs"
                            [value]="studio.selectedDomNode().boxModel.paddingLeft"
                            (input)="onBoxModelInput('paddingLeft', $event)"
                          />
                        </label>
                      </div>
                    </div>

                    <div class="dc-ws-pane-head">
                      <span class="dc-ws-strong">Matched CSS &amp; Custom Properties</span>
                    </div>
                    <div class="dc-ws-rules-list">
                      @for (rule of studio.selectedDomNode().matchedRules; track rule.id) {
                        <div class="dc-ws-rule-card">
                          <div class="dc-ws-rule-head">
                            <code class="dc-ws-mono dc-ws-strong">{{ rule.selector }}</code>
                            <span class="dc-ws-tag">{{ rule.specificity }}</span>
                            <button
                              type="button"
                              class="dc-ws-link-btn dc-ws-push-right"
                              (click)="
                                emitLocation(rule.sourceFile, rule.sourceLine, rule.selector)
                              "
                            >
                              {{ rule.relPath }}:{{ rule.sourceLine }}
                            </button>
                          </div>
                          @for (decl of rule.declarations; track decl.property) {
                            <label
                              class="dc-ws-decl-row"
                              [class.overridden]="decl.overridden || !decl.enabled"
                            >
                              <input
                                type="checkbox"
                                [checked]="decl.enabled"
                                (change)="
                                  studio.toggleCssDeclaration(
                                    studio.selectedDomNode().id,
                                    rule.id,
                                    decl.property
                                  )
                                "
                              />
                              <span class="dc-ws-decl-prop">{{ decl.property }}:</span>
                              <span class="dc-ws-mono">{{ decl.value }}</span>
                              @if (decl.resolvedValue) {
                                <span class="dc-ws-muted">/* {{ decl.resolvedValue }} */</span>
                              }
                            </label>
                          }
                        </div>
                      }
                    </div>
                  </div>
                </div>
              }
            }
          }

          @case ('apiExplorer') {
            <div class="dc-ws-toolbar">
              <div class="dc-ws-row" role="group" aria-label="API schema protocol filter">
                @for (proto of apiProtocols; track proto.id) {
                  <button
                    type="button"
                    class="dc-ws-chip"
                    [class.active]="studio.apiProtocolFilter() === proto.id"
                    [attr.aria-pressed]="studio.apiProtocolFilter() === proto.id"
                    (click)="studio.setApiProtocolFilter(proto.id)"
                  >
                    {{ proto.label }}
                  </button>
                }
              </div>
              <label class="dc-ws-sr" for="dc-ws-api-search">Search API endpoints</label>
              <input
                id="dc-ws-api-search"
                type="search"
                class="dc-ws-input"
                placeholder="Search OpenAPI paths or GraphQL operations..."
                [value]="studio.apiSearchQuery()"
                (input)="onApiSearch($event)"
              />
            </div>

            <div class="dc-ws-split">
              <div class="dc-ws-sidebar" role="listbox" aria-label="API Explorer endpoints">
                @for (ep of studio.filteredEndpoints(); track ep.id) {
                  <button
                    type="button"
                    role="option"
                    class="dc-ws-list-btn"
                    [class.selected]="studio.selectedEndpoint()?.id === ep.id"
                    [attr.aria-selected]="studio.selectedEndpoint()?.id === ep.id"
                    (click)="studio.selectEndpoint(ep.id)"
                  >
                    <span class="dc-ws-row">
                      <span class="dc-ws-tag">{{ ep.method }}</span>
                      <span class="dc-ws-mono dc-ws-strong">{{ ep.path }}</span>
                    </span>
                    <span class="dc-ws-muted">{{ ep.group }}</span>
                  </button>
                }
              </div>

              <div class="dc-ws-detail">
                @if (studio.selectedEndpoint(); as ep) {
                  <div class="dc-ws-pane-head">
                    <span class="dc-ws-strong">{{ ep.method }} {{ ep.path }}</span>
                    <div class="dc-ws-row">
                      <button
                        type="button"
                        class="dc-ws-btn dc-ws-btn-accent"
                        (click)="generateAndEmitHttp(ep)"
                      >
                        <dc-icon name="file-code" [size]="12" />
                        <span>Generate .http Request</span>
                      </button>
                      <button
                        type="button"
                        class="dc-ws-btn"
                        (click)="openEndpointInHttpClient(ep)"
                      >
                        <dc-icon name="send" [size]="12" />
                        <span>Open in HTTP Client</span>
                      </button>
                    </div>
                  </div>
                  <div class="dc-ws-api-detail">
                    <p class="dc-ws-muted">{{ ep.summary }}</p>
                    <div class="dc-ws-row">
                      <span class="dc-ws-tag">{{ ep.protocol }}</span>
                      <span class="dc-ws-tag">
                        {{ ep.authRequired ? 'Bearer Auth Required' : 'Public' }}
                      </span>
                      <button
                        type="button"
                        class="dc-ws-link-btn"
                        (click)="emitLocation(ep.sourceFile, ep.sourceLine, ep.path)"
                      >
                        {{ ep.relPath }}:{{ ep.sourceLine }}
                      </button>
                    </div>
                    <code class="dc-ws-code-inline">Request: {{ ep.requestSchema }}</code>
                    <code class="dc-ws-code-inline">Response: {{ ep.responseSchema }}</code>
                    @if (studio.lastGeneratedHttpText(); as httpText) {
                      <pre class="dc-ws-pre">{{ httpText }}</pre>
                    }
                  </div>
                }
              </div>
            </div>
          }
        }
      </div>
    </section>
  `,
  styles: `
    :host {
      display: block;
      width: 100%;
      height: 100%;
      min-width: 0;
      min-height: 0;
    }

    .dc-ws-sr {
      position: absolute;
      width: 1px;
      height: 1px;
      overflow: hidden;
      clip-path: inset(50%);
      white-space: nowrap;
    }

    .dc-ws-panel {
      display: flex;
      flex-direction: column;
      height: 100%;
      background: var(--dc-bg-toolwindow);
      color: var(--dc-text);
      font-family: var(--dc-font-ui);
      font-size: var(--dc-font-size-ui);
      overflow: hidden;
      container-type: inline-size;
    }

    .dc-ws-header,
    .dc-ws-toolbar,
    .dc-ws-subtabs,
    .dc-ws-pane-head {
      display: flex;
      align-items: center;
      gap: 6px;
      padding: 3px 8px;
      min-height: 28px;
      background: var(--dc-bg-header);
      border-bottom: 1px solid var(--dc-border-subtle);
      flex-wrap: nowrap;
      overflow-x: auto;
      scrollbar-width: none;
      flex-shrink: 0;
    }

    .dc-ws-header::-webkit-scrollbar,
    .dc-ws-toolbar::-webkit-scrollbar,
    .dc-ws-subtabs::-webkit-scrollbar,
    .dc-ws-pane-head::-webkit-scrollbar,
    .dc-ws-tabs::-webkit-scrollbar {
      display: none;
    }

    .dc-ws-demo-badge {
      padding: 1px 6px;
      border-radius: 999px;
      font-size: 10px;
      font-weight: 600;
      color: var(--dc-text-muted);
      background: var(--dc-bg-control);
      white-space: nowrap;
    }

    .dc-ws-empty-state {
      padding: 16px 12px;
      font-size: 12px;
      color: var(--dc-text-muted);
    }

    .dc-ws-header {
      justify-content: space-between;
    }

    .dc-ws-toolbar,
    .dc-ws-subtabs {
      background: var(--dc-bg-surface-alt);
    }

    .dc-ws-title-group,
    .dc-ws-header-actions,
    .dc-ws-row {
      display: flex;
      align-items: center;
      gap: 5px;
      flex-shrink: 0;
    }

    .dc-ws-title,
    .dc-ws-strong {
      font-weight: 600;
      font-size: 12px;
    }

    .dc-ws-pill {
      padding: 1px 7px;
      border-radius: 999px;
      font-size: 10px;
      font-weight: 600;
      background: color-mix(in oklab, var(--dc-success) 16%, var(--dc-bg-surface));
      color: var(--dc-success);
    }

    .dc-ws-status {
      display: flex;
      align-items: center;
      gap: 6px;
      padding: 4px 10px;
      background: var(--dc-bg-surface-alt);
      border-bottom: 1px solid var(--dc-border-subtle);
      font-size: 11px;
      color: var(--dc-text-muted);
      flex-shrink: 0;
    }

    .dc-ws-tabs {
      display: flex;
      align-items: center;
      gap: 2px;
      overflow-x: auto;
      scrollbar-width: none;
      flex-shrink: 0;
    }

    .dc-ws-tab {
      display: inline-flex;
      align-items: center;
      gap: 4px;
      padding: 3px 7px;
      border: none;
      border-radius: var(--dc-radius-sm);
      background: transparent;
      color: var(--dc-text-muted);
      font-size: 11.5px;
      cursor: pointer;
      white-space: nowrap;
      flex: none;
    }

    .dc-ws-tab:hover {
      background: var(--dc-bg-hover);
      color: var(--dc-text);
    }

    .dc-ws-tab[aria-selected='true'] {
      background: var(--dc-bg-toolwindow);
      color: var(--dc-text);
      border-color: var(--dc-border-subtle);
      border-bottom-color: var(--dc-accent);
    }

    .dc-ws-badge {
      padding: 0 5px;
      border-radius: 999px;
      background: var(--dc-bg-surface-alt);
      color: var(--dc-text-muted);
      font-family: var(--dc-font-mono);
      font-size: 10px;
    }

    .dc-ws-body {
      flex: 1;
      min-height: 0;
      display: flex;
      flex-direction: column;
      overflow: hidden;
    }

    .dc-ws-input,
    .dc-ws-select {
      height: 24px;
      padding: 0 7px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      font-size: 11px;
    }

    .dc-ws-input {
      flex: 1;
      min-width: 120px;
    }

    .dc-ws-input-sm {
      flex: none;
      width: 90px;
      min-width: 70px;
    }

    .dc-ws-input-xs {
      flex: none;
      width: 60px;
      min-width: 52px;
    }

    .dc-ws-btn,
    .dc-ws-chip {
      display: inline-flex;
      align-items: center;
      gap: 4px;
      height: 24px;
      padding: 0 8px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      font-size: 11px;
      cursor: pointer;
      white-space: nowrap;
    }

    .dc-ws-chip {
      height: 22px;
      padding: 0 7px;
      color: var(--dc-text-muted);
    }

    .dc-ws-chip.active {
      background: var(--dc-bg-selected);
      border-color: var(--dc-accent);
      color: var(--dc-text);
    }

    .dc-ws-btn-accent {
      background: var(--dc-accent);
      border-color: var(--dc-accent);
      color: var(--dc-accent-fg);
    }

    .dc-ws-link-btn {
      border: 0;
      padding: 0;
      background: transparent;
      color: var(--dc-accent);
      font-family: var(--dc-font-mono);
      font-size: 11px;
      cursor: pointer;
      text-decoration: underline;
    }

    .dc-ws-tab:focus-visible,
    .dc-ws-btn:focus-visible,
    .dc-ws-chip:focus-visible,
    .dc-ws-link-btn:focus-visible,
    .dc-ws-list-btn:focus-visible,
    .dc-ws-input:focus-visible,
    .dc-ws-select:focus-visible {
      outline: 2px solid var(--dc-accent);
      outline-offset: 1px;
    }

    .dc-ws-stage-scroll {
      flex: 1;
      overflow: auto;
      padding: 12px;
      background: var(--dc-bg-canvas);
      display: flex;
      justify-content: center;
      align-items: flex-start;
    }

    .dc-ws-device-frame {
      width: 100%;
      border: 1px solid var(--dc-border);
      border-radius: var(--dc-radius-md);
      background: var(--dc-bg-surface);
      overflow: hidden;
      box-shadow: var(--dc-shadow);
    }

    .dc-ws-device-bar {
      display: flex;
      align-items: center;
      gap: 6px;
      padding: 6px 10px;
      background: var(--dc-bg-header);
      border-bottom: 1px solid var(--dc-border-subtle);
      flex-wrap: wrap;
    }

    .dc-ws-device-canvas {
      padding: 10px;
      background: var(--ed-bg);
      color: var(--ed-text);
      min-height: 100px;
    }

    .dc-ws-mock-hero {
      display: flex;
      flex-direction: column;
      gap: 8px;
      padding: 14px;
      border-radius: var(--dc-radius-sm);
      border: 1px dashed var(--dc-border);
      background: var(--dc-bg-surface-alt);
    }

    .dc-ws-live-iframe {
      display: block;
      width: 100%;
      min-height: 130px;
      border: 0;
      border-radius: var(--dc-radius-sm);
      background: var(--dc-bg-surface);
    }

    .dc-ws-split {
      flex: 1;
      min-height: 0;
      display: grid;
      grid-template-columns: minmax(180px, 240px) minmax(0, 1fr);
      grid-template-rows: minmax(0, 1fr);
      overflow: hidden;
    }

    .dc-ws-sidebar {
      border-right: 1px solid var(--dc-border-subtle);
      overflow-y: auto;
      display: flex;
      flex-direction: column;
    }

    .dc-ws-list-btn {
      display: flex;
      flex-direction: column;
      align-items: flex-start;
      gap: 2px;
      padding: 6px 10px;
      border: 0;
      border-bottom: 1px solid var(--dc-border-subtle);
      background: transparent;
      color: var(--dc-text);
      text-align: left;
      cursor: pointer;
    }

    .dc-ws-list-btn:hover {
      background: var(--dc-bg-hover);
    }

    .dc-ws-list-btn.selected {
      background: var(--dc-bg-selected);
    }

    .dc-ws-detail {
      display: flex;
      flex-direction: column;
      min-width: 0;
      overflow-y: auto;
    }

    .dc-ws-story-stage {
      margin: 10px;
      padding: 12px;
      border-radius: var(--dc-radius-md);
      border: 1px solid var(--dc-border);
      background: var(--ed-bg);
      display: flex;
      flex-direction: column;
      gap: 8px;
    }

    .dc-ws-story-badge,
    .dc-ws-prop-row,
    .dc-ws-rule-head {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 8px;
      flex-wrap: wrap;
    }

    .dc-ws-story-preview-box {
      display: flex;
      gap: 6px;
      flex-wrap: wrap;
      padding: 10px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border-subtle);
      background: var(--dc-bg-surface);
    }

    .dc-ws-props-list,
    .dc-ws-rules-list,
    .dc-ws-api-detail {
      display: flex;
      flex-direction: column;
      gap: 6px;
      padding: 8px 10px;
    }

    .dc-ws-console-list {
      flex: 1;
      min-height: 0;
      overflow-y: auto;
      display: flex;
      flex-direction: column;
    }

    .dc-ws-console-row {
      display: flex;
      align-items: flex-start;
      gap: 6px;
      padding: 5px 10px;
      border-bottom: 1px solid var(--dc-border-subtle);
    }

    .dc-ws-console-row[data-level='warn'] {
      background: color-mix(in oklab, var(--dc-warning) 10%, var(--dc-bg-surface));
    }

    .dc-ws-console-row[data-level='error'] {
      background: color-mix(in oklab, var(--dc-danger) 10%, var(--dc-bg-surface));
    }

    .dc-ws-console-copy {
      flex: 1;
      min-width: 0;
      display: flex;
      flex-direction: column;
      gap: 3px;
    }

    .dc-ws-grid-split {
      flex: 1;
      min-height: 0;
      display: grid;
      grid-template-rows: minmax(0, 1fr) minmax(0, 0.7fr);
      overflow: hidden;
    }

    @container (min-width: 720px) {
      .dc-ws-grid-split {
        grid-template-columns: minmax(0, 1.3fr) minmax(240px, 1fr);
        grid-template-rows: minmax(0, 1fr);
      }

      .dc-ws-detail-box {
        border-top: none;
        border-left: 1px solid var(--dc-border);
      }
    }

    .dc-ws-grid-wrap {
      min-height: 0;
      overflow: hidden;
    }

    .dc-ws-detail-box {
      display: flex;
      flex-direction: column;
      border-top: 1px solid var(--dc-border);
      min-height: 0;
      overflow: auto;
    }

    .dc-ws-box-model {
      margin: 8px 10px;
      display: flex;
      flex-direction: column;
      gap: 8px;
    }

    .dc-ws-bm-margin,
    .dc-ws-bm-border,
    .dc-ws-bm-padding {
      padding: 6px 10px;
      border: 1px dashed var(--dc-border);
      border-radius: var(--dc-radius-sm);
    }

    .dc-ws-bm-margin {
      background: color-mix(in oklab, var(--dc-warning) 12%, var(--dc-bg-surface));
    }

    .dc-ws-bm-border {
      background: color-mix(in oklab, var(--dc-accent) 10%, var(--dc-bg-surface));
    }

    .dc-ws-bm-padding {
      background: color-mix(in oklab, var(--dc-success) 12%, var(--dc-bg-surface));
    }

    .dc-ws-bm-content {
      padding: 8px;
      text-align: center;
      font-family: var(--dc-font-mono);
      font-size: 11px;
      border-radius: var(--dc-radius-sm);
      background: var(--dc-bg-surface);
      border: 1px solid var(--dc-border);
    }

    .dc-ws-bm-label {
      display: block;
      font-size: 10px;
      color: var(--dc-text-muted);
      margin-bottom: 3px;
    }

    .dc-ws-bm-inputs {
      display: flex;
      gap: 8px;
      flex-wrap: wrap;
    }

    .dc-ws-bm-field {
      display: inline-flex;
      align-items: center;
      gap: 4px;
      font-size: 11px;
      color: var(--dc-text-muted);
    }

    .dc-ws-rule-card {
      padding: 7px 9px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border-subtle);
      background: var(--dc-bg-surface);
      display: flex;
      flex-direction: column;
      gap: 4px;
    }

    .dc-ws-decl-row {
      display: flex;
      align-items: center;
      gap: 6px;
      font-size: 11px;
    }

    .dc-ws-decl-row.overridden {
      text-decoration: line-through;
      opacity: 0.55;
    }

    .dc-ws-decl-prop {
      color: var(--syn-property);
      font-family: var(--dc-font-mono);
    }

    .dc-ws-code-inline,
    .dc-ws-pre {
      margin: 0;
      padding: 6px 8px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border-subtle);
      background: var(--ed-bg);
      color: var(--ed-text);
      font-family: var(--dc-font-mono);
      font-size: 11px;
      overflow: auto;
    }

    .dc-ws-tag {
      padding: 1px 6px;
      border-radius: 3px;
      border: 1px solid var(--dc-border-subtle);
      background: var(--dc-bg-surface-alt);
      font-family: var(--dc-font-mono);
      font-size: 10px;
      color: var(--dc-text-muted);
    }

    .dc-ws-mono {
      font-family: var(--dc-font-mono);
      font-size: 11px;
    }

    .dc-ws-muted {
      margin: 0;
      font-size: 11px;
      color: var(--dc-text-muted);
    }

    .dc-ws-push-right {
      margin-left: auto;
    }
  `,
})
export class WebStudioPanelComponent {
  readonly studio = inject(WebStudioService);
  private readonly previewFrameRef = viewChild<ElementRef<HTMLIFrameElement>>('previewFrame');

  readonly initialTab = input<WebStudioTab>('preview');

  readonly openLocation = output<WebStudioLocationEvent>();
  readonly openInHttpClient = output<WebStudioHttpRequestEvent>();
  readonly generatedHttpRequest = output<WebStudioHttpRequestEvent>();

  readonly tabs = STUDIO_TABS;
  readonly devToolsSubTabs = DEVTOOLS_SUBTABS;
  readonly consoleLevels = CONSOLE_LEVELS;
  readonly apiProtocols = API_PROTOCOLS;

  readonly activeTab = signal<WebStudioTab>('preview');
  readonly activeDevToolsTab = signal<DevToolsSubTab>('console');
  readonly urlDraft = signal<string>('');
  readonly replDraft = signal<string>('');
  readonly lastCopiedCurl = signal<string | null>(null);

  readonly activeTargetId = computed<string>(() => {
    const currentUrl = this.studio.activePreviewUrl();
    return (
      this.studio.previewTargets().find((t) => t.url === currentUrl)?.id ??
      this.studio.previewTargets()[0]?.id ??
      ''
    );
  });

  readonly scaledFrameWidth = computed<number>(() =>
    Math.round((this.studio.effectiveViewport().width * this.studio.previewZoom()) / 100),
  );

  readonly scaledFrameHeight = computed<number>(() =>
    Math.max(
      260,
      Math.min(
        720,
        Math.round((this.studio.effectiveViewport().height * this.studio.previewZoom()) / 100),
      ),
    ),
  );

  /**
   * Only permits real embedded iframe rendering for loopback preview URLs whose port matches an
   * actually started Dev Commander preview server in desktop mode (matching strict CSP `frame-src`).
   */
  readonly safePreviewIframeUrl = computed<string | null>(() => {
    const raw = this.studio.activePreviewUrl().trim();
    if (!raw) {
      return null;
    }
    const match = /^http:\/\/(127\.0\.0\.1|localhost)(?::(\d+))?(\/.*)?$/i.exec(raw);
    if (!match) {
      return null;
    }
    const port = match[2] ? Number.parseInt(match[2], 10) : 80;
    if (this.studio.isDesktopRuntime()) {
      const startedPorts = this.studio.startedPreviewPorts();
      if (!startedPorts.has(port)) {
        return null;
      }
    } else if (!this.studio.staticServerRunning()) {
      return null;
    }
    const sep = raw.includes('?') ? '&' : '?';
    return `${raw}${sep}__dc_r=${this.studio.previewReloadCount()}`;
  });

  onDiscoverCdp(): void {
    void this.studio.discoverCdp(9222).then((targets) => {
      if (targets.length === 1 && !this.studio.cdpConnected()) {
        void this.studio.connectCdp(targets[0].webSocketDebuggerUrl);
      }
    });
  }

  readonly networkTableOptions: Partial<TableOptions> = this.createRowSelectionOptions(
    (rowIndex) => {
      const row = this.studio.filteredNetworkRows()[rowIndex];
      if (row) {
        this.studio.selectNetworkRow(row.id);
        this.lastCopiedCurl.set(null);
      }
    },
  );

  readonly networkTableModel = computed<TableModelIf>(() => {
    const rows = this.studio.filteredNetworkRows().map((row) => ({
      method: row.method,
      path: row.path,
      status: `${row.status} ${row.statusText}`,
      type: row.resourceType,
      size:
        row.sizeBytes >= 1024 ? `${(row.sizeBytes / 1024).toFixed(1)} KB` : `${row.sizeBytes} B`,
      time: `${row.durationMs} ms`,
      waterfall: this.formatWaterfallBar(row.startOffsetMs, row.durationMs),
    }));

    return TableFactory.createTableModel({
      rows,
      columnDefs: [
        ColumnDef.create({ property: 'method', headerLabel: 'Method', width: px70 }),
        ColumnDef.create({ property: 'path', headerLabel: 'Endpoint', width: px180 }),
        ColumnDef.create({ property: 'status', headerLabel: 'Status', width: px90 }),
        ColumnDef.create({ property: 'type', headerLabel: 'Type', width: px80 }),
        ColumnDef.create({ property: 'size', headerLabel: 'Size', width: px80 }),
        ColumnDef.create({ property: 'time', headerLabel: 'Time', width: px80 }),
        ColumnDef.create({ property: 'waterfall', headerLabel: 'Waterfall', width: px140 }),
      ],
    });
  });

  constructor() {
    effect(() => {
      this.activeTab.set(this.initialTab());
    });
    effect(() => {
      this.urlDraft.set(this.studio.activePreviewUrl());
    });
    effect(() => {
      const url = this.safePreviewIframeUrl();
      const frame = this.previewFrameRef()?.nativeElement;
      if (frame && url && frame.src !== url) {
        frame.src = url;
      }
    });
  }

  tabBadge(tab: WebStudioTab): number {
    switch (tab) {
      case 'preview':
        return this.studio.previewTargets().filter((t) => t.running).length;
      case 'components':
        return this.studio.stories().length;
      case 'devtools':
        return this.studio.consoleRows().length + this.studio.networkRows().length;
      case 'apiExplorer':
        return this.studio.apiEndpoints().length;
    }
  }

  onTabsKeydown(event: KeyboardEvent): void {
    handleRovingTablistKeydown(
      event,
      this.tabs.map((t) => t.id),
      this.activeTab(),
      (nextTab) => this.activeTab.set(nextTab),
    );
  }

  onTargetSelect(event: Event): void {
    this.studio.selectPreviewTarget((event.target as HTMLSelectElement).value);
  }

  onUrlInput(event: Event): void {
    this.urlDraft.set((event.target as HTMLInputElement).value);
  }

  applyPreviewUrl(): void {
    this.studio.setPreviewUrl(this.urlDraft());
    this.studio.reloadPreview();
  }

  openDomInspector(): void {
    this.activeTab.set('devtools');
    this.activeDevToolsTab.set('domCss');
  }

  onPreviewThemeChange(event: Event): void {
    this.studio.setPreviewTheme((event.target as HTMLSelectElement).value);
  }

  isPropChecked(prop: ComponentStoryProp): boolean {
    return prop.value === true;
  }

  onStoryBoolProp(propName: string, event: Event): void {
    this.studio.updateStoryProp(
      this.studio.selectedStory().id,
      propName,
      (event.target as HTMLInputElement).checked,
    );
  }

  onStoryNumberProp(propName: string, event: Event): void {
    const parsed = Number((event.target as HTMLInputElement).value);
    if (!Number.isNaN(parsed)) {
      this.studio.updateStoryProp(this.studio.selectedStory().id, propName, parsed);
    }
  }

  onStoryStringProp(propName: string, event: Event): void {
    this.studio.updateStoryProp(
      this.studio.selectedStory().id,
      propName,
      (event.target as HTMLInputElement | HTMLSelectElement).value,
    );
  }

  onConsoleSearch(event: Event): void {
    this.studio.setConsoleSearchQuery((event.target as HTMLInputElement).value);
  }

  onReplInput(event: Event): void {
    this.replDraft.set((event.target as HTMLInputElement).value);
  }

  submitRepl(event: Event): void {
    event.preventDefault();
    const expr = this.replDraft().trim();
    if (!expr) {
      return;
    }
    this.studio.evalConsoleExpression(expr);
    this.replDraft.set('');
  }

  onNetworkFilter(event: Event): void {
    this.studio.setNetworkFilterQuery((event.target as HTMLInputElement).value);
  }

  openNetworkInHttpClient(row: DevToolsNetworkRow): void {
    const payload = this.studio.buildHttpRequestFromNetwork(row);
    this.openInHttpClient.emit(payload);
  }

  copyNetworkAsCurl(row: DevToolsNetworkRow): void {
    const curl = this.studio.buildCurlCommand(row);
    this.lastCopiedCurl.set(curl);
    this.studio.statusMessage.set(`Copied cURL snippet for ${row.method} ${row.path}.`);
    if (typeof navigator !== 'undefined' && navigator.clipboard?.writeText) {
      void navigator.clipboard.writeText(curl).catch(() => undefined);
    }
  }

  onBoxModelInput(field: DevToolsBoxModelKey, event: Event): void {
    const num = Number((event.target as HTMLInputElement).value);
    if (!Number.isNaN(num)) {
      this.studio.updateBoxModelField(this.studio.selectedDomNode().id, field, num);
    }
  }

  onApiSearch(event: Event): void {
    this.studio.setApiSearchQuery((event.target as HTMLInputElement).value);
  }

  generateAndEmitHttp(endpoint: ApiExplorerEndpoint): void {
    const req = this.studio.generateHttpRequest(endpoint);
    this.generatedHttpRequest.emit(req);
  }

  openEndpointInHttpClient(endpoint: ApiExplorerEndpoint): void {
    const req = this.studio.generateHttpRequest(endpoint);
    this.openInHttpClient.emit(req);
  }

  emitLocation(filePath: string, line: number, label?: string, column = 1): void {
    this.openLocation.emit({ filePath, line, column, label });
  }

  consoleIcon(level: DevToolsConsoleLevel): DcIconName {
    switch (level) {
      case 'error':
        return 'error';
      case 'warn':
        return 'warning';
      case 'info':
        return 'info';
      case 'log':
        return 'terminal';
    }
  }

  consoleTone(level: DevToolsConsoleLevel): DcIconTone {
    switch (level) {
      case 'error':
        return 'danger';
      case 'warn':
        return 'warning';
      case 'info':
        return 'accent';
      case 'log':
        return 'muted';
    }
  }

  private formatWaterfallBar(startOffsetMs: number, durationMs: number): string {
    const lead = Math.min(8, Math.floor(startOffsetMs / 25));
    const width = Math.max(1, Math.min(10, Math.ceil(durationMs / 10)));
    return `${'.'.repeat(lead)}${'='.repeat(width)} (${startOffsetMs}ms)`;
  }

  private createRowSelectionOptions(
    onRowSelected: (rowIndex: number) => void,
  ): Partial<TableOptions> {
    const selectionModel = new SelectionModel('row', 'single');
    selectionModel.addEventSelectionChangedListener({
      onSelectionChanged: () => {
        const indices = selectionModel.getMergedRowIndices();
        if (indices.length > 0) {
          onRowSelected(indices[0]);
        }
      },
    });
    return {
      getSelectionModel: () => selectionModel,
    };
  }
}
