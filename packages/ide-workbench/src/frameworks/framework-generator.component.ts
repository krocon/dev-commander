import {
  Component,
  computed,
  effect,
  inject,
  input,
  linkedSignal,
  output,
  signal,
} from '@angular/core';
import { ModalDialogComponent } from '@dev-commander/ui-kit';
import { buildLocalFrameworkPreview } from './workspace-packages.in-memory';
import {
  FrameworkGeneratorKind,
  GeneratedFile,
  GeneratorFrameworkFamily,
  WorkspacePackagesService,
} from './workspace-packages.service';

export interface GeneratorArtifactOption {
  readonly kind: FrameworkGeneratorKind;
  readonly framework: GeneratorFrameworkFamily;
  readonly label: string;
  readonly description: string;
}

const FRAMEWORK_TABS: readonly {
  readonly id: GeneratorFrameworkFamily;
  readonly label: string;
}[] = [
  { id: 'angular', label: 'Angular' },
  { id: 'nestJs', label: 'NestJS' },
  { id: 'vue', label: 'Vue' },
  { id: 'react', label: 'React' },
];

const ARTIFACT_OPTIONS: readonly GeneratorArtifactOption[] = [
  {
    kind: 'angularComponent',
    framework: 'angular',
    label: 'Component',
    description: 'Zoneless Angular 22 component with Signals, input()/output() + spec',
  },
  {
    kind: 'angularService',
    framework: 'angular',
    label: 'Service',
    description: 'Root-provided Signal state service + spec',
  },
  {
    kind: 'angularDirective',
    framework: 'angular',
    label: 'Directive',
    description: 'Standalone attribute directive with host bindings',
  },
  {
    kind: 'angularPipe',
    framework: 'angular',
    label: 'Pipe',
    description: 'Pure transform pipe',
  },
  {
    kind: 'angularGuard',
    framework: 'angular',
    label: 'Guard',
    description: 'Functional CanActivateFn route guard',
  },
  {
    kind: 'nestModule',
    framework: 'nestJs',
    label: 'Module',
    description: 'NestJS @Module wiring controller and service',
  },
  {
    kind: 'nestController',
    framework: 'nestJs',
    label: 'Controller',
    description: 'NestJS @Controller with GET/POST handlers + spec',
  },
  {
    kind: 'nestService',
    framework: 'nestJs',
    label: 'Service',
    description: 'Injectable NestJS domain service + spec',
  },
  {
    kind: 'nestDto',
    framework: 'nestJs',
    label: 'DTO',
    description: 'Typed Create DTO class',
  },
  {
    kind: 'vueComponent',
    framework: 'vue',
    label: 'SFC Component',
    description: 'Vue 3 <script setup lang="ts"> single-file component',
  },
  {
    kind: 'vueComposable',
    framework: 'vue',
    label: 'Composable',
    description: 'Typed Vue Composition API composable (useX)',
  },
  {
    kind: 'vuePiniaStore',
    framework: 'vue',
    label: 'Pinia Store',
    description: 'Pinia setup store with ref and computed',
  },
  {
    kind: 'reactComponent',
    framework: 'react',
    label: 'Component (TSX)',
    description: 'Typed React function component + Vitest spec',
  },
  {
    kind: 'reactHook',
    framework: 'react',
    label: 'Custom Hook',
    description: 'Typed React hook with useState/useCallback',
  },
  {
    kind: 'reactContext',
    framework: 'react',
    label: 'Context',
    description: 'React Context + Provider + typed hook',
  },
];

