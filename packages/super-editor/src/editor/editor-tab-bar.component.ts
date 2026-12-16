import { Component, inject } from '@angular/core';
import { DcFileIconComponent, DcIconComponent, TooltipDirective } from '@dev-commander/ui-kit';
import { SUPER_EDITOR_HOST } from './editor-host.token';

@Component({
  selector: 'dc-editor-tab-bar',
  imports: [DcFileIconComponent, DcIconComponent, TooltipDirective],
  host: { style: 'display: contents' },
  styleUrl: './editor-tab-bar.component.css',
  template: `
    <div class="se-tabbar">
      <div class="se-tabs" role="region" aria-label="Open editor buffers">
        @for (tab of se.orderedBuffers(); track tab.id) {
          @let gitStatus = se.tabGitStatus(tab);
          <div
            class="se-tab"
            draggable="true"
            [attr.data-git-status]="gitStatus !== 'clean' ? gitStatus : null"
            [class.active]="tab.id === se.activeBufferId()"
            [class.pinned]="se.isTabPinned(tab.id)"
            [class.preview]="se.previewBufferId() === tab.id"
            [style.--se-tab-accent]="se.colorCodedTabs() ? se.tabAccent(tab.path) : null"
            (dragstart)="se.onTabDragStart($event, tab.id)"
            (dragover)="se.onTabDragOver($event)"
            (drop)="se.onTabDrop($event, tab.id)"
            (contextmenu)="se.onTabContextMenu($event, tab)"
          >
            <button
              type="button"
              class="se-tab-select"
              [attr.aria-current]="tab.id === se.activeBufferId() ? 'page' : null"
              [dcTooltip]="se.tabTooltip(tab, gitStatus)"
              (click)="se.onTabSelect(tab.id)"
              (dblclick)="se.promotePreviewTab(tab.id)"
            >
              @if (se.isTabPinned(tab.id)) {
                <dc-icon name="pin" [size]="11" tone="accent" />
              }
              <dc-file-icon [path]="tab.path ?? tab.title" [size]="14" />
              <span class="se-tab-title">{{ tab.title }}</span>
              @if (gitStatus !== 'clean') {
                <span class="se-sr-only"> ({{ se.tabGitStatusLabel(gitStatus) }})</span>
              }
              @if (se.tabDisambiguators().get(tab.id); as disambig) {
                <span class="se-tab-path">{{ disambig }}</span>
              }
              @if (tab.dirty) {
                <span
                  class="se-dirty-dot"
                  aria-label="Unsaved changes"
                  title="Unsaved changes"
                ></span>
              }
            </button>
            <button
              type="button"
              class="se-tab-close"
              [attr.aria-label]="'Close ' + tab.title"
              title="Close tab"
              (click)="se.closeTab(tab.id)"
            >
              <dc-icon name="close" [size]="11" />
            </button>
          </div>
        }
      </div>
      <button
        type="button"
        class="se-icon-btn se-new-tab-btn"
        aria-label="New untitled buffer"
        title="New buffer"
        (click)="se.createUntitledBuffer()"
      >
        <dc-icon name="plus" [size]="13" />
      </button>

      <div class="se-tab-actions" role="toolbar" aria-label="Editor view controls">
        @if (se.isSvgActiveBuffer()) {
          <div class="se-svg-mode-group" role="tablist" aria-label="SVG preview mode">
            @for (m of se.svgModes; track m.id) {
              <button
                type="button"
                role="tab"
                class="se-action-btn"
                [class.active]="se.svgViewMode() === m.id"
                [attr.aria-selected]="se.svgViewMode() === m.id"
                (click)="se.svgViewMode.set(m.id)"
              >
                {{ m.label }}
              </button>
            }
          </div>
        }
        @if (se.isMarkdownActiveBuffer()) {
          <div class="se-md-mode-group" role="tablist" aria-label="Markdown preview mode">
            @for (m of se.markdownModes; track m.id) {
              <button
                type="button"
                role="tab"
                class="se-icon-btn se-md-mode-btn"
                [class.active]="se.markdownViewMode() === m.id"
                [attr.aria-selected]="se.markdownViewMode() === m.id"
                [attr.aria-label]="m.title"
                [title]="m.title"
                (click)="se.markdownViewMode.set(m.id)"
              >
                <dc-icon [name]="m.icon" [size]="16" />
              </button>
            }
          </div>
        }
        @if (
          !se.isImageActiveBuffer() && (se.codeActionsOpen() || se.activeCodeActions().length > 0)
        ) {
          <button
            type="button"
            class="se-lightbulb-btn"
            aria-label="Show Code Actions and Quick Fixes"
            title="Code Actions / Quick Fix (Cmd+. or Alt+Enter)"
            (click)="se.toggleCodeActions()"
          >
            <dc-icon name="lightbulb" [size]="15" tone="warning" />
          </button>
        }
        <ng-content select="[dcEditorBreadcrumbs]" />
        @if (!se.isImageActiveBuffer()) {
          <button
            type="button"
            class="se-action-btn"
            [class.active]="se.findOpen()"
            aria-label="Toggle Find and Replace"
            title="Find / Replace (Cmd+F)"
            (click)="se.openFind(false)"
          >
            <dc-icon name="search" [size]="16" />
            <span>Find</span>
          </button>
          <button
            type="button"
            class="se-icon-btn"
            [class.active]="se.wordWrap()"
            [attr.aria-pressed]="se.wordWrap()"
            aria-label="Toggle word wrap"
            title="Toggle Soft Word Wrap (Alt+Z)"
            (click)="se.wordWrap.set(!se.wordWrap())"
          >
            <dc-icon name="word-wrap" [size]="16" />
          </button>
          <button
            type="button"
            class="se-icon-btn"
            [class.active]="se.minimapEnabled()"
            [attr.aria-pressed]="se.minimapEnabled()"
            aria-label="Toggle code minimap"
            title="Toggle Minimap"
            (click)="se.minimapEnabled.set(!se.minimapEnabled())"
          >
            <dc-icon name="minimap" [size]="16" />
          </button>
        }
        <button
          type="button"
          class="se-action-btn"
          [class.active]="se.splitEnabled()"
          aria-label="Toggle split editor view"
          [attr.aria-pressed]="se.splitEnabled()"
          title="Split Editor Right"
          (click)="se.toggleSplitView()"
        >
          <dc-icon name="split-horizontal" [size]="16" />
          <span>Split</span>
        </button>
      </div>
    </div>
  `,
})
export class EditorTabBarComponent {
  readonly se = inject(SUPER_EDITOR_HOST);
}
