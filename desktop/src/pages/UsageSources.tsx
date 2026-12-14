import { ChevronDown, ChevronRight, LoaderCircle, RefreshCw } from 'lucide-react';
import { useEffect, useState } from 'react';
import FilterPicker from '../dashboard/FilterPicker';
import { toolLabel } from '../dashboard/model';
import { command } from '../bridge';
import { useDesk, useDirtyGuard } from '../context';
import { errorText, formatDate, Toggle } from '../ui';
import ToolBrand from '../ToolBrand';
import {sourceNames,sourceDescriptions} from '../toolIdentity';
import PageActions from '../PageActions';
import type { UsageConfig, UsageWorkspace } from '../../../protocol/workspace';

const stateNames={disabled:'未启用',ready:'已读取',stale:'缓存数据',error:'需检查',noData:'暂无记录'};
export default function UsageSources() {
  const {notify,navigate}=useDesk();
  const [expanded, setExpanded] = useState<string|null>(null);
  const [selectedTools,setSelectedTools]=useState<string[]>([]);
  const [ws,setWs]=useState<UsageWorkspace|null>(null),[draft,setDraft]=useState<UsageConfig|null>(null);
  const [error,setError]=useState(''),[busy,setBusy]=useState(false),[attempt,setAttempt]=useState(0);
  const accept=(value:UsageWorkspace)=>{setWs(value);setDraft(value.config);setError('');};
  useEffect(()=>{let active=true;void command<UsageWorkspace>('get_usage_workspace').then(v=>{if(active)accept(v);}).catch(e=>{if(active)setError(errorText(e));});return()=>{active=false;};},[attempt]);
  useDirtyGuard(Boolean(ws && draft && JSON.stringify(ws.config)!==JSON.stringify(draft)));
  if(!ws||!draft)return <p role="status">{error||'正在读取用量来源…'}{error&&<button className="text-button" onClick={()=>setAttempt(v=>v+1)}>重试</button>}</p>;
  const dirty=JSON.stringify(ws.config)!==JSON.stringify(draft);
  const update=(id:string,patch:{enabled?:boolean;path?:string})=>setDraft({...draft,sources:draft.sources.map(s=>s.id===id?{...s,...patch}:s)});
  const run=async(save:boolean)=>{
    setBusy(true);setError('');
    try {
      if(save)accept(await command<UsageWorkspace>('save_usage_config',{config:draft}));
      accept(await command<UsageWorkspace>('refresh_native_usage'));
      notify(save?'来源已应用并读取。':'用量来源已刷新。','success');
    }catch(e){setError(errorText(e));}finally{setBusy(false);}
  };
  return <div className="usage-sources">
    <PageActions><button className="button" disabled={busy||dirty} onClick={()=>void run(false)}>{busy?<LoaderCircle size={14} className="spin"/>:<RefreshCw size={14}/>}刷新来源</button>{dirty&&<button className="button primary" form="usage-source-form" disabled={busy}>应用修改</button>}</PageActions>
    <div className="source-list-heading"><div><h2>本机 AI 工具</h2><p>启用工具读取用量，展开可调整记录路径。</p></div><button className="text-button" onClick={()=>navigate('dashboard')}>分析看板<ChevronRight size={14}/></button></div>
    <form id="usage-source-form" onSubmit={e=>{
      e.preventDefault();
      const missing=draft.sources.find(source=>source.enabled&&!source.path.trim());
      if(missing){setExpanded(missing.id);setSelectedTools([]);setError(`请填写 ${sourceNames[missing.kind]} 的记录路径。`);return;}
      void run(true);
    }}>
      <div className="source-list-filter"><FilterPicker label="工具" options={[...new Set(draft.sources.map(s=>s.kind))]} display={toolLabel} value={selectedTools} onChange={setSelectedTools}/><span>{draft.sources.filter(s=>s.enabled).length} / {draft.sources.length} 项已启用</span></div>
      {error&&<p role="alert" className="inline-error">{error}</p>}
      <ul className="source-settings-list">{draft.sources.filter(s=>!selectedTools.length||selectedTools.includes(s.kind)).map(source=>{
        const status=ws.sources.find(v=>v.id===source.id);
        const open=expanded===source.id, name=sourceNames[source.kind];
        const panelId=`usage-source-${source.id}`;
        const statusName=!source.enabled?'未启用':status&&status.status!=='disabled'?stateNames[status.status]:'待首次读取';
        return <li key={source.id} data-source={source.kind}>
          <header><button type="button" className="source-expand" aria-label={`配置${name}记录路径`} aria-expanded={open} aria-controls={panelId} onClick={()=>setExpanded(open?null:source.id)}>
            <ChevronRight size={14} className={open?'expanded':''}/><span className="source-tool-icon"><ToolBrand tool={source.kind}/></span>
            <span className="source-ident"><strong>{name}</strong><small>{sourceDescriptions[source.kind]}</small></span>
          </button>
            <span className="source-state" data-status={source.enabled?status?.status:'disabled'}>{statusName}</span>
            <Toggle disabled={busy} label={`启用${name}用量`} checked={source.enabled} onChange={enabled=>{update(source.id,{enabled});if(enabled&&!source.path.trim())setExpanded(source.id);}}/>
          </header>
          {open&&<div className="source-edit" id={panelId}>
            <label className="field-label">记录路径<input disabled={busy} value={source.path} placeholder="本机记录目录或数据库的绝对路径" onChange={e=>update(source.id,{path:e.target.value})}/></label>
            {status&&<small>最近记录 {status.lastEventAt?formatDate(status.lastEventAt):'—'} · 已检查 {status.filesScanned} 个文件</small>}
          </div>}
          {status?.warning&&(open||source.enabled&&status.status==='error')&&<p className="controls-note">{status.warning}</p>}
        </li>;
      })}</ul>
      <details className="source-statistics-options"><summary>统计偏好<ChevronDown size={14}/></summary><div className="board-filters"><label>统计时区<select disabled={busy} value={draft.timeZone} onChange={e=>setDraft({...draft,timeZone:e.target.value})}>{[...new Set([draft.timeZone,'UTC','Asia/Shanghai','Asia/Tokyo','America/Los_Angeles','Europe/London'])].map(z=><option key={z}>{z}</option>)}</select></label><label>回溯天数<input disabled={busy} type="number" required min="7" max="365" value={draft.lookbackDays} onChange={e=>setDraft({...draft,lookbackDays:Number(e.target.value)})}/></label></div></details>
      <p className="source-privacy-note">只汇总计量记录。账户额度在 AI 用量页单独管理。</p>
    </form></div>;
}
