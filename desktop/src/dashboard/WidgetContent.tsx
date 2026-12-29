import { RollingValue } from '../RollingValue';
import { zoneFormat, zoneLabel } from '../zones';
import { useEffect, useState } from 'react';
import type { BoardAudioStatus, DashboardMetric, DashboardWidget, UsageAnalysis, UsageTotals } from '../../../protocol/workspace';
import type { AppState } from '../types';
import { useWindowVisible } from '../visibility';
import { metricLabels, metricsBySource, providerLabel, toolLabel } from './model';
import { SeriesChart } from './SeriesChart';

export function AudioMeter({ audio }: { audio:BoardAudioStatus|null }) {
  if (!audio?.available || !audio.capturing || !audio.levels.available) return <p className="widget-empty">{audio?.error || '没有来自设备的实时电平。'}</p>;
  return <div>{(['rms','peak'] as const).map(key=>{
    const value = Math.max(0,Math.min(1,audio.levels[key]));
    return <div className="audio-level-row" key={key}><span>{key==='rms'?'平均':'峰值'}</span><meter aria-label={key==='rms'?'平均电平':'峰值电平'} value={value} min={0} max={1} /><b><RollingValue text={Math.round(value*100)}/>%</b></div>;
  })}</div>;
}
function Clock({ seconds, zone }: { seconds:boolean; zone:string }) {
  const visible=useWindowVisible(), [now,setNow]=useState(()=>new Date());
  useEffect(()=>{if(!visible)return;setNow(new Date());const timer=setInterval(()=>setNow(new Date()),seconds?1000:15000);return()=>clearInterval(timer);},[visible,seconds]);
  return <><time className="widget-number"><RollingValue clock text={zoneFormat(zone,now,{hour:'2-digit',minute:'2-digit',...(seconds&&{second:'2-digit'}),hour12:false})}/></time><p className="widget-note">{zoneFormat(zone,now,{})} · {zoneLabel(zone,+now)}</p></>;
}
function numeric(values:UsageTotals|undefined,metric:DashboardMetric) {
  if(!values || !metricsBySource.usage.includes(metric))return null;
  const value=values[metric as keyof UsageTotals];
  if (typeof value==='number')return value;
  if (typeof value==='string' && value.trim() && Number.isFinite(Number(value)))return Number(value);
  return null;
}
function format(value:number|null, metric:DashboardMetric, display:DashboardWidget['options']['format']) {
  if(value===null)return '—';
  if(display==='usd'||(display!=='number'&&metric==='costUsd'))return new Intl.NumberFormat('en-US',{style:'currency',currency:'USD',maximumFractionDigits:5}).format(value);
  if(display==='percent'||(display==='auto'||!display)&&['rms','peak','cpuPercent'].includes(metric))return `${Number((value*(metric==='rms'||metric==='peak'?100:1)).toFixed(1))}%`;
  return value.toLocaleString('zh-CN',{maximumFractionDigits:2});
}
interface Props {widget:DashboardWidget; usage:UsageAnalysis|string|undefined; audio:BoardAudioStatus|null; app:AppState}
export function WidgetContent({widget,usage,audio,app}:Props) {
  const {kind,binding,options}=widget;
  const metric=binding.metric||'requests';
  if(kind==='text')return <p className="widget-text">{options.text||'尚未填写文字'}</p>;
  if(kind==='clock')return <Clock seconds={Boolean(options.showSeconds)} zone={app.settings.timeZone}/>;
  if(kind==='audio')return <AudioMeter audio={audio}/>;
  const query=typeof usage==='object'?usage:undefined;
  if(binding.source==='usage'&&!query)return <p className="widget-empty">{typeof usage==='string'?usage:'正在读取…'}</p>;
  const available=query && !['unconfigured','error'].includes(query.freshness);
  const note=query?.freshness==='cached'?'缓存数据':query?.freshness==='error'?'数据读取失败':query?.freshness==='unconfigured'?'':metric==='costUsd'&&query?.totals.costUsd===null?'费用未记录':metric==='costUsd'&&query?.totals.estimatedCost?'估算费用':metricLabels[metric];
  if(kind==='metric'){
    let value:number|null=null;
    if(binding.source==='usage') value=available?numeric(query.totals,metric):null;
    if(binding.source==='device' && app.device.connected && metricsBySource.device.includes(metric)) {
      const raw=app.data.system[metric as keyof typeof app.data.system];
      value=typeof raw==='number'?raw:null;
    }
    if(binding.source==='audio' && audio?.available && audio.capturing && audio.levels.available && (metric==='rms'||metric==='peak'))value=audio.levels[metric];
    return <><strong className="widget-number"><RollingValue text={format(value,metric,options.format)}/></strong>{(note||binding.source==='device')&&<p className="widget-note">{binding.source==='device'&&!app.device.connected?'设备未连接':note}</p>}</>;
  }
  if(!available)return <p className="widget-empty">{query?.freshness==='error' ? '数据读取失败' : '暂无记录'}{query?.freshness==='error'&&query.warnings.length>0&&<small>{query.warnings.join(' · ')}</small>}</p>;
  if(kind==='trend')return <SeriesChart points={query.series.map(point=>({label:point.at,value:numeric(point,metric)}))} style={options.style||'line'} label={metricLabels[metric]}/>;
  if(kind==='breakdown')return <dl className="breakdown-list">{(['inputTokens','outputTokens','cacheReadTokens','cacheWriteTokens'] as const).map(key=><div key={key}><dt>{metricLabels[key]}</dt><dd><RollingValue text={format(numeric(query.totals,key),key,'number')}/></dd></div>)}</dl>;
  const group = options.groupBy || 'model';
  const rows = (group === 'tool' ? query.byTool || [] : group === 'provider' ? query.byProvider : query.byModel).slice(0, options.rows || 8);
  if (!rows.length) return <p className="widget-empty">没有可显示的分组记录</p>;
  return <table className="widget-table"><thead><tr><th>{{tool:'工具',provider:'供应方',model:'模型'}[group]}</th><th>{metricLabels[metric]}</th></tr></thead>
    <tbody>{rows.map(row => <tr key={JSON.stringify([group,row.tool,row.provider,row.model])}><td>
      {group === 'tool' ? (row.tool ? toolLabel(row.tool) : '未记录') : group === 'provider' ? providerLabel(row.provider) || '未记录' : row.model || '未记录'}
      {group === 'model' && (row.tool || row.provider) && <small className="widget-source">{[row.tool && toolLabel(row.tool),row.provider && providerLabel(row.provider)].filter(Boolean).join(' · ')}</small>}
    </td><td><RollingValue text={format(numeric(row,metric),metric,options.format)}/></td></tr>)}</tbody></table>;
}
