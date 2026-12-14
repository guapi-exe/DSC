import {useState} from 'react';
import {Database,FolderOpen,History,Save} from 'lucide-react';
import {useDesk,useDirtyGuard} from '../context';
import {chooseFile} from '../bridge';
import {errorText} from '../ui';
import PageActions from '../PageActions';
import UsageSources from './UsageSources';
import CompatibilityUsage from './CompatibilityUsage';
export default function DataPage(){
 const {app,update,busy,guardNavigation,notify}=useDesk();
 const [tab,setTab]=useState<'usage'|'import'>('usage');
 const [path,setPath]=useState(app.integrations.ccSwitchPath);
 const dirty=path!==app.integrations.ccSwitchPath;useDirtyGuard(dirty);
 return <div className="data-page">
  <div className="data-toolbar"><div className="dc-tabs" aria-label="数据接入类别">{[{id:'usage',label:'用量来源',Icon:Database},{id:'import',label:'兼容导入',Icon:History}].map(({id,label,Icon})=><button key={id} aria-pressed={tab===id} onClick={()=>guardNavigation(()=>setTab(id as 'usage'|'import'))}><Icon size={15}/>{label}</button>)}</div></div>
  {tab==='usage'?<UsageSources/>:<section className="dc-panel"><header><h2>CC Switch 兼容记录</h2><small>读取已有数据库，与原生用量分别统计。</small></header>
   {dirty&&<PageActions><button className="button primary" disabled={busy} onClick={()=>void update('save_integrations',{settings:{...app.integrations,ccSwitchPath:path}},'兼容数据路径已保存。')}><Save size={14}/>保存路径</button></PageActions>}
   <label className="field-label">数据库文件<div className="input-action"><input aria-label="CC Switch 数据库路径" value={path} onChange={e=>setPath(e.target.value)} placeholder="选择本机数据库文件"/><button className="button" onClick={async()=>{try{const value=await chooseFile('database');if(value)setPath(value);}catch(e){notify(errorText(e),'error');}}}><FolderOpen size={14}/>选择文件</button></div></label>
   <CompatibilityUsage savedPath={app.integrations.ccSwitchPath} unsaved={dirty}/>
  </section>}
 </div>;
}
