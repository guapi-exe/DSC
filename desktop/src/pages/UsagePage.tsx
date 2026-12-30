import { RollingValue } from '../RollingValue';
import AgentTasks from './AgentTasks';
import ToolBrand from '../ToolBrand';
import { useEffect, useMemo, useState } from 'react';
import { ArrowUpRight, ChevronDown, ChevronLeft, ChevronRight, Clock3, RefreshCw, Send } from 'lucide-react';
import { useDesk } from '../context';
import { command, desktopRuntime } from '../bridge';
import { useWindowVisible } from '../visibility';
import { errorText, formatDate, Modal, Toggle } from '../ui';
import PageActions from '../PageActions';
import {
  calendarView, candleView, historyRecords, niceCeiling, localDate, tokenFields, tokenLabels, tokenNumber, toolNames, trendSpan, trendView, usageView,
  type DayRecord, type Dimension, type TrendRange, type UsagePeriod,
} from '../usage-view';
import type { UsageSummary } from '../types';
import '../usage-page.css';

const tabNames = { overview: '概览', tasks: '任务', trends: '趋势', sources: '额度' } as const;
const rangeNames = { today: '今日', '7d': '7 天', '30d': '30 天', '90d': '90 天', '1y': '1 年', '365d': '1 年' } as const;
type Tab = keyof typeof tabNames;

function RangeButtons<T extends keyof typeof rangeNames>({ options, value, onChange, title }: {
  options: readonly T[]; value: T; onChange: (value: T) => void; title: string;
}) {
  return <div className="usage-periods" role="group" aria-label={title}>{options.map(id =>
    <button type="button" key={id} aria-pressed={id === value} onClick={() => onChange(id)}>{rangeNames[id]}</button>
  )}</div>;
}

type Rate = NonNullable<UsageSummary['rate']>;
function RatePanel({ summary }: { summary: UsageSummary }) {
  const { app } = useDesk();
  const visible = useWindowVisible();
  const [second,setSecond] = useState(() => Math.floor(Date.now()/1000));
  const [instant,setInstant] = useState<Rate|null>(null);
  useEffect(() => {
    if (!visible || app.demoMode) return;
    let active=true, timer=0;
    function tick() { setSecond(Math.floor(Date.now()/1000)); }
    async function poll() {
      try {
        const sample=await command<Rate|null>('visible_usage_rate');
        if (active && sample) {
          setInstant(previous => !previous || sample.updatedAtEpoch >= previous.updatedAtEpoch ? sample : previous);
          tick();
        }
      } catch { /* Keep aging the previous sample on transient read failures. */ }
      finally { if (active) timer=window.setTimeout(poll,15000); }
    }
    tick();
    const ticks=window.setInterval(tick,1000);
    if (desktopRuntime) void poll();
    return ()=>{ active=false; window.clearInterval(ticks); window.clearTimeout(timer); };
  },[visible,app.demoMode]);
  const saved=summary.rate;
  const rate=instant && instant.updatedAtEpoch>(saved?.updatedAtEpoch??0)?instant:saved;
  const fresh=rate?.windowSeconds===60 && second>=rate.updatedAtEpoch && second-rate.updatedAtEpoch<60;
  const live=fresh && rate.outputTokensPerMinute!=null && (rate.samples?.length || !rate.tokensPerMinute);
  let output=0,total=0,requests=0;
  if (live) for(const [time,all,out,count] of rate.samples??[]) {
    if(time>second-60 && time<=second) { output+=out; total+=all; requests+=count; }
  }
  return <section className="usage-panel usage-rate">
    <h2>实时输出<span>{!live?'待采集':requests?<><RollingValue text={requests.toLocaleString()}/> 条请求</>:'等待中'}</span></h2>
    <strong><RollingValue text={live?output.toLocaleString():'—'}/> <small>TPM</small></strong>
    <p>{live?<>近 60 秒含输入和缓存共 <RollingValue text={total.toLocaleString()}/> Token</>:'等待最近 60 秒的用量记录'}</p>
    <div className="usage-rate-meta"><span>最近采集</span><time>{formatDate(rate?.updatedAt??summary.collectedAt)}</time></div>
  </section>;
}

