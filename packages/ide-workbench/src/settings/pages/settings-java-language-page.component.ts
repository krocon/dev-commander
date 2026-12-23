import { Component, OnInit, computed, inject, input, signal } from '@angular/core';
import { LspService } from '../../lsp/lsp.service';
import { SettingsStoreService } from '../settings-store.service';
import { SETTINGS_PAGE_STYLES } from './settings-page-styles';

@Component({
  selector: 'dc-settings-java-language-page',
  template: `
    <div class="dc-page">
      <section class="dc-section" aria-labelledby="dc-java-env-title">
        <h3 id="dc-java-env-title" class="dc-section-title">JDK &amp; Eclipse jdtls</h3>

        <div class="dc-row-inline">
          <span class="dc-label">Detected JDK:</span>
          <code class="dc-code-pill">
            {{
              detectedJava()?.jdk
                ? detectedJava()!.jdk!.javaHome +
                  (detectedJava()!.jdk!.majorVersion
                    ? ' (Java ' + detectedJava()!.jdk!.majorVersion + ')'
                    : '')
                : 'Not detected yet'
            }}
          </code>
          <button
            type="button"
            class="dc-btn-subtle dc-btn-compact"
            [disabled]="probing()"
            (click)="detectEnv()"
          >
            {{ probing() ? 'Detecting...' : 'Detect JDK / jdtls' }}
          </button>
        </div>

        <div class="dc-row-inline">
          <span class="dc-label">Build Tool:</span>
          <code class="dc-code-pill">{{ detectedJava()?.buildTool || 'none' }}</code>
          <span class="dc-label-inline">jdtls:</span>
          <code class="dc-code-pill">
            {{
              detectedJava()?.jdtls?.command || detectedJava()?.jdtls?.launcherJar || 'Not found'
            }}
          </code>
        </div>

        <div class="dc-row-inline">
          <label class="dc-label" for="dc-java-home">JAVA_HOME override:</label>
          <input
            id="dc-java-home"
            type="text"
            class="dc-input dc-input-grow"
            placeholder="Auto-detect JDK 17+"
            [value]="java().javaHome"
            (input)="onJavaHomeChange($event)"
          />
        </div>

        <div class="dc-row-inline">
          <label class="dc-label" for="dc-java-jdtls">jdtls executable / launcher:</label>
          <input
            id="dc-java-jdtls"
            type="text"
            class="dc-input dc-input-grow"
            placeholder="Auto-detect jdtls on PATH"
            [value]="java().jdtlsPath"
            (input)="onJdtlsPathChange($event)"
          />
        </div>
      </section>

      <section class="dc-section" aria-labelledby="dc-java-build-title">
        <h3 id="dc-java-build-title" class="dc-section-title">
          Maven / Gradle &amp; Workspace Cache
        </h3>

        <label class="dc-checkbox-label">
          <input
            id="dc-java-maven"
            type="checkbox"
            [checked]="java().mavenImportEnabled"
            (change)="onBoolChange('mavenImportEnabled', $event)"
          />
          <span>Enable Maven project import in jdtls (Trusted workspaces only)</span>
        </label>

        <label class="dc-checkbox-label">
          <input
            id="dc-java-gradle"
            type="checkbox"
            [checked]="java().gradleImportEnabled"
            (change)="onBoolChange('gradleImportEnabled', $event)"
          />
          <span>Enable Gradle project import in jdtls (Trusted workspaces only)</span>
        </label>

        <div class="dc-row-inline">
          <button
            type="button"
            class="dc-btn-subtle dc-btn-compact"
            [disabled]="cleaningCache()"
            (click)="cleanCache()"
          >
            {{ cleaningCache() ? 'Cleaning...' : 'Clean Java Workspace Cache' }}
          </button>
          @if (cacheFeedback(); as msg) {
            <span class="dc-help" role="status" aria-live="polite">{{ msg }}</span>
          }
        </div>
      </section>
    </div>
  `,
  styles: [
    SETTINGS_PAGE_STYLES,
    `
      .dc-code-pill {
        padding: 3px 8px;
        border-radius: var(--dc-radius-sm);
        border: 1px solid var(--dc-border-subtle);
        background: var(--dc-bg-surface);
        color: var(--dc-text);
        font-family: var(--dc-font-mono);
        font-size: 11px;
      }
    `,
  ],
})
export class SettingsJavaLanguagePageComponent implements OnInit {
  readonly store = inject(SettingsStoreService);
  private readonly lsp = inject(LspService);

  readonly searchQuery = input('');
  readonly java = computed(() => this.store.draft().javaLanguage);
  readonly detectedJava = computed(() => this.lsp.javaEnvironment());
  readonly probing = signal(false);
  readonly cleaningCache = signal(false);
  readonly cacheFeedback = signal<string | null>(null);

  ngOnInit(): void {
    if (!this.detectedJava()) {
      void this.detectEnv();
    }
  }

  async detectEnv(): Promise<void> {
    this.probing.set(true);
    try {
      await this.lsp.detectJavaEnvironment();
    } finally {
      this.probing.set(false);
    }
  }

  onJavaHomeChange(event: Event): void {
    this.store.patchJavaLanguage({ javaHome: (event.target as HTMLInputElement).value });
  }

  onJdtlsPathChange(event: Event): void {
    this.store.patchJavaLanguage({ jdtlsPath: (event.target as HTMLInputElement).value });
  }

  onBoolChange(key: 'mavenImportEnabled' | 'gradleImportEnabled', event: Event): void {
    this.store.patchJavaLanguage({ [key]: (event.target as HTMLInputElement).checked });
  }

  async cleanCache(): Promise<void> {
    this.cleaningCache.set(true);
    this.cacheFeedback.set(null);
    try {
      const removed = await this.lsp.cleanJavaWorkspaceCache();
      this.cacheFeedback.set(
        removed
          ? 'Cleared isolated jdtls -data workspace cache.'
          : 'No jdtls cache directory existed for this workspace.',
      );
    } finally {
      this.cleaningCache.set(false);
    }
  }
}
