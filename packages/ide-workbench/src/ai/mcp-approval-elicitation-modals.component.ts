import { Component, computed, effect, inject, output, signal } from '@angular/core';
import { ModalDialogComponent } from '@dev-commander/ui-kit';
import { AiAssistantService } from './ai.service';

interface ElicitationSchemaField {
  readonly key: string;
  readonly label: string;
  readonly description: string | null;
  readonly kind: 'string' | 'number' | 'boolean' | 'enum';
  readonly required: boolean;
  readonly options: readonly string[];
}

@Component({
  selector: 'dc-mcp-approval-elicitation-modals',
  imports: [ModalDialogComponent],
  template: `
    <!-- 1. IDE MCP Server Write/Execute Tool Approval Modal -->
    <dc-modal-dialog
      [open]="ai.pendingIdeMcpApproval() !== null"
      title="Approve External MCP Tool Execution"
      width="500px"
      [lightDismiss]="false"
      (closed)="ai.respondIdeMcpApproval(false)"
    >
      @if (ai.pendingIdeMcpApproval(); as req) {
        <div id="dc-mcp-approval-modal" class="mcp-modal-body">
          <p class="mcp-modal-summary">{{ req.summary }}</p>
          <div class="mcp-modal-meta">
            <span><strong>Client:</strong> {{ req.clientName }}</span>
            <span
              ><strong>Tool:</strong> <code>{{ req.toolName }}</code></span
            >
          </div>
          <label class="mcp-modal-label" for="dc-mcp-approval-args">Arguments Preview</label>
          <pre id="dc-mcp-approval-args" class="mcp-modal-pre">{{ req.argumentsPreview }}</pre>
        </div>
      }
      <div dcModalFooter class="mcp-modal-footer">
        <button
          type="button"
          id="dc-mcp-approval-deny-btn"
          class="mcp-modal-btn"
          (click)="ai.respondIdeMcpApproval(false)"
        >
          Deny
        </button>
        <button
          type="button"
          id="dc-mcp-approval-allow-btn"
          class="mcp-modal-btn primary"
          (click)="ai.respondIdeMcpApproval(true)"
        >
          Approve Once
        </button>
      </div>
    </dc-modal-dialog>

    <!-- 2. MCP Client Elicitation Modal (Form Mode & URL Mode per MCP 2025-11-25) -->
    <dc-modal-dialog
      [open]="ai.pendingMcpElicitation() !== null"
      title="MCP Server Input Request"
      width="520px"
      [lightDismiss]="false"
      (closed)="respondElicitation('cancel')"
    >
      @if (ai.pendingMcpElicitation(); as req) {
        <div id="dc-mcp-elicitation-modal" class="mcp-modal-body">
          <div class="mcp-modal-meta">
            <span><strong>Server:</strong> {{ req.serverName }}</span>
            <span class="mcp-modal-badge">
              {{ req.mode === 'url' ? 'URL Mode (Out-of-Band)' : 'Form Mode' }}
            </span>
          </div>
          <p class="mcp-modal-summary">{{ req.message }}</p>

          @if (req.mode === 'url') {
            <div class="mcp-modal-url-box">
              <p class="mcp-modal-warn">
                This MCP server is requesting you open an external URL in your browser. Verify the
                target host before continuing:
              </p>
              <div class="mcp-modal-meta">
                <span
                  ><strong>Host:</strong> <code>{{ req.targetHost ?? 'unknown' }}</code></span
                >
              </div>
              <code class="mcp-modal-url">{{ req.url }}</code>
            </div>
          } @else {
            <p class="mcp-modal-warn">
              Security reminder: never enter passwords, API keys, or secrets into MCP form prompts.
            </p>
            <div class="mcp-modal-fields">
              @for (field of formFields(); track field.key) {
                <div class="mcp-modal-field">
                  <label class="mcp-modal-label" [attr.for]="'dc-elicit-' + field.key">
                    {{ field.label }}
                    @if (field.required) {
                      <span aria-hidden="true">*</span>
                    }
                  </label>
                  @if (field.kind === 'boolean') {
                    <label class="mcp-modal-check">
                      <input
                        [id]="'dc-elicit-' + field.key"
                        type="checkbox"
                        [checked]="!!formValues()[field.key]"
                        (change)="setBoolField(field.key, $event)"
                      />
                      <span>{{ field.description ?? 'Enable' }}</span>
                    </label>
                  } @else if (field.kind === 'enum') {
                    <select
                      [id]="'dc-elicit-' + field.key"
                      class="mcp-modal-input"
                      [value]="stringFieldValue(field.key)"
                      (change)="setStringField(field.key, $event)"
                    >
                      <option value="">Select...</option>
                      @for (opt of field.options; track opt) {
                        <option [value]="opt">{{ opt }}</option>
                      }
                    </select>
                  } @else if (field.kind === 'number') {
                    <input
                      [id]="'dc-elicit-' + field.key"
                      type="number"
                      class="mcp-modal-input"
                      [value]="stringFieldValue(field.key)"
                      (input)="setNumberField(field.key, $event)"
                    />
                  } @else {
                    <input
                      [id]="'dc-elicit-' + field.key"
                      type="text"
                      class="mcp-modal-input"
                      [placeholder]="field.description ?? ''"
                      [value]="stringFieldValue(field.key)"
                      (input)="setStringField(field.key, $event)"
                    />
                  }
                </div>
              }
            </div>
          }
        </div>
      }
      <div dcModalFooter class="mcp-modal-footer">
        <button type="button" class="mcp-modal-btn" (click)="respondElicitation('cancel')">
          Cancel
        </button>
        <button type="button" class="mcp-modal-btn" (click)="respondElicitation('decline')">
          Decline
        </button>
        <button
          type="button"
          id="dc-mcp-elicitation-accept-btn"
          class="mcp-modal-btn primary"
          (click)="acceptElicitation()"
        >
          {{ ai.pendingMcpElicitation()?.mode === 'url' ? 'Open URL & Accept' : 'Submit' }}
        </button>
      </div>
    </dc-modal-dialog>
  `,
  styles: `
    .mcp-modal-body {
      display: flex;
      flex-direction: column;
      gap: 8px;
      font-size: 12px;
      color: var(--dc-text);
    }

    .mcp-modal-summary {
      margin: 0;
      line-height: 1.45;
    }

    .mcp-modal-meta {
      display: flex;
      align-items: center;
      justify-content: space-between;
      gap: 8px;
      flex-wrap: wrap;
      font-size: 11px;
      color: var(--dc-text-muted);
    }

    .mcp-modal-badge {
      padding: 1px 6px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface);
      font-size: 10px;
    }

    .mcp-modal-label {
      font-size: 11px;
      font-weight: 600;
      color: var(--dc-text);
    }

    .mcp-modal-pre {
      margin: 0;
      padding: 8px;
      max-height: 180px;
      overflow: auto;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border-subtle);
      background: var(--ed-bg);
      color: var(--ed-text);
      font-family: var(--dc-font-mono);
      font-size: 11px;
    }

    .mcp-modal-warn {
      margin: 0;
      padding: 6px 8px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-warning);
      background: var(--dc-bg-surface);
      font-size: 11px;
    }

    .mcp-modal-url-box {
      display: flex;
      flex-direction: column;
      gap: 6px;
    }

    .mcp-modal-url {
      display: block;
      padding: 6px 8px;
      border-radius: var(--dc-radius-sm);
      background: var(--ed-bg);
      color: var(--dc-accent);
      font-family: var(--dc-font-mono);
      font-size: 11px;
      word-break: break-all;
    }

    .mcp-modal-fields {
      display: flex;
      flex-direction: column;
      gap: 8px;
    }

    .mcp-modal-field {
      display: flex;
      flex-direction: column;
      gap: 4px;
    }

    .mcp-modal-input {
      padding: 5px 8px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      font-family: var(--dc-font-ui);
      font-size: 12px;
    }

    .mcp-modal-check {
      display: inline-flex;
      align-items: center;
      gap: 6px;
      font-size: 12px;
      cursor: pointer;
    }

    .mcp-modal-footer {
      display: flex;
      justify-content: flex-end;
      gap: 6px;
    }

    .mcp-modal-btn {
      padding: 4px 10px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      font-size: 12px;
      cursor: pointer;
    }

    .mcp-modal-btn.primary {
      background: var(--dc-accent);
      border-color: var(--dc-accent);
      color: var(--dc-accent-fg);
    }
  `,
})
export class McpApprovalElicitationModalsComponent {
  protected readonly ai = inject(AiAssistantService);

