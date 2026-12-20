import { Injectable, afterNextRender } from '@angular/core';
import { ProjectMetadata } from '@dev-commander/ide-workbench/tokens';
import { ContextMenuItem } from '@dev-commander/ui-kit';
import { WorkbenchHost } from './workbench-host.token';

export const WELCOME_RECENT_COMPACT_LIMIT = 5;

@Injectable({ providedIn: 'root' })
export class WorkbenchRecentProjectsService {
  private wb!: WorkbenchHost;

  attach(host: WorkbenchHost): void {
    this.wb = host;
  }

  async removeRecentProject(
    project: ProjectMetadata,
    options?: { event?: Event; rowIndex?: number; restoreFocus?: boolean },
  ): Promise<boolean> {
    options?.event?.stopPropagation();
    options?.event?.preventDefault();
    const removed = await this.wb.explorerService.removeRecentProject(project.id);
    if (this.wb.explorerService.recentProjects().length <= WELCOME_RECENT_COMPACT_LIMIT) {
      this.wb.welcomeShowAllRecent.set(false);
    }
    if (removed) {
      this.wb.toastService.show(
        this.wb.i18n.t('project.recent.toastRemoved', { name: project.name }),
        {
          detail: project.rootPath,
          severity: 'info',
        },
      );
      if (options?.restoreFocus) {
        this.scheduleWelcomeRecentFocusRestore(options.rowIndex ?? 0);
      }
    }
    return removed;
  }

  onWelcomeRecentKeydown(project: ProjectMetadata, rowIndex: number, event: KeyboardEvent): void {
    if (event.key !== 'Delete' && event.key !== 'Backspace') {
      return;
    }
    event.preventDefault();
    event.stopPropagation();
    void this.removeRecentProject(project, { rowIndex, restoreFocus: true });
  }

  async clearRecentProjects(options?: { restoreFocus?: boolean }): Promise<number> {
    const count = await this.wb.explorerService.clearRecentProjects();
    this.wb.welcomeShowAllRecent.set(false);
    this.wb.toastService.show(this.wb.i18n.t('project.recent.toastCleared', { count }), {
      severity: 'info',
    });
    if (count > 0 && options?.restoreFocus) {
      this.scheduleWelcomeRecentFocusRestore(0);
    }
    return count;
  }

  async pruneMissingRecentProjects(options?: { restoreFocus?: boolean }): Promise<number> {
    const count = await this.wb.explorerService.pruneMissingRecentProjects();
    if (this.wb.explorerService.recentProjects().length <= WELCOME_RECENT_COMPACT_LIMIT) {
      this.wb.welcomeShowAllRecent.set(false);
    }
    this.wb.toastService.show(this.wb.i18n.t('project.recent.toastPruned', { count }), {
      severity: 'info',
    });
    if (count > 0 && options?.restoreFocus) {
      this.scheduleWelcomeRecentFocusRestore(0);
    }
    return count;
  }

  toggleWelcomeShowAllRecent(): void {
    this.wb.welcomeShowAllRecent.update((expanded) => !expanded);
  }

  openRecentProjectContextMenu(
    project: ProjectMetadata,
    rowIndex: number,
    event: MouseEvent,
  ): void {
    event.preventDefault();
    event.stopPropagation();
    const items: ContextMenuItem[] = [
      {
        id: `welcome.recent.open.${project.id}`,
        label: this.wb.i18n.t('project.recent.openProject'),
        icon: 'folder-open',
        action: () => void this.wb.project.loadProjectAtPath(project.rootPath, false),
      },
      {
        id: `welcome.recent.attach.${project.id}`,
        label: this.wb.i18n.t('project.recent.attachWorkspace'),
        icon: 'folder-plus',
        action: () => void this.wb.project.loadProjectAtPath(project.rootPath, true),
      },
      {
        id: `welcome.recent.remove.${project.id}`,
        label: this.wb.i18n.t('project.recent.removeEntry'),
        icon: 'close',
        danger: true,
        separatorBefore: true,
        action: () => void this.removeRecentProject(project, { rowIndex, restoreFocus: true }),
      },
      {
        id: 'welcome.recent.pruneMissing',
        label: this.wb.i18n.t('project.recent.removeMissing'),
        action: () => void this.pruneMissingRecentProjects({ restoreFocus: true }),
      },
      {
        id: 'welcome.recent.clearAll',
        label: this.wb.i18n.t('project.recent.clearAll'),
        icon: 'trash',
        danger: true,
        action: () => void this.clearRecentProjects({ restoreFocus: true }),
      },
    ];
    this.wb.contextMenu.openAt(
      event.clientX,
      event.clientY,
      items,
      this.wb.i18n.t('project.recent.menuLabel'),
    );
  }

  buildManageRecentMenuItem(
    allRecent: readonly ProjectMetadata[],
    separatorBefore: boolean,
  ): ContextMenuItem | null {
    if (allRecent.length === 0) {
      return null;
    }
    const children: ContextMenuItem[] = [
      ...allRecent.map((proj) => ({
        id: `project.recent.remove.${proj.id}`,
        label: this.wb.i18n.t('project.recent.removeNamed', { name: proj.name }),
        icon: 'close',
        action: () => void this.removeRecentProject(proj),
      })),
      {
        id: 'project.recent.pruneMissing',
        label: this.wb.i18n.t('project.recent.removeMissing'),
        separatorBefore: true,
        action: () => void this.pruneMissingRecentProjects(),
      },
      {
        id: 'project.recent.clearAll',
        label: this.wb.i18n.t('project.recent.clearAll'),
        icon: 'trash',
        danger: true,
        action: () => void this.clearRecentProjects(),
      },
    ];
    return {
      id: 'project.recent.manage',
      label: this.wb.i18n.t('project.recent.manage'),
      separatorBefore,
      children,
    };
  }

  private scheduleWelcomeRecentFocusRestore(removedIndex: number): void {
    if (typeof document === 'undefined' || !this.wb.showWelcomeScreen()) {
      return;
    }
    afterNextRender(
      () => {
        if (!this.wb.showWelcomeScreen()) {
          return;
        }
        const openButtons = document.querySelectorAll<HTMLButtonElement>(
          '[data-testid="dc-welcome-recent-open"]',
        );
        if (openButtons.length > 0) {
          const targetIdx = Math.min(Math.max(0, removedIndex), openButtons.length - 1);
          openButtons.item(targetIdx)?.focus();
          return;
        }
        document
          .querySelector<HTMLButtonElement>('[data-testid="dc-welcome-open-folder-btn"]')
          ?.focus();
      },
      { injector: this.wb.envInjector },
    );
  }
}
