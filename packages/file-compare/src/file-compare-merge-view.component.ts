import { Component, inject } from '@angular/core';
import { DcFileIconComponent, DcIconComponent } from '@dev-commander/ui-kit';
import { FILE_COMPARE_HOST } from './file-compare.models';

@Component({
  selector: 'dc-file-compare-merge-view',
  imports: [DcFileIconComponent, DcIconComponent],
  host: { style: 'display: contents' },
  styleUrls: ['./file-compare-shared.css', './file-compare-merge-view.component.css'],
  template: `
    <!-- 3-WAY MERGE EDITOR -->
    @if (fc.mode() === 'merge') {
      <div class="dc-fc-merge-bar">
        <div class="dc-fc-merge-badges">
          <span
            class="dc-fc-badge"
            [class.removed]="fc.mergeResult().hasConflicts"
            [class.added]="!fc.mergeResult().hasConflicts"
          >
            <dc-icon
              [name]="fc.mergeResult().hasConflicts ? 'warning' : 'check-circle'"
              [size]="12"
              [tone]="fc.mergeResult().hasConflicts ? 'danger' : 'success'"
            />
            <span>{{ fc.mergeResult().conflictCount }} unresolved conflict(s)</span>
          </span>
          <span class="dc-fc-badge modified">
            {{ fc.mergeResult().autoMergedCount }} auto-merged
          </span>
        </div>
        <div class="dc-fc-merge-actions">
          <button
            type="button"
            class="dc-fc-btn"
            [class.active]="fc.showBasePane()"
            (click)="fc.toggleBasePane()"
          >
            <span>{{ fc.showBasePane() ? 'Hide Base' : 'Show Base' }}</span>
          </button>
          <button
            type="button"
            class="dc-fc-btn"
            [disabled]="fc.undoStack().length === 0"
            (click)="fc.undoChange()"
          >
            <dc-icon name="undo" [size]="12" />
            <span>Undo</span>
          </button>
          <button
            type="button"
            class="dc-fc-btn"
            [disabled]="fc.redoStack().length === 0"
            (click)="fc.redoChange()"
          >
            <dc-icon name="redo" [size]="12" />
            <span>Redo</span>
          </button>
          <button type="button" class="dc-fc-btn" (click)="fc.resolveAllConflicts('acceptLeft')">
            <dc-icon name="arrow-right" [size]="12" />
            <span>Accept All Left</span>
          </button>
          <button type="button" class="dc-fc-btn" (click)="fc.resolveAllConflicts('acceptRight')">
            <dc-icon name="arrow-left" [size]="12" />
            <span>Accept All Right</span>
          </button>
          <button type="button" class="dc-fc-btn" (click)="fc.applyAllNonConflicting()">
            <dc-icon name="check" [size]="13" />
            <span>Apply Non-Conflicting</span>
          </button>
          <button
            type="button"
            class="dc-fc-btn"
            title="Recompute 3-way merge"
            (click)="fc.recomputeMerge()"
          >
            <dc-icon name="refresh" [size]="13" />
            <span>Recompute</span>
          </button>
          <button
            type="button"
            class="dc-fc-btn primary"
            [disabled]="fc.mergeResult().hasConflicts"
            (click)="fc.emitMergedOutput()"
          >
            <dc-icon name="git-merge" [size]="13" />
            <span>Save &amp; Finish Merge</span>
          </button>
        </div>
      </div>

      @if (fc.mergeOverwriteWarning(); as warn) {
        <div class="dc-fc-merge-warning" role="alert">
          <span>
            Manual edits in Merged Output overlap Conflict #{{ warn.chunkId + 1 }}. Replace merged
            output with this resolution?
          </span>
          <div class="dc-fc-merge-actions">
            <button
              type="button"
              class="dc-fc-mini-btn"
              (click)="fc.confirmOverwriteMergeWarning()"
            >
              Replace Output
            </button>
            <button
              type="button"
              class="dc-fc-mini-btn"
              (click)="fc.mergeOverwriteWarning.set(null)"
            >
              Keep My Edits
            </button>
          </div>
        </div>
      }

      <div class="dc-fc-merge-grid" [class.with-base]="fc.showBasePane()">
        @if (fc.showBasePane()) {
          <div class="dc-fc-merge-col">
            <div class="dc-fc-pane-header">
              <dc-icon name="history" [size]="12" tone="muted" />
              <span class="dc-fc-pane-title">Base ({{ fc.baseLabel() }})</span>
            </div>
            <div class="dc-fc-merge-chunks">
              @for (chunk of fc.mergeResult().chunks; track chunk.id) {
                <div
                  class="dc-fc-chunk"
                  [class.conflict]="chunk.kind === 'conflict' && chunk.resolvedLines === null"
                >
                  @for (line of chunk.baseLines; track $index) {
                    <div class="dc-fc-chunk-line">{{ line }}</div>
                  }
                  @if (chunk.baseLines.length === 0) {
                    <div class="dc-fc-chunk-line empty">(empty in base)</div>
                  }
                </div>
              }
            </div>
          </div>
        }
        <!-- Left Input -->
        <div class="dc-fc-merge-col">
          <div class="dc-fc-pane-header">
            <dc-icon name="arrow-right" [size]="12" tone="muted" />
            <span class="dc-fc-pane-title">Left (Local)</span>
          </div>
          <div class="dc-fc-merge-chunks">
            @for (chunk of fc.mergeResult().chunks; track chunk.id) {
              <div
                class="dc-fc-chunk"
                [class.conflict]="chunk.kind === 'conflict' && chunk.resolvedLines === null"
                [class.auto-left]="chunk.kind === 'autoMergedLeft'"
              >
                @for (line of chunk.leftLines; track $index) {
                  <div class="dc-fc-chunk-line">{{ line }}</div>
                }
                @if (chunk.leftLines.length === 0) {
                  <div class="dc-fc-chunk-line empty">(deleted)</div>
                }
              </div>
            }
          </div>
        </div>

        <!-- Center Result + Conflict Resolver -->
        <div class="dc-fc-merge-col center">
          <div class="dc-fc-pane-header">
            <dc-file-icon [path]="fc.baseLabel()" [size]="14" />
            <span class="dc-fc-pane-title">Result ({{ fc.baseLabel() }})</span>
          </div>
          <div class="dc-fc-merge-chunks">
            @for (chunk of fc.mergeResult().chunks; track chunk.id) {
              <div
                class="dc-fc-chunk"
                [class.conflict]="chunk.kind === 'conflict' && chunk.resolvedLines === null"
                [class.resolved]="chunk.kind === 'conflict' && chunk.resolvedLines !== null"
                [class.auto-left]="chunk.kind === 'autoMergedLeft'"
                [class.auto-right]="chunk.kind === 'autoMergedRight'"
              >
                @if (chunk.kind === 'conflict') {
                  <div class="dc-fc-conflict-bar">
                    <span class="dc-fc-conflict-label">
                      {{ chunk.resolvedLines === null ? 'Conflict' : 'Resolved' }} #{{
                        chunk.id + 1
                      }}
                    </span>
                    <div class="dc-fc-conflict-btns">
                      <label class="dc-fc-check-chip">
                        <input
                          type="checkbox"
                          [checked]="fc.isConflictSideChecked(chunk.id, 'left')"
                          (change)="fc.toggleConflictSide(chunk.id, 'left')"
                        />
                        <span>Current</span>
                      </label>
                      <label class="dc-fc-check-chip">
                        <input
                          type="checkbox"
                          [checked]="fc.isConflictSideChecked(chunk.id, 'right')"
                          (change)="fc.toggleConflictSide(chunk.id, 'right')"
                        />
                        <span>Incoming</span>
                      </label>
                      <button
                        type="button"
                        class="dc-fc-mini-btn"
                        (click)="fc.resolveMergeChunk(chunk.id, { kind: 'acceptLeft' })"
                      >
                        <dc-icon name="arrow-right" [size]="11" />
                        <span>Accept Left</span>
                      </button>
                      <button
                        type="button"
                        class="dc-fc-mini-btn"
                        (click)="fc.resolveMergeChunk(chunk.id, { kind: 'acceptRight' })"
                      >
                        <dc-icon name="arrow-left" [size]="11" />
                        <span>Accept Right</span>
                      </button>
                      <button
                        type="button"
                        class="dc-fc-mini-btn"
                        (click)="fc.resolveMergeChunk(chunk.id, { kind: 'acceptBoth' })"
                      >
                        <dc-icon name="git-merge" [size]="11" />
                        <span>Accept Both</span>
                      </button>
                      <button
                        type="button"
                        class="dc-fc-mini-btn"
                        (click)="fc.resolveMergeChunk(chunk.id, { kind: 'acceptBase' })"
                      >
                        <dc-icon name="undo" [size]="11" />
                        <span>Accept Base</span>
                      </button>
                      <button
                        type="button"
                        class="dc-fc-mini-btn ai"
                        data-testid="merge-ai-suggest-btn"
                        [disabled]="!fc.aiAvailable() || fc.mergeAiBusyChunkId() === chunk.id"
                        [title]="
                          fc.aiAvailable()
                            ? 'Suggest merge resolution with AI (reviewable proposal, never auto-applied)'
                            : fc.aiDisabledHint()
                        "
                        (click)="fc.requestMergeAiSuggestion(chunk)"
                      >
                        <dc-icon name="sparkles" [size]="11" tone="accent" />
                        <span>{{
                          fc.mergeAiBusyChunkId() === chunk.id ? 'Suggesting...' : 'AI Suggest'
                        }}</span>
                      </button>
                    </div>
                  </div>
                  @if (fc.mergeAiSuggestions()[chunk.id]; as aiSug) {
                    <div class="dc-fc-ai-suggestion" data-testid="merge-ai-suggestion-box">
                      <div class="dc-fc-ai-suggestion-hdr">
                        <strong>AI Suggestion ({{ aiSug.model }}) - Review before applying</strong>
                        <div class="dc-fc-conflict-btns">
                          <button
                            type="button"
                            class="dc-fc-mini-btn"
                            data-testid="merge-ai-apply-btn"
                            (click)="fc.applyMergeAiSuggestion(chunk.id)"
                          >
                            Apply Suggestion
                          </button>
                          <button
                            type="button"
                            class="dc-fc-mini-btn"
                            data-testid="merge-ai-dismiss-btn"
                            (click)="fc.dismissMergeAiSuggestion(chunk.id)"
                          >
                            Dismiss
                          </button>
                        </div>
                      </div>
                      <p class="dc-fc-ai-suggestion-explain">{{ aiSug.explanation }}</p>
                      <pre class="dc-fc-ai-suggestion-code">{{ aiSug.resolvedContent }}</pre>
                    </div>
                  }
                  @if (fc.mergeAiError() && fc.mergeAiErrorChunkId() === chunk.id) {
                    <div class="dc-fc-ai-error" role="alert">{{ fc.mergeAiError() }}</div>
                  }
                }

                @if (chunk.resolvedLines !== null) {
                  @for (line of chunk.resolvedLines; track $index) {
                    <div class="dc-fc-chunk-line">{{ line }}</div>
                  }
                  @if (chunk.resolvedLines.length === 0) {
                    <div class="dc-fc-chunk-line empty">(empty)</div>
                  }
                } @else {
                  <div class="dc-fc-chunk-line marker">&lt;&lt;&lt;&lt;&lt;&lt;&lt; LEFT</div>
                  @for (line of chunk.leftLines; track $index) {
                    <div class="dc-fc-chunk-line">{{ line }}</div>
                  }
                  <div class="dc-fc-chunk-line marker">=======</div>
                  @for (line of chunk.rightLines; track $index) {
                    <div class="dc-fc-chunk-line">{{ line }}</div>
                  }
                  <div class="dc-fc-chunk-line marker">&gt;&gt;&gt;&gt;&gt;&gt;&gt; RIGHT</div>
                }
              </div>
            }
          </div>

          <div class="dc-fc-merge-editor-box">
            <label class="dc-fc-pane-header" for="dc-fc-merge-output">
              Editable Merged Output
            </label>
            <textarea
              id="dc-fc-merge-output"
              class="dc-fc-textarea compact"
              [value]="fc.mergeOutputText()"
              (input)="fc.onMergeOutputInput($event)"
            ></textarea>
          </div>
        </div>

        <!-- Right Input -->
        <div class="dc-fc-merge-col">
          <div class="dc-fc-pane-header">
            <dc-icon name="arrow-left" [size]="12" tone="muted" />
            <span class="dc-fc-pane-title">Right (Incoming)</span>
          </div>
          <div class="dc-fc-merge-chunks">
            @for (chunk of fc.mergeResult().chunks; track chunk.id) {
              <div
                class="dc-fc-chunk"
                [class.conflict]="chunk.kind === 'conflict' && chunk.resolvedLines === null"
                [class.auto-right]="chunk.kind === 'autoMergedRight'"
              >
                @for (line of chunk.rightLines; track $index) {
                  <div class="dc-fc-chunk-line">{{ line }}</div>
                }
                @if (chunk.rightLines.length === 0) {
                  <div class="dc-fc-chunk-line empty">(deleted)</div>
                }
              </div>
            }
          </div>
        </div>
      </div>
    }
  `,
})
export class FileCompareMergeViewComponent {
  readonly fc = inject(FILE_COMPARE_HOST);
}
