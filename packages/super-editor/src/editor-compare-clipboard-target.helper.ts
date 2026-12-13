import type { BufferSummary, EditorViewId } from './editor-backend.models';
import { isRasterImagePath } from './preview-images';

/** What `Compare with Clipboard` compares against: the buffer of one editor pane. */
export interface CompareWithClipboardTarget {
  readonly buffer: BufferSummary;
  readonly viewId: EditorViewId;
}

/**
 * `true` when `buffer` is shown as text: not a raster image, not an SVG in pure preview mode
 * (Prompt 036, 2.A.4). Never reads the clipboard.
 */
export function isComparableTextBuffer(
  buffer: BufferSummary | null,
  svgPreviewOnly: boolean,
): buffer is BufferSummary {
  if (!buffer) return false;
  const target = buffer.path ?? buffer.title;
  if (isRasterImagePath(target)) return false;
  return !(svgPreviewOnly && target.toLowerCase().endsWith('.svg'));
}