function Headline({ summary, period }: { summary: UsageSummary; period: UsagePeriod }) {
  const view = useMemo(() => usageView(summary, period), [summary, period]);
  return <div className="usage-hero-grid">
    <section className="usage-panel usage-total">
      <h2>总 Token<span>{rangeNames[period]}</span></h2>
      <div className="usage-total-number" data-testid="usage-total"><RollingValue text={tokenNumber(view.total)}/></div>
      <div className="usage-total-caption"><span>{view.cost === null ? '费用未记录' : <>记录费用 $<RollingValue text={view.cost}/></>}</span><span><RollingValue text={view.ready ? view.requests.toLocaleString() : '—'}/> 条请求记录</span></div>
      <div className="usage-composition" aria-label="输入、输出及缓存构成">{view.split && tokenFields.map((field, i) =>
        <i key={field} className={'usage-ink-' + i} style={{ width: (view.split![field] / Math.max(1, view.total || 0) * 100) + '%' }}/>)}</div>
      <div className="usage-components">{tokenFields.map((field, i) => <div key={field} className={'usage-ink-' + i}>
        <span><i/>{tokenLabels[i]}</span><strong data-testid={'usage-' + field}><RollingValue text={tokenNumber(view.split?.[field])}/></strong>
      </div>)}</div>
      {!view.split && view.ready && <small className="usage-footnote">此范围的构成明细尚未同步。</small>}
    </section>
    <RatePanel summary={summary}/>
  </div>;
}

function DailyStack({period, today, records}: {period: UsagePeriod; today: string; records: Map<string, DayRecord>}) {
  const span = trendSpan(period === 'today' ? '7d' : period === '365d' ? '1y' : period, today);
  const peak = Math.max(0, ...span.map(day => records.get(day)?.total ?? 0));
  const [selection, setSelection] = useState<{period: UsagePeriod; date: string}>();
  const match = selection?.period===period ? span.indexOf(selection.date) : -1;
  const selected = match<0 ? span.length-1 : match;
  const select = (index:number) => setSelection(index===span.length-1 ? undefined : {period, date:span[index]});
  const current = span[selected], rec = records.get(current);
  const title = (day: string, row?: DayRecord) => day + ' · ' + (row ? tokenNumber(row.total) + ' Token' : '无记录');
  return <section className="usage-panel daily-stack">
    <header><h2>{period === 'today' ? '近 7 天' : '每日用量'}</h2><output>{current} · {rec?<><RollingValue key={current} text={tokenNumber(rec.total)}/> Token</>:'无记录'}</output></header>
    {peak > 0 ? <><div className="daily-bars" tabIndex={0} role="slider" aria-label="每日 Token 用量" aria-valuenow={selected} aria-valuemin={0} aria-valuemax={span.length-1} aria-valuetext={title(current, rec)}
      onKeyDown={e=>{if(e.key === 'ArrowLeft' || e.key === 'ArrowRight'){e.preventDefault(); select(Math.max(0, Math.min(selected+(e.key==='ArrowLeft'?-1:1),span.length-1)));}}}>
      {span.map((day,index)=>{
        const row=records.get(day);
        const detail=row?.split ? tokenFields.map((f,i)=>tokenLabels[i]+' '+tokenNumber(row.split![f])).join(' · ') : '';
        return <div key={day} title={[title(day,row),detail].filter(Boolean).join('\n')} data-active={selected===index} onPointerEnter={()=>select(index)} onClick={()=>select(index)}>
          {row?.split ? tokenFields.map((f,i)=><i key={f} className={'usage-ink-'+i} style={{height: row.split![f]/peak*100+'%'}}/>) : row && <i style={{height:row.total/peak*100+'%'}}/>}
        </div>;
      })}
    </div><footer><span>{span[0].slice(5)}</span><span>峰值 <RollingValue text={tokenNumber(peak)}/></span><span>{today.slice(5)}</span></footer></> : <p>{span.some(d=>records.has(d))?'这段时间没有 Token 用量':'尚未同步每日记录'}</p>}
  </section>;
}

