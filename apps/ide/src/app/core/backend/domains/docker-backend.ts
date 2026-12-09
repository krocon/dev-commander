import type { ContainerRunRequest as RustContainerRunRequest } from '@dev-commander/tauri-adapters/ipc-types';
import {
  BrowserDockerBackendFake,
  ComposeAction,
  ComposeProject,
  ContainerAction,
  ContainerInfo,
  ContainerRunRequest,
  ContainerStats,
  DaemonStatus,
  DockerBackendApi,
  DockerStreamEvent,
  ImageInfo,
  NetworkInfo,
  RegistryConfig,
  RegistryRepository,
  RegistryTag,
  VolumeInfo,
} from '@dev-commander/ide-workbench/tokens';
import { createIpcChannel, invokeCommand, isDesktopRuntime } from '../ipc';

export class TauriDockerBackend implements DockerBackendApi {
  readonly isBrowserFake = false;
  private cachedRegistries: RegistryConfig[] = [];

  async getDaemonStatus(): Promise<DaemonStatus> {
    return invokeCommand<DaemonStatus>('docker_daemon_status');
  }

  async listContainers(includeAll = true): Promise<readonly ContainerInfo[]> {
    return invokeCommand<ContainerInfo[]>('docker_list_containers', { includeAll }).catch(() => []);
  }

  async performContainerAction(
    containerId: string,
    action: ContainerAction,
    force = false,
  ): Promise<string> {
    return invokeCommand<string>('docker_container_action', { containerId, action, force });
  }

  async getContainerLogs(containerId: string, tail = 200): Promise<string> {
    return invokeCommand<string>('docker_container_logs', { containerId, tail });
  }

  async streamContainerLogs(
    containerId: string,
    tail: number,
    follow: boolean,
    streamId: string,
    onEvent: (event: DockerStreamEvent) => void,
  ): Promise<void> {
    const onEventChannel = createIpcChannel<DockerStreamEvent>(onEvent);
    await invokeCommand<void>('docker_stream_logs', {
      containerId,
      tail,
      follow,
      streamId,
      onEvent: onEventChannel,
    });
  }

  async getContainerStats(): Promise<readonly ContainerStats[]> {
    return invokeCommand<ContainerStats[]>('docker_container_stats').catch(() => []);
  }

  async streamContainerStats(
    intervalMs: number,
    streamId: string,
    onStats: (stats: readonly ContainerStats[]) => void,
  ): Promise<void> {
    const onStatsChannel = createIpcChannel<ContainerStats[]>(onStats);
    await invokeCommand<void>('docker_stream_stats', {
      intervalMs,
      streamId,
      onStats: onStatsChannel,
    });
  }

  async cancelStream(streamId: string): Promise<boolean> {
    return invokeCommand<boolean>('docker_cancel_stream', { streamId });
  }

  async buildExecShellArgs(containerId: string, shell = '/bin/sh'): Promise<readonly string[]> {
    return invokeCommand<string[]>('docker_build_exec_shell_args', {
      containerId,
      shell,
    });
  }

  async runContainer(request: ContainerRunRequest): Promise<string> {
    const wireRequest: RustContainerRunRequest = {
      image: request.image,
      name: request.name ?? null,
      ports: request.ports ? [...request.ports] : [],
      env: request.env ? [...request.env] : [],
      detach: request.detach ?? true,
    };
    return invokeCommand<string>('docker_run_container', { request: wireRequest });
  }

  async listImages(): Promise<readonly ImageInfo[]> {
    return invokeCommand<ImageInfo[]>('docker_list_images').catch(() => []);
  }

  async pullImage(imageRef: string, onEvent?: (event: DockerStreamEvent) => void): Promise<string> {
    const onEventChannel = createIpcChannel<DockerStreamEvent>((ev) => {
      onEvent?.(ev);
    });
    return invokeCommand<string>('docker_pull_image', {
      imageRef,
      streamId: `pull-${Date.now()}`,
      onEvent: onEventChannel,
    });
  }

