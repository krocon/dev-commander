import { Injectable, computed, signal } from '@angular/core';
import {
  FrameworkGeneratorKind,
  GeneratedFile,
  RunConfiguration,
  WorkspacePackagesApi,
  WorkspacePackagesReport,
  capitalizeWord,
  normalizeTargetDir,
} from './workspace-packages.service';

function splitIdentifierWords(raw: string): string[] {
  const words: string[] = [];
  let current = '';
  let prevWasLower = false;

  for (const ch of raw) {
    if (/[a-zA-Z0-9]/.test(ch)) {
      const isUpper = ch >= 'A' && ch <= 'Z';
      if (isUpper && prevWasLower && current.length > 0) {
        words.push(current);
        current = '';
      }
      current += ch.toLowerCase();
      prevWasLower = (ch >= 'a' && ch <= 'z') || (ch >= '0' && ch <= '9');
    } else if (current.length > 0) {
      words.push(current);
      current = '';
      prevWasLower = false;
    }
  }
  if (current.length > 0) {
    words.push(current);
  }
  return words;
}

export function buildLocalFrameworkPreview(
  kind: FrameworkGeneratorKind,
  name: string,
  targetDir: string,
): readonly GeneratedFile[] {
  const words = splitIdentifierWords(name);
  if (words.length === 0) {
    return [];
  }

  const kebab = words.join('-');
  const pascal = words.map(capitalizeWord).join('');
  const camel = words.map((word, index) => (index === 0 ? word : capitalizeWord(word))).join('');
  const cleanDir = normalizeTargetDir(targetDir);
  const joinPath = (fileName: string): string => (cleanDir ? `${cleanDir}/${fileName}` : fileName);

  switch (kind) {
    case 'angularComponent':
      return [
        {
          relPath: joinPath(`${kebab}.component.ts`),
          content: [
            `import { Component, computed, input, output, signal } from '@angular/core';`,
            '',
            '@Component({',
            `  selector: 'dc-${kebab}',`,
            '  template: `',
            `    <section class="dc-${kebab}" [attr.aria-label]="title()">`,
            `      <header class="dc-${kebab}-header">`,
            `        <h2 class="dc-${kebab}-title">{{ title() }}</h2>`,
            `        <button type="button" class="dc-${kebab}-btn" (click)="onAction()">`,
            '          Count: {{ countLabel() }}',
            '        </button>',
            '      </header>',
            '    </section>',
            '  `,',
            '  styles: `',
            '    :host {',
            '      display: block;',
            '    }',
            '',
            `    .dc-${kebab} {`,
            '      padding: 12px;',
            '      border-radius: var(--dc-radius-md);',
            '      border: 1px solid var(--dc-border);',
            '      background: var(--dc-bg-surface);',
            '      color: var(--dc-text);',
            '    }',
            '  `,',
            '})',
            `export class ${pascal}Component {`,
            `  readonly title = input<string>('${pascal}');`,
            '  readonly activated = output<number>();',
            '',
            '  readonly count = signal<number>(0);',
            '  readonly countLabel = computed(() => `${this.count()}`);',
            '',
            '  onAction(): void {',
            '    this.count.update((value) => value + 1);',
            '    this.activated.emit(this.count());',
            '  }',
            '}',
          ].join('\n'),
        },
        {
          relPath: joinPath(`${kebab}.component.spec.ts`),
          content: [
            `import { describe, expect, it } from 'vitest';`,
            `import { ${pascal}Component } from './${kebab}.component';`,
            '',
            `describe('${pascal}Component', () => {`,
            `  it('increments count signal on action', () => {`,
            `    const component = new ${pascal}Component();`,
            '    expect(component.count()).toBe(0);',
            '    component.onAction();',
            '    expect(component.count()).toBe(1);',
            '  });',
            '});',
          ].join('\n'),
        },
      ];
    case 'angularService':
      return [
        {
          relPath: joinPath(`${kebab}.service.ts`),
          content: [
            `import { Injectable, computed, signal } from '@angular/core';`,
            '',
            `export interface ${pascal}Item {`,
            '  readonly id: string;',
            '  readonly label: string;',
            '}',
            '',
            `@Injectable({ providedIn: 'root' })`,
            `export class ${pascal}Service {`,
            `  private readonly itemsState = signal<readonly ${pascal}Item[]>([]);`,
            '',
            '  readonly items = this.itemsState.asReadonly();',
            '  readonly count = computed(() => this.itemsState().length);',
            '',
            `  add(item: ${pascal}Item): void {`,
            '    this.itemsState.update((current) => [...current, item]);',
            '  }',
            '',
            '  clear(): void {',
            '    this.itemsState.set([]);',
            '  }',
            '}',
          ].join('\n'),
        },
        {
          relPath: joinPath(`${kebab}.service.spec.ts`),
          content: [
            `import { describe, expect, it } from 'vitest';`,
            `import { ${pascal}Service } from './${kebab}.service';`,
            '',
            `describe('${pascal}Service', () => {`,
            `  it('manages signal items cleanly', () => {`,
            `    const service = new ${pascal}Service();`,
            `    service.add({ id: '1', label: 'First' });`,
            '    expect(service.count()).toBe(1);',
            '    service.clear();',
            '    expect(service.count()).toBe(0);',
            '  });',
            '});',
          ].join('\n'),
        },
      ];
    case 'angularDirective':
      return [
        {
          relPath: joinPath(`${kebab}.directive.ts`),
          content: [
            `import { Directive, input, signal } from '@angular/core';`,
            '',
            '@Directive({',
            `  selector: '[dc${pascal}]',`,
            '  host: {',
            `    '[attr.data-dc-${kebab}]': 'active()',`,
            `    '(mouseenter)': 'active.set(true)',`,
            `    '(mouseleave)': 'active.set(false)',`,
            '  },',
            '})',
            `export class ${pascal}Directive {`,
            `  readonly dc${pascal} = input<string>('');`,
            '  readonly active = signal<boolean>(false);',
            '}',
          ].join('\n'),
        },
      ];
    case 'angularPipe':
      return [
        {
          relPath: joinPath(`${kebab}.pipe.ts`),
          content: [
            `import { Pipe, PipeTransform } from '@angular/core';`,
            '',
            '@Pipe({',
            `  name: '${camel}',`,
            '})',
            `export class ${pascal}Pipe implements PipeTransform {`,
            '  transform(value: string | null | undefined): string {',
            `    return (value ?? '').trim();`,
            '  }',
            '}',
          ].join('\n'),
        },
      ];
    case 'angularGuard':
      return [
        {
          relPath: joinPath(`${kebab}.guard.ts`),
          content: [
            `import { CanActivateFn } from '@angular/router';`,
            '',
            `export const ${camel}Guard: CanActivateFn = (_route, _state) => {`,
            '  return true;',
            '};',
          ].join('\n'),
        },
      ];
    case 'nestModule':
      return [
        {
          relPath: joinPath(`${kebab}.module.ts`),
          content: [
            `import { Module } from '@nestjs/common';`,
            `import { ${pascal}Controller } from './${kebab}.controller';`,
            `import { ${pascal}Service } from './${kebab}.service';`,
            '',
            '@Module({',
            `  controllers: [${pascal}Controller],`,
            `  providers: [${pascal}Service],`,
            `  exports: [${pascal}Service],`,
            '})',
            `export class ${pascal}Module {}`,
          ].join('\n'),
        },
      ];
    case 'nestController':
      return [
        {
          relPath: joinPath(`${kebab}.controller.ts`),
          content: [
            `import { Body, Controller, Get, Post } from '@nestjs/common';`,
            `import { ${pascal}Service } from './${kebab}.service';`,
            `import { Create${pascal}Dto } from './create-${kebab}.dto';`,
            '',
            `@Controller('${kebab}')`,
            `export class ${pascal}Controller {`,
            `  constructor(private readonly ${camel}Service: ${pascal}Service) {}`,
            '',
            '  @Get()',
            '  findAll() {',
            `    return this.${camel}Service.findAll();`,
            '  }',
            '',
            '  @Post()',
            `  create(@Body() dto: Create${pascal}Dto) {`,
            `    return this.${camel}Service.create(dto);`,
            '  }',
            '}',
          ].join('\n'),
        },
        {
          relPath: joinPath(`${kebab}.controller.spec.ts`),
          content: [
            `import { ${pascal}Controller } from './${kebab}.controller';`,
            `import { ${pascal}Service } from './${kebab}.service';`,
            '',
            `describe('${pascal}Controller', () => {`,
            `  it('delegates findAll to service', () => {`,
            `    const service = new ${pascal}Service();`,
            `    const controller = new ${pascal}Controller(service);`,
            '    expect(controller.findAll()).toEqual([]);',
            '  });',
            '});',
          ].join('\n'),
        },
      ];
    case 'nestService':
      return [
        {
          relPath: joinPath(`${kebab}.service.ts`),
          content: [
            `import { Injectable } from '@nestjs/common';`,
            `import { Create${pascal}Dto } from './create-${kebab}.dto';`,
            '',
            `export interface ${pascal}Record {`,
            '  readonly id: string;',
            '  readonly name: string;',
            '}',
            '',
            '@Injectable()',
            `export class ${pascal}Service {`,
            `  private readonly records: ${pascal}Record[] = [];`,
            '',
            `  findAll(): readonly ${pascal}Record[] {`,
            '    return this.records;',
            '  }',
            '',
            `  create(dto: Create${pascal}Dto): ${pascal}Record {`,
            `    const created: ${pascal}Record = {`,
            '      id: String(this.records.length + 1),',
            '      name: dto.name,',
            '    };',
            '    this.records.push(created);',
            '    return created;',
            '  }',
            '}',
          ].join('\n'),
        },
        {
          relPath: joinPath(`${kebab}.service.spec.ts`),
          content: [
            `import { ${pascal}Service } from './${kebab}.service';`,
            '',
            `describe('${pascal}Service', () => {`,
            `  it('creates and lists records', () => {`,
            `    const service = new ${pascal}Service();`,
            `    service.create({ name: 'Sample' });`,
            '    expect(service.findAll()).toHaveLength(1);',
            '  });',
            '});',
          ].join('\n'),
        },
      ];
    case 'nestDto':
      return [
        {
          relPath: joinPath(`create-${kebab}.dto.ts`),
          content: [
            `export class Create${pascal}Dto {`,
            '  readonly name!: string;',
            '  readonly description?: string;',
            '}',
          ].join('\n'),
        },
      ];
    case 'vueComponent':
      return [
        {
          relPath: joinPath(`${pascal}.vue`),
          content: [
            '<script setup lang="ts">',
            `import { computed, ref } from 'vue';`,
            '',
            'const props = withDefaults(',
            '  defineProps<{ title?: string }>(),',
            `  { title: '${pascal}' },`,
            ');',
            '',
            `const emit = defineEmits<{ (event: 'activated', count: number): void }>();`,
            '',
            'const count = ref(0);',
            'const label = computed(() => `${props.title} (${count.value})`);',
            '',
            'function handleClick(): void {',
            '  count.value += 1;',
            `  emit('activated', count.value);`,
            '}',
            '</script>',
            '',
            '<template>',
            `  <section class="${kebab}">`,
            '    <h2>{{ label }}</h2>',
            '    <button type="button" @click="handleClick">Increment</button>',
            '  </section>',
            '</template>',
            '',
            '<style scoped>',
            `.${kebab} {`,
            '  display: flex;',
            '  flex-direction: column;',
            '  gap: 8px;',
            '}',
            '</style>',
          ].join('\n'),
        },
      ];
    case 'vueComposable':
      return [
        {
          relPath: joinPath(`use${pascal}.ts`),
          content: [
            `import { computed, ref } from 'vue';`,
            '',
            `export function use${pascal}(initialValue = 0) {`,
            '  const value = ref(initialValue);',
            '  const isPositive = computed(() => value.value > 0);',
            '',
            '  function increment(): void {',
            '    value.value += 1;',
            '  }',
            '',
            '  function reset(): void {',
            '    value.value = initialValue;',
            '  }',
            '',
            '  return { value, isPositive, increment, reset };',
            '}',
          ].join('\n'),
        },
      ];
    case 'vuePiniaStore':
      return [
        {
          relPath: joinPath(`${camel}.store.ts`),
          content: [
            `import { defineStore } from 'pinia';`,
            `import { computed, ref } from 'vue';`,
            '',
            `export const use${pascal}Store = defineStore('${kebab}', () => {`,
            '  const items = ref<string[]>([]);',
            '  const count = computed(() => items.value.length);',
            '',
            '  function add(item: string): void {',
            '    items.value = [...items.value, item];',
            '  }',
            '',
            '  function clear(): void {',
            '    items.value = [];',
            '  }',
            '',
            '  return { items, count, add, clear };',
            '});',
          ].join('\n'),
        },
      ];
    case 'reactComponent':
      return [
        {
          relPath: joinPath(`${pascal}.tsx`),
          content: [
            `import { useState } from 'react';`,
            '',
            `export interface ${pascal}Props {`,
            '  readonly title?: string;',
            '  readonly onActivated?: (count: number) => void;',
            '}',
            '',
            `export function ${pascal}({ title = '${pascal}', onActivated }: ${pascal}Props) {`,
            '  const [count, setCount] = useState(0);',
            '',
            '  const handleClick = () => {',
            '    const next = count + 1;',
            '    setCount(next);',
            '    onActivated?.(next);',
            '  };',
            '',
            '  return (',
            '    <section aria-label={title}>',
            '      <h2>{title}</h2>',
            '      <button type="button" onClick={handleClick}>',
            '        Count: {count}',
            '      </button>',
            '    </section>',
            '  );',
            '}',
          ].join('\n'),
        },
        {
          relPath: joinPath(`${pascal}.test.tsx`),
          content: [
            `import { describe, expect, it } from 'vitest';`,
            `import { ${pascal} } from './${pascal}';`,
            '',
            `describe('${pascal}', () => {`,
            `  it('exports a React function component', () => {`,
            `    expect(typeof ${pascal}).toBe('function');`,
            '  });',
            '});',
          ].join('\n'),
        },
      ];
    case 'reactHook':
      return [
        {
          relPath: joinPath(`use${pascal}.ts`),
          content: [
            `import { useCallback, useState } from 'react';`,
            '',
            `export function use${pascal}(initialValue = 0) {`,
            '  const [value, setValue] = useState(initialValue);',
            '',
            '  const increment = useCallback(() => {',
            '    setValue((prev) => prev + 1);',
            '  }, []);',
            '',
            '  const reset = useCallback(() => {',
            '    setValue(initialValue);',
            '  }, [initialValue]);',
            '',
            '  return { value, increment, reset };',
            '}',
          ].join('\n'),
        },
      ];
    case 'reactContext':
      return [
        {
          relPath: joinPath(`${pascal}Context.tsx`),
          content: [
            `import { createContext, useContext, useMemo, useState, type ReactNode } from 'react';`,
            '',
            `export interface ${pascal}ContextValue {`,
            '  readonly value: string;',
            '  readonly setValue: (next: string) => void;',
            '}',
            '',
            `const ${pascal}Context = createContext<${pascal}ContextValue | null>(null);`,
            '',
            `export function ${pascal}Provider({ children }: { readonly children: ReactNode }) {`,
            `  const [value, setValue] = useState('');`,
            '  const contextValue = useMemo(() => ({ value, setValue }), [value]);',
            '  return (',
            `    <${pascal}Context.Provider value={contextValue}>`,
            '      {children}',
            `    </${pascal}Context.Provider>`,
            '  );',
            '}',
            '',
            `export function use${pascal}Context(): ${pascal}ContextValue {`,
            `  const ctx = useContext(${pascal}Context);`,
            '  if (!ctx) {',
            `    throw new Error('use${pascal}Context must be used inside ${pascal}Provider');`,
            '  }',
            '  return ctx;',
            '}',
          ].join('\n'),
        },
      ];
  }
}