function Calendar({ today, records, activity }: { today: string; records: Map<string, DayRecord>; activity: UsageSummary['activityYear'] }) {
  const year = useMemo(() => calendarView(today, records, activity), [today, records, activity]);
  const [inspect, setInspect] = useState<string | null>(null);
  const day = year.cells.find(cell => cell.date === inspect);
  const label = (cell: typeof year.cells[number]) => cell.date + ' · ' + (cell.future ? '未来日期' : cell.total === null ? '无覆盖数据' : cell.total.toLocaleString() + ' Token');
  return <section className="usage-panel usage-activity">
    <h2>Token 活动<span>{year.year} 年</span></h2>
    <div className="usage-calendar-scroll">
      <div className="usage-calendar" style={{ '--weeks': year.columns } as React.CSSProperties}>
        <div className="usage-weekdays" aria-hidden="true"><span>一</span><span>四</span><span>日</span></div>
        <div className="usage-heatmap" tabIndex={0} role="group" aria-label={year.year + ' 年活动热图，使用方向键查看日期'} onPointerLeave={() => setInspect(null)}
          onBlur={() => setInspect(null)} onKeyDown={event => {
            const step: Record<string, number> = { ArrowLeft: -7, ArrowRight: 7, ArrowUp: -1, ArrowDown: 1 };
            if (!Object.hasOwn(step, event.key)) return;
            event.preventDefault();
            const index = year.cells.findIndex(cell => cell.date === (inspect || today));
            setInspect(year.cells[Math.max(0, Math.min(year.cells.length - 1, index + step[event.key]))].date);
          }}>
          {year.cells.map(cell => {
            const level = cell.future ? 'future' : cell.total === null ? 'missing' : cell.total === 0 ? '0' : Math.min(4, Math.max(1, Math.ceil(4 * Math.sqrt(cell.total / (year.peak || 1)))));
            return <span key={cell.date} data-date={cell.date} data-level={level} data-inspected={cell.date === inspect || undefined}
              style={{ gridColumn: cell.week + 1, gridRow: cell.weekday + 1 }} title={label(cell)} onPointerEnter={() => setInspect(cell.date)}/>;
          })}
        </div>
        <div className="usage-months" aria-hidden="true">{year.months.map((month, i) => <span key={month.date} style={{ gridColumn: (month.week + 1) + ' / span 3' }}>{i + 1}月</span>)}</div>
      </div>
    </div>
    <div className="usage-calendar-key"><span aria-live="polite">{day ? label(day) : '每格一天'}</span>
      <div className="usage-legend-scale"><span>少</span>{[0, 1, 2, 3, 4].map(v => <i key={v} data-level={v}/>)}<span>多</span></div>
      <span className="usage-calendar-symbol"><i data-level="missing"/>无覆盖</span><span className="usage-calendar-symbol"><i data-level="future"/>未来</span>
    </div>
    <div className="usage-year-stats">
      <div><span>峰值单日</span><strong><RollingValue text={tokenNumber(year.peak)}/></strong></div>
      <div><span>活跃天数</span><strong><RollingValue text={year.known ? year.active : '—'}/> <small>天</small></strong></div>
      <div title="按已有覆盖数据的日期计算"><span>已覆盖日均</span><strong><RollingValue text={tokenNumber(year.average)}/></strong></div>
    </div>
  </section>;
}

function Ranking({ title, rows, total }: { title: string; rows: { name: string; total: number; requests: number }[]; total: number | null }) {
  return <section className="usage-panel usage-ranking"><h2>{title}<span><RollingValue text={rows.length}/> 项</span></h2>
    {rows.length ? <div className="usage-ranking-list">{rows.map((row, i) => <div className="usage-rank" key={row.name + i}>
      <div><span title={row.name}>{row.name}</span><strong><RollingValue text={tokenNumber(row.total)}/></strong></div>
      <div className="usage-rank-track"><span style={{ width: Math.min(100, row.total / Math.max(1, total || 0) * 100) + '%' }}/></div>
      <small><RollingValue text={row.requests.toLocaleString()}/> 条请求记录</small>
    </div>)}</div> : <p className="usage-empty">此范围暂无来源明细</p>}
  </section>;
}

