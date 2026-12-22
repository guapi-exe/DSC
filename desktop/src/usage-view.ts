import { zoneTime } from './zones';
import type { UsageDay, UsageSplit, UsageSummary } from './types';

export const tokenFields = ['inputTokens', 'outputTokens', 'cacheReadTokens', 'cacheWriteTokens'] as const;
export const tokenLabels = ['未缓存输入', '输出', '缓存读取', '缓存写入'];
import {toolNames} from './toolIdentity';
export {toolNames} from './toolIdentity';
export type UsagePeriod = 'today' | '7d' | '30d' | '90d' | '365d';
export const periodDays: Record<UsagePeriod, number> = { today: 1, '7d': 7, '30d': 30, '90d': 90, '365d': 365 };
export type TrendRange = '7d' | '30d' | '90d' | '1y';
export type Dimension = 'tools' | 'models';

export const tokenNumber = (value: number | null | undefined) => {
  if (value == null || !Number.isFinite(value)) return '—';
  if (value >= 1e9) return (value / 1e9).toFixed(2) + 'B';
  if (value >= 1e7) return (value / 1e6).toFixed(1) + 'M';
  if (value >= 1e6) return (value / 1e6).toFixed(2) + 'M';
  if (value >= 1e3) return (value / 1e3).toFixed(1) + 'k';
  return Math.round(value).toLocaleString();
};

const DAY = 86400000;
const valid = (value: unknown): value is number => typeof value === 'number' && Number.isFinite(value) && value >= 0;
const atMidnight = (iso: string) => Date.parse(iso + 'T00:00:00Z');
const dateKey = (ms: number) => new Date(ms).toISOString().slice(0, 10);

export function localDate(timeZone: string, now = new Date()) {
  const local = zoneTime(timeZone, now);
  const parts = new Intl.DateTimeFormat('en-US', { timeZone: local.timeZone, year: 'numeric', month: '2-digit', day: '2-digit' }).formatToParts(local.date);
  const part = (type: Intl.DateTimeFormatPartTypes) => parts.find(p => p.type === type)?.value;
  return `${part('year')}-${part('month')}-${part('day')}`;
}

function dateSpan(from: string, to: string) {
  const first = atMidnight(from), count = Math.round((atMidnight(to) - first) / DAY) + 1;
  return Array.from({ length: count }, (_, i) => dateKey(first + i * DAY));
}

export function usageView(u: UsageSummary, period: UsagePeriod, now = new Date()) {
  const window = u.windows?.find(w => w.period === period);
  const to = window?.to || localDate(u.timeZone, now);
  const from = dateKey(atMidnight(to) - (periodDays[period] - 1) * DAY);
  const map = new Map<string, UsageDay>();
  for (const row of window?.daily || u.daily) {
    if (row.date < from || row.date > to) continue;
    const old = map.get(row.date);
    if (!old) { map.set(row.date, { ...row, split: row.split && { ...row.split } }); continue; }
    old.totalTokens += row.totalTokens;
    old.requests += row.requests;
    if (old.split && row.split) for (const field of tokenFields) old.split[field] += row.split[field];
    else old.split = null;
  }
  const daily = dateSpan(from, to).map(date => map.get(date) || { date, requests: 0, totalTokens: 0, costUsd: null });
  const ready = !!u.collectedAt && u.freshness !== 'unconfigured';
  const exact = !!window || u.period === period;
  const total = ready ? window?.totalTokens ?? (map.size ? daily.reduce((n, r) => n + r.totalTokens, 0) : exact ? u.totalTokens : 0) : null;
  let split: UsageSplit | null = window?.split || null;
  if (!split && u.period === period && total === u.totalTokens && tokenFields.every(f => valid(u[f]))) {
    split = { inputTokens: u.inputTokens, outputTokens: u.outputTokens, cacheReadTokens: u.cacheReadTokens, cacheWriteTokens: u.cacheWriteTokens };
  }
  if (!split && map.size && [...map.values()].every(r => r.split)) {
    split = { inputTokens: 0, outputTokens: 0, cacheReadTokens: 0, cacheWriteTokens: 0 };
    for (const r of map.values()) for (const f of tokenFields) split[f] += r.split![f];
  }
  if (split && tokenFields.reduce((n, f) => n + split![f], 0) !== total) split = null;
  return {
    ready, window, total, split, daily, from, to,
    active: daily.filter(r => r.totalTokens > 0).length, peak: Math.max(0, ...daily.map(r => r.totalTokens)),
    requests: window?.requests ?? (u.period === period ? u.requests : daily.reduce((n, r) => n + r.requests, 0)),
    cost: window ? window.costUsd : exact ? u.costUsd : null,
    models: exact ? window?.models ?? u.models : [], tools: exact ? window?.tools ?? u.tools ?? [] : [],
  };
}

export type DayRecord = {
  date: string; total: number; requests: number | null; cost: string | null; split?: UsageSplit | null;
  tools: Record<string, number>; models: Record<string, number>;
};

