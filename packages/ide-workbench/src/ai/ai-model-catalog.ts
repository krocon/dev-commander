import rawModelCatalog from '../../../../crates/dc-ai/data/model-catalog.json';
import {
  AiProviderCapabilities,
  AiProviderKind,
  ApiProviderConfig,
  ModelCatalogEntry,
} from './ai.models';

export interface OfflineModelCatalogFile {
  readonly schemaVersion: number;
  readonly updatedAt: string;
  readonly defaults: Readonly<Record<AiProviderKind, string>>;
  readonly models: readonly ModelCatalogEntry[];
}

/**
 * Single versioned offline model catalog shared directly with Rust (`crates/dc-ai/data/model-catalog.json`).
 * Zero duplicated model lists or prices in TypeScript constants.
 */
export const OFFLINE_MODEL_CATALOG: OfflineModelCatalogFile =
  rawModelCatalog as unknown as OfflineModelCatalogFile;

export function defaultCapabilitiesForKind(kind: AiProviderKind): AiProviderCapabilities {
  if (kind === 'claudeCodeCli') {
    return {
      supportsHttpChat: false,
      supportsTools: false,
      supportsAgentLoop: false,
      isCli: true,
    };
  }
  return {
    supportsHttpChat: true,
    supportsTools: true,
    supportsAgentLoop: true,
    isCli: false,
  };
}

export function resolveProviderCapabilities(
  provider: Pick<ApiProviderConfig, 'kind' | 'capabilities'>,
): AiProviderCapabilities {
  return provider.capabilities ?? defaultCapabilitiesForKind(provider.kind);
}

export function getDefaultModelForProviderKind(kind: AiProviderKind): string {
  const fromDefaults = OFFLINE_MODEL_CATALOG.defaults[kind];
  if (fromDefaults && fromDefaults.trim().length > 0) {
    return fromDefaults;
  }
  return (
    OFFLINE_MODEL_CATALOG.models.find((entry) => entry.providerKind === kind)?.id ??
    'claude-sonnet-5-5'
  );
}

export function getCatalogModelsForProviderKind(
  kind: AiProviderKind,
): readonly ModelCatalogEntry[] {
  return OFFLINE_MODEL_CATALOG.models.filter((entry) => entry.providerKind === kind);
}

export function findCatalogModel(kind: AiProviderKind, modelId: string): ModelCatalogEntry | null {
  const trimmed = modelId.trim();
  if (!trimmed) {
    return null;
  }
  return (
    OFFLINE_MODEL_CATALOG.models.find(
      (entry) => entry.providerKind === kind && entry.id === trimmed,
    ) ?? null
  );
}

export function formatContextWindow(tokens: number): string {
  if (tokens >= 1_000_000) {
    const m = tokens / 1_000_000;
    return Number.isInteger(m) ? `${m}M` : `${m.toFixed(1)}M`;
  }
  if (tokens >= 1_000) {
    return `${Math.round(tokens / 1_000)}k`;
  }
  return String(tokens);
}
