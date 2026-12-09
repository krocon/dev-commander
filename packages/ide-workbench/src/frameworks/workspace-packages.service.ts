import { createLazyBackendProxy } from '@dev-commander/ui-kit';
import { Injectable, InjectionToken, computed, inject, signal } from '@angular/core';

export type PackageManagerKind = 'pnpm' | 'npm' | 'yarn' | 'bun';

export type FrameworkKind = 'angular' | 'nestJs' | 'vue' | 'react' | 'tauri' | 'rustCargo';

export interface PackageScript {
  readonly name: string;
  readonly command: string;
  readonly lineNumber: number;
}

export interface WorkspacePackageInfo {
  readonly name: string;
  readonly version: string;
  readonly manifestPath: string;
  readonly relDir: string;
  readonly scripts: readonly PackageScript[];
  readonly dependencies: readonly string[];
  readonly devDependencies: readonly string[];
  readonly frameworks: readonly FrameworkKind[];
}

export interface WorkspacePackagesReport {
  readonly packageManager: PackageManagerKind;
  readonly isMonorepo: boolean;
  readonly workspaceGlobs: readonly string[];
  readonly packages: readonly WorkspacePackageInfo[];
}

export type RunConfigKind = 'npmScript' | 'nodeTsx' | 'cargo' | 'compound';

export interface RunConfiguration {
  readonly id: string;
  readonly name: string;
  readonly kind: RunConfigKind;
  readonly command: string;
  readonly args: readonly string[];
  readonly cwd: string;
  readonly packageManager?: PackageManagerKind | null;
  readonly compoundIds: readonly string[];
}

export type FrameworkGeneratorKind =
  | 'angularComponent'
  | 'angularService'
  | 'angularDirective'
  | 'angularPipe'
  | 'angularGuard'
  | 'nestModule'
  | 'nestController'
  | 'nestService'
  | 'nestDto'
  | 'vueComponent'
  | 'vueComposable'
  | 'vuePiniaStore'
  | 'reactComponent'
  | 'reactHook'
  | 'reactContext';

export type GeneratorFrameworkFamily = 'angular' | 'nestJs' | 'vue' | 'react';

export interface GeneratedFile {
  readonly relPath: string;
  readonly content: string;
}

export interface ScriptRunRequest {
  readonly packageName: string;
  readonly manifestPath: string;
  readonly relDir: string;
  readonly scriptName: string;
  readonly command: string;
  readonly resolvedCommand: string;
  readonly packageManager: PackageManagerKind;
  readonly debug: boolean;
  readonly lineNumber: number;
}

export interface ScriptFavoriteEntry {
  readonly key: string;
  readonly packageName: string;
  readonly manifestPath: string;
  readonly relDir: string;
  readonly script: PackageScript;
}

export interface ManifestOpenRequest {
  readonly manifestPath: string;
  readonly lineNumber?: number;
}

export interface PackageInstallRequest {
  readonly packageManager: PackageManagerKind;
  readonly command: string;
  readonly cwd: string;
}

export interface WorkspacePackagesApi {
  readonly isBrowserFake?: boolean;
  scanWorkspacePackages(workspaceRoot: string): Promise<WorkspacePackagesReport>;
  loadRunConfigurations(workspaceRoot: string): Promise<readonly RunConfiguration[]>;
  saveRunConfigurations(workspaceRoot: string, configs: readonly RunConfiguration[]): Promise<void>;
  previewFrameworkFiles(
    kind: FrameworkGeneratorKind,
    name: string,
    targetDir: string,
  ): Promise<readonly GeneratedFile[]>;
  generateFrameworkFiles(
    workspaceRoot: string,
    kind: FrameworkGeneratorKind,
    name: string,
    targetDir: string,
  ): Promise<readonly GeneratedFile[]>;
  findLinkedFiles(filePath: string): Promise<readonly string[]>;
}

export const WORKSPACE_PACKAGES_API = new InjectionToken<WorkspacePackagesApi>(
  'DC_WORKSPACE_PACKAGES_API',
);

export function getFrameworkLabel(framework: FrameworkKind): string {
  switch (framework) {
    case 'angular':
      return 'Angular';
    case 'nestJs':
      return 'NestJS';
    case 'vue':
      return 'Vue';
    case 'react':
      return 'React';
    case 'tauri':
      return 'Tauri';
    case 'rustCargo':
      return 'Rust';
  }
}

export function getPackageManagerRunCommand(
  pm: PackageManagerKind,
  scriptName: string,
  debug = false,
): string {
  const prefix = debug ? 'NODE_OPTIONS="--inspect" ' : '';
  return `${prefix}${pm} run ${scriptName}`;
}

export function getPackageManagerInstallCommand(pm: PackageManagerKind): string {
  return `${pm} install`;
}

