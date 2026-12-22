import { WritableSignal } from '@angular/core';
import type { BrowserLspBackendFake } from './lsp.in-memory';
import {
  CustomLspServerSpec,
  CustomLspServersSnapshot,
  InstalledLanguagePackResult,
  JavaEnvironmentInfo,
  LanguagePackStatus,
  LanguagePackSuggestion,
  LspInstallProgress,
  LspInstallResult,
  LspRegistryServerStatus,
  LspServerKind,
  LspServerStatus,
  PythonEnvDiscoveryResult,
} from './lsp.models';
import { LspFeaturesBase } from './lsp-features.base';
import { serverInstanceKey } from './lsp-utils.helper';

export abstract class LspRegistryBase extends LspFeaturesBase {
  protected abstract readonly fallbackBackend: BrowserLspBackendFake & {
    readonly isDesktopLive?: boolean;
  };
  protected abstract readonly tsServerMode: WritableSignal<'workspace' | 'bundled' | 'disabled'>;
  protected abstract readonly loadingSignal: WritableSignal<boolean>;
  protected abstract readonly errorMessageSignal: WritableSignal<string | null>;
  protected abstract readonly statusMessageSignal: WritableSignal<string | null>;
  protected abstract readonly serversSignal: WritableSignal<readonly LspServerStatus[]>;
  protected abstract readonly pythonEnvironmentSignal: WritableSignal<PythonEnvDiscoveryResult | null>;
  protected abstract readonly javaEnvironmentSignal: WritableSignal<JavaEnvironmentInfo | null>;
  protected abstract readonly registryServersSignal: WritableSignal<
    readonly LspRegistryServerStatus[]
  >;
  protected abstract readonly installingServerIdSignal: WritableSignal<string | null>;
  protected abstract readonly installProgressSignal: WritableSignal<LspInstallProgress | null>;
  protected abstract readonly installErrorSignal: WritableSignal<string | null>;
  protected abstract readonly languagePacksSignal: WritableSignal<readonly LanguagePackStatus[]>;
  protected abstract readonly activeFileSuggestionSignal: WritableSignal<LanguagePackSuggestion | null>;
  protected abstract readonly customServersSignal: WritableSignal<CustomLspServersSnapshot>;
  abstract refresh(): Promise<void>;

  async detectPythonEnvironment(
    workspaceRoot?: string,
    explicitPythonPath?: string | null,
  ): Promise<PythonEnvDiscoveryResult> {
    const root = workspaceRoot?.trim() || this.workspaceRootSignal();
    const res = this.backend.detectPythonEnvironment
      ? await this.backend.detectPythonEnvironment(root, explicitPythonPath)
      : await this.fallbackBackend.detectPythonEnvironment(root, explicitPythonPath);
    this.pythonEnvironmentSignal.set(res);
    return res;
  }

  async restartServer(kind: LspServerKind, workspaceRoot?: string): Promise<void> {
    if (kind === 'typeScript' && this.tsServerMode() === 'disabled') {
      this.statusMessageSignal.set('TypeScript language server is disabled in Settings.');
      return;
    }
    this.loadingSignal.set(true);
    this.errorMessageSignal.set(null);
    try {
      const updated = await this.backend.restartServer(kind, workspaceRoot);
      const key = serverInstanceKey(updated);
      this.capabilitiesCache.clear();
      this.serversSignal.update((list) => {
        const exists = list.some((s) => serverInstanceKey(s) === key);
        return exists
          ? list.map((s) => (serverInstanceKey(s) === key ? updated : s))
          : [...list, updated];
      });
      this.statusMessageSignal.set(`Restarted ${updated.name}`);
    } catch (err) {
      this.errorMessageSignal.set(err instanceof Error ? err.message : String(err));
    } finally {
      this.loadingSignal.set(false);
    }
  }

  async detectJavaEnvironment(workspaceRoot?: string): Promise<JavaEnvironmentInfo | null> {
    const root = workspaceRoot?.trim() || this.workspaceRootSignal() || '.';
    if (!this.backend.detectJavaEnvironment) {
      return null;
    }
    try {
      const info = await this.backend.detectJavaEnvironment(root);
      this.javaEnvironmentSignal.set(info);
      return info;
    } catch (err) {
      this.errorMessageSignal.set(err instanceof Error ? err.message : String(err));
      return null;
    }
  }

