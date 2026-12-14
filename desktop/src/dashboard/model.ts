import { defaultUsageFilter } from '../../../protocol/workspace';
import type { DashboardBinding, DashboardBoard, DashboardMetric, DashboardWidget, DashboardWidgetKind } from '../../../protocol/workspace';

import {toolNames} from '../toolIdentity';
export function toolLabel(id:string) { return toolNames[id] || id; }
export function providerLabel(raw:string) {
  return Object.hasOwn(toolNames, raw.toLowerCase()) ? `未记录（${toolLabel(raw.toLowerCase())} 日志）` : raw;
}
export const metricLabels: Record<DashboardMetric, string> = {
  requests: '请求次数', totalTokens: 'Token 总数', inputTokens: '输入 Token', outputTokens: '输出 Token',
  cacheReadTokens: '缓存读取 Token', cacheWriteTokens: '缓存写入 Token', costUsd: '费用（USD）',
  cpuPercent: 'CPU 利用率', memoryUsedMb: '已用内存（MB）', memoryTotalMb: '总内存（MB）',
  temperatureC: '温度（°C）', uptimeSeconds: '运行时长（秒）', rms: '平均电平', peak: '峰值电平',
};
export const sourceLabels = { usage: 'AI 用量', device: '设备状态', audio: '板载麦克风', clock: '本地时间', text: '自定义文字' };
export const metricsBySource: Record<DashboardBinding['source'], DashboardMetric[]> = {
  usage: ['requests','totalTokens','inputTokens','outputTokens','cacheReadTokens','cacheWriteTokens','costUsd'],
  device: ['cpuPercent','memoryUsedMb','memoryTotalMb','temperatureC','uptimeSeconds'],
  audio: ['rms','peak'], clock: [], text: [],
};
type WidgetSpec = { name: string; sources: DashboardBinding['source'][]; w: number; h: number };
export const widgets: Record<DashboardWidgetKind,WidgetSpec> = {
  metric: { name: '指标', sources: ['usage','device','audio'], w: 4, h: 3 },
  trend: { name: '趋势图', sources: ['usage'], w: 8, h: 5 },
  table: { name: '分组明细', sources: ['usage'], w: 6, h: 5 },
  breakdown: { name: 'Token 构成', sources: ['usage'], w: 6, h: 4 },
  clock: { name: '时钟', sources: ['clock'], w: 4, h: 3 },
  audio: { name: '麦克风电平', sources: ['audio'], w: 6, h: 3 },
  text: { name: '文本', sources: ['text'], w: 4, h: 3 },
};
export function newId() { return crypto.randomUUID(); }
export function makeWidget(kind: DashboardWidgetKind): DashboardWidget {
  const spec = widgets[kind], source = spec.sources[0];
  const metric = metricsBySource[source][0];
  return { id: newId(), kind, title: kind === 'metric' && metric ? metricLabels[metric] : spec.name,
    layout: { x: 0, y: 0, w: spec.w, h: spec.h },
    binding: { source, ...(metric && { metric }) }, options: {} };
}
type Layout = DashboardWidget['layout'];
function intersects(a: Layout, b: Layout) {
  return a.x < b.x+b.w && a.x+a.w > b.x && a.y < b.y+b.h && a.y+a.h > b.y;
}
export function place(requested: Layout, occupied: Layout[]): Layout {
  const rect = { ...requested, w: Math.min(12,Math.max(1,requested.w)), h: Math.min(12,Math.max(1,requested.h)) };
  rect.x = Math.max(0,Math.min(12-rect.w,rect.x)); rect.y = Math.max(0,Math.min(200-rect.h,rect.y));
  if (!occupied.some(b => intersects(rect,b))) return rect;
  for (let y=0;y<=200-rect.h;y++) for (let x=0;x<=12-rect.w;x++) {
    const candidate={ ...rect, x, y };
    if (!occupied.some(b=>intersects(candidate,b))) return candidate;
  }
  throw new Error('没有足够的布局空间，请先缩小或移除组件。');
}
export function positionWidget(current: DashboardWidget[], widget: DashboardWidget) {
  const first = place(widget.layout, []);
  const occupied = [first];
  const next = current.map(item => {
    if (item.id===widget.id) return { ...widget, layout: first };
    const layout=place(item.layout,occupied); occupied.push(layout); return { ...item, layout };
  });
  if (!current.some(item=>item.id===widget.id)) next.push({ ...widget, layout: first });
  return next.sort((a,b)=>a.layout.y-b.layout.y || a.layout.x-b.layout.x);
}
export function createBoard(name: string, template: 'usage'|'device'|'empty'): DashboardBoard {
  const board: DashboardBoard = { id:newId(), name, description:'', columns:12, filter:structuredClone(defaultUsageFilter), widgets:[] };
  const kinds: DashboardWidgetKind[] = template==='usage'? ['metric','metric','metric','trend','breakdown','table'] : template==='device'? ['clock','metric'] : [];
  for (const [index,kind] of kinds.entries()) {
    const widget=makeWidget(kind);
    if (kind==='metric') {
      const metric=template==='device'?'temperatureC':(['requests','totalTokens','costUsd'] as const)[index];
      widget.binding={ source:template==='device'?'device':'usage', metric }; widget.title=metricLabels[metric];
    }
    if (template==='usage' && kind==='breakdown') widget.layout.w=4;
    widget.layout=place(widget.layout,board.widgets.map(w=>w.layout)); board.widgets.push(widget);
  }
  return board;
}
