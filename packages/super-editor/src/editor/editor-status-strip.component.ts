import { Component, inject } from '@angular/core';
import { DcIconComponent } from '@dev-commander/ui-kit';
import { SUPER_EDITOR_HOST } from './editor-host.token';

@Component({
  selector: 'dc-editor-status-strip',
  imports: [DcIconComponent],
  host: { style: 'display: contents' },
  styleUrl: './editor-status-strip.component.css',
  template: `
    <footer class="se-status" aria-label="Editor status bar">
      @if (se.isImageActiveBuffer()) {
        <div class="se-status-left">
          @if (se.activeImageDimensionsLabel(); as dims) {
            <span class="se-status-item">{{ dims }}</span>
          }
          @if (se.activeImageByteSizeLabel(); as bytes) {
            <span class="se-status-item">{{ bytes }}</span>
          }
        </div>
        <div class="se-status-right">
          @if (se.activeImageMetrics(); as img) {
            <span class="se-status-item">{{
              img.fitMode ? 'Fit (' + img.zoomPct + '%)' : img.zoomPct + '%'
            }}</span>
          }
          <span class="se-status-item">{{ se.activeImageFormatLabel() }} Image</span>
        </div>
      } @else {
        <div class="se-status-left">
          @if (se.vimEnabled()) {
            <span
              class="se-status-item se-vim-badge"
              [attr.data-vim-mode]="se.vimStatus().mode"
              data-testid="se-vim-mode-badge"
            >
              -- {{ se.vimModeBadgeLabel() }} --
              @if (se.vimStatus().pendingKeys) {
                <span class="se-vim-pending">{{ se.vimStatus().pendingKeys }}</span>
              }
              @if (se.vimStatus().recordingRegister; as rec) {
                <span class="se-vim-pending">recording &#64;{{ rec }}</span>
              }
            </span>
          }
          <span class="se-status-item">{{ se.caretLabel() }}</span>
          @if (se.selectionLabel(); as selInfo) {
            <span class="se-status-item se-status-accent">{{ selInfo }}</span>
          }
          @if (se.tabFocusMode()) {
            <button
              type="button"
              class="se-status-btn active"
              data-testid="se-tab-focus-badge"
              aria-label="Tab Moves Focus active (click to restore Tab indent)"
              (click)="se.toggleTabFocusMode()"
            >
              Tab Moves Focus
            </button>
          }
        </div>
        <div class="se-status-right">
          <button
            type="button"
            class="se-status-btn se-lock-btn"
            [class.active]="se.readOnly()"
            [attr.aria-pressed]="se.readOnly()"
            [attr.aria-label]="se.readOnly() ? 'Disable read-only mode' : 'Enable read-only mode'"
            [title]="se.readOnly() ? 'Read-Only (click to unlock)' : 'Writable (click to lock)'"
            (click)="se.toggleReadOnly()"
          >
            <dc-icon
              [name]="se.readOnly() ? 'lock' : 'unlock'"
              [size]="11"
              [tone]="se.readOnly() ? 'warning' : 'muted'"
            />
            <span>{{ se.readOnly() ? 'Read-Only' : 'RW' }}</span>
          </button>
          <button
            type="button"
            class="se-status-btn"
            aria-label="Cycle line number mode"
            title="Cycle Absolute / Relative / Hybrid line numbers"
            (click)="se.cycleLineNumberMode()"
          >
            Ln: {{ se.lineNumberMode() }}
          </button>
          <button
            type="button"
            class="se-status-btn"
            [class.active]="se.activeBufferHasFileTypeOverride()"
            aria-label="Override file type"
            title="Click to Override File Type"
            (click)="se.openActiveFileTypePicker()"
          >
            {{ se.languageLabel() }}
          </button>
          <button
            type="button"
            class="se-status-btn"
            [class.active]="se.encodingPickerOpen()"
            aria-label="Change file encoding"
            title="Reopen or Save with Encoding"
            (click)="se.toggleEncodingPicker()"
          >
            {{ se.encodingLabel() }}
          </button>
          <button
            type="button"
            class="se-status-btn"
            aria-label="Toggle line ending"
            title="Click to cycle LF / CRLF / CR"
            (click)="se.cycleLineEnding()"
          >
            {{ se.lineEndingLabel() }}
          </button>
          <button
            type="button"
            class="se-status-btn"
            aria-label="Toggle indentation style"
            title="Click to toggle spaces and tabs"
            (click)="se.toggleIndentStyle()"
          >
            {{ se.indentLabel() }}
          </button>
          <button
            type="button"
            class="se-status-btn"
            aria-label="Reset editor font size"
            title="Cmd/Ctrl+Wheel to zoom; click to reset"
            (click)="se.fontSize.set(13)"
          >
            {{ se.fontSize() }}px
          </button>
        </div>
      }
    </footer>
  `,
})
export class EditorStatusStripComponent {
  readonly se = inject(SUPER_EDITOR_HOST);
}