function Trend({ range, today, records, history }: { range: TrendRange; today: string; records: Map<string, DayRecord>; history: UsageSummary['history'] }) {
  const [chart, setChart] = useState<'bars' | 'candles'>('bars');
  const [metric, setMetric] = useState<'tokens' | 'cost'>('tokens');
  const [dimension, setDimension] = useState<Dimension>('tools');
  const [pagination, setPagination] = useState({ range, page: 0 });
  const [position, setPosition] = useState<number | null>(null);
  const dates = useMemo(() => trendSpan(range, today), [range, today]);
  const dollars = useMemo(() => {
    const result = new Map<string, DayRecord>();
    for (const date of dates) {
      const r = records.get(date);
      if (!r || r.cost == null || !r.cost.trim() || !Number.isFinite(Number(r.cost)) || Number(r.cost) < 0) continue;
      const value = Number(r.cost);
      result.set(date, { ...r, total: value, tools: { '记录费用': value }, models: {} });
    }
    return result;
  }, [dates, records]);
  const costMode = metric === 'cost' && dollars.size > 0;
  const chartNumber = (n: number) => costMode ? '$' + n.toLocaleString('zh-CN', {maximumFractionDigits: 4}) : tokenNumber(n);
  const tokenTrend = useMemo(() => trendView(dates, records, dimension, history), [dates, records, dimension, history]);
  const trend = useMemo(() => costMode ? trendView(dates, dollars, 'tools') : tokenTrend, [dates, dollars, costMode, tokenTrend]);
  const { rows, series } = trend;
  const bucketSize = { '7d': 2, '30d': 3, '90d': 7, '1y': 14 }[range];
  const candles = useMemo(() => candleView(trend, bucketSize), [trend, bucketSize]);
  const ceiling = chart === 'bars' ? trend.ceiling : niceCeiling(Math.max(0, ...candles.flatMap(b => b.series.map(s => s?.high ?? 0))));
  const y = (value: number) => 200 - value / ceiling * 200;
  const labels = [...new Set([0, .25, .5, .75, 1].map(f => Math.round(f * (rows.length - 1))))];
  const highestPage = Math.ceil(rows.length / 10) - 1;
  const page = pagination.range === range ? Math.min(highestPage, pagination.page) : 0;
  const visible = tokenTrend.rows.slice(Math.max(0, rows.length - page * 10 - 10), rows.length - page * 10).reverse();
  const index = position == null ? null : Math.min(rows.length - 1, Math.floor(position * rows.length));
  const inspected = index == null ? null : rows[index];
  const groupIndex = index == null ? null : Math.floor(index / bucketSize);
  const bucket = groupIndex == null ? null : candles[groupIndex];
  const groupStart = (groupIndex || 0) * bucketSize;
  const withinGroup = ((position || 0) * rows.length - groupStart) / Math.min(bucketSize, rows.length - groupStart);
  const slot = Math.max(0, Math.min(series.length - 1, Math.floor((withinGroup - .09) / .82 * series.length)));
  const candle = bucket?.series[slot];
  let caption = dates[0] + ' 至 ' + today;
  if (chart === 'candles' && bucket) {
    caption = bucket.from + ' 至 ' + bucket.to;
    if (candle) caption += ' · ' + candle.label + ' · 开 ' + chartNumber(candle.open) + ' / 高 ' + chartNumber(candle.high) + ' / 低 ' + chartNumber(candle.low) + ' / 收 ' + chartNumber(candle.close);
  } else if (chart === 'bars' && inspected) {
    caption = inspected.date + ' · ' + (inspected.record ? chartNumber(inspected.record.total) + (costMode ? '' : ' Token') : '无覆盖数据');
  }
  const point = (event: React.PointerEvent<HTMLDivElement>) => {
    const rect = event.currentTarget.getBoundingClientRect();
    setPosition(Math.max(0, Math.min(1, (event.clientX - rect.left) / rect.width)));
  };
  const unit = 1000 / rows.length, bar = unit * (rows.length > 90 ? .88 : .74);
  return <>
    <section className="usage-panel usage-trend">
      <div className="usage-section-head"><h2>{costMode ? '费用趋势' : 'Token 趋势'}</h2>
        <div className="usage-chart-controls"><div className="usage-periods" role="group" aria-label="趋势指标">
          <button type="button" aria-pressed={!costMode} onClick={() => setMetric('tokens')}>Token</button>
          <button type="button" aria-pressed={costMode} disabled={!dollars.size} title={dollars.size ? '按有费用记录的日期汇总' : '所选范围没有记录费用'} onClick={() => setMetric('cost')}>费用</button>
        </div><div className="usage-periods" role="group" aria-label="图形">
          <button type="button" aria-pressed={chart === 'bars'} onClick={() => setChart('bars')}>堆叠柱</button>
          <button type="button" aria-pressed={chart === 'candles'} onClick={() => setChart('candles')}>K 线</button>
        </div><div className="usage-periods" role="group" aria-label="趋势分组">{(['tools', 'models'] as const).map(id =>
          <button type="button" key={id} aria-pressed={!costMode && dimension === id} disabled={costMode} title={costMode ? '费用仅有每日汇总' : undefined} onClick={() => setDimension(id)}>{id === 'tools' ? '按工具' : '按模型'}</button>
        )}</div></div>
      </div>
      <div className="usage-plot">
        <div className="usage-y-axis" aria-hidden="true">{[1, .75, .5, .25, 0].map(value => <span key={value}><RollingValue text={chartNumber(value * ceiling)}/></span>)}</div>
        <div className="usage-plot-area" onPointerLeave={() => setPosition(null)} onPointerDown={point} onPointerMove={point}>
          <svg viewBox="0 0 1000 200" preserveAspectRatio="none" role="img" aria-label={rangeNames[range] + (costMode ? '每日费用，按' : '每日 Token，按') + (dimension === 'tools' ? '工具' : '模型') + (chart === 'bars' ? '堆叠' : '按日用量聚合 K 线')}>
            {[0, 50, 100, 150, 200].map(y => <line key={y} x1="0" x2="1000" y1={y} y2={y} className="usage-grid-line"/>)}
            <g key={dimension + range + chart + costMode} className="usage-chart-series">{chart === 'bars' ? rows.map((row, i) => {
              let stacked = 0;
              return <g key={row.date}>{row.bars.map((n, j) => {
                if (!n) return null;
                stacked += n;
                return <rect key={series[j].key} className={'usage-series-' + series[j].color} x={i * unit + (unit - bar) / 2}
                  y={200 - stacked / ceiling * 200} width={bar} height={n / ceiling * 200}><title>{row.date} · {series[j].label} · {n.toLocaleString('zh-CN', {maximumFractionDigits: 6})} {costMode ? 'USD' : 'Token'}</title></rect>;
              })}</g>;
            }) : candles.map((bucket, i) => {
              const start = i * bucketSize, width = Math.min(bucketSize, rows.length - start) * unit;
              const slot = width * .82 / Math.max(1, series.length);
              return <g key={bucket.from}>{bucket.series.map((s, j) => {
                if (!s) return null;
                const x = start * unit + width * .09 + (j + .5) * slot;
                const upper = y(Math.max(s.open, s.close)), lower = y(Math.min(s.open, s.close));
                return <g key={j} className={'usage-candle usage-series-' + s.color}>
                  <title>{bucket.from} 至 {bucket.to} · {s.label} · 按日用量聚合（{s.observations} 个记录日） · 开 {s.open.toLocaleString()} · 高 {s.high.toLocaleString()} · 低 {s.low.toLocaleString()} · 收 {s.close.toLocaleString()} {costMode ? 'USD' : 'Token'}</title>
                  <line x1={x} x2={x} y1={y(s.high)} y2={y(s.low)}/>
                  {upper === lower ? <line x1={x - slot * .33} x2={x + slot * .33} y1={upper} y2={lower}/> :
                    <rect x={x - slot * .33} y={upper} width={slot * .66} height={lower - upper} data-rise={s.close > s.open}/>}
                </g>;
              })}</g>;
            })}</g>
          </svg>
          {!rows.some(r => r.record) && <div className="usage-plot-empty">此范围暂无每日记录</div>}
        </div>
        <div className="usage-x-axis">{labels.map(i => <span key={i} style={{ left: (i + .5) / rows.length * 100 + '%' }}>{rows[i].date.slice(5).replace('-', '/')}</span>)}</div>
      </div>
      <div className="usage-chart-caption"><span title={caption}>{caption}</span><span>{chart === 'bars' ? (costMode ? '记录费用 · USD' : '每日 Token') : '每 ' + bucketSize + ' 天一组 · 按日用量聚合'}</span></div>
      <div className="usage-series-key" aria-label="图例">{series.map(item => <span key={item.key} title={item.label}><i className={'usage-series-' + item.color}/><b>{item.label}</b><RollingValue text={chartNumber(item.value)}/><small><RollingValue text={trend.total ? (item.value / trend.total * 100).toFixed(1) + '%' : '—'}/></small></span>)}</div>
      <small className="usage-chart-note">{costMode ? '仅汇总日志明确记录的美元费用，来源分摊未知。' : !dollars.size ? '所选范围没有记录费用。' : '费用仅统计带金额的记录。'}</small>
    </section>
    <section className="usage-panel usage-daily">
      <h2>每日明细<span><RollingValue text={rows.length}/> 天</span></h2>
      <div className="usage-table-scroll"><table><thead><tr><th>日期</th><th>主要{dimension === 'tools' ? '工具' : '模型'}</th><th>Token</th><th>请求数</th><th>记录费用</th><th>较前日</th></tr></thead>
        <tbody>{visible.map(row => {
          const previous = tokenTrend.rows[tokenTrend.rows.indexOf(row) - 1]?.record?.total;
          const delta = row.record && previous != null && previous > 0 ? (row.record.total - previous) / previous * 100 : null;
          return <tr key={row.date}><td>{row.date}</td><td><span className="usage-table-lead">{row.leadColor != null && <i className={'usage-series-' + row.leadColor}/>}<span title={row.lead}>{row.record ? row.lead : '无覆盖数据'}</span></span></td>
            <td title={row.record?.total.toLocaleString()}><RollingValue text={tokenNumber(row.record?.total)}/></td><td><RollingValue text={row.record?.requests?.toLocaleString() ?? '—'}/></td>
            <td><RollingValue text={row.record?.cost != null ? '$' + row.record.cost : '—'}/></td><td><RollingValue text={delta === null ? '—' : (delta > 0 ? '+' : '') + delta.toFixed(1) + '%'}/></td></tr>;
        })}</tbody></table></div>
      {highestPage > 0 && <div className="usage-pagination"><button className="icon-button" aria-label="上一页每日明细" disabled={!page} onClick={() => setPagination({ range, page: page - 1 })}><ChevronLeft size={16}/></button>
        <span>{page + 1} / {highestPage + 1}</span><button className="icon-button" aria-label="下一页每日明细" disabled={page >= highestPage} onClick={() => setPagination({ range, page: page + 1 })}><ChevronRight size={16}/></button></div>}
    </section>
  </>;
}

