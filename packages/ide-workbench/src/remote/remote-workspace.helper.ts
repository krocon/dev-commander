import {
  DevContainerItem,
  DevContainerTemplateKind,
  K8sWorkloadRow,
  K8sYamlDiffRequest,
} from './remote.models';

export function buildDevContainerTemplateItem(
  kind: DevContainerTemplateKind,
  id: string,
  workspaceRootPath: string,
): {
  readonly created: DevContainerItem;
  readonly defaultJson: string;
  readonly cleanRoot: string;
} {
  const map: Record<
    DevContainerTemplateKind,
    {
      readonly name: string;
      readonly image: string;
      readonly ports: readonly number[];
      readonly postCreate: string;
    }
  > = {
    'node-ts': {
      name: 'node-typescript-24',
      image: 'mcr.microsoft.com/devcontainers/typescript-node:24',
      ports: [1460, 9229],
      postCreate: 'pnpm install',
    },
    rust: {
      name: 'rust-stable-cargo',
      image: 'mcr.microsoft.com/devcontainers/rust:1-bookworm',
      ports: [8080],
      postCreate: 'cargo fetch',
    },
    fullstack: {
      name: 'fullstack-rust-angular',
      image: 'ghcr.io/krocon/dc-fullstack:latest',
      ports: [1460, 5432, 8080],
      postCreate: 'pnpm install && cargo fetch',
    },
  };
  const spec = map[kind];
  const cleanRoot = workspaceRootPath.replace(/\\/g, '/').replace(/\/+$/, '');
  const folderName =
    cleanRoot && cleanRoot !== '.' ? (cleanRoot.split('/').pop() ?? 'project') : 'project';
  const created: DevContainerItem = {
    id,
    name: spec.name,
    configPath: `.devcontainer/${spec.name}/devcontainer.json`,
    sourceKind: 'image',
    imageOrService: spec.image,
    workspaceFolder: `/workspaces/${folderName}`,
    forwardPorts: spec.ports,
    postCreateCommand: spec.postCreate,
    status: 'stopped',
  };
  const defaultJson = JSON.stringify(
    {
      name: created.name,
      image: created.imageOrService,
      workspaceFolder: created.workspaceFolder,
      forwardPorts: created.forwardPorts,
      postCreateCommand: created.postCreateCommand,
    },
    null,
    2,
  );
  return { created, defaultJson, cleanRoot };
}

export function buildLiveYamlDiffHelper(ctx: string, workload: K8sWorkloadRow): K8sYamlDiffRequest {
  const liveYaml = [
    'apiVersion: apps/v1',
    `kind: ${workload.kind}`,
    'metadata:',
    `  name: ${workload.name}`,
    `  namespace: ${workload.namespace}`,
    'spec:',
    `  replicas: ${workload.replicas}`,
  ].join('\n');

  return {
    title: `Live Manifest: ${ctx}/${workload.namespace}/${workload.name}`,
    context: ctx,
    namespace: workload.namespace,
    resourceName: workload.name,
    liveYaml,
    proposedYaml: liveYaml,
  };
}

export function generateMockPodLogsHelper(
  podName: string,
  container: string,
  previous: boolean,
): readonly string[] {
  if (previous) {
    return [
      `2026-12-04T21:14:02Z [previous/${container}] WARN Graceful shutdown signal SIGTERM received on ${podName}`,
      `2026-12-04T21:14:03Z [previous/${container}] INFO Drained 14 active HTTP/2 streams cleanly`,
      `2026-12-04T21:14:04Z [previous/${container}] INFO Process exited with code 0`,
    ];
  }
  return [
    `2026-12-04T22:45:10Z [${container}] INFO Listening on 0.0.0.0:8080 (pod=${podName})`,
    `2026-12-04T22:46:18Z [${container}] INFO Health probe /readyz -> 200 OK (1.2ms)`,
    `2026-12-04T22:48:04Z [${container}] INFO Connected to upstream cluster service mesh`,
  ];
}
