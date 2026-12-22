import { zoneFormat } from './zones';
import type { AppState, CardManifest, CardScene, DeviceSettings, InstalledCard, SceneNode } from './types';
import { version as appVersion } from '../package.json';
import { defaultIdleClock, defaultIdlePolicy } from '../../protocol/screensaver';
import type { PrinterProfile, PrinterWorkspace } from '../../protocol/printers';

const STORAGE_KEY = 't113-desk-browser-demo-v2';
const bundledManifests = import.meta.glob<CardManifest>('../../cards/*/manifest.json', { eager: true, import: 'default' });
const bundledSources = import.meta.glob<string>('../../cards/*/card.lua', { eager: true, query: '?raw', import: 'default' });

export const customTemplate = `local card = {}

function card.render(ctx)
  local dark = ctx.theme ~= "light"
  return {
    width = ctx.width,
    height = ctx.height,
    background = dark and "#11151c" or "#f3f5f8",
    nodes = {
      { id = "label", type = "text", x = 32, y = 46,
        text = "自定义卡片", fontSize = 14, color = "#89b5ff" },
      { id = "title", type = "text", x = 32, y = 104,
        text = "Hello, DSC.", fontSize = 38,
        color = dark and "#ffffff" or "#172130" },
      { id = "line", type = "line", x = 32, y = 168,
        width = ctx.width - 64, height = 0, color = "#324152" },
      { id = "note", type = "text", x = 32, y = 200,
        text = "在这里填写卡片内容。",
        fontSize = 16, color = "#8e9bad" },
      { id = "bar", type = "progress", x = 32, y = ctx.height - 56,
        width = ctx.width - 64, height = 6,
        value = 0.68, color = "#89b5ff", background = "#26303e" }
    }
  }
end

function card.on_event(ctx, event)
  return ctx.state
end

return card
`;

export const newManifest = (): CardManifest => ({
  schemaVersion: 1, id: 'my-card', name: '我的第一张卡片', version: '1.0.0',
  description: '自定义 Lua 卡片。', author: 'Me', category: 'custom', icon: 'sparkles',
  accent: '#89b5ff', entry: 'card.lua', refreshMs: 1000,
  permissions: ['clock', 'storage.state'], settings: [],
});

const definitions: Array<[string, string, CardManifest['category'], string, string, string, CardManifest['permissions']]> = [
  ['clock', '时光', 'utility', 'clock', '#a9bcff', '让时间慢下来，享受眼前这一刻。', ['clock']],
  ['ai-usage', 'AI 用量', 'ai', 'chart-no-axes-combined', '#b59cff', 'Token、请求与费用，一目了然。', ['ai.usage']],
  ['system', '设备状态', 'utility', 'cpu', '#93b5dc', '关注 T113 的温度、内存与运行状态。', ['system.info']],
  ['pc-monitor', '电脑性能', 'utility', 'monitor', '#93b5dc', '同屏查看处理器、显卡、温度、风扇、存储和网速。', ['system.info','storage.state']],
  ['notes', '随心便签', 'utility', 'sticky-note', '#e0d18c', '一句提醒，或今天最想记住的事。', ['storage.state']],
];

const emptyState = (): AppState => ({
  appVersion, demoMode: true,
  device: { id: '', name: 'DSC 桌面屏', address: '', connected: false, firmwareVersion: null,
    runtimeVersion: null, width: 2048, height: 1536, lastSeenAt: null, capabilities: [] },
  settings: { mode: 'cards', brightness: 70, rotation: 0, theme: 'dark', layout: 'single',
    activeCardId: 'clock', cardOrder: definitions.map(c => c[0]), carouselEnabled: false,
    carouselSeconds: 15, fpsLimit: 30, encoderReversed: false, showStatusBar: true, timeZone: 'Asia/Shanghai', secondaryDisplay: { mode: 'wired', profile: 'balanced', fpsLimit: 60 }, idleClock: { ...defaultIdleClock }, idlePolicy: { ...defaultIdlePolicy } },
  integrations: { ccSwitchPath: '', syncIntervalSeconds: 60, includeConversationPreviews: false, stockProvider: 'none', stockSymbols: ['AAPL', 'MSFT', 'NVDA'] },
  cards: definitions.map(([id, name, category, icon, accent, description, permissions]) => ({
    manifest: { schemaVersion: 1, id, name, category, icon, accent, description, permissions, author: 'DSC', version: '1.0.0', entry: 'card.lua', refreshMs: id === 'audio' ? 50 : 1000,
      settings: id === 'notes' ? [{ key: 'text', label: '便签内容', type: 'string', default: '给今天留一点空白。' }] : id === 'clock' ? [{ key: 'showSeconds', label: '显示秒数', type: 'boolean', default: false }] : [] },
    enabled: id !== 'audio', builtin: true, settings: id === 'notes' ? { text: '给今天留一点空白。' } : {},
  })),
  data: { schemaVersion: 1, receivedAt: null,
    usage: { source: 'CC Switch', scope: '本地代理请求日志', collectedAt: null, sourceLastEventAt: null, freshness: 'unconfigured', period: 'today', timeZone: 'Asia/Shanghai', requests: 0, inputTokens: 0, outputTokens: 0, cacheReadTokens: 0, cacheWriteTokens: 0, totalTokens: 0, costUsd: null, estimatedCost: false, models: [], daily: [], warnings: [] },
    conversations: [], stocks: [], audio: { available: false, rms: 0, peak: 0, bands: [], updatedAt: null, source: '未启用音频采集' },
    system: { cpuPercent: null, memoryUsedMb: null, memoryTotalMb: null, temperatureC: null, uptimeSeconds: null, ipAddress: null },
  },
});

