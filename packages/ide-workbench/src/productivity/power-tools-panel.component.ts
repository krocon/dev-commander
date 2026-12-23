import { Component, computed, effect, inject, input, output, signal } from '@angular/core';
import {
  DataGridComponent,
  DcFileIconComponent,
  DcIconComponent,
  DcIconName,
  DcSymbolIconComponent,
  handleRovingTablistKeydown,
} from '@dev-commander/ui-kit';
import {
  ColumnDef,
  SelectionModel,
  TableFactory,
  TableModelIf,
  TableOptions,
  px100,
  px120,
  px180,
  px220,
  px70,
  px80,
  px90,
} from '@guiexpert/table';
import {
  EditorMacro,
  HierarchyMode,
  HierarchyNode,
  PowerToolsTab,
  ProductivityNavigationTarget,
  ScratchFileEntry,
  ScratchLanguage,
  SsrMatchEntry,
  TimelineDiffRequest,
  TimelineEntry,
  TimelineSource,
  TodoScopeFilter,
  TodoTag,
} from './productivity.models';
import { ProductivityService } from './productivity.service';

interface TabDescriptor {
  readonly id: PowerToolsTab;
  readonly label: string;
  readonly icon: DcIconName;
}

interface FlattenedHierarchyRow {
  readonly node: HierarchyNode;
  readonly depth: number;
  readonly hasChildren: boolean;
  readonly expanded: boolean;
}

const POWER_TOOLS_TABS: readonly TabDescriptor[] = [
  { id: 'scratches', label: 'Scratches', icon: 'file-code' },
  { id: 'ssr', label: 'Structural Search', icon: 'search' },
  { id: 'todos', label: 'TODOs', icon: 'check-square' },
  { id: 'hierarchy', label: 'Hierarchy', icon: 'list-tree' },
  { id: 'timeline', label: 'Timeline', icon: 'history' },
  { id: 'macros', label: 'Macros', icon: 'record' },
];

const SCRATCH_LANGUAGES: readonly { readonly id: ScratchLanguage; readonly label: string }[] = [
  { id: 'typescript', label: 'TypeScript' },
  { id: 'json', label: 'JSON' },
  { id: 'sql', label: 'SQL' },
  { id: 'http', label: 'HTTP' },
  { id: 'rust', label: 'Rust' },
  { id: 'markdown', label: 'Markdown' },
];

const TODO_TAGS: readonly ('ALL' | TodoTag)[] = ['ALL', 'TODO', 'FIXME', 'HACK', 'NOTE', 'BUG'];

@Component({
  selector: 'dc-power-tools-panel',
  imports: [DataGridComponent, DcIconComponent, DcFileIconComponent, DcSymbolIconComponent],
  host: {
    class: 'dc-power-tools-host',
  },
  templateUrl: './power-tools-panel.component.html',
  styleUrl: './power-tools-panel.component.css',
})
export class PowerToolsPanelComponent {
  readonly productivity = inject(ProductivityService);

  readonly activeFilePath = input<string>('/workspace/dev-commander/apps/ide/src/app/app.ts');
  readonly activeFileContent = input<string>('');
  readonly workspaceRoot = input<string>('');
  readonly activeSymbol = input<string>('openWorkbenchTab');
  readonly initialTab = input<PowerToolsTab>('scratches');

  readonly navigate = output<ProductivityNavigationTarget>();
  readonly openTimelineDiff = output<TimelineDiffRequest>();
  readonly openScratchInEditor = output<ScratchFileEntry>();
  readonly macroPlaybackRequested = output<EditorMacro>();

  readonly tabs = POWER_TOOLS_TABS;
  readonly scratchLanguages = SCRATCH_LANGUAGES;
  readonly todoTags = TODO_TAGS;

  readonly activeTab = signal<PowerToolsTab>('scratches');
  readonly newScratchLang = signal<ScratchLanguage>('typescript');
  readonly newScratchName = signal<string>('');
  readonly hierarchyMode = signal<HierarchyMode>('call');
  readonly hierarchyQuery = signal<string>('openWorkbenchTab');
  readonly collapsedNodeIds = signal<ReadonlySet<string>>(new Set());
  readonly selectedHierarchyNodeId = signal<string | null>(null);
  readonly newMacroName = signal<string>('');

