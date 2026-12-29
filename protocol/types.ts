/** Shared v1 contract. Cards run on the T113, not inside the desktop webview. */
import type { IdleClockSettings, IdlePolicy } from './screensaver';
import type { ClockAction, ClockSnapshot } from './clock';
import type {NotesAction,NotesSnapshot} from './notes';
import type { LocalPrinterAction, LocalPrinterSnapshot } from './printers';
export type Mode = 'cards' | 'wired' | 'wireless';
export type Freshness = 'current' | 'cached' | 'unconfigured' | 'error';
export type Permission = 'clock' | 'clock.control' | 'notes.local' | 'printer.local' | 'ai.usage' | 'conversations.summary' | 'stocks.quote' | 'audio.level' | 'system.info' | 'storage.state';
export interface CardSetting { key: string; label: string; type: 'string' | 'number' | 'boolean' | 'select'; default?: unknown; options?: string[]; min?: number; max?: number }
export interface CardManifest {
  schemaVersion: 1; id: string; name: string; version: string; description: string;
  author: string; category: 'utility' | 'ai' | 'finance' | 'audio' | 'custom';
  icon: string; accent: string; entry: 'card.lua'; refreshMs: number;
  permissions: Permission[]; settings: CardSetting[];
  surfaces?: Array<'preview' | 'detail'>;
}
export interface InstalledCard { manifest: CardManifest; enabled: boolean; builtin: boolean; settings: Record<string, unknown>; source?: string; modules?: Record<string,string>; lastError?: string }
export interface SceneNode {
  id: string; type: 'text' | 'rect' | 'line' | 'progress' | 'sparkline' | 'bars' | 'icon' | 'heatmap' | 'avatar' | 'usage-chart';
  x: number; y: number; width?: number; height?: number;
  text?: string; color?: string; background?: string; fontSize?: number;
  radius?: number; value?: number; values?: number[]; opacity?: number;
  motion?: 'selection' | 'action-focus'; focusInset?: number;
  align?: 'left' | 'center' | 'right'; strokeWidth?: number;
  centered?: boolean; knobRadius?: number; revision?: number;
  icon?: 'wind' | 'cloud' | 'eye' | 'github' | 'git-merge' | 'git-pull-request' | 'git-commit-horizontal' | 'git-branch' | 'git-fork' | 'star' | 'book-marked' | 'circle-dot' | 'message-square' | 'package' | 'server' | 'hard-drive' | 'lightbulb' | 'house' | 'plug' | 'door-open' | 'pin' | 'layers' | 'bell' | 'power' | 'calendar-days' | 'circle-alert' | 'wifi-off' | 'printer-3d' | 'droplet' | 'gauge' | 'check' | 'monitor' | 'copy' | 'wifi' | 'sun' | 'volume-2' | 'moon' | 'settings' | 'x' | 'chevron-left' | 'clock' | 'hourglass' | 'timer' | 'alarm-clock' | 'cpu' | 'memory-stick' | 'thermometer' | 'activity' | 'network' | 'file-text' | 'square-check' | 'timer-reset' | 'minus' | 'plus' | 'circle-play' | 'gpu' | 'fan' | 'arrow-down' | 'arrow-up' | 'pause' | 'list' | 'layout-grid' | 'maximize' | 'minimize' | 'volume-x' | 'gamepad-2' | 'library' | 'play' | 'heart' | 'info' | 'history' | 'trophy' | 'shuffle' | 'chevron-right' | 'chevron-down' | 'refresh-cw' | 'music' | 'skip-back' | 'skip-forward' | 'disc-3' | 'repeat' | 'repeat-1' | 'map-pin' | 'waves' | 'thermometer-sun' | 'cloud-sun' | 'cloud-moon' | 'cloud-rain' | 'cloud-snow' | 'cloud-fog' | 'cloud-lightning' | 'cloud-rain-wind' | 'sunrise' | 'sunset' | 'search' | 'delete' | 'locate-fixed' | 'umbrella' | 'navigation-2' | 'wx-coast';
  rangeMin?: number; rangeMax?: number; xValues?: number[];
  palette?: string[]; startWeekday?: number; cellGap?: number;
  series?: SceneSeries[]; variant?: 'stacked' | 'candles' | 'ring'; bucketSize?: number;
}
export interface SceneSeries { label: string; color: string; values: number[] }
export interface CardAction { id: string; x: number; y: number; width: number; height: number; label?: string; tabSelected?: boolean; navigation?: 'home'; clock?: ClockAction; notes?: NotesAction; printer?: LocalPrinterAction }
/** Half-open node/action ranges inside one vertically clipped viewport. Scene pixels. */
export interface SceneScroll {
  key: string; top: number; height: number; extent: number; offset: number;
  minOffset: number; maxOffset: number; nodeStart: number; nodeEnd: number; actionStart: number; actionEnd: number
}
export type CardDataStatus = 'loading'|'ready'|'cached'|'stale'|'offline'|'error'|'unconfigured';
export interface CardScene { dataStatus?: CardDataStatus; scroll?: SceneScroll; width: number; height: number; background: string; nodes: SceneNode[]; actions?: CardAction[] }
/** Disjoint buckets: inputTokens excludes cache reads/writes. */
export interface UsageSplit { inputTokens: number; outputTokens: number; cacheReadTokens: number; cacheWriteTokens: number }
export interface UsageModel { model: string; requests: number; totalTokens: number; costUsd: string | null; split?: UsageSplit | null }
export interface UsageDay { date: string; requests: number; totalTokens: number; costUsd: string | null; split?: UsageSplit | null }
export interface UsageTool { tool: string; requests: number; totalTokens: number; split: UsageSplit }
export interface UsageWindow { period: 'today' | '7d' | '30d' | '90d' | '365d'; from: string; to: string; requests: number; totalTokens: number; split: UsageSplit; costUsd: string | null; daily: UsageDay[]; models: UsageModel[]; tools: UsageTool[] }
export interface UsageSeries { key: string; label: string; values: Array<number | null> }
export interface UsageHistory { from: string; to: string; coverage: 'complete'|'partial'|'unknown'; daily: UsageDay[]; toolSeries: UsageSeries[]; modelSeries: UsageSeries[] }
export interface UsageActivityYear { year: number; from: string; to: string; values: Array<number|null>; coverage: 'complete'|'partial'|'unknown' }
export interface QuotaWindow { id: string; label: string; remainingPercent: number|null; resetAt: string|null; unit: 'percent'|'count'|'currency'; remaining: number|null; limit: number|null; status: string; currency?: string|null }
export interface QuotaSnapshot { tool: string; plan: string|null; status: 'ok'|'stale'|'notInstalled'|'needsAuth'|'disabled'|'unsupported'|'noData'|'error'; updatedAt: string|null; source: string; windows: QuotaWindow[] }
export interface UsageRate {
  tokensPerMinute: number; requestsPerMinute: number; windowSeconds: number; updatedAt: string; updatedAtEpoch: number;
  outputTokensPerMinute?: number; samples?: [epoch: number, total: number, output: number, requests: number][];
}
export interface UsageSummary {
  source: string; scope: string; collectedAt: string | null; sourceLastEventAt: string | null;
  freshness: Freshness; period: string; timeZone: string; requests: number;
  inputTokens: number; outputTokens: number; cacheReadTokens: number; cacheWriteTokens: number;
  totalTokens: number; costUsd: string | null; estimatedCost: boolean;
  models: UsageModel[]; daily: UsageDay[]; warnings: string[];
  coverage?: 'complete' | 'partial' | 'unknown'; collectionWarnings?: string[];
  tools?: UsageTool[]; windows?: UsageWindow[]; rate?: UsageRate | null;
  history?: UsageHistory|null; activityYear?: UsageActivityYear|null; quotas?: QuotaSnapshot[];
}
export interface ConversationSummary { id: string; app: string; title: string; preview?: string; model?: string; updatedAt: string; totalTokens?: number }
export interface StockQuote { symbol: string; name: string; currency: string; price: number | null; changePercent: number | null; history: number[]; updatedAt: string | null; freshness: Freshness }
export interface AudioLevel { available: boolean; rms: number; peak: number; bands: number[]; updatedAt: string | null; source: string }
export interface SystemInfo {
  cpuPercent: number | null; memoryUsedMb: number | null; memoryTotalMb: number | null;
  temperatureC: number | null; uptimeSeconds: number | null; ipAddress: string | null;
  cpuFrequencyMhz?: number | null; displayWidth?: number | null; displayHeight?: number | null;
  refreshHz?: number | null; brightnessPercent?: number | null; wifiRssiDbm?: number | null;
  wifiFrequencyMhz?: number | null; dataUsedMiB?: number | null; dataTotalMiB?: number | null;
  usbConnected?: boolean | null;
  cpuHistory?: { ageSeconds: number; percent: number }[] | null;
  memoryHistory?: { ageSeconds: number; percent: number }[] | null;
  temperatureHistory?: { ageSeconds: number; temperatureC: number }[] | null;
  networkName?: string | null;
  connectionType?: 'wifi' | 'ethernet' | 'unknown';
  hostConnected?: boolean;
  hostTransport?: 'usb' | 'lan' | null;
}
export interface SecondaryDisplaySettings { mode: 'wired' | 'wireless'; profile: 'quality' | 'balanced' | 'fast' | 'original'; fpsLimit: 30 | 45 | 60 }
export interface DataSnapshot {
  cardStatus?: Record<string,CardDataStatus>;
  schemaVersion: 1; receivedAt: string | null; demo?: boolean; usage: UsageSummary;
  conversations: ConversationSummary[]; stocks: StockQuote[]; audio: AudioLevel;
  system: SystemInfo;
}
export interface ScreenAppearance {
  accent: string; tint: string; wallpaper: string; shade: number;
  motion: 'fluid' | 'quick' | 'reduced'; radius: 10 | 20 | 30;
}
/** Cell is a global zero-based anchor on a two-column, four-cell page. */
export type HomeSize = 'small' | 'wide' | 'tall' | 'full';
export type HomePlacement = {cell:number; size: HomeSize};
export type HomeGrid = Record<string, HomePlacement>;
export interface GridLayout { landscape?: HomeGrid; portrait?: HomeGrid }
export interface DeviceSettings {
  gridLayout?: GridLayout;
  appearance?: ScreenAppearance;
  mode: Mode; brightness: number; speakerVolume?: number | null; rotation: 0 | 90 | 180 | 270; theme: 'dark' | 'light';
  layout: 'single' | 'grid'; activeCardId: string; cardOrder: string[];
  cardSpans?: Record<string, 1 | 2 | 4>; quietNotifications?: boolean;
  carouselEnabled: boolean; carouselSeconds: number; fpsLimit: number;
  encoderReversed: boolean; showStatusBar: boolean; timeZone: string;
  idleClock: IdleClockSettings;
  idlePolicy: IdlePolicy;
  secondaryDisplay: SecondaryDisplaySettings;
}
export interface DeviceInfo { id: string; name: string; address: string; connected: boolean; firmwareVersion: string | null; runtimeVersion: string | null; width: number; height: number; lastSeenAt: string | null; capabilities: string[] }
export interface IntegrationSettings { ccSwitchPath: string; syncIntervalSeconds: number; includeConversationPreviews: boolean; stockProvider: 'none' | 'alphavantage'; stockSymbols: string[] }
export interface AppState { appVersion: string; device: DeviceInfo; settings: DeviceSettings; cards: InstalledCard[]; data: DataSnapshot; integrations: IntegrationSettings; demoMode: boolean; syncWarning?: string | null; pendingSettings?:boolean }
export interface CardContext { now: string; epochSeconds: number; timeZone: string; theme: 'dark' | 'light'; locale: string; width: number; height: number; settings: Record<string, unknown>; state: Record<string, unknown>; data: DataSnapshot; focused: boolean; surface?: 'preview' | 'detail'; actionFocus?: number; clock?: ClockSnapshot; notes?: NotesSnapshot; printers?: LocalPrinterSnapshot }
export interface CardEvent { type: 'rotate' | 'click' | 'back' | 'tick' | 'action'; delta?: number; id?: string }
/** Physical screen coordinates before any display rotation, each in [0, 1]. */
export interface TouchInput { type: 'touch'; phase: 'down' | 'move' | 'up' | 'cancel'; x: number; y: number }

