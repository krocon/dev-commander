export const SETTINGS_PAGE_STYLES = `
  .dc-page {
    display: flex;
    flex-direction: column;
    gap: 14px;
  }

  .dc-section {
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding-bottom: 12px;
    border-bottom: 1px solid var(--dc-border-subtle);
  }

  .dc-section:last-child {
    border-bottom: none;
  }

  .dc-section-title {
    margin: 0 0 2px;
    font-size: 12px;
    font-weight: 600;
    color: var(--dc-text-muted);
    text-transform: uppercase;
    letter-spacing: 0.03em;
  }

  .dc-row-inline {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 8px;
  }

  .dc-indent-row {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 10px;
    padding-left: 22px;
  }

  .dc-field-stack {
    display: flex;
    flex-direction: column;
    gap: 4px;
  }

  .dc-two-col {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(240px, 1fr));
    gap: 8px 16px;
  }

  .dc-label {
    min-width: 145px;
    color: var(--dc-text);
  }

  .dc-label-inline {
    color: var(--dc-text);
    white-space: nowrap;
  }

  .dc-help {
    font-size: 11px;
    color: var(--dc-text-muted);
    padding-left: 22px;
  }

  .dc-checkbox-label {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    cursor: pointer;
    color: var(--dc-text);
  }

  .dc-input,
  .dc-select {
    height: 28px;
    padding: 0 8px;
    border-radius: var(--dc-radius-sm);
    border: 1px solid var(--dc-border);
    background: var(--dc-bg-surface);
    color: var(--dc-text);
    font: inherit;
  }

  .dc-input:focus-visible,
  .dc-select:focus-visible,
  .dc-btn-subtle:focus-visible,
  .dc-btn-primary:focus-visible,
  .dc-code-token:focus-visible {
    outline: none;
    box-shadow: var(--dc-focus-ring);
  }

  .dc-input-grow {
    flex: 1;
    min-width: 180px;
  }

  .dc-input-num {
    width: 74px;
  }

  .dc-select-sm {
    min-width: 120px;
  }

  .dc-color-input {
    width: 30px;
    height: 24px;
    padding: 1px;
    border-radius: var(--dc-radius-sm);
    border: 1px solid var(--dc-border);
    background: var(--dc-bg-surface);
    cursor: pointer;
  }

  .dc-search-hit {
    padding: 4px 6px;
    border-radius: var(--dc-radius-sm);
    background: color-mix(in oklab, var(--dc-accent) 14%, transparent);
    outline: 1px solid color-mix(in oklab, var(--dc-accent) 45%, transparent);
  }

  .dc-btn-subtle,
  .dc-btn-primary {
    height: 28px;
    padding: 0 12px;
    border-radius: var(--dc-radius-sm);
    font: inherit;
    cursor: pointer;
    white-space: nowrap;
  }

  .dc-btn-compact {
    height: 24px;
    padding: 0 8px;
    font-size: 12px;
  }

  .dc-btn-subtle {
    border: 1px solid var(--dc-border);
    background: var(--dc-bg-surface);
    color: var(--dc-text);
  }

  .dc-btn-subtle:hover:not(:disabled) {
    background: var(--dc-bg-hover);
  }

  .dc-btn-subtle.dc-btn-active {
    border-color: var(--dc-accent);
    background: var(--dc-bg-selected);
  }

  .dc-btn-primary {
    border: 1px solid var(--dc-accent);
    background: var(--dc-accent);
    color: var(--dc-accent-fg);
    font-weight: 600;
  }

  .dc-btn-subtle:disabled,
  .dc-btn-primary:disabled {
    opacity: 0.45;
    cursor: not-allowed;
  }

  .dc-sr-only {
    position: absolute;
    width: 1px;
    height: 1px;
    padding: 0;
    margin: -1px;
    overflow: hidden;
    clip: rect(0, 0, 0, 0);
    white-space: nowrap;
    border: 0;
  }
`;

export function matchesSettingsSearch(query: string, keywords: string): boolean {
  const needle = query.trim().toLowerCase();
  if (!needle) {
    return false;
  }
  return keywords.toLowerCase().includes(needle);
}
