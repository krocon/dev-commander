import { Component, inject } from '@angular/core';
import {
  DcFileIconComponent,
  DcIconComponent,
  MenuBarComponent,
  TooltipDirective,
} from '@dev-commander/ui-kit';
import { IdeWorkbenchController } from './ide-workbench.controller';

@Component({
  selector: 'dc-workbench-toolbar',
  imports: [DcFileIconComponent, DcIconComponent, MenuBarComponent, TooltipDirective],
  host: { style: 'display: contents' },
  template: `
    @if (wb.showInAppMenuBar()) {
      <dc-menu-bar />
    }

    <header class="toolbar" role="banner" [attr.aria-label]="wb.i18n.t('toolbar.mainAria')">
      <div class="toolbar-group toolbar-group-left">
        <button
          type="button"
          class="project-badge-btn"
          [attr.aria-label]="wb.i18n.t('toolbar.switchProject')"
          [dcTooltip]="wb.i18n.t('toolbar.switchProject')"
          (click)="wb.openProjectMenu($event)"
        >
          <span class="monogram" aria-hidden="true">
            {{ wb.activeProjectMonogram() }}
          </span>
          <span class="project-name">{{ wb.activeProjectName() }}</span>
          <span class="badge-caret" aria-hidden="true">
            <dc-icon name="chevron-down" [size]="12" tone="muted" />
          </span>
        </button>
        <button
          type="button"
          class="icon-btn"
          [attr.aria-label]="wb.i18n.t('toolbar.openProject')"
          [dcTooltip]="wb.i18n.t('welcome.openFolder')"
          (click)="wb.openProjectFolder(false)"
        >
          <dc-icon name="folder-open" [size]="14" tone="accent" />
          <span class="tb-btn-label">{{ wb.i18n.t('welcome.shortcut.openFolder') }}</span>
        </button>
        @if (wb.gitBranchLabel()) {
          <span class="pill branch-pill" [dcTooltip]="wb.i18n.t('toolbar.gitBranch')">
            <dc-icon name="git-branch" [size]="13" tone="accent" />
            <span>{{ wb.gitBranchLabel() }}</span>
          </span>
        }
        @if (!wb.showWelcomeScreen()) {
          <span class="active-file-chip" [title]="wb.activeFileDisplayPath()">
            <dc-file-icon [path]="wb.activeFileDisplayPath()" [size]="13" />
            <span class="active-file-chip-text active-file-chip-full">{{
              wb.activeFileDisplayPath()
            }}</span>
            <span class="active-file-chip-text active-file-chip-short">{{
              wb.activeFileDisplayName()
            }}</span>
          </span>
        }
      </div>

      <div class="toolbar-group toolbar-group-right">
        <label class="sr-only" for="run-config-select">
          {{ wb.i18n.t('toolbar.runConfigAria') }}
        </label>
        <select
          id="run-config-select"
          class="toolbar-select"
          [disabled]="wb.availableScripts().length === 0"
          [value]="wb.activeRunConfig()"
          (change)="wb.onRunConfigChange($event)"
        >
          @for (script of wb.availableScripts(); track script) {
            <option [value]="script" [selected]="script === wb.activeRunConfig()">
              {{ wb.packagesService.packageManager() }}: {{ script }}
            </option>
          } @empty {
            <option value="" disabled selected>{{ wb.i18n.t('toolbar.noScripts') }}</option>
          }
        </select>
        <button
          type="button"
          class="icon-btn run-btn"
          [attr.aria-label]="wb.i18n.t('toolbar.runSelected')"
          [dcTooltip]="wb.i18n.t('toolbar.runSelected')"
          [disabled]="wb.availableScripts().length === 0 || !wb.activeRunConfig()"
          (click)="wb.runScript(wb.activeRunConfig())"
        >
          <dc-icon name="play" [size]="13" />
          <span class="tb-btn-label">{{ wb.i18n.t('menu.cat.Run') }}</span>
        </button>
        <button
          type="button"
          class="icon-btn"
          [attr.aria-label]="wb.i18n.t('toolbar.debugSelected')"
          [dcTooltip]="wb.i18n.t('toolbar.debugSelected')"
          (click)="wb.startDebugSelected()"
        >
          <dc-icon name="debug" [size]="13" tone="success" />
          <span class="tb-btn-label">{{ wb.i18n.t('tool.debug') }}</span>
        </button>

        <label class="sr-only" for="quick-theme-select">
          {{ wb.i18n.t('toolbar.ideThemeAria') }}
        </label>
        <select
          id="quick-theme-select"
          class="toolbar-select toolbar-theme-select"
          [value]="wb.themeService.ideThemeId()"
          (change)="wb.onIdeThemeChange($event)"
        >
          @for (theme of wb.themeService.themes(); track theme.id) {
            <option [value]="theme.id" [selected]="theme.id === wb.themeService.ideThemeId()">
              {{ theme.name }}
            </option>
          }
        </select>

        <div
          class="layout-toggle-group"
          role="group"
          [attr.aria-label]="wb.i18n.t('toolbar.togglePanelsAria')"
        >
          <button
            type="button"
            class="layout-toggle-btn"
            [class.active]="wb.layoutService.leftDock().open"
            [attr.aria-pressed]="wb.layoutService.leftDock().open"
            [attr.aria-label]="wb.i18n.t('toolbar.toggleLeftSidebar')"
            [dcTooltip]="wb.i18n.t('toolbar.toggleLeftSidebarTip')"
            (click)="wb.toggleLeftDock()"
          >
            <dc-icon name="panel-left" [size]="16" />
          </button>
          <button
            type="button"
            class="layout-toggle-btn"
            [class.active]="wb.layoutService.bottomDock().open"
            [attr.aria-pressed]="wb.layoutService.bottomDock().open"
            [attr.aria-label]="wb.i18n.t('toolbar.toggleBottomPanel')"
            [dcTooltip]="wb.i18n.t('toolbar.toggleBottomPanelTip')"
            (click)="wb.toggleBottomPanel()"
          >
            <dc-icon name="panel-bottom" [size]="16" />
          </button>
          <button
            type="button"
            class="layout-toggle-btn"
            [class.active]="wb.layoutService.rightDock().open"
            [attr.aria-pressed]="wb.layoutService.rightDock().open"
            [attr.aria-label]="wb.i18n.t('toolbar.toggleRightSidebar')"
            [dcTooltip]="wb.i18n.t('toolbar.toggleRightSidebarTip')"
            (click)="wb.toggleRightDock()"
          >
            <dc-icon name="panel-right" [size]="16" />
          </button>
        </div>

        <button
          type="button"
          class="icon-btn"
          [attr.aria-label]="wb.i18n.t('toolbar.searchEverywhere')"
          [dcTooltip]="wb.i18n.t('toolbar.searchEverywhere')"
          (click)="wb.openCommandPalette()"
        >
          <dc-icon name="search" [size]="16" />
          <span class="tb-btn-label">{{ wb.i18n.t('toolbar.searchShort') }}</span>
        </button>

        <button
          type="button"
          class="icon-btn"
          [attr.aria-label]="wb.i18n.t('toolbar.settings')"
          [dcTooltip]="wb.i18n.t('toolbar.settings')"
          (click)="wb.openSettings()"
        >
          <dc-icon name="settings" [size]="16" />
          <span class="tb-btn-label">{{ wb.i18n.t('settings.title') }}</span>
        </button>
      </div>
    </header>
  `,
})
export class WorkbenchToolbarComponent {
  readonly wb = inject(IdeWorkbenchController);
}