  async cleanJavaWorkspaceCache(workspaceRoot?: string): Promise<boolean> {
    const root = workspaceRoot?.trim() || this.workspaceRootSignal() || '.';
    if (!this.backend.cleanJavaWorkspaceCache) {
      return false;
    }
    try {
      const removed = await this.backend.cleanJavaWorkspaceCache(root);
      this.statusMessageSignal.set(
        removed
          ? 'Cleared Eclipse jdtls workspace cache.'
          : 'Java workspace cache was already clean.',
      );
      return removed;
    } catch (err) {
      this.errorMessageSignal.set(err instanceof Error ? err.message : String(err));
      return false;
    }
  }

  async requestJavaClassfileContents(uri: string): Promise<string | null> {
    if (!uri.trim().startsWith('jdt://') || !this.backend.requestJavaClassfileContents) {
      return null;
    }
    try {
      return await this.backend.requestJavaClassfileContents(uri.trim());
    } catch {
      return null;
    }
  }

  async refreshRegistry(
    activeFilePath?: string | null,
  ): Promise<readonly LspRegistryServerStatus[]> {
    if (!this.backend.listLspRegistry) {
      return [];
    }
    const root = this.workspaceRootSignal() || '.';
    try {
      const list = await this.backend.listLspRegistry(root, activeFilePath ?? null);
      this.registryServersSignal.set(list);
      return list;
    } catch (err) {
      this.errorMessageSignal.set(err instanceof Error ? err.message : String(err));
      return [];
    }
  }

  async installRegistryServer(
    serverId: string,
    confirmed: boolean,
    activeFilePath?: string | null,
  ): Promise<LspInstallResult | null> {
    if (!confirmed) {
      this.installErrorSignal.set(
        `Explicit user confirmation is required before installing '${serverId}'.`,
      );
      return null;
    }
    if (!this.backend.installLspServer) {
      return null;
    }
    const root = this.workspaceRootSignal() || '.';
    this.installingServerIdSignal.set(serverId);
    this.installErrorSignal.set(null);
    this.installProgressSignal.set({
      serverId,
      stage: 'downloading',
      bytesDownloaded: 0,
      totalBytes: null,
      message: `Starting isolated install of ${serverId}...`,
    });
    try {
      const res = await this.backend.installLspServer(
        serverId,
        true,
        (progress) => this.installProgressSignal.set(progress),
        root,
      );
      this.statusMessageSignal.set(`Installed ${res.serverId} v${res.version} into IDE directory.`);
      await this.refreshRegistry(activeFilePath);
      await this.refresh();
      return res;
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      this.installErrorSignal.set(msg);
      this.errorMessageSignal.set(msg);
      return null;
    } finally {
      this.installingServerIdSignal.set(null);
    }
  }

  clearInstallError(): void {
    this.installErrorSignal.set(null);
  }

  async uninstallRegistryServer(
    serverId: string,
    activeFilePath?: string | null,
  ): Promise<boolean> {
    if (!this.backend.uninstallLspServer) {
      return false;
    }
    const root = this.workspaceRootSignal() || '.';
    try {
      await this.backend.uninstallLspServer(serverId, root);
      this.statusMessageSignal.set(`Uninstalled IDE-managed LSP server '${serverId}'.`);
      await this.refreshRegistry(activeFilePath);
      await this.refresh();
      return true;
    } catch (err) {
      this.errorMessageSignal.set(err instanceof Error ? err.message : String(err));
      return false;
    }
  }

  async refreshLanguagePacks(): Promise<readonly LanguagePackStatus[]> {
    if (!this.backend.listLanguagePacks) {
      return [];
    }
    try {
      const packs = await this.backend.listLanguagePacks();
      this.languagePacksSignal.set(packs);
      return packs;
    } catch (err) {
      this.errorMessageSignal.set(err instanceof Error ? err.message : String(err));
      return [];
    }
  }