@Component({
  selector: 'dc-framework-generator',
  imports: [ModalDialogComponent],
  template: `
    <dc-modal-dialog
      [open]="open()"
      title="Framework Code Generator"
      width="780px"
      (closed)="onClose()"
    >
      <div class="dc-gen-layout">
        <div class="dc-gen-tabs" role="tablist" aria-label="Target framework">
          @for (tab of frameworkTabs; track tab.id) {
            <button
              type="button"
              role="tab"
              class="dc-gen-tab"
              [class.active]="selectedFramework() === tab.id"
              [attr.aria-selected]="selectedFramework() === tab.id"
              (click)="selectFramework(tab.id)"
            >
              {{ tab.label }}
            </button>
          }
        </div>

        <div class="dc-gen-grid">
          <div class="dc-gen-form">
            <div class="dc-gen-field">
              <span class="dc-gen-label">Artifact Type</span>
              <div class="dc-gen-artifacts" role="radiogroup" aria-label="Artifact type">
                @for (item of visibleArtifacts(); track item.kind) {
                  <button
                    type="button"
                    role="radio"
                    class="dc-gen-artifact-btn"
                    [class.selected]="selectedKind() === item.kind"
                    [attr.aria-checked]="selectedKind() === item.kind"
                    (click)="selectedKind.set(item.kind)"
                  >
                    <span class="dc-gen-artifact-title">{{ item.label }}</span>
                    <span class="dc-gen-artifact-desc">{{ item.description }}</span>
                  </button>
                }
              </div>
            </div>

            <div class="dc-gen-field">
              <label class="dc-gen-label" for="dc-gen-name-input">Name</label>
              <input
                id="dc-gen-name-input"
                type="text"
                class="dc-gen-input"
                placeholder="e.g. UserProfile or order-summary"
                [value]="artifactName()"
                (input)="onNameInput($event)"
              />
              @if (!isNameValid()) {
                <span class="dc-gen-hint-error">
                  Enter a name with at least one ASCII letter or digit.
                </span>
              }
            </div>

            <div class="dc-gen-field">
              <label class="dc-gen-label" for="dc-gen-dir-input">Target Directory</label>
              <input
                id="dc-gen-dir-input"
                type="text"
                class="dc-gen-input"
                placeholder="src/app"
                [value]="targetDir()"
                (input)="onTargetDirInput($event)"
              />
              @if (suggestedDirs().length > 0) {
                <div class="dc-gen-dir-chips" aria-label="Workspace directory shortcuts">
                  @for (dir of suggestedDirs(); track dir) {
                    <button type="button" class="dc-gen-chip" (click)="targetDir.set(dir)">
                      {{ dir }}
                    </button>
                  }
                </div>
              }
            </div>

            @if (errorMessage(); as errMsg) {
              <div class="dc-gen-error" role="alert">{{ errMsg }}</div>
            }
          </div>

          <div class="dc-gen-preview" aria-label="Generated code preview">
            <div class="dc-gen-preview-header">
              <span class="dc-gen-label">Live Preview</span>
              <span class="dc-gen-file-count">
                {{ previewFiles().length }} {{ previewFiles().length === 1 ? 'file' : 'files' }}
              </span>
            </div>

            @if (previewFiles().length > 0) {
              <div class="dc-gen-file-tabs" role="tablist" aria-label="Generated files">
                @for (file of previewFiles(); track file.relPath; let idx = $index) {
                  <button
                    type="button"
                    role="tab"
                    class="dc-gen-file-tab"
                    [class.active]="activePreviewIndex() === idx"
                    [attr.aria-selected]="activePreviewIndex() === idx"
                    [title]="file.relPath"
                    (click)="activePreviewIndex.set(idx)"
                  >
                    {{ fileBaseName(file.relPath) }}
                  </button>
                }
              </div>

              @if (activePreviewFile(); as file) {
                <div class="dc-gen-path-bar">{{ file.relPath }}</div>
                <pre class="dc-gen-code"><code>{{ file.content }}</code></pre>
              }
            } @else {
              <div class="dc-gen-preview-empty">
                Enter an artifact name to preview generated code.
              </div>
            }
          </div>
        </div>
      </div>

      <ng-container dcModalFooter>
        <button type="button" class="dc-gen-btn" (click)="onClose()">Cancel</button>
        <button
          type="button"
          class="dc-gen-btn primary"
          [disabled]="!canGenerate()"
          (click)="onGenerate()"
        >
          @if (generating()) {
            Generating...
          } @else {
            Generate ({{ previewFiles().length }})
          }
        </button>
      </ng-container>
    </dc-modal-dialog>
  `,
  styles: `
    .dc-gen-layout {
      display: flex;
      flex-direction: column;
      gap: 12px;
      font-family: var(--dc-font-ui);
      color: var(--dc-text);
    }

    .dc-gen-tabs {
      display: flex;
      gap: 6px;
      flex-wrap: wrap;
      border-bottom: 1px solid var(--dc-border-subtle);
      padding-bottom: 8px;
    }

    .dc-gen-tab {
      padding: 5px 12px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface-alt);
      color: var(--dc-text-muted);
      font-size: 12px;
      font-weight: 600;
      cursor: pointer;
    }

    .dc-gen-tab.active {
      background: var(--dc-bg-selected);
      color: var(--dc-accent);
      border-color: var(--dc-accent);
    }

    .dc-gen-grid {
      display: grid;
      grid-template-columns: minmax(250px, 290px) minmax(0, 1fr);
      gap: 14px;
      min-height: 360px;
    }

    .dc-gen-form {
      display: flex;
      flex-direction: column;
      gap: 10px;
    }

    .dc-gen-field {
      display: flex;
      flex-direction: column;
      gap: 4px;
    }

    .dc-gen-label {
      font-size: 11px;
      font-weight: 600;
      color: var(--dc-text-muted);
    }

    .dc-gen-artifacts {
      display: flex;
      flex-direction: column;
      gap: 4px;
    }

    .dc-gen-artifact-btn {
      display: flex;
      flex-direction: column;
      gap: 2px;
      padding: 6px 8px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border-subtle);
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      text-align: left;
      cursor: pointer;
    }

    .dc-gen-artifact-btn:hover {
      background: var(--dc-bg-hover);
    }

    .dc-gen-artifact-btn.selected {
      background: var(--dc-bg-selected);
      border-color: var(--dc-accent);
    }

    .dc-gen-artifact-title {
      font-size: 12px;
      font-weight: 600;
    }

    .dc-gen-artifact-desc {
      font-size: 11px;
      color: var(--dc-text-muted);
    }

    .dc-gen-input {
      height: 28px;
      padding: 2px 8px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      font-family: var(--dc-font-mono);
      font-size: 12px;
    }

    .dc-gen-dir-chips {
      display: flex;
      flex-wrap: wrap;
      gap: 4px;
      margin-top: 2px;
    }

    .dc-gen-chip {
      padding: 2px 6px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border-subtle);
      background: var(--dc-bg-surface-alt);
      color: var(--dc-text-muted);
      font-family: var(--dc-font-mono);
      font-size: 10px;
      cursor: pointer;
    }

    .dc-gen-chip:hover {
      background: var(--dc-bg-hover);
      color: var(--dc-text);
    }

    .dc-gen-hint-error,
    .dc-gen-error {
      font-size: 11px;
      color: var(--dc-danger);
    }

    .dc-gen-preview {
      display: flex;
      flex-direction: column;
      min-width: 0;
      border: 1px solid var(--dc-border);
      border-radius: var(--dc-radius-md);
      background: var(--ed-bg);
      overflow: hidden;
    }

    .dc-gen-preview-header {
      display: flex;
      align-items: center;
      justify-content: space-between;
      padding: 6px 10px;
      background: var(--dc-bg-header);
      border-bottom: 1px solid var(--dc-border-subtle);
    }

    .dc-gen-file-count {
      font-size: 11px;
      color: var(--dc-text-muted);
    }

    .dc-gen-file-tabs {
      display: flex;
      gap: 4px;
      padding: 4px 8px;
      background: var(--dc-bg-surface-alt);
      border-bottom: 1px solid var(--dc-border-subtle);
      overflow-x: auto;
    }

    .dc-gen-file-tab {
      padding: 3px 8px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border-subtle);
      background: var(--dc-bg-surface);
      color: var(--dc-text-muted);
      font-family: var(--dc-font-mono);
      font-size: 11px;
      cursor: pointer;
      white-space: nowrap;
    }

    .dc-gen-file-tab.active {
      background: var(--dc-bg-selected);
      color: var(--dc-text);
      border-color: var(--dc-accent);
      font-weight: 600;
    }

    .dc-gen-path-bar {
      padding: 4px 10px;
      background: var(--ed-gutter-bg);
      border-bottom: 1px solid var(--dc-border-subtle);
      color: var(--ed-gutter-fg);
      font-family: var(--dc-font-mono);
      font-size: 11px;
    }

    .dc-gen-code {
      margin: 0;
      padding: 10px 12px;
      flex: 1;
      overflow: auto;
      max-height: 320px;
      background: var(--ed-bg);
      color: var(--ed-text);
      font-family: var(--dc-font-mono);
      font-size: 12px;
      line-height: 1.5;
    }

    .dc-gen-preview-empty {
      padding: 24px 16px;
      text-align: center;
      color: var(--dc-text-muted);
      font-size: 12px;
    }

    .dc-gen-btn {
      height: 28px;
      padding: 0 12px;
      border-radius: var(--dc-radius-sm);
      border: 1px solid var(--dc-border);
      background: var(--dc-bg-surface);
      color: var(--dc-text);
      font-size: 12px;
      font-weight: 500;
      cursor: pointer;
    }

    .dc-gen-btn:hover:not(:disabled) {
      background: var(--dc-bg-hover);
    }

    .dc-gen-btn.primary {
      border-color: var(--dc-accent);
      background: var(--dc-accent);
      color: var(--dc-accent-fg);
    }

    .dc-gen-btn:disabled {
      opacity: 0.5;
      cursor: not-allowed;
    }

    .dc-gen-tab:focus-visible,
    .dc-gen-artifact-btn:focus-visible,
    .dc-gen-input:focus-visible,
    .dc-gen-chip:focus-visible,
    .dc-gen-file-tab:focus-visible,
    .dc-gen-btn:focus-visible {
      outline: none;
      box-shadow: var(--dc-focus-ring);
    }
  `,
})
export class FrameworkGeneratorComponent {
  private readonly packagesService = inject(WorkspacePackagesService);

