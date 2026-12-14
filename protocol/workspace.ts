/** Desktop workspace v1, introduced in 0.3.0. No arbitrary scripts or remote web pages. */
import type { AudioLevel, Freshness, UsageSummary } from './types';

export type UsageSourceKind = 'codex' | 'claude' | 'gemini' | 'opencode' | 'pi' | 'openclaw' | 'omp' | 'qwen' | 'kimi' | 'cline' | 'roo' | 'hermes' | 'copilot';
export interface UsageSource { id: string; kind: UsageSourceKind; enabled: boolean; path: string }
export interface UsageConfig { sources: UsageSource[]; timeZone: string; lookbackDays: number }
export interface UsageSourceStatus {
  id: string; status: 'disabled' | 'ready' | 'stale' | 'error' | 'noData';
  lastScanAt: string | null; lastEventAt: string | null; filesScanned: number; warning: string | null;
}
export interface UsageTotals {
  requests: number; inputTokens: number; outputTokens: number; cacheReadTokens: number;
  cacheWriteTokens: number; totalTokens: number; costUsd: string | null; estimatedCost: boolean;
}
export interface UsageBreakdownRow extends UsageTotals { provider: string; model: string; tool?: string | null }
export interface UsageWorkspace {
  config: UsageConfig; summary: UsageSummary; sources: UsageSourceStatus[]; providers: UsageBreakdownRow[];
}
export interface UsageFilter {
  from: string | null; to: string | null; providers: string[]; models: string[];
  granularity: 'day' | 'hour'; tools?: string[];
}
export interface UsageAnalysis {
  filter: UsageFilter; timeZone: string; collectedAt: string | null; sourceLastEventAt: string | null;
  freshness: Freshness; totals: UsageTotals; series: Array<UsageTotals & { at: string }>;
  byModel: UsageBreakdownRow[]; byProvider: UsageBreakdownRow[]; byTool: UsageBreakdownRow[]; warnings: string[];
}

export type UpdateRoute = 'auto' | 'accelerated' | 'direct';
export interface UpdatePreferences {
  enabled: boolean; download: boolean; preview: boolean; route: UpdateRoute;
}
export interface ApplicationPreferences {
  updates: UpdatePreferences;
  schemaVersion: 1; startHidden: boolean; closeToTray: boolean; autostartEnabled: boolean;
  lowPowerMode: boolean; collectionEnabled: boolean; backgroundRefreshSeconds: number;
}
export interface ApplicationSettingsState {
  preferences: ApplicationPreferences; autostartActual: boolean; autostartError: string | null;
  windowVisible: boolean; trayAvailable: boolean;
}
export const defaultApplicationPreferences: ApplicationPreferences = {
  schemaVersion: 1, startHidden: true, closeToTray: true, autostartEnabled: false,
  lowPowerMode: true, collectionEnabled: true, backgroundRefreshSeconds: 120,
  updates: { enabled: true, download: true, preview: true, route: 'auto' },
};

export interface BoardAudioConfig { enabled: boolean; device: string; channel: number; gain: number }
export interface BoardAudioStatus {
  config: BoardAudioConfig; supported: boolean; available: boolean; capturing: boolean;
  devices: Array<{ id: string; name: string }>; error: string | null; levels: AudioLevel;
}
export const defaultBoardAudioConfig: BoardAudioConfig = { enabled: false, device: 'default', channel: 0, gain: 1 };

export type DashboardWidgetKind = 'metric' | 'trend' | 'table' | 'breakdown' | 'text' | 'clock' | 'audio';
export type DashboardMetric = 'requests' | 'inputTokens' | 'outputTokens' | 'cacheReadTokens' |
  'cacheWriteTokens' | 'totalTokens' | 'costUsd' | 'cpuPercent' | 'memoryUsedMb' |
  'memoryTotalMb' | 'temperatureC' | 'uptimeSeconds' | 'rms' | 'peak';
export interface DashboardBinding {
  source: 'usage' | 'device' | 'audio' | 'clock' | 'text'; metric?: DashboardMetric;
  provider?: string | null; model?: string | null; tool?: string | null; from?: string | null; to?: string | null;
}
export interface DashboardWidgetOptions {
  style?: 'line' | 'bar'; groupBy?: 'model' | 'provider' | 'tool'; rows?: number;
  text?: string; showSeconds?: boolean; format?: 'auto' | 'number' | 'tokens' | 'usd' | 'percent';
  color?: string;
}
export interface DashboardWidget {
  id: string; kind: DashboardWidgetKind; title: string;
  layout: { x: number; y: number; w: number; h: number };
  binding: DashboardBinding; options: DashboardWidgetOptions;
}
export interface DashboardBoard {
  id: string; name: string; description: string; columns: 12;
  filter: UsageFilter; widgets: DashboardWidget[];
}
export interface DashboardWorkspace {
  schemaVersion: 1; revision: number; activeBoardId: string; boards: DashboardBoard[];
}
export const defaultUsageFilter: UsageFilter = { from: null, to: null, providers: [], models: [], tools: [], granularity: 'day' };

/* New Tauri IPC (camelCase args):
 * get_usage_workspace() -> UsageWorkspace
 * save_usage_config({config:UsageConfig}) -> UsageWorkspace
 * refresh_native_usage() -> UsageWorkspace
 * query_usage({filter:UsageFilter}) -> UsageAnalysis (cached aggregation; no disk scan)
 * get_application_settings() -> ApplicationSettingsState
 * save_application_settings({preferences:ApplicationPreferences}) -> ApplicationSettingsState
 * get_board_audio() -> BoardAudioStatus
 * save_board_audio({config:BoardAudioConfig}) -> BoardAudioStatus
 * get_dashboard_workspace() -> DashboardWorkspace
 * save_dashboard_workspace({workspace:DashboardWorkspace,expectedRevision:number}) -> DashboardWorkspace
 * reset_dashboard_workspace() -> DashboardWorkspace (explicit user action)
 * import_dashboard({text:string,expectedRevision:number}) -> DashboardWorkspace
 * export_dashboard({id:string,path:string}) -> {path:string}
 * export_dashboard_json({id:string}) -> string
 * Device GET/PUT /v1/audio: authenticated, PUT receives BoardAudioConfig, returns BoardAudioStatus.
 * Device capability: audio.capture-config. Levels contain only meter/spectrum; no recording or PCM upload.
 * Layout: <=20 boards, <=32 widgets/board, integer x[0..11]/y[0..199]/w[1..12]/h[1..12],
 * x+w<=12, y+h<=200, no overlap. UI resolves collisions before save. Import is data-only v1.
 * Import accepts one {schemaVersion:1,board:DashboardBoard}; it regenerates IDs and appends a board.
 * Revision mismatch rejects atomically; exports contain layout/config only, never credentials or usage records.
 */
