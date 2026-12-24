import {
  afterEveryRender,
  Component,
  DestroyRef,
  DOCUMENT,
  effect,
  ElementRef,
  inject,
  signal,
  untracked,
  viewChild,
  ViewEncapsulation,
} from '@angular/core';
import { I18nService } from '@dev-commander/ui-kit';
import { ColorEditorComponent } from './color-editor/color-editor.component';
import { PickedListComponent } from './picked-list.component';
import { applyChrome } from './studio-chrome';
import { StudioFooterComponent } from './studio-footer.component';
import { StudioGripComponent } from './studio-grip.component';
import { StudioHeaderComponent } from './studio-header.component';
import { StudioToolbarComponent } from './studio-toolbar.component';
import { StudioStore } from './studio.store';
import { TokenListComponent } from './token-list.component';

/** Where the menu of the WebView has copy and paste. */
const TEXT_FIELD = 'input:not([type=checkbox])';

/** Root of the live color editor's window. */
@Component({
  selector: 'dc-theme-studio',
  encapsulation: ViewEncapsulation.None,
  imports: [
    StudioHeaderComponent,
    StudioToolbarComponent,
    PickedListComponent,
    ColorEditorComponent,
    TokenListComponent,
    StudioFooterComponent,
    StudioGripComponent,
  ],
  template: `
    @if (store.base()) {
      <dc-studio-header />
      <dc-studio-toolbar />
      <main #main>
        @if (store.picked().length > 0) {
          <dc-picked-list />
        }
        <dc-color-editor #editor />
        <dc-token-list />
      </main>
      <dc-studio-footer />
      <dc-studio-grip />
    } @else {
      <p class="wait" role="status">{{ error() ?? i18n.t('themeStudio.connecting') }}</p>
    }
  `,
  styleUrl: './studio-app.component.css',
  host: {
    '(document:keydown)': 'onKey($event)',
    '(document:contextmenu)': 'onContextMenu($event)',
  },
})
export class StudioAppComponent {
  protected readonly store = inject(StudioStore);
  protected readonly i18n = inject(I18nService);
  private readonly main = viewChild<ElementRef<HTMLElement>>('main');
  private readonly editor = viewChild<unknown, ElementRef<HTMLElement>>('editor', {
    read: ElementRef,
  });
  protected readonly error = signal<string | null>(null);

  constructor() {
    const doc = inject(DOCUMENT);
    effect(() => applyChrome(doc, this.store.base()?.dark ?? null));
    // a chosen color is there to be edited: its editor comes into view
    effect(() => {
      const token = this.store.editing();
      const main = this.main()?.nativeElement;
      const editor = this.editor()?.nativeElement;
      if (token && main && editor) {
        const spot = untracked(this.store.picked).some((i) => i.token === token);
        main.scrollTop = spot ? 0 : editor.offsetTop - main.offsetTop;
      }
    });
    // a button that goes away or is switched off by its own click must not take the
    // keyboard focus with it
    let last: HTMLElement | null = null;
    const focus = (e: FocusEvent) => (last = e.target as HTMLElement);
    doc.addEventListener('focusin', focus);
    inject(DestroyRef).onDestroy(() => doc.removeEventListener('focusin', focus));
    afterEveryRender(() => {
      const gone = last && (!last.isConnected || (last as HTMLButtonElement).disabled);
      if (gone && [last, doc.body].includes(doc.activeElement as HTMLElement)) {
        last = null;
        const next =
          doc.querySelector('dc-sv-area') ?? doc.querySelector('dc-studio-toolbar button');
        (next as HTMLElement | null)?.focus();
      }
    });
    // the pointer works in the main window: it follows the mouse there only with the focus
    // (macOS), so it gets it as soon as the mouse is on its way
    const leave = (e: MouseEvent) => {
      const { mode, countdownMs } = this.store.pick();
      const typing = doc.activeElement?.matches('input:not([type=checkbox])') === true;
      if (mode !== 'off' && countdownMs === 0 && !typing && e.buttons === 0) {
        this.store.focusMain();
      }
    };
    doc.documentElement.addEventListener('mouseleave', leave);
    inject(DestroyRef).onDestroy(() =>
      doc.documentElement.removeEventListener('mouseleave', leave),
    );
    this.store.connect().catch((err) => this.error.set(this.i18n.formatBackendError(err)));
  }

  /** The WebView's own menu has "Reload" - that would drop the page and its history. */
  protected onContextMenu(e: MouseEvent): void {
    if (!(e.target instanceof Element && e.target.matches(TEXT_FIELD))) {
      e.preventDefault();
    }
  }

  protected onKey(e: KeyboardEvent): void {
    if (this.store.handleKey(e)) {
      e.preventDefault();
    }
  }
}
