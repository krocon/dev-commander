import { InjectionToken } from '@angular/core';

export type DaemonRuntime =
  'dockerDesktop' | 'orbStack' | 'colima' | 'podman' | 'nativeDocker' | 'unavailable';

export interface DaemonStatus {
  readonly available: boolean;
  readonly runtime: DaemonRuntime;
  readonly socketPath: string | null;
  readonly version: string | null;
  readonly message: string;
}

export type ContainerState = 'running' | 'exited' | 'paused' | 'created' | 'restarting';

export interface ContainerInfo {
  readonly id: string;
  readonly shortId: string;
  readonly name: string;
  readonly image: string;
  readonly state: ContainerState;
  readonly status: string;
  readonly ports: readonly string[];
  readonly createdAt: string;
  readonly composeProject: string | null;
  readonly composeService: string | null;
}

export interface ContainerStats {
  readonly containerId: string;
  readonly name: string;
  readonly cpuPercent: number;
  readonly memUsage: string;
  readonly memPercent: number;
  readonly netIo: string;
  readonly blockIo: string;
  readonly pids: number;
}

export interface ImageInfo {
  readonly id: string;
  readonly repository: string;
  readonly tag: string;
  readonly size: string;
  readonly createdSince: string;
  readonly digest: string | null;
}

export interface VolumeInfo {
  readonly name: string;
  readonly driver: string;
  readonly mountpoint: string;
  readonly scope: string;
}

export interface NetworkInfo {
  readonly id: string;
  readonly name: string;
  readonly driver: string;
  readonly scope: string;
  readonly internal: boolean;
}

export interface ComposeService {
  readonly name: string;
  readonly image: string | null;
  readonly buildContext: string | null;
  readonly ports: readonly string[];
  readonly lineNumber: number;
  readonly containerName: string | null;
  readonly dependsOn: readonly string[];
}

export interface ComposeProject {
  readonly name: string;
  readonly filePath: string;
  readonly services: readonly ComposeService[];
}

export type ComposeAction = 'up' | 'down' | 'restart' | 'logs' | 'build' | 'pull';

export type RegistryKind = 'dockerHub' | 'ghcr' | 'gitLab' | 'private';

export interface RegistryConfig {
  readonly id: string;
  readonly name: string;
  readonly kind: RegistryKind;
  readonly url: string;
  readonly username: string | null;
  readonly namespace: string | null;
  readonly enabled: boolean;
}

export interface RegistryTag {
  readonly name: string;
  readonly digest: string | null;
  readonly sizeBytes: number | null;
  readonly pushedAt: string | null;
}

export interface RegistryRepository {
  readonly registryId: string;
  readonly name: string;
  readonly fullName: string;
  readonly tags: readonly RegistryTag[];
}

export type ContainerAction = 'start' | 'stop' | 'restart' | 'pause' | 'unpause' | 'remove';

export type DockerTabId =
  'containers' | 'images' | 'compose' | 'volumes' | 'networks' | 'registries';

export interface DockerExecShellRequest {
  readonly containerId: string;
  readonly containerName: string;
  readonly shell: string;
  readonly commandArgs: readonly string[];
}

export interface DockerComposeOpenFileEvent {
  readonly filePath: string;
  readonly lineNumber: number;
  readonly serviceName: string;
}

export interface ContainerRunRequest {
  readonly image: string;
  readonly name?: string | null;
  readonly ports?: readonly string[];
  readonly env?: readonly string[];
  readonly detach?: boolean;
}

export type DockerStreamEvent =
  | { readonly kind: 'stdout'; readonly streamId: string; readonly line: string }
  | { readonly kind: 'stderr'; readonly streamId: string; readonly line: string }
  | { readonly kind: 'progress'; readonly streamId: string; readonly message: string }
  | {
      readonly kind: 'done';
      readonly streamId: string;
      readonly exitCode: number;
      readonly message: string;
    }
  | { readonly kind: 'error'; readonly streamId: string; readonly message: string };

export interface DockerBackendApi {
  readonly isBrowserFake?: boolean;
  getDaemonStatus(): Promise<DaemonStatus>;
  listContainers(includeAll?: boolean): Promise<readonly ContainerInfo[]>;
  performContainerAction(
    containerId: string,
    action: ContainerAction,
    force?: boolean,
  ): Promise<string>;
  getContainerLogs(containerId: string, tail?: number): Promise<string>;
  streamContainerLogs?(
    containerId: string,
    tail: number,
    follow: boolean,
    streamId: string,
    onEvent: (event: DockerStreamEvent) => void,
  ): Promise<void>;
  getContainerStats(): Promise<readonly ContainerStats[]>;
  streamContainerStats?(
    intervalMs: number,
    streamId: string,
    onStats: (stats: readonly ContainerStats[]) => void,
  ): Promise<void>;
  cancelStream?(streamId: string): Promise<boolean>;
  buildExecShellArgs(containerId: string, shell?: string): Promise<readonly string[]>;
  runContainer?(request: ContainerRunRequest): Promise<string>;
  listImages(): Promise<readonly ImageInfo[]>;
  pullImage(imageRef: string, onEvent?: (event: DockerStreamEvent) => void): Promise<string>;
  buildImage?(
    dockerfilePath: string,
    contextDir: string,
    tag: string,
    onEvent?: (event: DockerStreamEvent) => void,
  ): Promise<string>;
  removeImage(imageId: string, force?: boolean): Promise<string>;
  pruneImages(): Promise<string>;
  listVolumes(): Promise<readonly VolumeInfo[]>;
  removeVolume(name: string): Promise<string>;
  listNetworks(): Promise<readonly NetworkInfo[]>;
  removeNetwork(idOrName: string): Promise<string>;
  listComposeProjects(workspaceRoot?: string): Promise<readonly ComposeProject[]>;
  runComposeAction(filePath: string, action: ComposeAction, service?: string): Promise<string>;
  listRegistries(): Promise<readonly RegistryConfig[]>;
  saveRegistry(registry: RegistryConfig): Promise<readonly RegistryConfig[]>;
  removeRegistry(registryId: string): Promise<readonly RegistryConfig[]>;
  browseRegistryRepositories(
    registryId: string,
    query?: string,
  ): Promise<readonly RegistryRepository[]>;
  listRegistryTags?(registryId: string, repository: string): Promise<readonly RegistryTag[]>;
}

export const DOCKER_BACKEND_API = new InjectionToken<DockerBackendApi>('DC_DOCKER_BACKEND_API');
