import type { ExtensionDocumentSnapshot } from '@dev-commander/ide-workbench/tokens';
import type { WorkbenchHost } from './workbench-host.token';

export async function resolveWorkbenchActiveExtDoc(
  wb: WorkbenchHost,
): Promise<ExtensionDocumentSnapshot | null> {
  const filePath = wb.computed.activeFileDisplayPath();
  if (!filePath) {
    return null;
  }
  const languageId = wb.computed.activeFileDisplayLanguage() || 'plaintext';
  if (wb.backend.isDesktop) {
    try {
      const text = await wb.backend.readTextFile(filePath);
      return { filePath, languageId, text };
    } catch {
      // Fall back to in-memory tab lines below.
    }
  }
  const localTab = wb.activeFile();
  if (localTab && localTab.lines.length > 0) {
    return { filePath, languageId, text: localTab.lines.map((l) => l.text).join('\n') };
  }
  return null;
}

export async function syncAndAnalyzeActiveExtDoc(wb: WorkbenchHost): Promise<void> {
  const doc = await resolveWorkbenchActiveExtDoc(wb);
  if (doc) {
    await wb.extensionHostService.analyzeDocument(doc);
  }
}
