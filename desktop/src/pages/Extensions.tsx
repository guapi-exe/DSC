import { useEffect, useRef, useState } from 'react';
import { ArrowUpRight, FileUp, Plus, RefreshCw, Search } from 'lucide-react';
import type { ExtensionKind, ExtensionPackage, ExtensionWorkspace, InstalledExtension } from '../../../protocol/extensions';
import { command, desktopRuntime } from '../bridge';
import { useDesk } from '../context';
import { useExtensions } from '../extensions';
import { Empty, Modal, errorText } from '../ui';
import ChoiceMenu from './ChoiceMenu';
import PageActions from '../PageActions';
import ExtensionEditor from './ExtensionEditor';
import type { EditorSession } from './ExtensionEditor';
import ExtensionHistory from './ExtensionHistory';
import { demoTemplate, freshId, withIdentity } from './extensionDraft';
import StarterShelf from './StarterShelf';
import './extensions.css';

const pretty=(value:unknown)=>JSON.stringify(value,null,2);
const kindLabel={'desktop.page':'桌面页面','device.card':'设备卡片'};
type Session=EditorSession & {key:number};
function editorFor(pkg:ExtensionPackage,revision:number):Session{
  return {key:performance.now(),initial:pretty(pkg),id:pkg.id,revision,visual:pkg.kind==='desktop.page',created:false};
}
export default function Extensions(){
  const {registry,accept,refresh,error:loadError,requestedEditor}=useExtensions();
  const {notify,navigate,update,app,holdNavigation}=useDesk();
  const [editor,setEditor]=useState<Session|null>(()=>{const entry=registry.extensions.find(e=>e.package.id===requestedEditor.current);return entry?editorFor(entry.package,registry.revision):null;});
  useEffect(()=>{requestedEditor.current=null;},[requestedEditor]);
  const [query,setQuery]=useState(''),[kind,setKind]=useState<ExtensionKind|'all'>('all');
  const [creating,setCreating]=useState(false),[templateKind,setTemplateKind]=useState<ExtensionKind>('desktop.page');
  const [name,setName]=useState(''),[id,setId]=useState('');
  const [history,setHistory]=useState<InstalledExtension|null>(null),[removing,setRemoving]=useState<InstalledExtension|null>(null);
  const [busy,setBusy]=useState(false),[error,setError]=useState('');
  const lock=useRef(false);
  async function run(work:()=>Promise<void>){
    if(lock.current)return;lock.current=true;const release=holdNavigation();setBusy(true);setError('');
    try{await work();}catch(e){setError(errorText(e));}finally{release();lock.current=false;setBusy(false);}
  }
  const taken=new Set([...registry.extensions.map(e=>e.package.id),...app.cards.map(c=>c.manifest.id)]);
  function beginTemplate(type:ExtensionKind){setTemplateKind(type);setName(type==='desktop.page'?'我的页面':'我的卡片');setId(freshId(type==='desktop.page'?'my-page':'my-card',taken));setCreating(true);setError('');}
  function newDraft(pkg:ExtensionPackage){
    setEditor({...editorFor(pkg,registry.revision),id:null,created:true});
  }
  async function create(){
    if(!name.trim()||!/^[a-z][a-z0-9-]{1,47}$/.test(id))throw Error('请输入名称，ID 需为 2～48 位小写字母、数字或短横线，以字母开头。');
    if(taken.has(id))throw Error('此 ID 已在使用，请换一个。');
    const pkg=desktopRuntime?await command<ExtensionPackage>('get_extension_template',{kind:templateKind,id,name:name.trim()}):demoTemplate(templateKind,id,name.trim());
    setCreating(false);newDraft(pkg);
  }
  function startFrom(pkg:ExtensionPackage){
    setError('');
    const id=freshId(pkg.id,taken);
    newDraft(withIdentity(pkg,id,pkg.name));
  }
  function copy(pkg:ExtensionPackage){
    const copyId=freshId(pkg.id.slice(0,34)+'-copy',taken);
    newDraft(withIdentity(pkg,copyId,pkg.name.slice(0,58)+' · 副本'));
  }
  async function exportFile(pkg:ExtensionPackage){
    const {save}=await import('@tauri-apps/plugin-dialog');
    const revision=registry.revision;
    const path=await save({title:'导出已保存的扩展包',defaultPath:pkg.id+'.dsc.json',filters:[{name:'DSC 扩展 JSON',extensions:['json']}]});
    if(path){await command('export_extension',{id:pkg.id,path,expectedRevision:revision});notify('已导出扩展包。','success');}
  }
  const search=query.trim().toLocaleLowerCase();
  const entries=registry.extensions.filter(({package:p})=>(kind==='all'||p.kind===kind)&&[p.name,p.id,p.description].some(t=>t.toLocaleLowerCase().includes(search)));
  function openExisting(id:string){const entry=registry.extensions.find(e=>e.package.id===id);if(entry)setEditor(editorFor(entry.package,registry.revision));}
  return <><div className="extension-grid desk-extensions"><section><div className="panel-heading"><h2>从模板开始</h2><PageActions>
    <button disabled={busy} className="icon-button" aria-label="刷新扩展" title="刷新扩展" onClick={()=>void run(refresh)}><RefreshCw size={16}/></button>
    <button disabled={busy} className="button" onClick={()=>{setError('');setEditor({key:performance.now(),id:null,initial:'',created:false,visual:false,revision:registry.revision});}}><FileUp size={15}/>导入 JSON</button>
    <button disabled={busy} className="button primary" onClick={()=>beginTemplate('desktop.page')}><Plus size={15}/>新建扩展</button></PageActions></div>
    <StarterShelf disabled={busy} choose={startFrom}/>
    <div className="panel-heading"><h2>我的扩展</h2><span className="tag">{registry.extensions.length}</span></div>
    {!registry.extensions.length&&<p className="extension-guide">选择模板或导入 JSON。保存后，可在这里启用页面或安装卡片。</p>}
    {registry.extensions.length>0&&<div className="extension-filters"><label className="search-field"><Search size={15}/><input aria-label="搜索扩展" placeholder="搜索名称或 ID" value={query} onChange={e=>setQuery(e.target.value)}/></label>
    <div className="desk-segments" role="group" aria-label="筛选扩展类型">{([['all','全部'],['desktop.page','桌面页面'],['device.card','设备卡片']] as const).map(([id,label])=><button key={id} aria-pressed={kind===id} onClick={()=>setKind(id)}>{label}</button>)}</div></div>}
    {registry.extensions.length>0&&!entries.length&&<Empty icon={Search} title="没有匹配的扩展" description="试试其他搜索词或扩展类型。" action={<button className="button" onClick={()=>{setQuery('');setKind('all');}}>清除筛选</button>}/>}
    {entries.map(entry=>{const pkg=entry.package;return <article className="extension-item" key={pkg.id}><strong>{pkg.name}</strong><p>{pkg.description}</p><small>{kindLabel[pkg.kind]} · v{pkg.version} · {entry.enabled?'已启用':'已停用'} · {entry.origin==='mcp'?'来自 MCP':'本机创建或导入'}</small>
    <div className="row-actions"><button className="button" disabled={busy} onClick={()=>openExisting(pkg.id)}>查看与编辑</button>
    <button className="button" disabled={busy} onClick={()=>void run(async()=>accept(await command<ExtensionWorkspace>('set_extension_enabled',{id:pkg.id,enabled:!entry.enabled,expectedRevision:registry.revision})))}>{entry.enabled?'停用':'启用'}</button>
    {pkg.kind==='desktop.page'&&entry.enabled&&<button className="button" disabled={busy} onClick={()=>navigate(`extension:${pkg.id}`)}>打开页面</button>}
    {pkg.kind==='device.card'&&<button className="button" disabled={busy} onClick={()=>void run(async()=>{await update('save_custom_card',pkg.card,'已安装到本机卡片库，启用后可手动同步到设备。');})}>安装到卡片库</button>}
    <details className="board-menu"><summary>更多操作</summary><div onClick={e=>e.currentTarget.closest('details')?.removeAttribute('open')}>
      <button disabled={busy} onClick={()=>copy(pkg)}>创建副本</button><button disabled={busy||!desktopRuntime} onClick={()=>void run(()=>exportFile(pkg))}>导出 JSON</button>
      <button disabled={busy} onClick={()=>setHistory(entry)}>版本历史</button><button disabled={busy} onClick={()=>setRemoving(entry)}>移除</button></div></details></div></article>;})}</section>
    <div className="desk-extension-link"><button className="text-button" onClick={()=>navigate('ai-integration')}>管理 MCP 与 Skill<ArrowUpRight size={14}/></button></div></div>
    {(loadError||(error&&!creating))&&<p role="alert" className="inline-error">{loadError||error}</p>}
    {creating&&<Modal title="新建扩展" onClose={()=>{if(!lock.current)setCreating(false);}}><form className="form-body" onSubmit={e=>{e.preventDefault();void run(create);}}>
      <div className="field-label"><span>模板</span><ChoiceMenu label="扩展模板" value={templateKind} disabled={busy} options={[{value:'desktop.page',label:'桌面页面'},{value:'device.card',label:'设备卡片'}]} onChange={value=>beginTemplate(value as ExtensionKind)}/></div>
      <label className="field-label">扩展名称<input required maxLength={64} disabled={busy} value={name} onChange={e=>setName(e.target.value)}/></label>
      <label className="field-label">扩展 ID<input required maxLength={48} disabled={busy} value={id} onChange={e=>setId(e.target.value)}/></label>
      {error&&<p role="alert" className="inline-error">{error}</p>}<div className="modal-actions"><button type="button" className="button" disabled={busy} onClick={()=>setCreating(false)}>取消</button><button disabled={busy} className="button primary">使用模板</button></div>
    </form></Modal>}
    {editor&&<ExtensionEditor key={editor.key} session={editor} onOpen={openExisting} onClose={()=>setEditor(null)}/>}
    {history&&<ExtensionHistory entry={history} onClose={()=>setHistory(null)}/>}
    {removing&&<Modal title={'移除「'+removing.package.name+'」？'} onClose={()=>{if(!lock.current)setRemoving(null);}}><div className="form-body"><p>将移除此扩展及其版本历史。已安装到本机卡片库的设备卡会保留。</p>
    {error&&<p role="alert" className="inline-error">{error}</p>}<div className="modal-actions"><button disabled={busy} className="button" onClick={()=>setRemoving(null)}>取消</button><button disabled={busy} className="button primary" onClick={()=>void run(async()=>{accept(await command<ExtensionWorkspace>('remove_extension',{id:removing.package.id,expectedRevision:registry.revision}));setRemoving(null);})}>确认移除</button></div></div></Modal>}
  </>;
}
