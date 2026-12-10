import { Component, inject } from '@angular/core';
import { DcIconComponent } from '@dev-commander/ui-kit';
import { IdeWorkbenchController } from './ide-workbench.controller';

@Component({
  selector: 'dc-workbench-inline-completion-popover',
  imports: [DcIconComponent],
  host: { style: 'display: contents' },
  template: `
    <div
      class="ic-pop-backdrop"
      aria-hidden="true"
      (click)="wb.inlineCompletionPopoverOpen.set(false)"
    ></div>
    <section
      id="dc-inline-completion-popover"
      class="ic-pop-panel"
      role="dialog"
      aria-label="Inline Completion Status and Controls"
      aria-modal="false"
    >
      <header class="ic-pop-header">
        <div class="ic-pop-title">
          <dc-icon name="sparkles" [size]="13" />
          <strong>Inline Completion</strong>
          <span class="ic-pop-badge" [attr.data-state]="wb.inlineCompletionStatusBarState()">
            {{ wb.inlineCompletionStatusBarLabel() }}
          </span>
        </div>
        <button
          type="button"
          class="ic-pop-close"
          aria-label="Close Inline Completion Popover"
          (click)="wb.inlineCompletionPopoverOpen.set(false)"
        >
          <dc-icon name="close" [size]="12" />
        </button>
      </header>
      <div class="ic-pop-body">
        <p class="ic-pop-detail">
          {{ wb.inlineCompletionStatusBarTooltip() }}
        </p>
        <div class="ic-pop-modes" role="group" aria-label="Inline Completion Mode">
          <button
            type="button"
            class="ic-pop-btn"
            data-testid="inline-mode-local-btn"
            [class.primary]="wb.inlineCompletionStatusBarState() === 'local'"
            (click)="wb.setInlineCompletionModeFromStatusBar('local')"
          >
            Local (Ollama)
          </button>
          <button
            type="button"
            class="ic-pop-btn"
            data-testid="inline-mode-cloud-btn"
            [class.primary]="wb.inlineCompletionStatusBarState() === 'cloud'"
            [disabled]="
              !wb.settingsStore.committed().codeCompletion.cloudCompletionConsent &&
              !wb.showCloudCompletionOnboarding()
            "
            (click)="wb.setInlineCompletionModeFromStatusBar('cloud')"
          >
            Cloud
          </button>
          <button
            type="button"
            class="ic-pop-btn"
            data-testid="inline-mode-off-btn"
            [class.primary]="wb.inlineCompletionStatusBarState() === 'off'"
            (click)="wb.setInlineCompletionModeFromStatusBar('off')"
          >
            Off
          </button>
        </div>
        @if (wb.aiAssistantService.inlineCompletionStatus(); as st) {
          <div class="ic-pop-meta">
            <span>
              Target: &lt;
              {{ st.state === 'cloud' ? st.telemetry.targetCloudMs : st.telemetry.targetLocalMs }}
              ms
              @if (st.telemetry.sampleCount > 0) {
                | Last: {{ st.telemetry.lastLatencyMs ?? 0 }} ms | p50:
                {{ st.telemetry.p50LatencyMs ?? 0 }} ms | p95:
                {{ st.telemetry.p95LatencyMs ?? 0 }} ms (n={{ st.telemetry.sampleCount }})
              }
            </span>
          </div>
        }
        @if (
          wb.showCloudCompletionOnboarding() ||
          (wb.aiAssistantService.inlineCompletionStatus()?.cloudProviderAvailable &&
            !wb.settingsStore.committed().codeCompletion.cloudCompletionConsent)
        ) {
          <div
            class="ic-pop-onboarding"
            data-testid="cloud-completion-onboarding"
            role="region"
            aria-label="Cloud Inline Completion Opt-In"
          >
            <div class="ic-pop-onboarding-title">Enable Cloud Inline Completion (Opt-In)?</div>
            <p class="ic-pop-onboarding-copy">
              No local Ollama FIM model is running, but a cloud provider is configured. If you opt
              in, code surrounding your caret, imports, and open symbol signatures will be sent to
              your cloud provider (.dcaiignore and secret redaction stay active). Cloud completion
              is never enabled automatically.
            </p>
            <div class="ic-pop-onboarding-actions">
              <button
                id="dc-inline-cloud-optin-btn"
                type="button"
                class="ic-pop-btn primary"
                (click)="wb.acceptCloudCompletionOptIn()"
              >
                Enable Cloud Completion
              </button>
              <button
                type="button"
                class="ic-pop-btn"
                (click)="wb.dismissCloudCompletionOnboarding()"
              >
                Keep Local / Off
              </button>
            </div>
          </div>
        }
      </div>
    </section>
  `,
  styles: `
    .ic-pop-backdrop {
      position: fixed;
      inset: 0;
      z-index: 44;
    }

    .ic-pop-panel {
      position: fixed;
      right: 14px;
      bottom: 30px;
      width: 340px;
      z-index: 45;
      border: 1px solid var(--dc-border);
      border-radius: var(--dc-radius-md);
      background: var(--dc-bg-elevated);
      color: var(--dc-text);
      box-shadow: var(--dc-shadow-popover);
      display: flex;
      flex-direction: column;
      overflow: hidden;
    }

    .ic-pop-header {
      display: flex;
      align-items: center;
      justify-content: space-between;
      padding: 8px 10px;
      border-bottom: 1px solid var(--dc-border-subtle);
      background: var(--dc-bg-surface);
    }

    .ic-pop-title {
      display: inline-flex;
      align-items: center;
      gap: 6px;
      font-size: 12px;
    }

    .ic-pop-badge {
      font-size: 10px;
      padding: 1px 6px;
      border-radius: var(--dc-radius-sm);
      background: var(--dc-bg-hover);
      color: var(--dc-text);
    }

    .ic-pop-badge[data-state='noModel'] {
      color: var(--dc-warning);
    }

    .ic-pop-badge[data-state='local'],
    .ic-pop-badge[data-state='cloud'] {
      color: var(--dc-accent);
    }

    .ic-pop-close {
      border: 0;
      background: transparent;
      color: var(--dc-text-muted);
      cursor: pointer;
      font-size: 13px;
      padding: 0 4px;
    }

    .ic-pop-body {
      padding: 10px;
      display: flex;
      flex-direction: column;
      gap: 8px;
      font-size: 12px;
    }

    .ic-pop-detail {
      margin: 0;
      color: var(--dc-text-muted);
      line-height: 1.4;
    }

    .ic-pop-modes {
      display: flex;
      gap: 6px;
      flex-wrap: wrap;
    }

    .ic-pop-btn {
      border: 1px solid var(--dc-border-subtle);
      border-radius: var(--dc-radius-sm);
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      padding: 4px 8px;
      font-size: 11px;
      cursor: pointer;
    }

    .ic-pop-btn.primary {
      border-color: var(--dc-accent);
      background: var(--dc-accent);
      color: var(--dc-accent-fg);
    }

    .ic-pop-btn:disabled {
      opacity: 0.5;
      cursor: not-allowed;
    }

    .ic-pop-meta {
      font-size: 11px;
      color: var(--dc-text-muted);
      font-family: var(--dc-font-mono);
    }

    .ic-pop-onboarding {
      border: 1px solid var(--dc-accent);
      border-radius: var(--dc-radius-sm);
      padding: 8px;
      background: var(--dc-bg-surface);
      display: flex;
      flex-direction: column;
      gap: 6px;
    }

    .ic-pop-onboarding-title {
      font-weight: 600;
      font-size: 12px;
      color: var(--dc-text);
    }

    .ic-pop-onboarding-copy {
      margin: 0;
      font-size: 11px;
      color: var(--dc-text-muted);
      line-height: 1.4;
    }

    .ic-pop-onboarding-actions {
      display: flex;
      gap: 6px;
    }
  `,
})
export class WorkbenchInlineCompletionPopoverComponent {
  readonly wb = inject(IdeWorkbenchController);
}