  readonly openExternalUrlRequested = output<string>();

  protected readonly formValues = signal<Record<string, unknown>>({});

  protected readonly formFields = computed<readonly ElicitationSchemaField[]>(() => {
    const req = this.ai.pendingMcpElicitation();
    if (!req || req.mode !== 'form' || !req.requestedSchema) {
      return [];
    }
    const schema = req.requestedSchema;
    const props = schema['properties'];
    if (!props || typeof props !== 'object') {
      return [];
    }
    const requiredList = Array.isArray(schema['required'])
      ? (schema['required'] as unknown[]).filter((x): x is string => typeof x === 'string')
      : [];
    const requiredSet = new Set(requiredList);

    const out: ElicitationSchemaField[] = [];
    for (const [key, rawDef] of Object.entries(props as Record<string, unknown>)) {
      const def = (rawDef && typeof rawDef === 'object' ? rawDef : {}) as Record<string, unknown>;
      const rawEnum = Array.isArray(def['enum'])
        ? def['enum'].filter((x): x is string => typeof x === 'string')
        : [];
      const rawType = typeof def['type'] === 'string' ? def['type'] : 'string';
      const kind: ElicitationSchemaField['kind'] =
        rawEnum.length > 0
          ? 'enum'
          : rawType === 'boolean'
            ? 'boolean'
            : rawType === 'number' || rawType === 'integer'
              ? 'number'
              : 'string';
      out.push({
        key,
        label: typeof def['title'] === 'string' ? def['title'] : key,
        description: typeof def['description'] === 'string' ? def['description'] : null,
        kind,
        required: requiredSet.has(key),
        options: rawEnum,
      });
    }
    return out;
  });

