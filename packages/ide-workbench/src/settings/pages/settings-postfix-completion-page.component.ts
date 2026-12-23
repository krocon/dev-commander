import { Component, computed, inject, input, signal } from '@angular/core';
import { DataGridComponent } from '@dev-commander/ui-kit';
import {
  ColumnDef,
  ColumnDefIf,
  TableFactory,
  TableModelIf,
  TableOptions,
  px100,
  px220,
  px90,
} from '@guiexpert/table';
import { SettingsStoreService } from '../settings-store.service';
import { PostfixExpandKeyKind } from '../settings.models';
import { SETTINGS_PAGE_STYLES } from './settings-page-styles';

interface PostfixCatalogEntry {
  readonly id: string;
  readonly languageGroup: 'TS/JS' | 'Rust' | 'Python' | 'Java';
  readonly key: string;
  readonly description: string;
  readonly before: string;
  readonly after: string;
}

const POSTFIX_CATALOG: readonly PostfixCatalogEntry[] = [
  // TypeScript / JavaScript
  {
    id: 'ts:.log',
    languageGroup: 'TS/JS',
    key: '.log',
    description: 'Wrap expression in console.log(...)',
    before: 'user.name.log',
    after: 'console.log(user.name)',
  },
  {
    id: 'ts:.const',
    languageGroup: 'TS/JS',
    key: '.const',
    description: 'Introduce const variable',
    before: 'fetchUser().const',
    after: 'const value = fetchUser();',
  },
  {
    id: 'ts:.let',
    languageGroup: 'TS/JS',
    key: '.let',
    description: 'Introduce let variable',
    before: 'count + 1.let',
    after: 'let value = count + 1;',
  },
  {
    id: 'ts:.if',
    languageGroup: 'TS/JS',
    key: '.if',
    description: 'Wrap condition in if block',
    before: 'isReady.if',
    after: 'if (isReady) {\n  |\n}',
  },
  {
    id: 'ts:.not',
    languageGroup: 'TS/JS',
    key: '.not',
    description: 'Negate boolean expression',
    before: 'isValid.not',
    after: '!isValid',
  },
  {
    id: 'ts:.for',
    languageGroup: 'TS/JS',
    key: '.for',
    description: 'Iterate with for..of loop',
    before: 'orders.for',
    after: 'for (const item of orders) {\n  |\n}',
  },
  {
    id: 'ts:.return',
    languageGroup: 'TS/JS',
    key: '.return',
    description: 'Return expression from function',
    before: 'result.return',
    after: 'return result;',
  },
  {
    id: 'ts:.await',
    languageGroup: 'TS/JS',
    key: '.await',
    description: 'Await promise expression',
    before: 'loadOrder(id).await',
    after: 'await loadOrder(id)',
  },
  // Rust
  {
    id: 'rust:.dbg',
    languageGroup: 'Rust',
    key: '.dbg',
    description: 'Wrap expression in dbg!(...)',
    before: 'config.dbg',
    after: 'dbg!(config)',
  },
  {
    id: 'rust:.ok',
    languageGroup: 'Rust',
    key: '.ok',
    description: 'Wrap value in Ok(...)',
    before: 'value.ok',
    after: 'Ok(value)',
  },
  {
    id: 'rust:.some',
    languageGroup: 'Rust',
    key: '.some',
    description: 'Wrap value in Some(...)',
    before: 'user.some',
    after: 'Some(user)',
  },
  {
    id: 'rust:.let',
    languageGroup: 'Rust',
    key: '.let',
    description: 'Bind expression to immutable let',
    before: 'compute().let',
    after: 'let value = compute();',
  },
  {
    id: 'rust:.letm',
    languageGroup: 'Rust',
    key: '.letm',
    description: 'Bind expression to mutable let mut',
    before: 'Vec::new().letm',
    after: 'let mut value = Vec::new();',
  },
  {
    id: 'rust:.match',
    languageGroup: 'Rust',
    key: '.match',
    description: 'Expand match expression',
    before: 'status.match',
    after: 'match status {\n    pattern => |,\n    _ => todo!(),\n}',
  },
  // Python
  {
    id: 'python:.print',
    languageGroup: 'Python',
    key: '.print',
    description: 'Wrap expression in print(...)',
    before: 'user.name.print',
    after: 'print(user.name)',
  },
  {
    id: 'python:.if',
    languageGroup: 'Python',
    key: '.if',
    description: 'Wrap condition in if block',
    before: 'is_valid.if',
    after: 'if is_valid:\n    |',
  },
  {
    id: 'python:.not',
    languageGroup: 'Python',
    key: '.not',
    description: 'Negate with Python not',
    before: 'flag.not',
    after: 'not flag',
  },
  {
    id: 'python:.for',
    languageGroup: 'Python',
    key: '.for',
    description: 'Iterate with for item in expr',
    before: 'items.for',
    after: 'for item in items:\n    |',
  },
  {
    id: 'python:.fori',
    languageGroup: 'Python',
    key: '.fori',
    description: 'Iterate with enumerate(...)',
    before: 'items.fori',
    after: 'for idx, item in enumerate(items):\n    |',
  },
  {
    id: 'python:.len',
    languageGroup: 'Python',
    key: '.len',
    description: 'Wrap expression in len(...)',
    before: 'items.len',
    after: 'len(items)',
  },
  {
    id: 'python:.none',
    languageGroup: 'Python',
    key: '.none',
    description: 'Check if expr is None',
    before: 'user.none',
    after: 'if user is None:\n    |',
  },
  {
    id: 'python:.notnull',
    languageGroup: 'Python',
    key: '.notnull',
    description: 'Check if expr is not None',
    before: 'user.notnull',
    after: 'if user is not None:\n    |',
  },
  {
    id: 'python:.return',
    languageGroup: 'Python',
    key: '.return',
    description: 'Return expression',
    before: 'result.return',
    after: 'return result',
  },
  {
    id: 'python:.var',
    languageGroup: 'Python',
    key: '.var',
    description: 'Introduce Python variable',
    before: 'load().var',
    after: 'value = load()',
  },
  {
    id: 'python:.await',
    languageGroup: 'Python',
    key: '.await',
    description: 'Await coroutine expression',
    before: 'fetch().await',
    after: 'await fetch()',
  },
  {
    id: 'python:.try',
    languageGroup: 'Python',
    key: '.try',
    description: 'Wrap statement in try / except',
    before: 'parse(raw).try',
    after: 'try:\n    parse(raw)\nexcept Exception as err:\n    |',
  },
  {
    id: 'python:.with',
    languageGroup: 'Python',
    key: '.with',
    description: 'Wrap context manager in with',
    before: 'open(path).with',
    after: 'with open(path) as ctx:\n    |',
  },
  {
    id: 'python:.list',
    languageGroup: 'Python',
    key: '.list',
    description: 'Convert iterable to list(...)',
    before: 'gen.list',
    after: 'list(gen)',
  },
  // Java
  {
    id: 'java:.sout',
    languageGroup: 'Java',
    key: '.sout',
    description: 'Print with System.out.println',
    before: 'user.sout',
    after: 'System.out.println(user);',
  },
  {
    id: 'java:.soutv',
    languageGroup: 'Java',
    key: '.soutv',
    description: 'Print name and value',
    before: 'count.soutv',
    after: 'System.out.println("count = " + count);',
  },
  {
    id: 'java:.serr',
    languageGroup: 'Java',
    key: '.serr',
    description: 'Print to System.err.println',
    before: 'err.serr',
    after: 'System.err.println(err);',
  },
  {
    id: 'java:.var',
    languageGroup: 'Java',
    key: '.var',
    description: 'Introduce local var variable',
    before: 'service.load().var',
    after: 'var value = service.load();',
  },
  {
    id: 'java:.field',
    languageGroup: 'Java',
    key: '.field',
    description: 'Assign to this.<field>',
    before: 'name.field',
    after: 'this.field = name;',
  },
  {
    id: 'java:.if',
    languageGroup: 'Java',
    key: '.if',
    description: 'Wrap condition in if block',
    before: 'ready.if',
    after: 'if (ready) {\n    |\n}',
  },
  {
    id: 'java:.null',
    languageGroup: 'Java',
    key: '.null',
    description: 'Check if expression == null',
    before: 'user.null',
    after: 'if (user == null) {\n    |\n}',
  },
  {
    id: 'java:.nn',
    languageGroup: 'Java',
    key: '.nn',
    description: 'Check if expression != null',
    before: 'user.nn',
    after: 'if (user != null) {\n    |\n}',
  },
  {
    id: 'java:.for',
    languageGroup: 'Java',
    key: '.for',
    description: 'Enhanced for-each loop',
    before: 'orders.for',
    after: 'for (var item : orders) {\n    |\n}',
  },
  {
    id: 'java:.fori',
    languageGroup: 'Java',
    key: '.fori',
    description: 'Indexed for loop',
    before: 'items.fori',
    after: 'for (int i = 0; i < items.size(); i++) {\n    |\n}',
  },
  {
    id: 'java:.return',
    languageGroup: 'Java',
    key: '.return',
    description: 'Return expression',
    before: 'result.return',
    after: 'return result;',
  },
  {
    id: 'java:.opt',
    languageGroup: 'Java',
    key: '.opt',
    description: 'Wrap in Optional.ofNullable(...)',
    before: 'user.opt',
    after: 'Optional.ofNullable(user)',
  },
  {
    id: 'java:.try',
    languageGroup: 'Java',
    key: '.try',
    description: 'Wrap statement in try / catch',
    before: 'readFile().try',
    after: 'try {\n    readFile();\n} catch (Exception e) {\n    |\n}',
  },
];