export class BrowserWorkspacePackagesApiFake implements WorkspacePackagesApi {
  readonly isBrowserFake = true;
  private runConfigs: readonly RunConfiguration[] = [
    {
      id: 'dc-tauri-dev',
      name: 'tauri:dev',
      kind: 'npmScript',
      command: 'tauri:dev',
      args: [],
      cwd: '.',
      packageManager: 'pnpm',
      compoundIds: [],
    },
    {
      id: 'dc-ide-start',
      name: 'IDE Web Dev (1460)',
      kind: 'npmScript',
      command: 'start',
      args: [],
      cwd: '.',
      packageManager: 'pnpm',
      compoundIds: [],
    },
    {
      id: 'dc-full-check',
      name: 'Full Check Gate',
      kind: 'npmScript',
      command: 'check',
      args: [],
      cwd: '.',
      packageManager: 'pnpm',
      compoundIds: [],
    },
    {
      id: 'dc-rust-test',
      name: 'Cargo Workspace Test',
      kind: 'cargo',
      command: 'test',
      args: ['--workspace'],
      cwd: '.',
      packageManager: null,
      compoundIds: [],
    },
    {
      id: 'dc-compound-dev',
      name: 'Dev Stack (Compound)',
      kind: 'compound',
      command: '',
      args: [],
      cwd: '.',
      packageManager: null,
      compoundIds: ['dc-ide-start', 'dc-rust-test'],
    },
  ];