  async checkLanguagePackSuggestion(
    filePath: string | null,
  ): Promise<LanguagePackSuggestion | null> {
    if (!filePath || !this.backend.suggestLanguagePackForPath) {
      this.activeFileSuggestionSignal.set(null);
      return null;
    }
    try {
      const suggestion = await this.backend.suggestLanguagePackForPath(filePath);
      this.activeFileSuggestionSignal.set(suggestion.activePackId ? null : suggestion);
      return suggestion;
    } catch {
      this.activeFileSuggestionSignal.set(null);
      return null;
    }
  }

  dismissLanguagePackSuggestion(): void {
    this.activeFileSuggestionSignal.set(null);
  }

  async setLanguagePackEnabled(
    packId: string,
    enabled: boolean,
  ): Promise<LanguagePackStatus | null> {
    if (!this.backend.setLanguagePackEnabled) {
      return null;
    }
    const root = this.workspaceRootSignal() || '.';
    try {
      const updated = await this.backend.setLanguagePackEnabled(packId, enabled, root);
      await this.refreshLanguagePacks();
      return updated;
    } catch (err) {
      this.errorMessageSignal.set(err instanceof Error ? err.message : String(err));
      return null;
    }
  }

  async installLanguagePackExtension(
    sourcePath: string,
    confirmed: boolean,
  ): Promise<InstalledLanguagePackResult | null> {
    if (!this.backend.installLanguagePackExtension) {
      return null;
    }
    const root = this.workspaceRootSignal() || '.';
    try {
      const res = await this.backend.installLanguagePackExtension(sourcePath, confirmed, root);
      this.statusMessageSignal.set(`Installed language pack '${res.packId}' v${res.version}.`);
      await this.refreshLanguagePacks();
      return res;
    } catch (err) {
      this.errorMessageSignal.set(err instanceof Error ? err.message : String(err));
      return null;
    }
  }

  async uninstallLanguagePackExtension(packId: string): Promise<boolean> {
    if (!this.backend.uninstallLanguagePackExtension) {
      return false;
    }
    const root = this.workspaceRootSignal() || '.';
    try {
      await this.backend.uninstallLanguagePackExtension(packId, root);
      this.statusMessageSignal.set(`Uninstalled extension language pack '${packId}'.`);
      await this.refreshLanguagePacks();
      return true;
    } catch (err) {
      this.errorMessageSignal.set(err instanceof Error ? err.message : String(err));
      return false;
    }
  }

  async refreshCustomServers(): Promise<CustomLspServersSnapshot> {
    if (!this.backend.loadCustomLspServers) {
      return this.customServersSignal();
    }
    const root = this.workspaceRootSignal() || undefined;
    try {
      const snap = await this.backend.loadCustomLspServers(root);
      this.customServersSignal.set(snap);
      return snap;
    } catch (err) {
      this.errorMessageSignal.set(err instanceof Error ? err.message : String(err));
      return this.customServersSignal();
    }
  }

  async saveUserCustomServers(
    servers: readonly CustomLspServerSpec[],
  ): Promise<readonly CustomLspServerSpec[] | null> {
    if (!this.backend.saveUserCustomLspServers) {
      return null;
    }
    const root = this.workspaceRootSignal() || '.';
    try {
      const saved = await this.backend.saveUserCustomLspServers(servers, root);
      await this.refreshCustomServers();
      return saved;
    } catch (err) {
      this.errorMessageSignal.set(err instanceof Error ? err.message : String(err));
      return null;
    }
  }

  async approveProjectServer(
    serverId: string,
    specHash: string,
    approved: boolean,
    confirmed: boolean,
  ): Promise<CustomLspServersSnapshot | null> {
    if (!this.backend.approveProjectLspServer) {
      return null;
    }
    const root = this.workspaceRootSignal() || '.';
    try {
      const snap = await this.backend.approveProjectLspServer(
        root,
        serverId,
        specHash,
        approved,
        confirmed,
      );
      this.customServersSignal.set(snap);
      return snap;
    } catch (err) {
      this.errorMessageSignal.set(err instanceof Error ? err.message : String(err));
      return null;
    }
  }
}
