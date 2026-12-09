import type {
  RemoteConnectWorkspaceRequest,
  RemoteConnectionStatus,
} from '@dev-commander/ide-workbench/tokens';
import {
  RemoteSessionService,
  buildRemoteTrustUriPreview,
} from '@dev-commander/ide-workbench/remote-service';
import type { WorkbenchHost } from './workbench-host.token';
import { describeBackendError, isRestrictedModeError } from './workbench-helpers';

export function syncBackendConnectionState(
  wb: WorkbenchHost,
  status: RemoteConnectionStatus,
): void {
  const kind =
    status.kind === 'devContainer'
      ? 'devcontainer'
      : status.kind === 'directStdio'
        ? 'direct'
        : status.kind;
  wb.backendConnection.update({
    kind,
    phase: status.phase,
    label: status.label,
    authority: status.authority,
    remoteWorkspaceRoot: status.remoteWorkspaceRoot,
    trustUri: status.trustUri,
    serverVersion: status.serverVersion,
    clientVersion: status.clientVersion,
    targetPlatform: status.targetPlatform,
    lastError: status.lastError,
    protectedDirtyBuffers: status.protectedDirtyBuffers,
    forwardedPortsCount: status.forwardedPortsCount,
  });
}

export async function initializeRemoteSessionRuntime(wb: WorkbenchHost): Promise<void> {
  if (wb.destroyRef.destroyed) {
    return;
  }
  wb.actionCatalog.registerAction(
    {
      id: 'remote.openFolderOnHost',
      title: 'Remote: Open Folder on Host...',
      category: 'Tools',
      icon: 'cloud',
      when: 'global',
      shortcuts: {},
    },
    () => wb.tools.openRemoteFolderPicker(),
  );
  wb.actionCatalog.registerAction(
    {
      id: 'remote.reconnectWorkspace',
      title: 'Remote: Reconnect Active Workspace',
      category: 'Tools',
      icon: 'refresh',
      when: 'global',
      shortcuts: {},
    },
    () => void runReconnectRemoteWorkspace(wb),
  );
  wb.actionCatalog.registerAction(
    {
      id: 'remote.disconnectWorkspace',
      title: 'Remote: Disconnect Remote Workspace',
      category: 'Tools',
      icon: 'close',
      when: 'global',
      shortcuts: {},
    },
    () => void runDisconnectRemoteWorkspace(wb),
  );

  const svc = wb.envInjector.get(RemoteSessionService);
  const unsubConnect = svc.onConnectRequest((request) => {
    void runConnectRemoteWorkspace(wb, request, () =>
      wb.tools.openSecuritySection('trust-security'),
    );
  });
  const unsubUi = svc.onUiRequest((action) => {
    if (action === 'openFolderPicker') {
      wb.remoteFolderPickerOpen.set(true);
    } else if (action === 'openReconnectDialog') {
      wb.remoteReconnectDialogOpen.set(true);
    }
  });
  const unsubscribe = svc.onLifecycleEvent((ev) => {
    if (ev.kind === 'stateChanged') {
      syncBackendConnectionState(wb, ev.status);
      if (ev.status.phase === 'connected' || ev.status.phase === 'local') {
        wb.remoteReconnectDialogOpen.set(false);
      }
    } else if (ev.kind === 'reconnected') {
      syncBackendConnectionState(wb, ev.status);
      wb.remoteReconnectDialogOpen.set(false);
      wb.toastService.show(`Reconnected to ${ev.status.label}`, {
        detail:
          ev.restoredBuffers > 0
            ? `${ev.restoredBuffers} unsaved buffer(s) preserved without data loss.`
            : 'All buffers synchronized.',
        severity: 'success',
      });
    } else if (ev.kind === 'disconnected') {
      syncBackendConnectionState(wb, svc.status());
      wb.remoteReconnectDialogOpen.set(true);
    } else if (ev.kind === 'portsUpdated') {
      syncBackendConnectionState(wb, svc.status());
      const root = svc.status().remoteWorkspaceRoot;
      if (root) {
        void wb.servicesStore.hydrateWorkspace(root);
      }
    }
  });
  wb.destroyRef.onDestroy(() => {
    unsubConnect();
    unsubUi();
    unsubscribe();
  });
  await svc.initialize();
  if (!wb.destroyRef.destroyed) {
    syncBackendConnectionState(wb, svc.status());
  }
}

export async function runConnectRemoteWorkspace(
  wb: WorkbenchHost,
  request: RemoteConnectWorkspaceRequest,
  openSecurityTrust: () => void,
): Promise<void> {
  try {
    const svc = wb.envInjector.get(RemoteSessionService);
    const status = await svc.connect(request);
    syncBackendConnectionState(wb, status);
    wb.remoteFolderPickerOpen.set(false);
    wb.remoteReconnectDialogOpen.set(false);
    if (status.trustUri) {
      wb.securityService.syncTrustFromBackend(status.trustUri, status.workspaceTrusted);
    }
    if (status.remoteWorkspaceRoot) {
      await wb.explorerService.openProject(status.remoteWorkspaceRoot);
      void wb.servicesStore.hydrateWorkspace(status.remoteWorkspaceRoot);
    }
    wb.toastService.show(`Connected: ${status.label}`, {
      detail: status.remoteWorkspaceRoot ?? undefined,
      severity: 'success',
    });
  } catch (err) {
    const msg = describeBackendError(err);
    if (isRestrictedModeError(err)) {
      const trustUri = buildRemoteTrustUriPreview(request.target, request.remotePath);
      wb.toastService.show('Remote target is untrusted (Restricted Mode)', {
        detail: `Trust ${trustUri} in Security Center before connecting.`,
        severity: 'warning',
      });
      openSecurityTrust();
    } else {
      wb.toastService.show('Failed to connect to remote workspace', {
        detail: msg,
        severity: 'error',
      });
    }
  }
}

export async function runReconnectRemoteWorkspace(wb: WorkbenchHost): Promise<void> {
  try {
    const svc = wb.envInjector.get(RemoteSessionService);
    const res = await svc.reconnect();
    syncBackendConnectionState(wb, res.status);
    wb.remoteReconnectDialogOpen.set(false);
    if (res.status.remoteWorkspaceRoot) {
      void wb.servicesStore.hydrateWorkspace(res.status.remoteWorkspaceRoot);
    }
    wb.toastService.show(`Reconnected to ${res.status.label}`, {
      detail:
        res.restoredBuffers > 0 ? `${res.restoredBuffers} unsaved buffer(s) preserved.` : undefined,
      severity: 'success',
    });
  } catch (err) {
    wb.toastService.show('Remote reconnect failed', {
      detail: describeBackendError(err),
      severity: 'error',
    });
  }
}

export async function runDisconnectRemoteWorkspace(wb: WorkbenchHost): Promise<void> {
  const svc = wb.envInjector.get(RemoteSessionService);
  const status = await svc.disconnect();
  syncBackendConnectionState(wb, status);
  wb.remoteReconnectDialogOpen.set(false);
  wb.toastService.show('Disconnected from remote workspace (Local mode)', {
    severity: 'info',
  });
}