  async scanWorkspacePackages(workspaceRoot: string): Promise<WorkspacePackagesReport> {
    const cleanRoot = workspaceRoot.replace(/\/+$/, '') || '/workspace/dev-commander';
    return {
      packageManager: 'pnpm',
      isMonorepo: true,
      workspaceGlobs: ['apps/*', 'packages/*'],
      packages: [
        {
          name: 'dev-commander',
          version: '0.1.0',
          manifestPath: `${cleanRoot}/package.json`,
          relDir: '.',
          scripts: [
            { name: 'start', command: 'pnpm --filter @dev-commander/ide start', lineNumber: 12 },
            { name: 'build', command: 'pnpm --filter @dev-commander/ide build', lineNumber: 13 },
            { name: 'test', command: 'pnpm --filter @dev-commander/ide test', lineNumber: 14 },
            { name: 'lint', command: 'eslint apps packages', lineNumber: 15 },
            { name: 'format', command: 'prettier --write .', lineNumber: 16 },
            { name: 'format:check', command: 'prettier --check .', lineNumber: 17 },
            {
              name: 'tauri:dev',
              command: 'pnpm --filter @dev-commander/ide tauri:dev',
              lineNumber: 18,
            },
            { name: 'rust:fmt', command: 'cargo fmt --all -- --check', lineNumber: 19 },
            {
              name: 'rust:lint',
              command: 'cargo clippy --workspace --all-targets -- -D warnings',
              lineNumber: 20,
            },
            { name: 'rust:test', command: 'cargo test --workspace', lineNumber: 21 },
            {
              name: 'check',
              command:
                'pnpm rust:fmt && pnpm rust:lint && pnpm rust:test && pnpm format:check && pnpm lint && pnpm test && pnpm build',
              lineNumber: 22,
            },
          ],
          dependencies: [],
          devDependencies: ['eslint', 'prettier', 'typescript'],
          frameworks: ['tauri', 'rustCargo'],
        },
        {
          name: '@dev-commander/ide',
          version: '0.1.0',
          manifestPath: `${cleanRoot}/apps/ide/package.json`,
          relDir: 'apps/ide',
          scripts: [
            { name: 'ng', command: 'ng', lineNumber: 8 },
            { name: 'start', command: 'ng serve --port 1460', lineNumber: 9 },
            { name: 'build', command: 'ng build', lineNumber: 10 },
            { name: 'test', command: 'vitest run', lineNumber: 11 },
            { name: 'tauri:dev', command: 'tauri dev', lineNumber: 12 },
          ],
          dependencies: [
            '@angular/core',
            '@dev-commander/ide-workbench',
            '@dev-commander/super-editor',
            '@dev-commander/ui-kit',
            '@tauri-apps/api',
          ],
          devDependencies: ['@angular/cli', '@tauri-apps/cli', 'vitest'],
          frameworks: ['angular', 'tauri'],
        },
        {
          name: '@dev-commander/ide-workbench',
          version: '0.1.0',
          manifestPath: `${cleanRoot}/packages/ide-workbench/package.json`,
          relDir: 'packages/ide-workbench',
          scripts: [
            { name: 'lint', command: 'eslint src', lineNumber: 10 },
            { name: 'test', command: 'vitest run', lineNumber: 11 },
          ],
          dependencies: ['@dev-commander/ui-kit', '@dev-commander/super-editor'],
          devDependencies: ['@angular/core'],
          frameworks: ['angular'],
        },
        {
          name: '@dev-commander/ui-kit',
          version: '0.1.0',
          manifestPath: `${cleanRoot}/packages/ui-kit/package.json`,
          relDir: 'packages/ui-kit',
          scripts: [{ name: 'lint', command: 'eslint src', lineNumber: 10 }],
          dependencies: [],
          devDependencies: ['@angular/core', '@guiexpert/angular-table'],
          frameworks: ['angular'],
        },
      ],
    };
  }