let state = emptyState();
state.cards = state.cards.map(card => {
  const path = `../../cards/${card.manifest.id}/manifest.json`;
  const manifest = bundledManifests[path];
  return manifest ? { ...card, manifest, source: bundledSources[`../../cards/${manifest.id}/card.lua`], settings: Object.fromEntries(manifest.settings.map(setting => [setting.key, setting.default ?? (setting.type === 'boolean' ? false : '')])) } : card;
});
try {
  const saved = JSON.parse(localStorage.getItem(STORAGE_KEY) || 'null');
  if (saved && Array.isArray(saved.cards) && saved.settings) {
    state.cards = saved.cards;
    state.settings = { ...state.settings, ...saved.settings, secondaryDisplay: { mode: 'wired', profile: 'balanced', fpsLimit: 60, ...saved.settings.secondaryDisplay }, idleClock: { ...defaultIdleClock, ...saved.settings.idleClock }, idlePolicy: { ...defaultIdlePolicy, ...saved.settings.idlePolicy } };
    state.integrations = { ...state.integrations, ...saved.integrations };
  }
} catch { /* A malformed old demo session must not prevent startup. */ }

const PRINTER_KEY = 't113-desk-demo-printers-v1';
let printers: PrinterWorkspace = { printers: [], events: [] };
try { const saved = JSON.parse(localStorage.getItem(PRINTER_KEY) || 'null'); if (saved?.printers && Array.isArray(saved.printers)) printers = saved; } catch { /* Ignore invalid demo profiles. */ }
const persistPrinters = () => { localStorage.setItem(PRINTER_KEY, JSON.stringify(printers)); return structuredClone(printers); };

function idlePreview(settings: DeviceSettings, width: number, height: number): CardScene {
  const config = settings.idleClock;
  const now = new Date();
  const opts: Intl.DateTimeFormatOptions = { timeZone: settings.timeZone, hour: '2-digit', minute: '2-digit', hour12: config.hourFormat === '12h', ...(config.showSeconds ? { second: '2-digit' as const } : {}) };
  const time = zoneFormat(settings.timeZone,now,opts,config.hourFormat === '12h' ? 'en-US' : 'en-GB');
  const fontSize = width * (config.showSeconds || config.hourFormat === '12h' ? .14 : .2);
  const offset = config.positionDrift ? Math.sin(now.getMinutes() / 10) * width * .015 : 0;
  const nodes: SceneNode[] = [{ id: 'time', type: 'text', x: width * .04 + offset, y: height * .35, width: width * .92, height: fontSize * 1.5, text: time, color: config.style === 'minimal' ? '#b5b8bc' : '#e5e7e9', fontSize, align: 'center' }];
  if (config.showDate) nodes.push({ id: 'date', type: 'text', x: width * .04 + offset, y: height * .65, width: width * .92, height: height * .1, text: zoneFormat(settings.timeZone,now,{ timeZone: settings.timeZone, month: 'long', day: 'numeric', weekday: 'long' }), color: '#74787e', fontSize: width * .035, align: 'center' });
  return { width, height, background: '#000000', nodes };
}

const persist = () => {
  localStorage.setItem(STORAGE_KEY, JSON.stringify({ cards: state.cards, settings: state.settings, integrations: state.integrations }));
  return structuredClone(state);
};

const node = (id: string, type: SceneNode['type'], x: number, y: number, props: Partial<SceneNode>): SceneNode => ({ id, type, x, y, ...props });