  async buildImage(
    dockerfilePath: string,
    contextDir: string,
    tag: string,
    onEvent?: (event: DockerStreamEvent) => void,
  ): Promise<string> {
    const onEventChannel = createIpcChannel<DockerStreamEvent>((ev) => {
      onEvent?.(ev);
    });
    return invokeCommand<string>('docker_build_image', {
      dockerfilePath,
      contextDir,
      tag,
      streamId: `build-${Date.now()}`,
      onEvent: onEventChannel,
    });
  }

  async removeImage(imageId: string, force = false): Promise<string> {
    return invokeCommand<string>('docker_remove_image', { imageId, force });
  }

  async pruneImages(): Promise<string> {
    return invokeCommand<string>('docker_prune_images');
  }

  async listVolumes(): Promise<readonly VolumeInfo[]> {
    return invokeCommand<VolumeInfo[]>('docker_list_volumes').catch(() => []);
  }

  async removeVolume(name: string): Promise<string> {
    return invokeCommand<string>('docker_remove_volume', { name });
  }

  async listNetworks(): Promise<readonly NetworkInfo[]> {
    return invokeCommand<NetworkInfo[]>('docker_list_networks').catch(() => []);
  }

  async removeNetwork(idOrName: string): Promise<string> {
    return invokeCommand<string>('docker_remove_network', { idOrName });
  }

  async listComposeProjects(workspaceRoot?: string): Promise<readonly ComposeProject[]> {
    if (!workspaceRoot) {
      return [];
    }
    return invokeCommand<ComposeProject[]>('docker_discover_compose', { workspaceRoot }).catch(
      () => [],
    );
  }

  async runComposeAction(
    filePath: string,
    action: ComposeAction,
    service?: string,
  ): Promise<string> {
    return invokeCommand<string>('docker_compose_action', {
      filePath,
      action,
      service: service ?? null,
    });
  }

  async listRegistries(): Promise<readonly RegistryConfig[]> {
    const loaded = await invokeCommand<RegistryConfig[]>('docker_load_registries').catch(() => []);
    this.cachedRegistries = [...loaded];
    return loaded;
  }

  async saveRegistry(registry: RegistryConfig): Promise<readonly RegistryConfig[]> {
    const existing = await this.listRegistries();
    const next = [...existing.filter((r) => r.id !== registry.id), registry];
    await invokeCommand<void>('docker_save_registries', { registries: next });
    this.cachedRegistries = next;
    return next;
  }

  async removeRegistry(registryId: string): Promise<readonly RegistryConfig[]> {
    const existing = await this.listRegistries();
    const next = existing.filter((r) => r.id !== registryId);
    await invokeCommand<void>('docker_save_registries', { registries: next });
    this.cachedRegistries = next;
    return next;
  }

  async browseRegistryRepositories(
    registryId: string,
    query?: string,
  ): Promise<readonly RegistryRepository[]> {
    let registry = this.cachedRegistries.find((r) => r.id === registryId);
    if (!registry) {
      await this.listRegistries();
      registry = this.cachedRegistries.find((r) => r.id === registryId);
    }
    if (!registry) {
      return [];
    }
    return invokeCommand<RegistryRepository[]>('docker_registry_list_repos', {
      registry,
      query: query ?? null,
    });
  }

  async listRegistryTags(registryId: string, repository: string): Promise<readonly RegistryTag[]> {
    let registry = this.cachedRegistries.find((r) => r.id === registryId);
    if (!registry) {
      await this.listRegistries();
      registry = this.cachedRegistries.find((r) => r.id === registryId);
    }
    if (!registry) {
      return [];
    }
    return invokeCommand<RegistryTag[]>('docker_registry_list_tags', {
      registry,
      repository,
    });
  }
}

export function createDockerBackend(): DockerBackendApi {
  return isDesktopRuntime() ? new TauriDockerBackend() : new BrowserDockerBackendFake();
}