@Component({
  selector: 'dc-settings-postfix-completion-page',
  imports: [DataGridComponent],
  template: `
    <div class="dc-page dc-postfix-page">
      <div class="dc-row-inline">
        <label class="dc-label-inline" for="dc-pf-expand-key">Expand postfix templates with:</label>
        <select
          id="dc-pf-expand-key"
          class="dc-select dc-select-sm"
          [value]="cc().postfixExpandKey"
          (change)="onExpandKeyChange($event)"
        >
          <option value="tab" [selected]="cc().postfixExpandKey === 'tab'">Tab</option>
          <option value="enter" [selected]="cc().postfixExpandKey === 'enter'">Enter</option>
          <option value="space" [selected]="cc().postfixExpandKey === 'space'">Space</option>
        </select>

        <label class="dc-label-inline" for="dc-pf-lang">Language:</label>
        <select
          id="dc-pf-lang"
          class="dc-select dc-select-sm"
          [value]="languageFilter()"
          (change)="onLanguageFilterChange($event)"
        >
          <option value="ALL">All Languages</option>
          <option value="TS/JS">TypeScript / JavaScript</option>
          <option value="Rust">Rust</option>
          <option value="Python">Python</option>
          <option value="Java">Java</option>
        </select>

        <label class="dc-sr-only" for="dc-pf-search">Filter postfix templates</label>
        <input
          id="dc-pf-search"
          type="search"
          class="dc-input dc-input-grow"
          placeholder="Search postfix templates (.log, .sout, .print)..."
          [value]="filterQuery()"
          (input)="onFilterInput($event)"
        />
      </div>

      <div class="dc-pf-grid-host">
        <dc-data-grid
          [tableModel]="tableModel()"
          [tableOptions]="tableOptions"
          ariaLabel="Postfix completion templates"
        />
      </div>

      <div class="dc-row-inline">
        <label class="dc-label-inline" for="dc-pf-select">Inspect / toggle template:</label>
        <select
          id="dc-pf-select"
          class="dc-select dc-input-grow"
          [value]="selectedEntry()?.id ?? ''"
          (change)="onSelectedChange($event)"
        >
          @for (item of filteredEntries(); track item.id) {
            <option [value]="item.id" [selected]="item.id === selectedEntry()?.id">
              {{ item.languageGroup }} {{ item.key }} — {{ item.description }}
            </option>
          }
        </select>
      </div>

      @if (selectedEntry(); as entry) {
        <section class="dc-section dc-pf-preview" aria-label="Postfix template preview">
          <div class="dc-row-inline">
            <strong>{{ entry.languageGroup }} {{ entry.key }}</strong>
            <span class="dc-help">{{ entry.description }}</span>
            <label class="dc-checkbox-label">
              <input
                type="checkbox"
                [checked]="isEntryEnabled(entry.id)"
                (change)="toggleEntryEnabled(entry.id, $event)"
              />
              <span>Enabled</span>
            </label>
          </div>
          <div class="dc-two-col">
            <div class="dc-field-stack">
              <span class="dc-section-title">Before</span>
              <pre class="dc-preview-code">{{ entry.before }}</pre>
            </div>
            <div class="dc-field-stack">
              <span class="dc-section-title">After</span>
              <pre class="dc-preview-code">{{ entry.after }}</pre>
            </div>
          </div>
        </section>
      }
    </div>
  `,
  styles: [
    SETTINGS_PAGE_STYLES,
    `
      .dc-postfix-page {
        gap: 10px;
      }
      .dc-pf-grid-host {
        height: 250px;
        border: 1px solid var(--dc-border);
        border-radius: var(--dc-radius-sm);
        overflow: hidden;
      }
      .dc-preview-code {
        margin: 0;
        padding: 8px 10px;
        border-radius: var(--dc-radius-sm);
        border: 1px solid var(--dc-border-subtle);
        background: var(--dc-bg-surface);
        color: var(--dc-text);
        font-family: var(--dc-font-mono);
        font-size: 11px;
        white-space: pre-wrap;
      }
    `,
  ],
})
export class SettingsPostfixCompletionPageComponent {
  readonly store = inject(SettingsStoreService);
  readonly searchQuery = input('');

