import { Component, computed, inject, input } from '@angular/core';
import { DcIconComponent } from '@dev-commander/ui-kit';
import { ExtensionHostService } from '../extensions/extension-host.service';

@Component({
  selector: 'dc-vsix-compatibility-banner',
  imports: [DcIconComponent],
  template: `
    <section
      class="vsix-banner"
      [class.vsix-banner-warn]="!auditReport() || auditReport()!.hasUnexecutedCode"
      aria-label="Open VSX VSIX compatibility notice"
    >
      <div class="vsix-head">
        <dc-icon name="info" [size]="13" tone="warning" />
        <strong>Open VSX VSIX Compatibility (Declarative Only)</strong>
        @if (installed()) {
          <button type="button" class="vsix-audit-btn" (click)="runAudit()">
            Inspect Installed VSIX
          </button>
        }
      </div>
      @if (auditReport(); as report) {
        <p class="vsix-copy">{{ report.summary }}</p>
        @if (report.adoptedDeclarative.length > 0) {
          <div class="vsix-group">
            <span class="vsix-ok">Adopted declarative parts:</span>
            <span>{{ report.adoptedDeclarative.join(', ') }}</span>
          </div>
        }
        @if (report.ignoredCodeParts.length > 0) {
          <div class="vsix-group">
            <span class="vsix-warn">Not executed (JS/TS code disabled):</span>
            <span>{{ report.ignoredCodeParts.join('; ') }}</span>
          </div>
        }
      } @else {
        <p class="vsix-copy">
          Declarative assets (color themes, icon themes, grammars, snippets, language metadata) are
          adopted. Bundled VS Code JavaScript/TypeScript runtime code is
          <strong>not executed</strong>
          in Dev Commander — use WebAssembly Component Model (WIT v1) extensions for executable
          logic.
        </p>
      }
      @if (auditError(); as err) {
        <p class="vsix-error" role="alert">VSIX audit failed: {{ err }}</p>
      }
    </section>
  `,
  styles: [
    `
      .vsix-banner {
        display: flex;
        flex-direction: column;
        gap: 4px;
        padding: 8px 10px;
        border-radius: var(--dc-radius-sm);
        border: 1px solid var(--dc-border);
        background: var(--dc-bg-surface-alt);
        font-size: 12px;
        color: var(--dc-text);
      }
      .vsix-banner-warn {
        border-color: var(--dc-warning);
      }
      .vsix-head {
        display: flex;
        align-items: center;
        gap: 6px;
      }
      .vsix-audit-btn {
        margin-left: auto;
        font-size: 11px;
        padding: 2px 8px;
        border-radius: var(--dc-radius-sm);
        border: 1px solid var(--dc-border);
        background: var(--dc-bg-control);
        color: var(--dc-text);
        cursor: pointer;
      }
      .vsix-audit-btn:hover {
        background: var(--dc-bg-control-hover);
      }
      .vsix-copy {
        margin: 0;
        color: var(--dc-text-muted);
        line-height: 1.4;
      }
      .vsix-group {
        display: flex;
        flex-wrap: wrap;
        gap: 4px;
        font-size: 11px;
        color: var(--dc-text-muted);
      }
      .vsix-ok {
        font-weight: 600;
        color: var(--dc-success);
      }
      .vsix-warn {
        font-weight: 600;
        color: var(--dc-warning);
      }
      .vsix-error {
        margin: 2px 0 0;
        font-size: 11px;
        color: var(--dc-danger);
      }
    `,
  ],
})
export class VsixCompatibilityBannerComponent {
  readonly packageId = input.required<string>();
  readonly installed = input<boolean>(false);

  private readonly host = inject(ExtensionHostService);

  protected readonly auditReport = computed(
    () => this.host.vsixAudits().get(this.packageId()) ?? null,
  );
  protected readonly auditError = computed(
    () => this.host.vsixAuditErrors().get(this.packageId()) ?? null,
  );

  protected async runAudit(): Promise<void> {
    await this.host.auditVsix(this.packageId());
  }
}