  readonly open = input<boolean>(false);
  readonly initialFramework = input<GeneratorFrameworkFamily>('angular');
  readonly initialTargetDir = input<string>('src/app');

  readonly closed = output<void>();
  readonly filesGenerated = output<readonly GeneratedFile[]>();

  readonly frameworkTabs = FRAMEWORK_TABS;
  readonly selectedFramework = linkedSignal<GeneratorFrameworkFamily>(() =>
    this.initialFramework(),
  );
  readonly visibleArtifacts = computed<readonly GeneratorArtifactOption[]>(() =>
    ARTIFACT_OPTIONS.filter((opt) => opt.framework === this.selectedFramework()),
  );
  readonly selectedKind = linkedSignal<FrameworkGeneratorKind>(
    () => this.visibleArtifacts()[0]?.kind ?? 'angularComponent',
  );
  readonly artifactName = signal<string>('WorkspaceCard');
  readonly targetDir = linkedSignal<string>(() => this.initialTargetDir());
  readonly generating = signal<boolean>(false);
  readonly errorMessage = signal<string | null>(null);
  readonly previewFiles = signal<readonly GeneratedFile[]>([]);
  readonly activePreviewIndex = linkedSignal<number>(() => {
    const len = this.previewFiles().length;
    return len > 0 ? 0 : 0;
  });