export function demoScene(card: InstalledCard, width: number, height: number, settings: DeviceSettings): CardScene {
  const light = settings.theme === 'light';
  const foreground = light ? '#192231' : '#edf1f8';
  const muted = light ? '#687286' : '#7e8ba1';
  const accent = card.manifest.accent;
  const nodes: SceneNode[] = [];
  const scale = width / 480;
  const now = new Date();
  if (card.manifest.id === 'clock') {
    const parts = zoneFormat(settings.timeZone,now,{ hour: '2-digit', minute: '2-digit', hour12: false, timeZone: settings.timeZone });
    nodes.push(node('eyebrow', 'text', 0, 80, { width: 480, height: 24, text: '时钟', color: accent, fontSize: 12, align: 'center' }));
    nodes.push(node('time', 'text', 0, 164, { width: 480, height: 125, text: parts, color: foreground, fontSize: 104, align: 'center' }));
    nodes.push(node('date', 'text', 0, 294, { width: 480, height: 30, text: zoneFormat(settings.timeZone,now,{ month: 'long', day: 'numeric', weekday: 'long', timeZone: settings.timeZone }), color: muted, fontSize: 19, align: 'center' }));
    nodes.push(node('line', 'line', 216, 343, { width: 48, height: 0, color: '#536689', strokeWidth: 2 }));
    nodes.push(node('caption', 'text', 0, 380, { width: 480, height: 30, text: String(card.settings.caption || ''), color: muted, fontSize: 15, align: 'center' }));
  } else if (card.manifest.id === 'notes') {
    nodes.push(node('label', 'text', 36, 61, { text: '便签', fontSize: 13, color: accent }));
    const lines = String(card.settings.body || card.settings.text || '给今天留一点空白。').match(/.{1,18}/gu) || [];
    lines.slice(0, 7).forEach((line, i) => nodes.push(node(`note${i}`, 'text', 36, 160 + i * 40, { text: line, fontSize: 25, color: foreground })));
  } else {
    const descriptions: Record<string, [string, string]> = {
      'ai-usage': ['尚未接入 AI 数据', '在数据接入中选择本机工具'],
      conversations: ['还没有同步的会话', '会话摘要会在下一次数据同步后显示'],
      stocks: ['行情数据尚未配置', '设置数据来源与自选列表后刷新'],
      audio: ['等待音频输入', '启用设备音频输入后显示实时频谱'],
      'pc-monitor': ['等待电脑连接', '连接后显示电脑负载和网速'],
      system: ['等待设备连接', '连接后查看屏幕运行状态'],
    };
    const [title, subtitle] = descriptions[card.manifest.id] || ['自定义卡片', '在桌面应用中运行 Lua 实时预览'];
    nodes.push(node('label', 'text', 36, 61, { text: card.manifest.name.toUpperCase(), fontSize: 15, color: accent }));
    nodes.push(node('title', 'text', 0, 210, { width: 480, height: 40, text: title, fontSize: 25, color: foreground, align: 'center' }));
    nodes.push(node('subtitle', 'text', 0, 260, { width: 480, height: 30, text: subtitle, fontSize: 15, color: muted, align: 'center' }));
  }
  return { width, height, background: light ? '#eef1f6' : '#10151f', nodes: nodes.map(n => ({ ...n, x: n.x * scale, y: n.y * (height / 480), width: n.width === undefined ? undefined : n.width * scale, height: n.height === undefined ? undefined : n.height * (height / 480), fontSize: n.fontSize === undefined ? undefined : n.fontSize * Math.min(scale, height / 480) })) };
}

