import type {
  ExtensionBinaryDownloadResult,
  ExtensionChatResponseDto,
  ExtensionCodeActionDto,
  ExtensionCommandExecutionResult,
  ExtensionCompletionDto,
  ExtensionDiagnosticDto,
  ExtensionDocumentSnapshot,
  ExtensionHostBackendApi,
  ExtensionHostSnapshot,
  ExtensionHoverDto,
  ExtensionPermission,
  ExtensionPositionDto,
  ExtensionRegistrySourceDto,
  ExtensionRegistryState,
  StaticRegistryIndex,
  UnifiedExtensionInstallResult,
  VsixCompatibilityReport,
  WorkspaceExtensionRecommendations,
} from '@dev-commander/ide-workbench/tokens';
import { invokeCommand, isDesktopRuntime } from '../ipc';

export class TauriExtensionHostBackend implements ExtensionHostBackendApi {
  installUnified(
    sourcePath: string,
    confirmed: boolean,
    approvedPermissions: readonly ExtensionPermission[],
    workspaceRoot?: string | null,
  ): Promise<UnifiedExtensionInstallResult> {
    return invokeCommand<UnifiedExtensionInstallResult>('ext_install_unified', {
      sourcePath,
      confirmed,
      approvedPermissions: [...approvedPermissions],
      workspaceRoot: workspaceRoot ?? null,
    });
  }

  setWorkspaceDisabled(
    workspaceRoot: string,
    extensionId: string,
    disabled: boolean,
  ): Promise<ExtensionRegistryState> {
    return invokeCommand<ExtensionRegistryState>('ext_set_workspace_disabled', {
      workspaceRoot,
      extensionId,
      disabled,
    });
  }

  getHostSnapshot(workspaceRoot?: string | null): Promise<ExtensionHostSnapshot> {
    return invokeCommand<ExtensionHostSnapshot>('ext_host_snapshot', {
      workspaceRoot: workspaceRoot ?? null,
    });
  }

  activateEvent(
    activationEvent: string,
    workspaceRoot?: string | null,
    profileId?: string | null,
  ): Promise<ExtensionHostSnapshot> {
    return invokeCommand<ExtensionHostSnapshot>('ext_host_activate_event', {
      activationEvent,
      workspaceRoot: workspaceRoot ?? null,
      profileId: profileId ?? null,
    });
  }

  executeCommand(
    commandId: string,
    argsJson?: string | null,
    activeDoc?: ExtensionDocumentSnapshot | null,
    workspaceRoot?: string | null,
    profileId?: string | null,
  ): Promise<ExtensionCommandExecutionResult> {
    return invokeCommand<ExtensionCommandExecutionResult>('ext_host_execute_command', {
      commandId,
      argsJson: argsJson ?? null,
      activeDoc: activeDoc ?? null,
      workspaceRoot: workspaceRoot ?? null,
      profileId: profileId ?? null,
    });
  }

  analyzeDocument(
    doc: ExtensionDocumentSnapshot,
    workspaceRoot?: string | null,
    profileId?: string | null,
  ): Promise<readonly ExtensionDiagnosticDto[]> {
    return invokeCommand<ExtensionDiagnosticDto[]>('ext_host_analyze_document', {
      doc,
      workspaceRoot: workspaceRoot ?? null,
      profileId: profileId ?? null,
    });
  }

  provideCompletions(
    doc: ExtensionDocumentSnapshot,
    position: ExtensionPositionDto,
    workspaceRoot?: string | null,
  ): Promise<readonly ExtensionCompletionDto[]> {
    return invokeCommand<ExtensionCompletionDto[]>('ext_host_provide_completions', {
      doc,
      position,
      workspaceRoot: workspaceRoot ?? null,
    });
  }

  provideHover(
    doc: ExtensionDocumentSnapshot,
    position: ExtensionPositionDto,
    workspaceRoot?: string | null,
  ): Promise<readonly ExtensionHoverDto[]> {
    return invokeCommand<ExtensionHoverDto[]>('ext_host_provide_hover', {
      doc,
      position,
      workspaceRoot: workspaceRoot ?? null,
    });
  }

