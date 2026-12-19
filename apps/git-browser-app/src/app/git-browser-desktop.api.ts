import { Injectable } from '@angular/core';
import { invokeCommand, isDesktopRuntime } from '@dev-commander/tauri-adapters/ipc';

/**
 * Typed IPC service for standalone Git-Browser workspace-trust sync and external browser links.
 */
@Injectable({ providedIn: 'root' })
export class GitBrowserDesktopApi {
  readonly isDesktop = isDesktopRuntime();

  async setActiveWorkspaceRoot(root: string | null): Promise<void> {
    if (!this.isDesktop) {
      return;
    }
    const normalized = root?.trim() || null;
    await invokeCommand<void>('set_active_workspace_root', { root: normalized });
  }

  async openExternalUrl(url: string): Promise<void> {
    const trimmed = url.trim();
    if (!/^https?:\/\//i.test(trimmed)) {
      throw new Error('Only http:// and https:// URLs can be opened in the browser');
    }
    if (!this.isDesktop) {
      globalThis.window?.open(trimmed, '_blank', 'noopener,noreferrer');
      return;
    }
    await invokeCommand<void>('open_external_url', { url: trimmed });
  }
}