type Quota = NonNullable<UsageSummary['quotas']>[number];
const quotaStatuses: Record<Quota['status'], string> = {
  ok: '已更新', stale: '上次记录', notInstalled: '未安装', needsAuth: '待授权',
  disabled: '已停用', unsupported: '暂不支持', noData: '无额度记录', error: '读取失败',
};

const sourceLabels: Record<string, string> = { localLog: '本机日志', officialApi: '官方接口', none: '无额度接口' };

function QuotaWindow({ window: w }: { window: Quota['windows'][number] }) {
  const percent = w.remainingPercent;
  const label = ({ weekly: '每周额度', daily: '每日额度', '5h': '5 小时额度', primary: '主要额度', secondary: '次要额度' } as Record<string,string>)[w.label] || w.label || w.id;
  const amount = (n: number) => n.toLocaleString('zh-CN', { maximumFractionDigits: 2 });
  const value = w.status === 'unlimited' ? '不限额' : w.unit === 'percent' && percent != null ? amount(percent) + '%' :
    w.remaining != null ? amount(w.remaining) + (w.limit != null ? ' / ' + amount(w.limit) : '') + (w.currency ? ' ' + w.currency : w.unit === 'count' ? ' 单位' : '') :
    percent != null ? amount(percent) + '%' : '—';
  return <div className="usage-quota-window">
    <div><span>{label}</span><strong>{w.status !== 'unlimited' && value !== '—' ? '剩余 ' : ''}<RollingValue text={value}/></strong></div>
    {w.status !== 'unlimited' && percent != null && Number.isFinite(percent) && <div className="usage-meter" role="meter" aria-label={label + ' 剩余额度'} aria-valuemin={0} aria-valuemax={100} aria-valuenow={Math.max(0, Math.min(100, percent))}>
      <i style={{width: Math.max(0, Math.min(100, percent)) + '%'}}/></div>}
    {w.resetAt && <small>重置于 {formatDate(w.resetAt)}</small>}
  </div>;
}

