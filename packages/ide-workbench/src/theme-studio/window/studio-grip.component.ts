import { Component, inject, signal } from '@angular/core';
import { I18nService } from '@dev-commander/ui-kit';
import { THEME_STUDIO_API } from '../theme-studio.api';

/** More than any screen: Rust makes the window as tall as there is room below it. */
const ALL_THE_ROOM = 100_000;

/**
 * Lower edge of the window: pull it to make the window taller. The edge of the system is
 * a few invisible pixels wide and shows no cursor while the main window has the focus
 * (it has, as soon as the pointer is on). APG window splitter with a horizontal line.
 */
@Component({
  selector: 'dc-studio-grip',
  template: '<i aria-hidden="true"></i>',
  styles: `
    :host {
      display: grid;
      flex: none;
      place-items: center;
      height: 14px;
      cursor: ns-resize;
      touch-action: none;
    }
    i {
      width: 44px;
      height: 4px;
      background: var(--dc-text-muted);
      border-radius: 2px;
      opacity: 0.55;
    }
    :host(:hover) i {
      opacity: 1;
    }
    :host(:focus-visible) {
      outline: 2px solid var(--dc-accent);
      outline-offset: -2px;
    }
  `,
  host: {
    role: 'separator',
    tabindex: '0',
    'aria-orientation': 'horizontal',
    '[attr.aria-label]': 'i18n.t("themeStudio.windowHeight")',
    '[attr.aria-valuenow]': 'height()',
    '[title]': 'i18n.t("themeStudio.windowHeightTip")',
    '(window:resize)': 'height.set(viewHeight())',
    '(pointerdown)': 'start($event)',
    '(pointermove)': 'move($event)',
    '(pointerup)': 'from = null',
    '(pointercancel)': 'from = null',
    '(dblclick)': 'ask(allTheRoom)',
    '(keydown)': 'key($event)',
  },
})
export class StudioGripComponent {
  private readonly api = inject(THEME_STUDIO_API);
  protected readonly i18n = inject(I18nService);
  protected readonly allTheRoom = ALL_THE_ROOM;
  protected readonly viewHeight = () => window.innerHeight;
  protected readonly height = signal(window.innerHeight);
  protected from: { readonly y: number; readonly height: number } | null = null;
  private wanted: number | null = null;
  private busy = false;

  protected start(e: PointerEvent): void {
    if (e.button === 0) {
      (e.currentTarget as HTMLElement).setPointerCapture?.(e.pointerId);
      this.from = { y: e.screenY, height: window.innerHeight };
    }
  }

  protected move(e: PointerEvent): void {
    if (this.from) {
      this.ask(this.from.height + e.screenY - this.from.y);
    }
  }

  protected key(e: KeyboardEvent): void {
    if (e.metaKey || e.ctrlKey || e.altKey) {
      return;
    }
    const by = e.shiftKey ? 10 : 40;
    const to = {
      ArrowDown: window.innerHeight + by,
      ArrowUp: window.innerHeight - by,
      End: ALL_THE_ROOM,
      Home: 0,
    }[e.key];
    if (to !== undefined) {
      e.preventDefault();
      this.ask(to);
    }
  }

  /** One request at a time; of those that came meanwhile only the last one counts. */
  protected ask(height: number): void {
    this.wanted = height;
    if (!this.busy) {
      void this.send();
    }
  }

  private async send(): Promise<void> {
    this.busy = true;
    while (this.wanted !== null) {
      const height = this.wanted;
      this.wanted = null;
      await this.api.setHeight(height).catch(() => undefined); // it stays as tall as it is
    }
    this.busy = false;
  }
}
