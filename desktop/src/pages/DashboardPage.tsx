import { useEffect, useRef, useState } from 'react';
import { Check, ChevronDown, Database, Download, LayoutDashboard, Pencil, Plus, RefreshCw, Upload } from 'lucide-react';
import type { DashboardBoard, DashboardWidget, DashboardWorkspace, UsageWorkspace } from '../../../protocol/workspace';
import { command, desktopRuntime } from '../bridge';
import { useDesk, useDirtyGuard } from '../context';
import { Empty, errorText, Modal } from '../ui';
import { createBoard, newId, place, positionWidget, providerLabel, toolLabel } from '../dashboard/model';
import { useBoardData, widgetFilter } from '../dashboard/data';
import { WidgetContent } from '../dashboard/WidgetContent';
import WidgetEditor from '../dashboard/WidgetEditor';
import WidgetFrame from '../dashboard/WidgetFrame';
import PageActions from '../PageActions';
import FilterPicker from '../dashboard/FilterPicker';

export default function DashboardPage() {
  const { app,notify,navigate }=useDesk();
  const [saved,setSaved]=useState<DashboardWorkspace|null>(null),[draft,setDraft]=useState<DashboardWorkspace|null>(null);
  const [editing,setEditing]=useState(false),[widget,setWidget]=useState<DashboardWidget|'new'|null>(null);
  const [action,setAction]=useState<null|'create'|'rename'|'duplicate'|'delete'|'reset'>(null);
  const [name,setName]=useState(''),[template,setTemplate]=useState<'usage'|'device'|'empty'>('usage');
  const [refresh,setRefresh]=useState(0),[busy,setBusy]=useState(false),[error,setError]=useState('');
  const [usage,setUsage]=useState<UsageWorkspace|null>(null),[loadKey,reload]=useState(0);
  const file=useRef<HTMLInputElement>(null);
  const dirty=JSON.stringify(saved)!==JSON.stringify(draft);
  useDirtyGuard(dirty);
  const board=draft?.boards.find(b=>b.id===draft.activeBoardId);
  const {results,audio}=useBoardData(board,refresh,app.device.connected?app.device.address:null,app.data.usage.collectedAt);
  const accept=(ws:DashboardWorkspace)=>{setSaved(ws);setDraft(ws);setError('');};
  useEffect(()=>{let active=true;void command<DashboardWorkspace>('get_dashboard_workspace').then(ws=>{if(active)accept(ws);}).catch(e=>{if(active)setError(errorText(e));});return()=>{active=false;};},[loadKey]);
  useEffect(()=>{let active=true;void command<UsageWorkspace>('get_usage_workspace').then(ws=>{if(active)setUsage(ws);}).catch(e=>{if(active)setError(errorText(e));});return()=>{active=false;};},[refresh,app.data.usage.collectedAt]);
  const run=async(fn:()=>Promise<void>)=>{if(busy)return;setBusy(true);setError('');try{await fn();}catch(e){setError(errorText(e));}finally{setBusy(false);}};
  if (!draft||!board||!saved)return <div role="status">{error||'正在读取看板…'}{error&&<button className="text-button" onClick={()=>reload(v=>v+1)}>重新读取</button>}</div>;
  const updateBoard=(next:DashboardBoard)=>setDraft({...draft,boards:draft.boards.map(b=>b.id===next.id?next:b)});
  const changeWidget=(w:DashboardWidget)=>{try{updateBoard({...board,widgets:positionWidget(board.widgets,w)});setWidget(null);}catch(e){setError(errorText(e));}};
  const persist=async(next:DashboardWorkspace)=>{const ws=await command<DashboardWorkspace>('save_dashboard_workspace',{workspace:next,expectedRevision:saved.revision});accept(ws);};
  const sorted=[...board.widgets].sort((a,b)=>a.layout.y-b.layout.y||a.layout.x-b.layout.x);
  const providers=[...new Set((usage?.providers||[]).map(r=>r.provider).filter(Boolean))];
  const tools=[...new Set([...(usage?.config.sources||[]).map(s=>s.kind),...(usage?.providers||[]).flatMap(r=>r.tool?[r.tool]:[])])];
  const models=[...new Set([...(usage?.summary.models||[]).map(r=>r.model),...(usage?.providers||[]).map(r=>r.model)].filter(Boolean))];
  const moveTo=(id:string,x:number,y:number)=>{const w=board.widgets.find(item=>item.id===id);if(w)changeWidget({...w,layout:{...w.layout,x,y}});};
  const startAction=(value:NonNullable<typeof action>)=>{setAction(value);setName(value==='rename'?board.name:value==='duplicate'?board.name+' 副本':'');};
  const applyAction=async()=>{
    if(action==='reset') {accept(await command<DashboardWorkspace>('reset_dashboard_workspace'));setEditing(false);}
    else if(action==='delete'){const remaining=draft.boards.filter(b=>b.id!==board.id);await persist({...draft,boards:remaining,activeBoardId:remaining[0].id});}
    else if(action==='rename'){await persist({...draft,boards:draft.boards.map(b=>b.id===board.id?{...b,name:name.trim()}:b)});}
    else if(action==='create'||action==='duplicate'){
      const next=action==='create'?createBoard(name.trim(),template):{...structuredClone(board),id:newId(),name:name.trim(),widgets:board.widgets.map(w=>({...structuredClone(w),id:newId()}))};
      await persist({...draft,boards:[...draft.boards,next],activeBoardId:next.id});setEditing(true);
    }
    setAction(null);
  };
  const exportFile=async()=>{
    const filename=board.name.replace(/[\\/:*?"<>|]/g,'_')+'.json';
    if(desktopRuntime){const {save}=await import('@tauri-apps/plugin-dialog');const path=await save({defaultPath:filename,filters:[{name:'看板 JSON',extensions:['json']}]});if(path)await command('export_dashboard',{id:board.id,path});}
    else{const json=await command<string>('export_dashboard_json',{id:board.id});const url=URL.createObjectURL(new Blob([json],{type:'application/json'}));const a=document.createElement('a');a.href=url;a.download=filename;a.click();setTimeout(()=>URL.revokeObjectURL(url),1000);}
  };
  const importFile=async(f:File)=>{if(f.size>262144)throw new Error('看板文件不得超过 256 KB。');const ws=await command<DashboardWorkspace>('import_dashboard',{text:await f.text(),expectedRevision:saved.revision});accept(ws);setEditing(false);notify('已导入为独立看板。','success');};
  const filter=(patch:Partial<typeof board.filter>)=>updateBoard({...board,filter:{...board.filter,...patch}});
  const invalid=Boolean(board.filter.from&&board.filter.to&&board.filter.from>board.filter.to);
  return <div className="dashboard-page">
    {error&&<div role="alert" className="notice error-notice">{error}<button className="text-button" onClick={()=>{if(!dirty||window.confirm('放弃当前修改并重新读取？'))reload(k=>k+1);}}>重新读取</button></div>}
    <div className="board-toolbar"><div className="board-tools">
      <select aria-label="选择看板" disabled={dirty||busy} value={board.id} onChange={e=>void run(()=>persist({...draft,activeBoardId:e.target.value}))}>{draft.boards.map(b=><option key={b.id} value={b.id}>{b.name}</option>)}</select>
      <button className="button" disabled={dirty||busy||draft.boards.length>=20} onClick={()=>startAction('create')}><Plus size={15}/>新建看板</button>
      <details className="board-menu"><summary>管理看板<ChevronDown size={14}/></summary><div>
        {(['rename','duplicate','delete','reset'] as const).map(a=><button key={a} disabled={dirty||busy||(a==='delete'&&draft.boards.length===1)||(a==='duplicate'&&draft.boards.length>=20)} onClick={e=>{e.currentTarget.closest('details')?.removeAttribute('open');startAction(a);}}>{{rename:'重命名',duplicate:'创建副本',delete:'删除看板',reset:'恢复默认工作区'}[a]}</button>)}
        <button disabled={dirty||busy} onClick={()=>void run(exportFile)}><Download size={14}/>导出 JSON</button>
        <button disabled={dirty||busy} onClick={()=>file.current?.click()}><Upload size={14}/>导入 JSON</button>
      </div></details>
      <input hidden ref={file} type="file" aria-label="导入看板 JSON 文件" accept=".json,application/json" onChange={e=>{const f=e.target.files?.[0];e.target.value='';if(f)void run(()=>importFile(f));}}/>
    </div><PageActions><button className="button" disabled={busy} onClick={()=>void run(async()=>{await command('refresh_native_usage');setRefresh(v=>v+1);})}><RefreshCw size={14}/>刷新用量</button>
      {editing?<button className="button" disabled={busy||board.widgets.length>=32} onClick={()=>setWidget('new')}><Plus size={15}/>添加组件</button>:<button className="button primary" onClick={()=>setEditing(true)}><Pencil size={14}/>编辑布局</button>}
    </PageActions></div>
    <div className="board-filters">
      <div className="date-range"><label><span className="sr-only">开始</span><input type="date" aria-label="看板开始日期" value={board.filter.from||''} onChange={e=>filter({from:e.target.value||null})}/></label><span className="date-divider">至</span>
      <label><span className="sr-only">结束</span><input type="date" aria-label="看板结束日期" value={board.filter.to||''} onChange={e=>filter({to:e.target.value||null})}/></label></div>
      <div className="filter-field"><FilterPicker label="工具" options={tools} display={toolLabel} value={board.filter.tools||[]} onChange={tools=>filter({tools})}/></div>
      <div className="filter-field"><FilterPicker label="供应方" display={providerLabel} options={providers} value={board.filter.providers} onChange={providers=>filter({providers})}/></div>
      <div className="filter-field"><FilterPicker label="模型" options={models} value={board.filter.models} onChange={models=>filter({models})}/></div>
      <label>粒度<select value={board.filter.granularity} onChange={e=>filter({granularity:e.target.value as 'hour'|'day'})}><option value="day">按日</option><option value="hour">按小时</option></select></label>
    </div>
    {board.widgets.some(w=>w.binding.source==='usage') && usage?.summary.freshness==='unconfigured' && <div className="usage-onboarding"><Database size={16}/><span>尚未读取本机用量记录。</span><button className="text-button" onClick={()=>navigate('data')}>配置用量来源</button></div>}
    {invalid&&<p role="alert" className="danger-text">开始日期应早于或等于结束日期。</p>}
    {editing&&<p className="field-help">拖动组件到目标位置，或使用前移、后移与组件设置调整行列。</p>}
    <div className={`board-grid${editing?' editing':''}`} onDragOver={e=>{if(editing&&e.dataTransfer.types.includes('application/x-t113-dashboard-widget'))e.preventDefault();}}
      onDrop={e=>{if(!editing)return;const id=e.dataTransfer.getData('application/x-t113-dashboard-widget');if(!id)return;e.preventDefault();const rect=e.currentTarget.getBoundingClientRect(),style=getComputedStyle(e.currentTarget);moveTo(id,Math.floor((e.clientX-rect.left)/((rect.width+parseFloat(style.columnGap))/12)),Math.floor((e.clientY-rect.top)/(parseFloat(style.gridAutoRows)+parseFloat(style.rowGap))));}}>
      {sorted.map((w,i)=>{
        const analysis=results[JSON.stringify(widgetFilter(board,w))];
        return <WidgetFrame key={w.id} id={w.id} title={w.title} cached={w.kind!=='metric'&&w.binding.source==='usage'&&typeof analysis==='object'&&analysis.freshness==='cached'} x={w.layout.x} y={w.layout.y} width={w.layout.w} height={w.layout.h} editing={editing} first={i===0} last={i===sorted.length-1}
        onMove={step=>{const target=sorted[i+step];if(target){const next=board.widgets.map(item=>item.id===target.id?{...target,layout:{...target.layout,x:w.layout.x,y:w.layout.y}}:item);updateBoard({...board,widgets:positionWidget(next,{...w,layout:{...w.layout,x:target.layout.x,y:target.layout.y}})});}}}
        onResize={delta=>changeWidget({...w,layout:{...w.layout,w:w.layout.w+delta}})} onDropBefore={id=>moveTo(id,w.layout.x,w.layout.y)} onConfigure={()=>setWidget(w)} onRemove={()=>updateBoard({...board,widgets:board.widgets.filter(item=>item.id!==w.id)})}>
        <WidgetContent widget={w} usage={analysis} audio={audio} app={app}/>
      </WidgetFrame>;})}
    </div>
    {!sorted.length&&<section className="panel"><Empty icon={LayoutDashboard} title="看板还没有组件" description="添加指标、趋势图或设备状态后，可调整它们的大小和位置。" action={<button className="button" disabled={busy} onClick={()=>{setEditing(true);setWidget('new');}}><Plus size={14}/>添加组件</button>}/></section>}
    {(editing||dirty)&&<div className="board-actions sticky-save"><p>{dirty?'看板有未保存修改':'正在编辑布局'}</p><button className="button" disabled={busy} onClick={()=>{setDraft(saved);setEditing(false);}}>取消编辑</button><button className="button primary" disabled={busy||invalid} onClick={()=>void run(async()=>{await persist(draft);setEditing(false);notify('看板已保存。','success');})}><Check size={15}/>保存看板</button></div>}
    {widget&&<WidgetEditor initial={widget==='new'?null:widget} onClose={()=>setWidget(null)} onApply={w=>{if(widget==='new'){w={...w,layout:place(w.layout,board.widgets.map(item=>item.layout))};}changeWidget(w);}} tools={tools} providers={providers} models={models}/>}
    {action&&<Modal title={{create:'新建看板',rename:'重命名看板',duplicate:'创建看板副本',delete:'删除当前看板？',reset:'恢复默认工作区？'}[action]} onClose={()=>setAction(null)}><form className="form-body" onSubmit={e=>{e.preventDefault();void run(applyAction);}}>
      {['create','rename','duplicate'].includes(action)&&<label className="field-label">看板名称<input required maxLength={64} value={name} onChange={e=>setName(e.target.value)}/></label>}
      {action==='create'&&<label className="field-label">起始模板<select value={template} onChange={e=>setTemplate(e.target.value as typeof template)}><option value="usage">AI 用量</option><option value="device">设备状态</option><option value="empty">空白看板</option></select></label>}
      {action==='reset'&&<p>将替换所有本机看板。需要保留时，请先导出 JSON。</p>}{action==='delete'&&<p>将从工作区移除“{board.name}”。</p>}
      {error&&<p role="alert" className="danger-text">{error}</p>}
      <div className="modal-actions"><button type="button" className="button" onClick={()=>setAction(null)}>取消</button><button className="button primary" disabled={busy||(['create','rename','duplicate'].includes(action)&&!name.trim())}>确认</button></div>
    </form></Modal>}
  </div>;
}