function quotaStatus(q: Quota): Quota['status'] {
  if (q.status !== 'ok') return q.status;
  const now = Date.now();
  return (q.updatedAt && now - Date.parse(q.updatedAt) > 15 * 60_000) || q.windows.some(w => w.status === 'stale' || (w.resetAt && Date.parse(w.resetAt) <= now)) ? 'stale' : 'ok';
}

function Quotas({ quotas, compact, showAll, configure, refresh, busy }: { quotas: Quota[]; compact?: boolean; showAll?: () => void; configure: () => void; refresh?: () => void; busy?: boolean }) {
  const sorted = [...quotas].sort((a, b) => Number(b.windows.length > 0) - Number(a.windows.length > 0));
  const available = sorted.filter(q => q.windows.length > 0);
  const visible = compact ? (available.length ? available.slice(0, 2) : sorted.slice(0, 3)) : sorted;
  return <section className={'usage-panel usage-quota' + (compact ? ' compact' : '')}>
    <div className="usage-section-head"><h2>{compact ? '账户额度' : '工具状态'}</h2>
      <div className="usage-quota-actions">{!compact && <button className="text-button" onClick={refresh} disabled={busy}><RefreshCw size={13}/>刷新额度</button>}
      <button className="text-button" onClick={compact ? showAll : configure}>{compact ? '全部工具' : '额度设置'}<ArrowUpRight size={13}/></button></div></div>
    {visible.length ? <div className="usage-quota-list">{visible.map(q =>
      <article className="usage-quota-item" key={q.tool}>
        <div className="usage-quota-title"><ToolBrand tool={q.tool} size={18}/><strong>{toolNames[q.tool] || q.tool}</strong>{q.plan && <small title={q.plan}>{q.plan.replaceAll('_', ' ')}</small>}
          <span className="usage-source-status" data-status={quotaStatus(q)}>{quotaStatuses[quotaStatus(q)]}</span></div>
        {!!q.windows.length && <div className="usage-quota-windows">{(compact ? q.windows.slice(0, 2) : q.windows).map(w => <QuotaWindow key={w.id} window={w}/>)}</div>}
        {!compact && <p>{[(sourceLabels[q.source] ?? q.source), q.updatedAt && '更新于 ' + formatDate(q.updatedAt)].filter(Boolean).join(' · ')}</p>}
      </article>
    )}</div> : <div className="usage-quota-empty"><strong>尚无额度记录</strong><p>有记录后会显示各工具的剩余额度与重置时间。</p></div>}
  </section>;
}

const providers = {
  claude: { field: 'claudeEnabled', hint: 'Claude Code OAuth access token' },
  copilot: { field: 'copilotEnabled', hint: '已获 Copilot 授权的 GitHub OAuth token' },
  deepseek: { field: 'deepseekEnabled', hint: 'DeepSeek API key' },
  openrouter: { field: 'openrouterEnabled', hint: 'OpenRouter API key，仅查询该密钥的额度' },
  kimi: { field: 'kimiEnabled', hint: 'Kimi Code API key' },
} as const;
type Provider = keyof typeof providers;
type QuotaConfig = Record<(typeof providers)[Provider]['field'], boolean>;
type QuotaWorkspace = { config: QuotaConfig; quotas: Quota[] };