  readonly selectedSsrIndex = signal<number>(0);
  readonly selectedTimelineIndex = signal<number>(0);
  readonly selectedMacroIndex = signal<number>(0);

  readonly pendingSsrCount = computed<number>(
    () => this.productivity.ssrMatches().filter((item) => !item.applied).length,
  );

  readonly selectedSsrMatch = computed<SsrMatchEntry | null>(() => {
    const list = this.productivity.ssrMatches();
    return list[this.selectedSsrIndex()] ?? list[0] ?? null;
  });

  readonly selectedTimelineEntry = computed<TimelineEntry | null>(() => {
    const list = this.productivity.filteredTimelineEntries();
    return list[this.selectedTimelineIndex()] ?? list[0] ?? null;
  });

  readonly selectedMacro = computed<EditorMacro | null>(() => {
    const list = this.productivity.macros();
    return list[this.selectedMacroIndex()] ?? list[0] ?? null;
  });

  readonly flattenedHierarchy = computed<readonly FlattenedHierarchyRow[]>(() => {
    const roots =
      this.hierarchyMode() === 'call'
        ? this.productivity.callHierarchy()
        : this.productivity.typeHierarchy();
    const collapsed = this.collapsedNodeIds();
    const out: FlattenedHierarchyRow[] = [];

    const visit = (nodes: readonly HierarchyNode[], depth: number): void => {
      for (const node of nodes) {
        const hasChildren = node.children.length > 0;
        const expanded = !collapsed.has(node.id);
        out.push({ node, depth, hasChildren, expanded });
        if (hasChildren && expanded) {
          visit(node.children, depth + 1);
        }
      }
    };

    visit(roots, 0);
    return out;
  });

  readonly ssrTableOptions: Partial<TableOptions> = this.createRowSelectionOptions((rowIndex) => {
    this.selectedSsrIndex.set(rowIndex);
  });

  readonly ssrTableModel = computed<TableModelIf>(() => {
    const rows = this.productivity.ssrMatches().map((match) => ({
      file: match.relPath,
      line: `${match.line}:${match.column}`,
      matched: match.matchedText,
      replacement: match.replacementPreview,
      status: match.applied ? 'APPLIED' : 'MATCH',
    }));

    return TableFactory.createTableModel({
      rows,
      columnDefs: [
        ColumnDef.create({ property: 'file', headerLabel: 'File', width: px180 }),
        ColumnDef.create({ property: 'line', headerLabel: 'Ln:Col', width: px70 }),
        ColumnDef.create({ property: 'matched', headerLabel: 'Match', width: px220 }),
        ColumnDef.create({ property: 'replacement', headerLabel: 'Replacement', width: px220 }),
        ColumnDef.create({ property: 'status', headerLabel: 'Status', width: px80 }),
      ],
    });
  });

  readonly todoTableOptions: Partial<TableOptions> = this.createRowSelectionOptions((rowIndex) => {
    const item = this.productivity.filteredTodos()[rowIndex];
    if (item) {
      this.navigate.emit({
        filePath: item.filePath,
        relPath: item.relPath,
        line: item.line,
        column: item.column,
        reason: 'todo',
      });
    }
  });

  readonly todoTableModel = computed<TableModelIf>(() => {
    const rows = this.productivity.filteredTodos().map((item) => ({
      tag: item.tag,
      file: item.relPath,
      line: `${item.line}:${item.column}`,
      text: item.text,
    }));

    return TableFactory.createTableModel({
      rows,
      columnDefs: [
        ColumnDef.create({ property: 'tag', headerLabel: 'Tag', width: px80 }),
        ColumnDef.create({ property: 'file', headerLabel: 'File', width: px180 }),
        ColumnDef.create({ property: 'line', headerLabel: 'Ln:Col', width: px70 }),
        ColumnDef.create({ property: 'text', headerLabel: 'Comment', width: px220 }),
      ],
    });
  });

  readonly timelineTableOptions: Partial<TableOptions> = this.createRowSelectionOptions(
    (rowIndex) => {
      this.selectedTimelineIndex.set(rowIndex);
    },
  );

