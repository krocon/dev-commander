/**
 * WAI-ARIA roving-tabindex keyboard handler for horizontal `[role="tablist"]` controls.
 * Handles ArrowRight, ArrowLeft, Home, and End with wrapping, updates the active tab via
 * `onSelect`, and moves DOM focus to the newly activated `[role="tab"]` button.
 */
export function handleRovingTablistKeydown<T extends string>(
  event: KeyboardEvent,
  tabIds: readonly T[],
  activeTabId: T,
  onSelect: (nextTabId: T) => void,
): boolean {
  if (tabIds.length === 0) {
    return false;
  }

  const currentIdx = Math.max(0, tabIds.indexOf(activeTabId));
  let nextIdx: number | null = null;
  switch (event.key) {
    case 'ArrowRight':
      nextIdx = (currentIdx + 1) % tabIds.length;
      break;
    case 'ArrowLeft':
      nextIdx = (currentIdx - 1 + tabIds.length) % tabIds.length;
      break;
    case 'Home':
      nextIdx = 0;
      break;
    case 'End':
      nextIdx = tabIds.length - 1;
      break;
    default:
      return false;
  }

  event.preventDefault();
  const nextTabId = tabIds[nextIdx];
  onSelect(nextTabId);

  const sourceEl = (event.currentTarget ?? event.target) as HTMLElement | null;
  const tablistEl = sourceEl?.closest('[role="tablist"]') as HTMLElement | null;
  if (tablistEl) {
    const targetIndex = nextIdx;
    queueMicrotask(() => {
      const tabButtons = Array.from(
        tablistEl.querySelectorAll<HTMLElement>('[role="tab"]:not(:disabled)'),
      );
      const targetBtn = tabButtons[targetIndex];
      if (targetBtn && typeof targetBtn.focus === 'function') {
        targetBtn.focus();
      }
    });
  }
  return true;
}