  readonly cc = computed(() => this.store.draft().codeCompletion);
  readonly languageFilter = signal<'ALL' | 'TS/JS' | 'Rust' | 'Python' | 'Java'>('ALL');
  readonly filterQuery = signal('');
  readonly selectedId = signal<string>(POSTFIX_CATALOG[0]?.id ?? '');

  readonly filteredEntries = computed(() => {
    const lang = this.languageFilter();
    const q = (this.filterQuery().trim() || this.searchQuery().trim()).toLowerCase();
    return POSTFIX_CATALOG.filter((entry) => {
      if (lang !== 'ALL' && entry.languageGroup !== lang) return false;
      if (!q) return true;
      return (
        entry.key.toLowerCase().includes(q) ||
        entry.description.toLowerCase().includes(q) ||
        entry.languageGroup.toLowerCase().includes(q) ||
        entry.after.toLowerCase().includes(q)
      );
    });
  });

  readonly selectedEntry = computed(() => {
    const list = this.filteredEntries();
    return list.find((e) => e.id === this.selectedId()) ?? list[0] ?? null;
  });

  readonly tableOptions: TableOptions = {
    ...new TableOptions(),
    hoverRowVisible: true,
    defaultRowHeights: { header: 28, body: 26, footer: 0 },
  };

  readonly tableModel = computed<TableModelIf>(() => {
    const disabled = new Set(this.cc().disabledPostfixIds);
    const rows = this.filteredEntries().map((entry) => ({
      id: entry.id,
      language: entry.languageGroup,
      key: entry.key,
      status: disabled.has(entry.id) ? 'Disabled' : 'Active',
      description: entry.description,
    }));
    const columns: ColumnDefIf[] = [
      ColumnDef.create({ property: 'language', headerLabel: 'Language', width: px90 }),
      ColumnDef.create({ property: 'key', headerLabel: 'Key', width: px100 }),
      ColumnDef.create({ property: 'status', headerLabel: 'Status', width: px100 }),
      ColumnDef.create({ property: 'description', headerLabel: 'Description', width: px220 }),
    ];
    return TableFactory.createTableModel({ rows, columnDefs: columns });
  });

  isEntryEnabled(id: string): boolean {
    return !this.cc().disabledPostfixIds.includes(id);
  }

  toggleEntryEnabled(id: string, event: Event): void {
    const enabled = (event.target as HTMLInputElement).checked;
    const cur = new Set(this.cc().disabledPostfixIds);
    if (enabled) cur.delete(id);
    else cur.add(id);
    this.store.patchCodeCompletion({ disabledPostfixIds: [...cur] });
  }

  onExpandKeyChange(event: Event): void {
    const value = (event.target as HTMLSelectElement).value as PostfixExpandKeyKind;
    this.store.patchCodeCompletion({ postfixExpandKey: value });
  }

  onLanguageFilterChange(event: Event): void {
    this.languageFilter.set(
      (event.target as HTMLSelectElement).value as 'ALL' | 'TS/JS' | 'Rust' | 'Python' | 'Java',
    );
  }

  onFilterInput(event: Event): void {
    this.filterQuery.set((event.target as HTMLInputElement).value);
  }

  onSelectedChange(event: Event): void {
    this.selectedId.set((event.target as HTMLSelectElement).value);
  }
}