  readonly timelineTableModel = computed<TableModelIf>(() => {
    const rows = this.productivity.filteredTimelineEntries().map((entry) => ({
      source: entry.source === 'git' ? 'Git' : 'Local History',
      title: entry.title,
      ref: entry.refId,
      author: entry.author,
      when: entry.relativeTime,
    }));

    return TableFactory.createTableModel({
      rows,
      columnDefs: [
        ColumnDef.create({ property: 'source', headerLabel: 'Source', width: px100 }),
        ColumnDef.create({ property: 'title', headerLabel: 'Revision / Event', width: px220 }),
        ColumnDef.create({ property: 'ref', headerLabel: 'Ref', width: px100 }),
        ColumnDef.create({ property: 'author', headerLabel: 'Author', width: px120 }),
        ColumnDef.create({ property: 'when', headerLabel: 'When', width: px90 }),
      ],
    });
  });

  readonly macroTableOptions: Partial<TableOptions> = this.createRowSelectionOptions((rowIndex) => {
    this.selectedMacroIndex.set(rowIndex);
  });

  readonly macroTableModel = computed<TableModelIf>(() => {
    const rows = this.productivity.macros().map((macro) => ({
      name: macro.name,
      steps: `${macro.steps.length} steps`,
      runs: `${macro.runCount}x`,
      description: macro.description ?? '-',
    }));

    return TableFactory.createTableModel({
      rows,
      columnDefs: [
        ColumnDef.create({ property: 'name', headerLabel: 'Macro Name', width: px180 }),
        ColumnDef.create({ property: 'steps', headerLabel: 'Steps', width: px80 }),
        ColumnDef.create({ property: 'runs', headerLabel: 'Runs', width: px70 }),
        ColumnDef.create({ property: 'description', headerLabel: 'Description', width: px220 }),
      ],
    });
  });

  constructor() {
    effect(() => {
      this.activeTab.set(this.initialTab());
    });

    effect(() => {
      this.productivity.setActiveFilePath(this.activeFilePath());
    });

    effect(() => {
      const symbol = this.activeSymbol();
      if (symbol) {
        this.hierarchyQuery.set(symbol);
      }
    });

    effect(() => {
      const seq = this.productivity.requestedHierarchySeq();
      const mode = this.productivity.requestedHierarchyMode();
      if (seq > 0 && mode) {
        this.activeTab.set('hierarchy');
        this.hierarchyMode.set(mode);
        const target =
          mode === 'call'
            ? this.productivity.callHierarchyTarget()
            : this.productivity.typeHierarchyTarget();
        if (target) {
          this.hierarchyQuery.set(target);
        }
        this.collapsedNodeIds.set(new Set());
      }
    });
  }