/* Tauri invoke commands and camelCase parameters:
 * get_app_state() -> AppState
 * save_settings({settings: DeviceSettings}) -> AppState
 * save_integrations({settings: IntegrationSettings}) -> AppState
 * set_integration_secret({provider:'alphavantage',secret:string,syncToDevice?:boolean}) -> AppState
 * get_integration_status() -> {stockSecretConfigured:boolean,deviceTokenConfigured:boolean}
 * set_card_enabled({id: string, enabled: boolean}) -> AppState
 * save_card_settings({id: string, settings: object}) -> AppState
 * get_card_source({id: string}) -> {manifest: CardManifest, source: string, modules: Record<string,string>}
 * save_custom_card({manifest: CardManifest, source: string, modules?: Record<string,string>}) -> AppState
 * remove_custom_card({id: string}) -> AppState
 * render_card_preview({id: string, width: number, height: number, source?: string}) -> CardScene
 * dispatch_card_event({id: string, event: CardEvent}) -> CardScene
 * import_card_package({path: string}) -> AppState
 * export_card_package({id: string, path: string}) -> {path: string}
 * refresh_data() -> AppState
 * connect_device({address: string, token: string}) -> AppState
 * sync_device() -> {ok: boolean, message: string}
 * disconnect_device() -> AppState
 * set_demo_mode({enabled: boolean}) -> AppState
 */

/* Device HTTP v1 (port 17832, LAN pairing token via Authorization: Bearer ...):
 * GET /v1/health -> {ok:true, runtimeVersion, deviceId, capabilities, width,height}
 * GET /v1/state -> {settings,cards,data,activeCardId}
 * PUT /v1/settings -> DeviceSettings (validated, atomic persistence)
 * PUT /v1/data -> DataSnapshot (replace cache, never invent activity)
 * PUT /v1/integrations/alphavantage -> {apiKey:string,symbols:string[]} (explicit secret sync; never returned to scripts)
 * GET /v1/cards -> InstalledCard[]
 * PUT /v1/cards/:id -> {manifest:CardManifest,source:string,settings:object,enabled:boolean}
 * DELETE /v1/cards/:id (custom only)
 * POST /v1/input -> CardEvent
 * POST /v1/mode -> {mode:Mode} (report unsupported legacy integrations explicitly)
 * GET /v1/frame -> CardScene (debug preview; optional capability)
 * All mutations require the configured pairing token. Scripts never receive it.
 */
