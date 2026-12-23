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
  templateUrl: './http-client-panel.component.html',
  styleUrl: './http-client-panel.component.css',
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