export function historyRecords(u: UsageSummary): Map<string, DayRecord> {
  const records = new Map<string, DayRecord>();
  if (!u.collectedAt || u.freshness === 'unconfigured') return records;
  const history = u.history;
  const add = (row: UsageDay) => {
    if (!valid(row.totalTokens)) return;
    const split = row.split && tokenFields.every(f => valid(row.split![f])) && tokenFields.reduce((sum,f) => sum + row.split![f], 0) === row.totalTokens ? row.split : null;
    records.set(row.date, { date: row.date, split, total: row.totalTokens, requests: row.requests, cost: row.costUsd, tools: {}, models: {} });
  };
  if (!history) {
    for (const rows of [u.daily, ...(u.windows || []).map(w => w.daily)]) for (const row of rows) add(row);
    return records;
  }
  for (const row of history.daily) add(row);
  for (const [i, date] of dateSpan(history.from, history.to).entries()) {
    const observed = records.get(date);
    const daily = (series: typeof history.toolSeries) => Object.fromEntries(series.flatMap(s => valid(s.values[i]) ? [[s.key, s.values[i]!]] : []));
    const tools = daily(history.toolSeries), models = daily(history.modelSeries);
    if (observed) { observed.tools = tools; observed.models = models; continue; }
    const totals = Object.values(tools);
    const modelTotals = Object.values(models);
    const confirmedZero = history.coverage === 'complete' || (totals.length > 0 && totals.length === history.toolSeries.length && totals.every(n => n === 0));
    if (confirmedZero && !totals.some(n => n > 0) && !modelTotals.some(n => n > 0)) records.set(date, { date, total: 0, requests: 0, cost: null, tools, models });
  }
  return records;
}

export function calendarView(today: string, records: Map<string, DayRecord>, activity?: UsageSummary['activityYear']) {
  const year = today.slice(0, 4), first = year + '-01-01', last = year + '-12-31';
  const offset = (new Date(atMidnight(first)).getUTCDay() + 6) % 7;
  const dates = dateSpan(first, last);
  const cells = dates.map((date, i) => {
    const at = activity && activity.year === Number(year) ? activity.values[Math.round((atMidnight(date) - atMidnight(activity.from)) / DAY)] : records.get(date)?.total;
    const total = date > today || !valid(at) ? null : at;
    return { date, total, future: date > today, week: Math.floor((offset + i) / 7), weekday: (offset + i) % 7 };
  });
  const known = cells.filter(cell => cell.total !== null);
  const active = known.filter(cell => cell.total! > 0);
  const peak = known.length ? Math.max(...known.map(cell => cell.total!)) : null;
  return {
    year, cells, columns: Math.ceil((offset + dates.length) / 7),
    months: cells.filter(cell => cell.date.endsWith('-01')),
    peak, active: active.length, known: known.length,
    average: known.length ? known.reduce((n, cell) => n + cell.total!, 0) / known.length : null,
  };
}

export function trendSpan(range: TrendRange, to: string) {
  const end = atMidnight(to);
  return dateSpan(dateKey(end - ((range === '1y' ? 365 : periodDays[range]) - 1) * DAY), to);
}

type Segment = { key: string; value: number };
export function trendView(dates: string[], records: Map<string, DayRecord>, dimension: Dimension, history?: UsageSummary['history']) {
  const catalog = (dimension === 'tools' ? history?.toolSeries : history?.modelSeries) || [];
  const totals = new Map<string, number>();
  const days = dates.map(date => {
    const record = records.get(date);
    if (!record) return { date, record: null, segments: [] as Segment[] };
    const segments = Object.entries(record[dimension]).filter(([, value]) => valid(value)).map(([key, value]) => ({ key, value }));
    const classified = segments.reduce((n, item) => n + item.value, 0);
    if (classified > record.total) segments.length = 0;
    const rest = record.total - (classified > record.total ? 0 : classified);
    if (rest > 0) segments.push({ key: '__unclassified', value: rest });
    for (const s of segments) totals.set(s.key, (totals.get(s.key) || 0) + s.value);
    return { date, record, segments };
  });
  const name = (key: string) => key === '__unclassified' ? '未归类' : (dimension === 'tools' ? toolNames[key] : null) || catalog.find(item => item.key === key)?.label || key;
  const ranked = [...totals].filter(([key]) => key !== '__unclassified').sort((a, b) => b[1] - a[1] || a[0].localeCompare(b[0]));
  const series = ranked.map(([key, value], index) => {
    const position = catalog.findIndex(item => item.key === key);
    return { key, value, color: (position >= 0 ? position : index) % 6, label: name(key) };
  });
  if (totals.has('__unclassified')) series.push({ key: '__unclassified', value: totals.get('__unclassified')!, color: 6, label: '未归类' });
  const indices = new Map(series.map((item, i) => [item.key, i]));
  const rows = days.map(day => {
    const bars = series.map<number | null>(() => null);
    for (const segment of day.segments) bars[indices.get(segment.key)!] = segment.value;
    const top = day.segments.reduce<Segment | null>((best, current) => current.value > 0 && (!best || current.value > best.value) ? current : best, null);
    return { date: day.date, record: day.record, bars, lead: top ? name(top.key) : '—', leadColor: top ? series[indices.get(top.key)!].color : undefined };
  });
  const peak = Math.max(0, ...rows.map(row => row.record?.total || 0));
  return { rows, series, peak, ceiling: niceCeiling(peak), total: [...totals.values()].reduce((sum, value) => sum + value, 0) };
}

export function niceCeiling(peak: number) {
  const magnitude = 10 ** Math.floor(Math.log10(peak > 0 ? peak : 1));
  return ([1, 2, 4, 5, 8, 10].find(m => m * magnitude >= peak) || 10) * magnitude;
}

export function candleView(trend: ReturnType<typeof trendView>, size: number) {
  const buckets = [];
  for (let i = 0; i < trend.rows.length; i += size) {
    const days = trend.rows.slice(i, i + size);
    const series = trend.series.map((item, j) => {
      const values = days.flatMap(day => day.bars[j] === null ? [] : [day.bars[j]!]);
      return values.length ? { label: item.label, color: item.color, open: values[0], close: values[values.length - 1],
        high: Math.max(...values), low: Math.min(...values), observations: values.length } : null;
    });
    buckets.push({ from: days[0].date, to: days[days.length - 1].date, series });
  }
  return buckets;
}