export function makeScriptFavoriteKey(manifestPath: string, scriptName: string): string {
  return `${manifestPath}::${scriptName}`;
}

export function capitalizeWord(word: string): string {
  return word.length > 0 ? `${word[0].toUpperCase()}${word.slice(1)}` : '';
}

export function normalizeTargetDir(targetDir: string): string {
  return targetDir
    .trim()
    .replace(/\\/g, '/')
    .split('/')
    .map((seg) => seg.trim())
    .filter((seg) => seg.length > 0 && seg !== '.' && seg !== '..')
    .join('/');
}

@Injectable({ providedIn: 'root' })
export class WorkspacePackagesService {
  private readonly api: WorkspacePackagesApi =
    inject(WORKSPACE_PACKAGES_API, { optional: true }) ??
    createLazyBackendProxy(
      () =>
        import('./workspace-packages.in-memory').then(
          (m) => new m.BrowserWorkspacePackagesApiFake(),
        ),
      { isBrowserFake: true },
    );
  private readonly isBrowserFakeBackend = this.api.isBrowserFake === true;

  readonly workspaceRoot = signal<string>(
    this.isBrowserFakeBackend ? '/workspace/dev-commander' : '',
  );
  readonly report = signal<WorkspacePackagesReport | null>(null);
  readonly loading = signal<boolean>(false);
  readonly error = signal<string | null>(null);
  readonly filterQuery = signal<string>('');
  readonly favoriteKeys = signal<readonly string[]>(
    this.isBrowserFakeBackend
      ? [
          makeScriptFavoriteKey('/workspace/dev-commander/package.json', 'tauri:dev'),
          makeScriptFavoriteKey('/workspace/dev-commander/package.json', 'check'),
        ]
      : [],
  );
  readonly collapsedManifests = signal<readonly string[]>([]);
  readonly runConfigurations = signal<readonly RunConfiguration[]>([]);
  readonly selectedRunConfigId = signal<string | null>(null);

  readonly packageManager = computed<PackageManagerKind>(
    () => this.report()?.packageManager ?? 'pnpm',
  );
  readonly isMonorepo = computed<boolean>(() => this.report()?.isMonorepo ?? false);
  readonly workspaceGlobs = computed<readonly string[]>(() => this.report()?.workspaceGlobs ?? []);
  readonly packages = computed<readonly WorkspacePackageInfo[]>(
    () => this.report()?.packages ?? [],
  );

  readonly detectedFrameworks = computed<readonly FrameworkKind[]>(() => {
    const seen = new Set<FrameworkKind>();
    for (const pkg of this.packages()) {
      for (const fw of pkg.frameworks) {
        seen.add(fw);
      }
    }
    return [...seen];
  });

  readonly filteredPackages = computed<readonly WorkspacePackageInfo[]>(() => {
    const query = this.filterQuery().trim().toLowerCase();
    const all = this.packages();
    if (!query) {
      return all;
    }

    const matched: WorkspacePackageInfo[] = [];
    for (const pkg of all) {
      const pkgMatches =
        pkg.name.toLowerCase().includes(query) ||
        pkg.relDir.toLowerCase().includes(query) ||
        pkg.frameworks.some((fw) => getFrameworkLabel(fw).toLowerCase().includes(query));

      if (pkgMatches) {
        matched.push(pkg);
        continue;
      }

      const matchingScripts = pkg.scripts.filter(
        (script) =>
          script.name.toLowerCase().includes(query) || script.command.toLowerCase().includes(query),
      );
      if (matchingScripts.length > 0) {
        matched.push({
          ...pkg,
          scripts: matchingScripts,
        });
      }
    }
    return matched;
  });

  readonly favoriteScripts = computed<readonly ScriptFavoriteEntry[]>(() => {
    const favSet = new Set(this.favoriteKeys());
    const query = this.filterQuery().trim().toLowerCase();
    const entries: ScriptFavoriteEntry[] = [];

    for (const pkg of this.packages()) {
      for (const script of pkg.scripts) {
        const key = makeScriptFavoriteKey(pkg.manifestPath, script.name);
        if (!favSet.has(key)) {
          continue;
        }
        if (
          query &&
          !script.name.toLowerCase().includes(query) &&
          !script.command.toLowerCase().includes(query) &&
          !pkg.name.toLowerCase().includes(query)
        ) {
          continue;
        }
        entries.push({
          key,
          packageName: pkg.name,
          manifestPath: pkg.manifestPath,
          relDir: pkg.relDir,
          script,
        });
      }
    }
    return entries;
  });

  readonly selectedRunConfig = computed<RunConfiguration | null>(() => {
    const id = this.selectedRunConfigId();
    const all = this.runConfigurations();
    if (!id) {
      return all[0] ?? null;
    }
    return all.find((cfg) => cfg.id === id) ?? all[0] ?? null;
  });