  provideCodeActions(
    doc: ExtensionDocumentSnapshot,
    line: number,
    workspaceRoot?: string | null,
  ): Promise<readonly ExtensionCodeActionDto[]> {
    return invokeCommand<ExtensionCodeActionDto[]>('ext_host_provide_code_actions', {
      doc,
      line,
      workspaceRoot: workspaceRoot ?? null,
    });
  }

  handleChatSlashCommand(
    name: string,
    prompt: string,
    activeDoc?: ExtensionDocumentSnapshot | null,
    workspaceRoot?: string | null,
    profileId?: string | null,
  ): Promise<ExtensionChatResponseDto> {
    return invokeCommand<ExtensionChatResponseDto>('ext_host_chat_slash_command', {
      name,
      prompt,
      activeDoc: activeDoc ?? null,
      workspaceRoot: workspaceRoot ?? null,
      profileId: profileId ?? null,
    });
  }

  resolveChatContext(
    providerId: string,
    query: string,
    activeDoc?: ExtensionDocumentSnapshot | null,
    workspaceRoot?: string | null,
  ): Promise<string> {
    return invokeCommand<string>('ext_host_chat_context', {
      providerId,
      query,
      activeDoc: activeDoc ?? null,
      workspaceRoot: workspaceRoot ?? null,
    });
  }

  downloadVerifiedBinary(
    extensionId: string,
    serverId: string,
    url: string,
    expectedSha256: string,
    binaryName: string,
    confirmed: boolean,
    workspaceRoot?: string | null,
  ): Promise<ExtensionBinaryDownloadResult> {
    return invokeCommand<ExtensionBinaryDownloadResult>('ext_download_verified_binary', {
      extensionId,
      serverId,
      url,
      expectedSha256,
      binaryName,
      confirmed,
      workspaceRoot: workspaceRoot ?? null,
    });
  }

  listRegistrySources(): Promise<readonly ExtensionRegistrySourceDto[]> {
    return invokeCommand<ExtensionRegistrySourceDto[]>('ext_registry_list_sources', {});
  }

  saveRegistrySources(
    sources: readonly ExtensionRegistrySourceDto[],
    workspaceRoot?: string | null,
  ): Promise<readonly ExtensionRegistrySourceDto[]> {
    return invokeCommand<ExtensionRegistrySourceDto[]>('ext_registry_save_sources', {
      sources: [...sources],
      workspaceRoot: workspaceRoot ?? null,
    });
  }

  fetchStaticRegistryIndex(
    baseUrl: string,
    workspaceRoot?: string | null,
  ): Promise<StaticRegistryIndex> {
    return invokeCommand<StaticRegistryIndex>('ext_registry_fetch_index', {
      baseUrl,
      workspaceRoot: workspaceRoot ?? null,
    });
  }

  installFromStaticRegistry(
    baseUrl: string,
    packageId: string,
    version: string | null,
    confirmed: boolean,
    approvedPermissions: readonly ExtensionPermission[],
    workspaceRoot?: string | null,
  ): Promise<UnifiedExtensionInstallResult> {
    return invokeCommand<UnifiedExtensionInstallResult>('ext_registry_install_package', {
      baseUrl,
      packageId,
      version,
      confirmed,
      approvedPermissions: [...approvedPermissions],
      workspaceRoot: workspaceRoot ?? null,
    });
  }

  getWorkspaceRecommendations(workspaceRoot: string): Promise<WorkspaceExtensionRecommendations> {
    return invokeCommand<WorkspaceExtensionRecommendations>('ext_workspace_recommendations', {
      workspaceRoot,
    });
  }

  auditVsixPath(packageId: string, targetPath?: string | null): Promise<VsixCompatibilityReport> {
    return invokeCommand<VsixCompatibilityReport>('ext_audit_vsix_path', {
      packageId,
      targetPath: targetPath ?? null,
    });
  }
}

export async function createExtensionHostBackend(): Promise<ExtensionHostBackendApi> {
  if (isDesktopRuntime()) {
    return new TauriExtensionHostBackend();
  }
  const mod = await import('@dev-commander/ide-workbench/extension-host-service');
  return new mod.BrowserExtensionHostFake();
}
