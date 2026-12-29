import type {DataSnapshot,UsageSplit,UsageDay} from '../types';
import type {Field,Part} from './model';

export const splitKeys=['inputTokens','outputTokens','cacheReadTokens','cacheWriteTokens'] as const;
export const splitLabels=['未缓存输入','输出','缓存读取','缓存写入'];
export const splitColors=['blue','purple','mint','amber'] as const;
export type StudioState=Record<string,number>;
export const finite=(v:unknown):v is number=>typeof v==='number'&&Number.isFinite(v)&&Math.abs(v)<1e15;
const count=(v:unknown)=>finite(v)&&v>=0?v:null;
export function compact(n?:number|null){
  if(!finite(n))return '—';
  for(const [scale,unit] of [[1e12,'T'],[1e9,'B'],[1e6,'M'],[1e3,'K']] as const){
    if(n>=scale)return (Math.floor(n/scale*10+.5)/10).toFixed(1)+unit;
  }
  return String(Math.round(n));
}
export function validSplit(split:UsageSplit|undefined|null,total:number|null){
  if(!split||total==null||splitKeys.some(k=>count(split[k])===null))return null;
  const values=splitKeys.map(k=>split[k]);
  return values.reduce((sum,n)=>sum+n,0)===total?values:null;
}
export function dayNumber(iso?:string|null){
  if(!iso)return null;
  const date=iso.slice(0,10),ms=Date.parse(date+'T00:00:00Z');
  return Number.isFinite(ms)&&new Date(ms).toISOString().slice(0,10)===date?ms/86400000:null;
}
export const dayISO=(idx:number)=>new Date(idx*86400000).toISOString().slice(0,10);
export function usageWindow(u:DataSnapshot['usage'],state:StudioState){
  const span=state.span===7?7:30;
  const unavailable=!u||['unconfigured','error'].includes(u.freshness)||u.coverage==='unknown';
  const bounds=unavailable?undefined:u.windows?.find(w=>w.period===span+'d');
  const today=unavailable?null:count(u.windows?.find(w=>w.period==='today')?.totalTokens);
  const history=unavailable?[]:bounds?.daily?.length?bounds.daily:u.history?.daily?.length?u.history.daily:u.daily??[];
  const latest=dayNumber(bounds?.to)??dayNumber(u?.history?.to)??dayNumber(history[history.length-1]?.date);
  const rows:(UsageDay|null)[]=Array(span).fill(null);
  if(latest!==null)for(const v of history.slice(-366)){
    const day=dayNumber(v?.date);
    if(day!==null&&day<=latest&&day>latest-span&&count(v?.totalTokens)!==null)rows[span-1+day-latest]=v;
  }
  const seen=rows.filter((v):v is UsageDay=>!!v);
  const match=bounds??(!unavailable&&u.period===span+'d'?{...u,split:u}:null);
  const total=count(match?.totalTokens)??(seen.length?seen.reduce((s,v)=>s+v.totalTokens,0):null);
  const requests=count(match?.requests)??(seen.length&&seen.every(v=>count(v.requests)!==null)?seen.reduce((s,v)=>s+v.requests,0):null);
  let split=validSplit(match?.split,total);
  if(!split&&total!=null&&seen.length){
    const pieces=seen.map(v=>validSplit(v.split,v.totalTokens));
    if(pieces.every(Boolean)&&seen.reduce((s,v)=>s+v.totalTokens,0)===total)split=splitKeys.map((_,i)=>pieces.reduce((s,v)=>s+(v?.[i]??0),0));
  }
  const partial=u?.coverage==='partial'||(count(match?.totalTokens)===null&&seen.length>0&&(seen.length<span||u?.history?.coverage==='partial'));
  const status=unavailable?(u?.freshness==='error'?'采集失败':'未同步'):total==null?'暂无记录':partial?'部分记录':u.freshness==='cached'?(latest===null?'历史数据':'截至 '+dayISO(latest).slice(5).replace('-','/')):'已同步';
  return {span,total,requests,today,split,latest,rows,unavailable,status,partial,
    average:total===null||partial?null:Math.round(total/span)};
}
export type WindowData=ReturnType<typeof usageWindow>;
export function samples(s:DataSnapshot['system'],field:Field){
  const entries=field==='temp'?s.temperatureHistory:field==='cpu'?s.cpuHistory:s.memoryHistory;
  return (entries??[]).slice(-60).filter(v=>finite(v?.ageSeconds)&&v.ageSeconds>=0&&v.ageSeconds<=60)
    .map(v=>({t:v.ageSeconds,v:'temperatureC' in v?v.temperatureC:v.percent})).filter(p=>finite(p.v)).sort((a,b)=>b.t-a.t);
}
export function metricValue(field:Field,d:DataSnapshot,win:WindowData):string|null{
  const s=d.system;
  switch(field){
    case 'frequency':return finite(s.cpuFrequencyMhz)&&s.cpuFrequencyMhz>0?Math.round(s.cpuFrequencyMhz)+' MHz':'—';
    case 'running':{const value=metricValue('uptime',d,win);return value==='—'?'—':'已运行  '+value;}
    case 'uptime':{
      if(count(s.uptimeSeconds)===null)return '—';
      const t=Math.floor(s.uptimeSeconds!/60);
      if(t>=1440)return Math.floor(t/1440)+' 天 '+Math.floor(t/60)%24+' 时';
      return t>=60?Math.floor(t/60)+' 小时 '+t%60+' 分':t+' 分钟';
    }
    case 'tempPeak':{
      const values=samples(s,'temp');return values.length?'60 秒峰值  '+Math.round(Math.max(...values.map(v=>v.v)))+'°C':'暂无温度记录';
    }
    case 'ram':case 'disk':{
      const [a,b]=field==='ram'?[s.memoryUsedMb,s.memoryTotalMb]:[s.dataUsedMiB,s.dataTotalMiB];
      if(!finite(a)||!finite(b)||b<=0||a<0)return '—';
      return b>=1024?(a/1024).toFixed(1)+' / '+(b/1024).toFixed(1)+' GiB':Math.round(a)+' / '+Math.round(b)+' MiB';
    }
    case 'screen':return finite(s.displayWidth)&&finite(s.displayHeight)&&s.displayWidth>0&&s.displayHeight>0?
      s.displayWidth+' × '+s.displayHeight+(finite(s.refreshHz)&&s.refreshHz>0?' · '+Math.round(s.refreshHz)+' Hz':''):'—';
    case 'ip':return s.ipAddress?(s.ipAddress.length>22?s.ipAddress.slice(0,21)+'…':s.ipAddress):'—';
    case 'today':return compact(win.today);
    case 'period':return '近 '+win.span+' 天 · Token';
    case 'periodTokens':return compact(win.total);
    case 'periodAverage':return compact(win.average);
    case 'periodRequests':return compact(win.requests);
    case 'usageStatus':return win.status;
    case 'input':case 'output':case 'read':case 'write':return compact(win.split?.[(['input','output','read','write'] as const).indexOf(field)]);
    default:return null;
  }
}
export function stampAt(now:Date,zone:string){
  const opts:Intl.DateTimeFormatOptions={timeZone:zone,year:'numeric',month:'2-digit',day:'2-digit',hour:'2-digit',minute:'2-digit',second:'2-digit',hourCycle:'h23'};
  try{
    const parts=new Intl.DateTimeFormat('sv-SE',opts).formatToParts(now);
    const {year,month,day,hour,minute,second}=Object.fromEntries(parts.map(v=>[v.type,v.value]));
    return {date:[year,month,day].join('-'),time:[hour,minute,second].join(':')};
  }catch{return {date:'—',time:'—'};}
}
export const week='一二三四五六日';
export const weekday=(day:number)=>((day+3)%7+7)%7;
export function formatDay(iso:string,style:string){
  const day=dayNumber(iso);if(day===null)return '—';
  const [y,m,d]=iso.split('-').map(Number),name='星期'+week[weekday(day)];
  return style==='long'?y+'年'+m+'月'+d+'日  '+name:style==='yearMonth'?y+' 年 '+m+' 月':style==='monthDay'?m+'月'+d+'日':style==='weekday'?name:iso;
}
export function actionState(parts:Part[],state:StudioState,action:string):StudioState{
  const next={...state};
  for(const p of parts){
    if(p.hidden)continue;
    const k=p.kind,id=p.id;
    if(!action.startsWith(id))continue;
    const suffix=action.slice(id.length),n=state[id]||0;
    if(k==='counter'&&suffix==='')next[id]=n+1;
    if(k==='tracker'&&(suffix===''||suffix==='-less'))next[id]=Math.max(0,n+(suffix?-1:1));
    if(k==='month'&&['-prev','-now','-next'].includes(suffix))next[id]=suffix==='-now'?0:Math.min(120,Math.max(-120,n+(suffix==='-prev'?-1:1)));
    if(k==='monitor'&&['-1','-2','-3'].includes(suffix))next[id]=Number(suffix.slice(1));
    if(k==='daily'&&(suffix==='-7'||suffix==='-30'))next.span=Number(suffix.slice(1));
  }
  return next;
}
