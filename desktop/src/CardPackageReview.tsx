import {lazy,Suspense,useState} from 'react';
import {ArrowRight,FileArchive,Plus} from 'lucide-react';
import {Modal} from './ui';
import type {CardManifest,Permission} from './types';
import {useDesk} from './context';
import './card-manager.css';

const PackagePreview=lazy(()=>import('./studio/PackagePreview'));
export interface PackageReview {
  studio?:{source:string;modules:Record<string,string>}|null;
  path:string;manifest:CardManifest;installed:CardManifest|null;modules:string[];bytes:number;sha256:string;revision:string;
}
export const accessNames:Record<Permission,string>={clock:'读取时间','clock.control':'控制时钟','notes.local':'读取便签','printer.local':'读取打印机状态','ai.usage':'AI 用量','conversations.summary':'对话摘要','stocks.quote':'行情','audio.level':'音量电平','system.info':'系统信息','storage.state':'保存卡片状态'};
export function AccessList({list,previous}:{list:Permission[];previous?:Permission[]}){
  return <div className="card-access">{list.length?list.map(k=><span key={k} title={k}>{previous&&!previous.includes(k)&&<Plus size={13} aria-label="新增"/>}{accessNames[k]||k}</span>):<span>无需数据权限</span>}</div>;
}
function changeOf(next:string,prev:string){
  if(next===prev)return '重新安装';
  if(![next,prev].every(v=>/^\d+\.\d+\.\d+$/.test(v)))return '替换版本';
  const before=prev.split('.').map(Number),after=next.split('.').map(Number);
  return (after.map((v,i)=>v-before[i]).find(Boolean)??0)<0?'回退版本':'更新卡片';
}
export default function CardPackageReview({info,onClose}:{info:PackageReview;onClose:()=>void}){
  const {update,busy}=useDesk(),[submitting,set]=useState(false);
  const {manifest:m,installed:old,path,sha256,revision}=info,action=old?changeOf(m.version,old.version):'安装卡片';
  const submit=async()=>{
    if(submitting||busy)return;
    set(true);
    try{if(await update('import_card_package',{path,sha256,expectedRevision:revision},'已安装到卡片库。同步后可在屏幕上使用。'))onClose();}
    finally{set(false);}
  };
  const removed=old?.permissions.filter(key=>!m.permissions.includes(key))??[];
  return <Modal title={action} onClose={()=>{if(!submitting)onClose();}} className={'package-review'+(info.studio?' has-design':'')}>
    <div className="form-body">
      {info.studio&&<Suspense fallback={<p role="status">正在读取设计稿…</p>}><PackagePreview info={info}/></Suspense>}
      <div className="package-facts">
        <div className="package-heading"><FileArchive size={24}/><div><strong>{m.name}</strong><small>{m.author||'未知作者'} · {m.id}</small></div></div>
        {m.description&&<p>{m.description}</p>}
        <div className="package-version">{old&&<><span>{old.name===m.name?'':old.name+' · '}v{old.version}</span><ArrowRight size={15} aria-label="替换为"/></>}<strong>v{m.version}</strong><span>{(info.bytes/1024).toFixed(1)} KB</span></div>
        {old&&<p className="field-help">替换当前版本，保留启用状态和兼容的设置。</p>}
        <div className="package-access"><h3>数据权限</h3><AccessList list={m.permissions} previous={old?.permissions}/>
          {removed.length>0&&<p className="package-removed">不再需要：{removed.map(key=>accessNames[key]||key).join('、')}</p>}
        </div>
        <details><summary>文件与校验值 · {info.modules.length+1} 个脚本</summary><code>card.lua{info.modules.map(s=>'\nmodules/'+s.replaceAll('.','/')+'.lua').join('')}</code><code>SHA-256 · {sha256}</code></details>
      </div>
    </div>
    <div className="modal-actions">
      <button className="button" disabled={submitting} onClick={onClose}>取消</button>
      <button className="button primary" disabled={busy||submitting} onClick={()=>void submit()}>{submitting?'正在校验…':action}</button>
    </div>
  </Modal>;
}