function QuotaSettings({ onClose, onChange }: { onClose: () => void; onChange: (quotas: Quota[]) => void }) {
  const [workspace, setWorkspace] = useState<QuotaWorkspace | null>(null);
  const [provider, setProvider] = useState<Provider>('claude');
  const [token, setToken] = useState('');
  const [clear, setClear] = useState(false);
  const [pending, setPending] = useState(false);
  const [feedback, setFeedback] = useState('');
  useEffect(() => {
    let current = true;
    command<QuotaWorkspace>('get_quota_workspace').then(w => { if (current) setWorkspace(w); })
      .catch(e => { if (current) setFeedback(errorText(e)); });
    return () => { current = false; };
  }, []);
  const spec = providers[provider];
  const save = async (kind: 'switch'|'token'|'clear', checked?: boolean) => {
    if (!workspace || pending) return;
    setPending(true); setFeedback('');
    try {
      const next = kind === 'switch' ? await command<QuotaWorkspace>('save_quota_config', { config: { ...workspace.config, [spec.field]: checked } }) :
        await command<QuotaWorkspace>('set_quota_credential', { provider, token: kind === 'clear' ? '' : token.trim() });
      if (kind !== 'switch') setToken('');
      setClear(false);
      setFeedback(kind === 'switch' ? '设置已保存。' : kind === 'clear' ? '凭据已清除。' : '凭据已保存。');
      setWorkspace(next); onChange(next.quotas);
    } catch (e) { setFeedback(errorText(e)); } finally { setPending(false); }
  };
  return <Modal title="额度设置" subtitle="Codex 读取本机日志。启用的在线工具会在刷新额度时查询官方接口。" onClose={onClose}>
    <div className="usage-config">
      <label>在线工具<span className="usage-provider-select"><select value={provider} disabled={pending} onChange={e => { setProvider(e.target.value as Provider); setToken(''); setClear(false); setFeedback(''); }}>
        {(Object.keys(providers) as Provider[]).map(p => <option key={p} value={p}>{toolNames[p]}</option>)}</select><ChevronDown size={15} aria-hidden="true"/></span></label>
      <div className="usage-config-enable"><span>启用 {toolNames[provider]} 额度查询</span><Toggle checked={!!workspace?.config[spec.field]} disabled={!workspace || pending}
        onChange={v => void save('switch', v)} label={'启用 ' + toolNames[provider] + ' 额度查询'}/></div>
      <form onSubmit={e => { e.preventDefault(); if (token.trim()) void save('token'); }}>
        <label>访问凭据<input type="password" autoComplete="new-password" value={token} spellCheck={false} disabled={!workspace || pending}
          onChange={e => { setToken(e.target.value); setClear(false); }} aria-describedby="usage-credential-hint"/></label>
        <small id="usage-credential-hint">{spec.hint}。凭据仅写入系统凭据库。</small>
        <div className="usage-config-buttons"><button type="submit" className="button" disabled={!workspace || pending || !token.trim()}>保存凭据</button>
          <button type="button" className="text-button" disabled={!workspace || pending} onClick={() => setClear(true)}>清除已存凭据</button></div>
      </form>
      {clear && <div className="usage-config-confirm"><span>清除 {toolNames[provider]} 的已存凭据？</span><button type="button" className="button" disabled={pending} onClick={() => void save('clear')}>确认清除</button>
        <button type="button" className="text-button" disabled={pending} onClick={() => setClear(false)}>取消</button></div>}
      <div className="usage-config-feedback" role="status">{feedback || (!workspace ? '正在读取设置…' : '')}</div>
    </div>
  </Modal>;
}