  private readonly runConfigsByRoot = new Map<string, readonly RunConfiguration[]>();

  async loadRunConfigurations(workspaceRoot: string): Promise<readonly RunConfiguration[]> {
    return this.runConfigsByRoot.get(workspaceRoot) ?? this.runConfigs;
  }

  async saveRunConfigurations(
    workspaceRoot: string,
    configs: readonly RunConfiguration[],
  ): Promise<void> {
    this.runConfigsByRoot.set(workspaceRoot, [...configs]);
  }

  async previewFrameworkFiles(
    kind: FrameworkGeneratorKind,
    name: string,
    targetDir: string,
  ): Promise<readonly GeneratedFile[]> {
    return buildLocalFrameworkPreview(kind, name, targetDir);
  }

  async generateFrameworkFiles(
    workspaceRoot: string,
    kind: FrameworkGeneratorKind,
    name: string,
    targetDir: string,
  ): Promise<readonly GeneratedFile[]> {
    void workspaceRoot;
    return buildLocalFrameworkPreview(kind, name, targetDir);
  }

  async findLinkedFiles(filePath: string): Promise<readonly string[]> {
    if (filePath.endsWith('.component.ts')) {
      const stem = filePath.slice(0, -'.component.ts'.length);
      return [`${stem}.component.spec.ts`];
    }
    if (filePath.endsWith('.controller.ts')) {
      const stem = filePath.slice(0, -'.controller.ts'.length);
      return [`${stem}.service.ts`, `${stem}.module.ts`];
    }
    return [];
  }
}
