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
  templateUrl: './web-studio-panel.component.html',
  styleUrl: './web-studio-panel.component.css',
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