  constructor() {
    if (this.isBrowserFakeBackend) {
      void this.refresh();
    }
  }

  reset(): void {
    this.workspaceRoot.set('');
    this.report.set(null);
    this.runConfigurations.set([]);
    this.selectedRunConfigId.set(null);
    this.collapsedManifests.set([]);
    this.filterQuery.set('');
    this.error.set(null);
    this.loading.set(false);
    if (!this.isBrowserFakeBackend) {
      this.favoriteKeys.set([]);
    }
  }

  async refresh(nextRoot?: string): Promise<void> {
    if (nextRoot !== undefined) {
      this.workspaceRoot.set(nextRoot.trim());
    }
    const root = this.workspaceRoot();
    if (!root) {
      this.report.set(null);
      this.runConfigurations.set([]);
      this.selectedRunConfigId.set(null);
      this.error.set(null);
      this.loading.set(false);
      return;
    }
    this.loading.set(true);
    this.error.set(null);

    try {
      const [report, configs] = await Promise.all([
        this.api.scanWorkspacePackages(root),
        this.api.loadRunConfigurations(root),
      ]);
      if (this.workspaceRoot() !== root) {
        return;
      }
      this.report.set(report);
      this.runConfigurations.set(configs);
      const currentConfigId = this.selectedRunConfigId();
      if (!currentConfigId || !configs.some((cfg) => cfg.id === currentConfigId)) {
        this.selectedRunConfigId.set(configs[0]?.id ?? null);
      }
    } catch (err: unknown) {
      if (this.workspaceRoot() !== root) {
        return;
      }
      this.report.set(null);
      this.runConfigurations.set([]);
      this.selectedRunConfigId.set(null);
      const message = err instanceof Error ? err.message : 'Failed to scan workspace packages';
      this.error.set(message);
    } finally {
      if (this.workspaceRoot() === root) {
        this.loading.set(false);
      }
    }
  }

  setFilterQuery(query: string): void {
    this.filterQuery.set(query);
  }

  toggleFavorite(manifestPath: string, scriptName: string): void {
    const key = makeScriptFavoriteKey(manifestPath, scriptName);
    this.favoriteKeys.update((current) =>
      current.includes(key) ? current.filter((item) => item !== key) : [...current, key],
    );
  }

  isFavorite(manifestPath: string, scriptName: string): boolean {
    return this.favoriteKeys().includes(makeScriptFavoriteKey(manifestPath, scriptName));
  }

  togglePackageCollapsed(manifestPath: string): void {
    this.collapsedManifests.update((current) =>
      current.includes(manifestPath)
        ? current.filter((item) => item !== manifestPath)
        : [...current, manifestPath],
    );
  }

  isPackageCollapsed(manifestPath: string): boolean {
    return this.collapsedManifests().includes(manifestPath);
  }

  collapseAll(): void {
    this.collapsedManifests.set(this.packages().map((pkg) => pkg.manifestPath));
  }

  expandAll(): void {
    this.collapsedManifests.set([]);
  }

  selectRunConfig(id: string): void {
    this.selectedRunConfigId.set(id);
  }

  async upsertRunConfig(config: RunConfiguration): Promise<void> {
    const next = this.runConfigurations().some((item) => item.id === config.id)
      ? this.runConfigurations().map((item) => (item.id === config.id ? config : item))
      : [...this.runConfigurations(), config];
    this.runConfigurations.set(next);
    this.selectedRunConfigId.set(config.id);
    await this.api.saveRunConfigurations(this.workspaceRoot(), next);
  }

  async removeRunConfig(id: string): Promise<void> {
    const next = this.runConfigurations().filter((item) => item.id !== id);
    this.runConfigurations.set(next);
    if (this.selectedRunConfigId() === id) {
      this.selectedRunConfigId.set(next[0]?.id ?? null);
    }
    await this.api.saveRunConfigurations(this.workspaceRoot(), next);
  }

  buildRunCommand(scriptName: string, debug = false): string {
    return getPackageManagerRunCommand(this.packageManager(), scriptName, debug);
  }

  buildInstallCommand(): string {
    return getPackageManagerInstallCommand(this.packageManager());
  }

  previewFrameworkFiles(
    kind: FrameworkGeneratorKind,
    name: string,
    targetDir: string,
  ): Promise<readonly GeneratedFile[]> {
    return this.api.previewFrameworkFiles(kind, name, targetDir);
  }

  generateFrameworkFiles(
    kind: FrameworkGeneratorKind,
    name: string,
    targetDir: string,
  ): Promise<readonly GeneratedFile[]> {
    return this.api.generateFrameworkFiles(this.workspaceRoot(), kind, name, targetDir);
  }

  findLinkedFiles(filePath: string): Promise<readonly string[]> {
    return this.api.findLinkedFiles(filePath);
  }
}