export default function UsagePage() {
  const { app, update, notify, navigate } = useDesk();
  const u = app.data.usage;
  const [period, setPeriod] = useState<UsagePeriod>('30d');
  const [range, setRange] = useState<TrendRange>('30d');
  const [tab, setTab] = useState<Tab>('overview');
  const [busy, setBusy] = useState(false);
  const today = localDate(u.timeZone);
  const records = useMemo(() => historyRecords(u), [u]);
  const view = useMemo(() => usageView(u, period), [u, period]);
  const tools = view.tools.map(r => ({ name: toolNames[r.tool] || r.tool, total: r.totalTokens, requests: r.requests }));
  const models = view.models.map(r => ({ name: r.model, total: r.totalTokens, requests: r.requests }));
  const refresh = async () => {
    setBusy(true);
    try { await command('refresh_native_usage'); await update('get_app_state', {}); notify('本机用量已更新。', 'success'); }
    catch (e) { notify(errorText(e), 'error'); } finally { setBusy(false); }
  };
  const sync = async () => {
    setBusy(true);
    try { const r = await command<{ok: boolean; message: string}>('sync_device'); notify(r.message, r.ok ? 'success' : 'error'); }
    catch (e) { notify(errorText(e), 'error'); } finally { setBusy(false); }
  };
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [quotaBusy, setQuotaBusy] = useState(false);
  const [edited, setEdited] = useState<{base: typeof u.quotas; quotas: Quota[]} | null>(null);
  const quotas = edited && edited.base === u.quotas ? edited.quotas : u.quotas || [];
  const refreshQuotas = async () => {
    setQuotaBusy(true);
    try {
      const w = await command<QuotaWorkspace>('refresh_quotas');
      setEdited({base:u.quotas, quotas:w.quotas});
      await update('get_app_state', {}); notify('额度状态已更新。', 'success');
    } catch (e) { notify(errorText(e), 'error'); } finally { setQuotaBusy(false); }
  };
  const hitDenominator = view.split ? view.split.inputTokens + view.split.cacheReadTokens + view.split.cacheWriteTokens : 0;
  return <div className="usage-page">
    {tab !== 'tasks' && <PageActions><button className="button" disabled={busy} onClick={() => void refresh()}><RefreshCw size={15} className={busy ? 'spin' : ''}/>刷新用量</button>
      <button className="button" disabled={busy || !app.device.connected} onClick={() => void sync()}><Send size={15}/>同步到屏幕</button></PageActions>}
    <div className="usage-toolbar"><div className="usage-view-tabs" role="tablist" aria-label="用量页面">
      {(Object.keys(tabNames) as Tab[]).map(id => <button key={id} id={'usage-tab-' + id} role="tab" aria-selected={id === tab} aria-controls="usage-tabpanel" onClick={() => setTab(id)}>{tabNames[id]}</button>)}
    </div>{tab === 'tasks' ? null : tab === 'trends' ? <RangeButtons options={['7d', '30d', '90d', '1y']} value={range} onChange={setRange} title="趋势范围"/> :
      <RangeButtons options={['today', '7d', '30d', '90d', '365d']} value={period} onChange={setPeriod} title="统计范围"/>}</div>
    {tab === 'tasks' ? <div className="usage-content" role="tabpanel" id="usage-tabpanel" aria-labelledby="usage-tab-tasks"><AgentTasks demo={app.demoMode}/></div> : <>
    <div className="usage-scope"><span>{app.demoMode ? '示例数据' : u.freshness === 'cached' ? '上次同步记录' : '本机日志统计'}{tab !== 'trends' && ' · ' + view.from + ' 至 ' + view.to}</span><span><Clock3 size={13}/>{formatDate(u.collectedAt)}</span></div>
    {u.coverage === 'partial' && <div className="usage-coverage-note" role="status"><strong>统计未完整</strong><span>{(u.collectionWarnings || []).join('；') || '历史记录尚未完整读取，正在后台补齐。'}</span></div>}
    <div className="usage-content" role="tabpanel" id="usage-tabpanel" aria-labelledby={'usage-tab-' + tab} key={tab}>
      {tab === 'overview' && <>
        <div className="usage-period-content"><Headline summary={u} period={period}/><DailyStack period={period} today={today} records={records}/></div>
        <div className="usage-middle-grid"><Calendar records={records} today={today} activity={u.activityYear}/><Quotas quotas={quotas} compact configure={() => setSettingsOpen(true)} showAll={() => setTab('sources')}/></div>
        <div className="usage-stat-strip">
          {[[view.ready ? view.active : '—', '活跃天数'],
            [view.ready ? tokenNumber(view.peak) : '—', '峰值单日'],
            [view.split && hitDenominator ? (view.split.cacheReadTokens / hitDenominator * 100).toFixed(1) + '%' : '—', '输入缓存命中率']].map(([value, label]) => <div key={label}><strong><RollingValue text={value}/></strong><span>{label}</span></div>)}
        </div>
      </>}
      {tab === 'sources' && <Quotas quotas={quotas} configure={() => setSettingsOpen(true)} refresh={() => void refreshQuotas()} busy={quotaBusy}/>}
      {tab === 'trends' && <Trend range={range} today={today} records={records} history={u.history}/>}
      {tab !== 'trends' && <div className="usage-ranking-grid">
        <Ranking title="按工具" rows={tab === 'overview' ? tools.slice(0, 5) : tools} total={view.total}/><Ranking title="按模型" rows={tab === 'overview' ? models.slice(0, 5) : models} total={view.total}/>
      </div>}
    </div>
    {settingsOpen && <QuotaSettings onClose={() => setSettingsOpen(false)} onChange={items => setEdited({base:u.quotas, quotas:items})}/>}
    <div className="usage-bottom"><span>总量 = 未缓存输入 + 输出 + 缓存读取 + 缓存写入</span><button className="text-button" onClick={() => navigate('dashboard')}>打开自定义分析看板<ArrowUpRight size={14}/></button></div>
    </>}
  </div>;
}