  readonly isNameValid = computed<boolean>(() => /[a-zA-Z0-9]/.test(this.artifactName()));
  readonly canGenerate = computed<boolean>(
    () => this.isNameValid() && this.previewFiles().length > 0 && !this.generating(),
  );

  readonly activePreviewFile = computed<GeneratedFile | null>(() => {
    const files = this.previewFiles();
    const index = this.activePreviewIndex();
    return files[index] ?? files[0] ?? null;
  });

  readonly suggestedDirs = computed<readonly string[]>(() => {
    const dirs = this.packagesService
      .packages()
      .filter((pkg) => pkg.relDir !== '.')
      .map((pkg) => `${pkg.relDir}/src`);
    return dirs.slice(0, 4);
  });

  constructor() {
    effect((onCleanup) => {
      const kind = this.selectedKind();
      const name = this.artifactName();
      const dir = this.targetDir();

      if (!/[a-zA-Z0-9]/.test(name)) {
        this.previewFiles.set([]);
        return;
      }

      // Immediate synchronous fallback preview so UI updates with zero flicker,
      // then reconcile with backend API response.
      this.previewFiles.set(buildLocalFrameworkPreview(kind, name, dir));

      let cancelled = false;
      onCleanup(() => {
        cancelled = true;
      });

      void this.packagesService
        .previewFrameworkFiles(kind, name, dir)
        .then((files) => {
          if (!cancelled) {
            this.previewFiles.set(files);
          }
        })
        .catch(() => {
          // Keep local preview if backend preview fails.
        });
    });
  }

  selectFramework(framework: GeneratorFrameworkFamily): void {
    this.selectedFramework.set(framework);
    this.errorMessage.set(null);
  }

  onNameInput(event: Event): void {
    const inputEl = event.target as HTMLInputElement;
    this.artifactName.set(inputEl.value);
    this.errorMessage.set(null);
  }

  onTargetDirInput(event: Event): void {
    const inputEl = event.target as HTMLInputElement;
    this.targetDir.set(inputEl.value);
    this.errorMessage.set(null);
  }

  fileBaseName(relPath: string): string {
    const parts = relPath.split('/');
    return parts[parts.length - 1] ?? relPath;
  }

  async onGenerate(): Promise<void> {
    if (!this.canGenerate()) {
      return;
    }
    this.generating.set(true);
    this.errorMessage.set(null);

    try {
      const generated = await this.packagesService.generateFrameworkFiles(
        this.selectedKind(),
        this.artifactName().trim(),
        this.targetDir().trim(),
      );
      this.filesGenerated.emit(generated);
      this.closed.emit();
    } catch (err: unknown) {
      const message = err instanceof Error ? err.message : 'Failed to generate files';
      this.errorMessage.set(message);
    } finally {
      this.generating.set(false);
    }
  }

  onClose(): void {
    this.errorMessage.set(null);
    this.closed.emit();
  }
}
