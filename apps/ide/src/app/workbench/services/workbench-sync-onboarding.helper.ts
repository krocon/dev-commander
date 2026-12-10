import type { SyncConflictResolutionDto } from '@dev-commander/ide-workbench/tokens';
import type { WorkbenchHost } from './workbench-host.token';

export async function reloadLiveWorkbenchProfile(wb: WorkbenchHost): Promise<void> {
  try {
    await wb.settingsStore.reloadFromPersistence();
    const nextLocale =
      wb.themeService.preferences().locale ?? wb.settingsStore.committed().appearance.locale;
    if (nextLocale) {
      await wb.i18n.hydratePreference(nextLocale);
    }
  } catch {
    // Keep current runtime services active if reload fails.
  }
}

export async function runResolveSyncConflictFromDiff(
  wb: WorkbenchHost,
  resolution: SyncConflictResolutionDto,
): Promise<void> {
  const { SyncOnboardingService } =
    await import('@dev-commander/ide-workbench/sync-onboarding-service');
  const svc = wb.envInjector.get(SyncOnboardingService);
  const mergedJson =
    resolution === 'useMerged' ? wb.compareMergedContent().trim() || wb.compareLeftContent() : null;
  try {
    const outcome = await svc.resolveConflict(resolution, mergedJson, wb.activeProjectRoot());
    wb.activeSyncConflict.set(null);
    if (resolution === 'useRemote' || resolution === 'useMerged') {
      await reloadLiveWorkbenchProfile(wb);
    }
    wb.toastService.show(wb.i18n.t('settings.tree.settings-sync'), {
      detail: wb.i18n.t(outcome.messageKey),
      severity: 'success',
    });
  } catch (err) {
    wb.toastService.show(wb.i18n.t('settings.tree.settings-sync'), {
      detail: wb.i18n.formatBackendError(err),
      severity: 'error',
    });
  }
}

export async function runSyncPickFolder(
  wb: WorkbenchHost,
  onPicked: (path: string) => void,
): Promise<void> {
  const picked = await wb.backend.pickFolderDialog(wb.i18n.t('settingsSync.folderPathLabel'));
  if (picked) {
    onPicked(picked);
  }
}

export async function runSyncExportFile(
  wb: WorkbenchHost,
  deviceLabel: string | null,
): Promise<void> {
  const folder = await wb.backend.pickFolderDialog(wb.i18n.t('settingsSync.exportFileBtn'));
  if (!folder) return;
  const targetPath = `${folder.replace(/\/+$/, '')}/dev-commander-profile.json`;
  const { SyncOnboardingService } =
    await import('@dev-commander/ide-workbench/sync-onboarding-service');
  const svc = wb.envInjector.get(SyncOnboardingService);
  try {
    const res = await svc.exportProfileFile(targetPath, deviceLabel, wb.activeProjectRoot());
    wb.toastService.show(wb.i18n.t('settingsSync.exportFileBtn'), {
      detail: wb.i18n.t('settingsSync.secretAudit', { count: res.secretAudit.strippedCount }),
      severity: 'success',
    });
  } catch (err) {
    wb.toastService.show(wb.i18n.t('settingsSync.exportFileBtn'), {
      detail: wb.i18n.formatBackendError(err),
      severity: 'error',
    });
  }
}

export async function runSyncImportFile(wb: WorkbenchHost): Promise<void> {
  const picked = await wb.backend.pickFileDialog(wb.i18n.t('settingsSync.importFileBtn'));
  if (!picked) return;
  const { SyncOnboardingService } =
    await import('@dev-commander/ide-workbench/sync-onboarding-service');
  const svc = wb.envInjector.get(SyncOnboardingService);
  try {
    const res = await svc.importProfileFile(picked, wb.activeProjectRoot());
    await reloadLiveWorkbenchProfile(wb);
    wb.toastService.show(wb.i18n.t('settingsSync.importFileBtn'), {
      detail: wb.i18n.t('settingsSync.secretAudit', { count: res.secretAudit.strippedCount }),
      severity: 'success',
    });
  } catch (err) {
    wb.toastService.show(wb.i18n.t('settingsSync.importFileBtn'), {
      detail: wb.i18n.formatBackendError(err),
      severity: 'error',
    });
  }
}
