import { TestBed } from '@angular/core/testing';
import { App } from './app';

describe('Prompt 019: Accessibility Landmarks & Keyboard Navigation', () => {
  beforeEach(async () => {
    await TestBed.configureTestingModule({
      imports: [App],
    }).compileComponents();
  });

  it('exposes semantic ARIA landmarks and supports F6 keyboard region cycling', () => {
    const fixture = TestBed.createComponent(App);
    fixture.detectChanges();
    const el = fixture.nativeElement as HTMLElement;

    expect(el.querySelector('header[role="banner"]')).toBeTruthy();
    expect(el.querySelector('main')).toBeTruthy();
    expect(el.querySelector('footer[role="contentinfo"]')).toBeTruthy();
    expect(el.querySelector('nav[aria-label="Left Tool Windows"]')).toBeTruthy();

    const app = fixture.componentInstance;
    const before = app.activeFocusRegionIndex();
    app.cycleWorkbenchFocus(new KeyboardEvent('keydown', { key: 'F6' }));
    expect(app.activeFocusRegionIndex()).not.toBe(before);
  });
});