  tabCount(tab: PowerToolsTab): number {
    switch (tab) {
      case 'scratches':
        return this.productivity.scratches().length;
      case 'ssr':
        return this.productivity.ssrMatches().length;
      case 'todos':
        return this.productivity.filteredTodos().length;
      case 'hierarchy':
        return this.flattenedHierarchy().length;
      case 'timeline':
        return this.productivity.filteredTimelineEntries().length;
      case 'macros':
        return this.productivity.macros().length;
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

  onScratchLangChange(event: Event): void {
    const selectEl = event.target as HTMLSelectElement;
    this.newScratchLang.set(selectEl.value as ScratchLanguage);
  }

  onScratchNameInput(event: Event): void {
    const inputEl = event.target as HTMLInputElement;
    this.newScratchName.set(inputEl.value);
  }

  createScratch(): void {
    this.productivity.createScratch(this.newScratchLang(), this.newScratchName() || undefined);
    this.newScratchName.set('');
  }

  onScratchContentInput(id: string, event: Event): void {
    const textarea = event.target as HTMLTextAreaElement;
    this.productivity.updateScratchContent(id, textarea.value);
  }

  applySsrTemplate(templateId: string): void {
    this.productivity.applySsrTemplate(templateId);
    this.selectedSsrIndex.set(0);
  }

  onSsrPatternInput(event: Event): void {
    const inputEl = event.target as HTMLInputElement;
    this.productivity.ssrSearchPattern.set(inputEl.value);
  }

  onSsrReplaceInput(event: Event): void {
    const inputEl = event.target as HTMLInputElement;
    this.productivity.ssrReplaceTemplate.set(inputEl.value);
  }

  runSsrSearch(): void {
    this.productivity.structuralSearch(
      this.productivity.ssrSearchPattern(),
      this.productivity.ssrReplaceTemplate(),
    );
    this.selectedSsrIndex.set(0);
  }

  applyAllSsr(): void {
    this.productivity.applyAllSsrMatches();
  }

  navigateToSsr(match: SsrMatchEntry): void {
    this.navigate.emit({
      filePath: match.filePath,
      relPath: match.relPath,
      line: match.line,
      column: match.column,
      reason: 'ssr',
    });
  }

  setTodoScope(scope: TodoScopeFilter): void {
    this.productivity.setTodoScopeFilter(scope);
  }

  onTodoSearchInput(event: Event): void {
    const inputEl = event.target as HTMLInputElement;
    this.productivity.setTodoSearchQuery(inputEl.value);
  }

  onHierarchyQueryInput(event: Event): void {
    const inputEl = event.target as HTMLInputElement;
    this.hierarchyQuery.set(inputEl.value);
  }

  inspectHierarchy(): void {
    const target = this.hierarchyQuery().trim();
    if (this.hierarchyMode() === 'call') {
      this.productivity.loadCallHierarchy(target);
    } else {
      this.productivity.loadTypeHierarchy(target);
    }
    this.collapsedNodeIds.set(new Set());
  }

  toggleHierarchyNode(id: string): void {
    this.collapsedNodeIds.update((prev) => {
      const next = new Set(prev);
      if (next.has(id)) {
        next.delete(id);
      } else {
        next.add(id);
      }
      return next;
    });
  }

  navigateToHierarchyNode(node: HierarchyNode): void {
    this.selectedHierarchyNodeId.set(node.id);
    this.navigate.emit({
      filePath: node.filePath,
      relPath: node.relPath,
      line: node.line,
      column: node.column,
      reason: 'hierarchy',
    });
  }

  setTimelineFilter(source: 'all' | TimelineSource): void {
    this.productivity.setTimelineSourceFilter(source);
    this.selectedTimelineIndex.set(0);
  }

  captureSnapshot(): void {
    const active = this.productivity.activeFilePath();
    const bufferText = this.activeFileContent();
    this.productivity.addLocalHistorySnapshot(active, 'Manual snapshot', bufferText, bufferText);
    this.selectedTimelineIndex.set(0);
  }

  emitTimelineDiff(entry: TimelineEntry): void {
    const currentText = this.activeFileContent();
    this.openTimelineDiff.emit(
      this.productivity.buildTimelineDiffRequest(entry, currentText || undefined),
    );
  }

  onMacroNameInput(event: Event): void {
    const inputEl = event.target as HTMLInputElement;
    this.newMacroName.set(inputEl.value);
  }

  cancelMacroRecording(): void {
    this.productivity.stopMacroRecording();
    this.newMacroName.set('');
  }

  stopAndSaveMacro(): void {
    if (this.productivity.recordedSteps().length === 0) {
      return;
    }
    const name = this.newMacroName().trim() || `Macro ${this.productivity.macros().length + 1}`;
    this.productivity.stopMacroRecording(name);
    this.newMacroName.set('');
    this.selectedMacroIndex.set(0);
  }

  playMacro(macro: EditorMacro): void {
    const played = this.productivity.playbackMacro(macro.id);
    if (played) {
      this.macroPlaybackRequested.emit(played);
    }
  }

  deleteMacro(id: string): void {
    this.productivity.deleteMacro(id);
    this.selectedMacroIndex.set(0);
  }

  shortFilePath(filePath: string): string {
    const normalizedFile = filePath.replace(/\\/g, '/');
    const wsRoot = (this.workspaceRoot() || this.productivity.workspaceRoot())
      .trim()
      .replace(/\\/g, '/')
      .replace(/\/+$/, '');
    if (wsRoot && normalizedFile.toLowerCase().startsWith(`${wsRoot.toLowerCase()}/`)) {
      return normalizedFile.slice(wsRoot.length + 1);
    }
    return normalizedFile;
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
