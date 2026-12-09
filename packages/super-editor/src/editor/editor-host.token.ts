import { ElementRef, InjectionToken, Signal } from '@angular/core';
import type { BufferSummary } from '../editor-backend.models';
import type { InlineEditMentionChip } from '../editor-inline-edit-zone.component';
import type { SuperEditorComponent } from '../super-editor.component';

export interface EditorSecondaryPaneHandle {
  readonly secondaryImeInput: Signal<ElementRef<HTMLTextAreaElement> | undefined>;
  readonly secondaryViewport: Signal<ElementRef<HTMLElement> | undefined>;
}

export interface EditorInlineEditZoneHandle {
  addResolvedMention(chip: InlineEditMentionChip): void;
}

export type SuperEditorHost = SuperEditorComponent;
export const SUPER_EDITOR_HOST = new InjectionToken<SuperEditorHost>('SUPER_EDITOR_HOST');

export type MarkdownPreviewMode = 'source' | 'split' | 'preview';

export interface ClosedTabRecord {
  readonly path: string | null;
  readonly title: string;
  readonly text: string;
  readonly language: BufferSummary['language'];
}

export const IS_JSDOM = typeof navigator !== 'undefined' && /jsdom/i.test(navigator.userAgent);
export const IS_MAC =
  typeof navigator !== 'undefined' &&
  /mac|iphone|ipad/i.test(navigator.platform || navigator.userAgent);

export function normalizeEditPath(pathOrUri: string): string {
  const withoutScheme = pathOrUri.startsWith('file://')
    ? decodeURIComponent(pathOrUri.slice('file://'.length))
    : pathOrUri;
  return withoutScheme.replace(/\\/g, '/').replace(/^\/([A-Za-z]:\/)/, '$1');
}