  constructor() {
    effect(() => {
      const req = this.ai.pendingMcpElicitation();
      if (req) {
        this.formValues.set({});
      }
    });
  }

  protected stringFieldValue(key: string): string {
    const val = this.formValues()[key];
    return val === undefined || val === null ? '' : String(val);
  }

  protected setStringField(key: string, event: Event): void {
    const value = (event.target as HTMLInputElement | HTMLSelectElement).value;
    this.formValues.update((cur) => ({ ...cur, [key]: value }));
  }

  protected setNumberField(key: string, event: Event): void {
    const raw = (event.target as HTMLInputElement).value;
    const parsed = Number(raw);
    this.formValues.update((cur) => ({ ...cur, [key]: Number.isFinite(parsed) ? parsed : raw }));
  }

  protected setBoolField(key: string, event: Event): void {
    const checked = (event.target as HTMLInputElement).checked;
    this.formValues.update((cur) => ({ ...cur, [key]: checked }));
  }

  protected respondElicitation(action: 'decline' | 'cancel'): void {
    void this.ai.respondMcpElicitation({ action });
  }

  protected acceptElicitation(): void {
    const req = this.ai.pendingMcpElicitation();
    if (!req) {
      return;
    }
    if (req.mode === 'url') {
      if (req.url) {
        this.openExternalUrlRequested.emit(req.url);
      }
      void this.ai.respondMcpElicitation({ action: 'accept' });
      return;
    }
    void this.ai.respondMcpElicitation({
      action: 'accept',
      content: { ...this.formValues() },
    });
  }
}
