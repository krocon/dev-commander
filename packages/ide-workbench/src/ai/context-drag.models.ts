/**
 * Standardized drag-and-drop MIME protocol allowing Project Explorer, Editor Tabs,
 * Problems Panel, and Git Log to drop context directly into AI Chat & Agent inputs.
 */
export const DC_CONTEXT_DRAG_MIME = 'application/x-dc-context';

export type DcDragContextPayload =
  | {
      readonly kind: 'file';
      readonly path: string;
      readonly label?: string;
    }
  | {
      readonly kind: 'folder';
      readonly path: string;
      readonly label?: string;
    }
  | {
      readonly kind: 'problems';
      readonly path?: string;
      readonly line?: number;
      readonly message?: string;
      readonly label?: string;
    }
  | {
      readonly kind: 'commit';
      readonly hash: string;
      readonly subject?: string;
      readonly label?: string;
    };

export function serializeDragContextPayload(payload: DcDragContextPayload): string {
  return JSON.stringify(payload);
}

export function parseDragContextPayload(
  raw: string | null | undefined,
): DcDragContextPayload | null {
  if (!raw || raw.trim().length === 0) {
    return null;
  }
  try {
    const parsed: unknown = JSON.parse(raw);
    if (!parsed || typeof parsed !== 'object') {
      return null;
    }
    const rec = parsed as Record<string, unknown>;
    const kind = rec['kind'];
    if (kind === 'file' || kind === 'folder') {
      const path = typeof rec['path'] === 'string' ? rec['path'].trim() : '';
      if (!path) {
        return null;
      }
      return {
        kind,
        path,
        label: typeof rec['label'] === 'string' ? rec['label'] : undefined,
      };
    }
    if (kind === 'problems') {
      return {
        kind: 'problems',
        path: typeof rec['path'] === 'string' ? rec['path'].trim() : undefined,
        line: typeof rec['line'] === 'number' ? rec['line'] : undefined,
        message: typeof rec['message'] === 'string' ? rec['message'] : undefined,
        label: typeof rec['label'] === 'string' ? rec['label'] : undefined,
      };
    }
    if (kind === 'commit') {
      const hash = typeof rec['hash'] === 'string' ? rec['hash'].trim() : '';
      if (!hash) {
        return null;
      }
      return {
        kind: 'commit',
        hash,
        subject: typeof rec['subject'] === 'string' ? rec['subject'] : undefined,
        label: typeof rec['label'] === 'string' ? rec['label'] : undefined,
      };
    }
    return null;
  } catch {
    return null;
  }
}
