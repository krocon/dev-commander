import {
  EnvironmentInjector,
  createEnvironmentInjector,
  runInInjectionContext,
} from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { injectThemeRevision } from './theme-revision';

describe('injectThemeRevision', () => {
  it('counts when the colors change, until its owner is gone', async () => {
    const root = document.documentElement;
    const owner = createEnvironmentInjector([], TestBed.inject(EnvironmentInjector));
    const revision = runInInjectionContext(owner, injectThemeRevision);
    root.setAttribute('data-dc-look', 'a');
    await Promise.resolve();
    expect(revision()).toBe(1);
    root.setAttribute('data-dc-other', 'a');
    await Promise.resolve();
    expect(revision()).toBe(1);
    owner.destroy();
    root.setAttribute('data-dc-look', 'b');
    await Promise.resolve();
    expect(revision()).toBe(1);
    root.removeAttribute('data-dc-look');
    root.removeAttribute('data-dc-other');
  });
});
