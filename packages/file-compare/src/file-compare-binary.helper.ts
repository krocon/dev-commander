import { Signal, computed } from '@angular/core';
import { formatBinaryHexPreview } from './file-compare.models';

/** Binary detection and hex preview of a two-way comparison (extracted from the component). */
export function createBinaryDiffState(left: Signal<string>, right: Signal<string>) {
  return {
    isBinaryDiff: computed(() => left().includes('\0') || right().includes('\0')),
    binarySummaryLabel: computed(() => {
      const l = left();
      const r = right();
      if (l === r) {
        return `Binary files are identical (${l.length} B).`;
      }
      return `Binary files differ (left: ${l.length} B, right: ${r.length} B). Showing first 128 bytes.`;
    }),
    leftHexPreview: computed(() => formatBinaryHexPreview(left())),
    rightHexPreview: computed(() => formatBinaryHexPreview(right())),
  };
}
