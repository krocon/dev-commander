import { TestBed } from '@angular/core/testing';
import { FakeStudioRelay } from '../fake-studio-relay.fixture';
import { STUDIO_LIGHT } from '../studio-theme.fixture';
import { THEME_STUDIO_API } from '../theme-studio.api';
import { StudioAppComponent } from './studio-app.component';
import { StudioStore } from './studio.store';

it('keeps the focus in the editor when the pressed button goes away', async () => {
  const relay = new FakeStudioRelay();
  TestBed.configureTestingModule({
    providers: [{ provide: THEME_STUDIO_API, useValue: relay.studio }],
  });
  const fixture = TestBed.createComponent(StudioAppComponent);
  const el = fixture.nativeElement as HTMLElement;
  document.body.append(el);
  await fixture.whenStable();
  relay.toStudio({
    type: 'init',
    theme: STUDIO_LIGHT,
    draft: null,
    takenNames: [],
    language: 'en',
    platform: 'macos',
    pickShortcut: null,
  });
  const store = TestBed.inject(StudioStore);
  store.edit('--dc-accent');
  store.setColor('--dc-accent', '#010203', 'commit');
  fixture.detectChanges();
  const undo = el.querySelector<HTMLButtonElement>('[data-id=undo]')!;
  undo.focus();
  undo.click();
  fixture.detectChanges();
  expect(undo.disabled).toBe(true);
  expect(document.activeElement).toBe(el.querySelector('dc-sv-area'));
});

it('offers no menu of the WebView (it could load the page again) except in text fields', async () => {
  const relay = new FakeStudioRelay();
  TestBed.configureTestingModule({
    providers: [{ provide: THEME_STUDIO_API, useValue: relay.studio }],
  });
  const fixture = TestBed.createComponent(StudioAppComponent);
  const el = fixture.nativeElement as HTMLElement;
  document.body.append(el);
  await fixture.whenStable();
  const input = document.createElement('input');
  el.append(input);
  const prevented = (target: Element) =>
    !target.dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, cancelable: true }));
  expect(prevented(el)).toBe(true);
  expect(prevented(input)).toBe(false);
});