export async function demoInvoke<T>(command: string, args: Record<string, unknown> = {}): Promise<T> {
  const find = () => {
    const card = state.cards.find(c => c.manifest.id === args.id);
    if (!card) throw new Error('找不到这张卡片。');
    return card;
  };
  let result: unknown;
  switch (command) {
    case 'get_printer_workspace': result = structuredClone(printers); break;
    case 'save_printer': {
      if (args.secret) throw new Error('浏览器演示不保存打印机凭据。请在桌面版中设置访问码或 API key。');
      const profile = { ...(args.profile as PrinterProfile) };
      if (!profile.id) profile.id = `demo-${Date.now().toString(36)}`;
      const existing = printers.printers.findIndex(item => item.profile.id === profile.id);
      const status = { id: profile.id, connection: 'unconfigured' as const, state: 'unknown' as const, message: '演示配置：浏览器未连接打印机。', jobName: null, progress: null, elapsedSeconds: null, remainingSeconds: null, nozzle: { actual: null, target: null }, bed: { actual: null, target: null }, chamber: { actual: null, target: null }, currentLayer: null, totalLayers: null, lightOn: null, updatedAt: null, lastAttemptAt: null, stale: true, capabilities: [], firmware: null };
      const record = { profile, status, secretConfigured: false };
      if (existing >= 0) printers.printers[existing] = record; else printers.printers.push(record);
      result = persistPrinters(); break;
    }
    case 'remove_printer': printers.printers = printers.printers.filter(item => item.profile.id !== args.id); result = persistPrinters(); break;
    case 'refresh_printers': throw new Error('浏览器演示无法连接局域网打印机。请在桌面版中刷新真实状态。');
    case 'probe_printer_certificate': throw new Error('证书探测需要桌面版；浏览器演示不会发送凭据或伪造指纹。');
    case 'printer_command': throw new Error('浏览器演示不能向打印机发送控制命令。');
    case 'get_printer_files': result = { supported: false, message: '浏览器演示无法读取打印机文件。请使用桌面版。', files: [] }; break;
    case 'get_device_display':
    case 'set_device_display': throw new Error('设备未连接。浏览器演示只能预览时钟，不能控制设备屏保。');
    case 'render_idle_preview': result = idlePreview(args.settings as DeviceSettings, Number(args.width) || 640, Number(args.height) || 480); break;
    case 'get_app_state': result = structuredClone(state); break;
    case 'get_integration_status': result = { stockSecretConfigured: false, deviceTokenConfigured: false }; break;
    case 'save_settings': state.settings = args.settings as DeviceSettings; result = persist(); break;
    case 'save_integrations': state.integrations = args.settings as AppState['integrations']; result = persist(); break;
    case 'set_card_enabled': {
      const card = find();
      if (!args.enabled && card.enabled && state.cards.filter(item => item.enabled).length <= 1) throw new Error('至少需要保留一张启用的卡片。');
      card.enabled = Boolean(args.enabled);
      if (!card.enabled && state.settings.activeCardId === card.manifest.id) state.settings.activeCardId = state.cards.find(item => item.enabled)?.manifest.id || '';
      result = persist(); break;
    }
    case 'save_card_settings': find().settings = args.settings as Record<string, unknown>; result = persist(); break;
    case 'get_card_source': result = { manifest: find().manifest, source: find().source || customTemplate }; break;
    case 'save_custom_card': {
      const manifest = args.manifest as CardManifest;
      const existing = state.cards.find(c => c.manifest.id === manifest.id);
      if (existing?.builtin) throw new Error('内置卡片不能覆盖，请修改卡片 ID 后另存为自定义卡片。');
      if (existing) { existing.manifest = manifest; existing.source = String(args.source); }
      else { state.cards.push({ manifest, source: String(args.source), settings: {}, builtin: false, enabled: true }); state.settings.cardOrder.push(manifest.id); }
      result = persist(); break;
    }
    case 'remove_custom_card': {
      if (find().builtin) throw new Error('不能删除内置卡片。');
      if (find().enabled && state.cards.filter(item => item.enabled).length <= 1) throw new Error('至少需要保留一张启用的卡片。');
      state.cards = state.cards.filter(c => c.manifest.id !== args.id);
      state.settings.cardOrder = state.settings.cardOrder.filter(id => id !== args.id);
      if (state.settings.activeCardId === args.id) state.settings.activeCardId = state.cards[0]?.manifest.id || '';
      result = persist(); break;
    }
    case 'render_card_preview': {
      if (args.source) throw new Error('浏览器演示不执行 Lua。请运行 Tauri 桌面应用以预览编辑后的代码。');
      result = demoScene(find(), Number(args.width) || 480, Number(args.height) || 480, { ...state.settings, theme: args.theme === 'light' || args.theme === 'dark' ? args.theme : state.settings.theme }); break;
    }
    case 'dispatch_card_event': throw new Error('浏览器演示不执行 Lua 事件。请在桌面应用中测试滚轮和按键。');
    case 'refresh_data': throw new Error('当前为浏览器演示模式，无法读取本机 CC Switch 数据或请求真实行情。请使用 Tauri 桌面应用。');
    case 'connect_device': throw new Error('当前为浏览器演示模式。请启动 Tauri 桌面应用后通过局域网连接 T113。');
    case 'sync_device': throw new Error('尚未连接设备。浏览器演示中不能向设备同步。');
    case 'set_integration_secret': throw new Error('请在 Tauri 桌面应用中保存密钥；浏览器演示不会存储密钥。');
    case 'disconnect_device': state.device.connected = false; result = persist(); break;
    case 'set_demo_mode': throw new Error('浏览器只能运行演示模式。真实设备管理请使用桌面应用。');
    default: throw new Error('此操作需要 Tauri 桌面应用。');
  }
  return result as T;
}
