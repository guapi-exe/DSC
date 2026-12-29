import { useRef, useState } from 'react';
import { FileUp } from 'lucide-react';
import type { ExtensionPackage, ExtensionPreview, ExtensionValidation, ExtensionWorkspace } from '../../../protocol/extensions';
import { command, desktopRuntime } from '../bridge';
import { useDesk, useDirtyGuard } from '../context';
import { useExtensions } from '../extensions';
import { Modal, errorText } from '../ui';
import Scene from '../Scene';
import ExtensionLayout from './ExtensionLayout';
import { parsePackage, visualPage } from './extensionDraft';

export type EditorSession={initial:string;id:string|null;revision:number;visual:boolean;created:boolean};
const permissionLabels:Record<string,string>={
  'desktop.usage':'本机 AI 用量','desktop.device':'设备状态','desktop.clock':'本地时间',
  'desktop.audio':'麦克风电平','desktop.text':'自定义文字','device.storage.state':'卡片本地存储',
  'device.clock':'屏幕时间','device.card':'设备卡片','desktop.page':'桌面页面',
};
const pretty=(value:unknown)=>JSON.stringify(value,null,2);
type Props={session:EditorSession;onClose:()=>void;onOpen:(id:string)=>void};
export default function ExtensionEditor({session,onClose,onOpen}:Props) {
  const {registry,accept}=useExtensions();
  const {guardNavigation,notify,holdNavigation}=useDesk();
  const [text,setText]=useState(session.initial),[mode,setMode]=useState<'visual'|'json'>(session.visual?'visual':'json');
  const [validation,setValidation]=useState<ExtensionValidation|null>(null),[preview,setPreview]=useState<ExtensionPreview|null>(null);
  const [busy,setBusy]=useState(false),[error,setError]=useState('');
  const running=useRef(false),picker=useRef<HTMLInputElement>(null);
  const stale=registry.revision!==session.revision;
  const dirty=text!==session.initial||session.created;
  useDirtyGuard(dirty,text);
  let draft:ExtensionPackage|null=null;
  try{draft=parsePackage(text);}catch{/* Invalid JSON remains editable. */}
  const apply=(next:string)=>{setText(next);setValidation(null);setPreview(null);setError('');};
  const close=()=>{if(!running.current)guardNavigation(onClose);};
  async function run(work:()=>Promise<void>){
    if(running.current)return;
    running.current=true;const release=holdNavigation();setBusy(true);setError('');
    try{await work();}catch(e){setError(errorText(e));}
    finally{release();running.current=false;setBusy(false);}
  }
  async function visual(){
    const pkg=visualPage(parsePackage(text));
    if(desktopRuntime){
      const result=await command<ExtensionValidation>('validate_extension',{extension:pkg});setValidation(result);
      if(!result.ok)return;
    }
    setMode('visual');
  }
  async function check(action:'validate'|'preview'|'save'){
    const extension=parsePackage(text);
    if(session.id&&extension.id!==session.id)throw Error('已安装扩展的 ID 不可更改。请使用“创建副本”另存为独立扩展。');
    if(!session.id&&registry.extensions.some(e=>e.package.id===extension.id))throw Error('此 ID 已存在。请更换 ID，或关闭草稿后编辑已安装版本。');
    const result=await command<ExtensionValidation>('validate_extension',{extension});setValidation(result);
    if(!result.ok||action==='validate')return;
    if(action==='preview'){
      const value=await command<ExtensionPreview>('preview_extension',{extension,theme:document.documentElement.dataset.theme,width:640,height:480});setPreview(value);setValidation(value.validation);return;
    }
    const next=await command<ExtensionWorkspace>('save_extension',{extension,expectedRevision:session.revision});
    accept(next);onClose();notify(session.id?'已保存扩展修改。':'已保存新扩展，可在扩展中心启用。','success');
  }
  return <Modal title={session.id?'编辑扩展包':'新建扩展包'} subtitle={session.id||'保存后在本机扩展中心管理'} wide onClose={close}>
    <div className="form-body extension-editor-body"><fieldset disabled={busy} className="extension-fields">
      <div className="extension-mode-bar"><div className="tab-row" aria-label="编辑方式">
        <button className={mode==='visual'?'active':''} disabled={draft?.kind==='device.card'} aria-pressed={mode==='visual'} onClick={()=>void run(visual)}>可视化布局</button>
        <button className={mode==='json'?'active':''} aria-pressed={mode==='json'} onClick={()=>setMode('json')}>高级 JSON</button>
      </div>{registry.extensions.length>0&&<select aria-label="选择扩展资源" value={session.id||''} onChange={e=>{const id=e.target.value;if(id)guardNavigation(()=>onOpen(id));}}><option value="" disabled>新扩展</option>{registry.extensions.map(e=><option key={e.package.id} value={e.package.id}>{e.package.name}</option>)}</select>}</div>
      {mode==='visual'&&draft?.kind==='desktop.page'?<>
        <div className="extension-meta"><label className="field-label">页面名称<input maxLength={64} value={draft.name} onChange={e=>{const name=e.target.value;apply(pretty({...draft,name,page:{...draft.page,name}}));}}/></label>
        <label className="field-label">扩展 ID<input disabled={Boolean(session.id)} value={draft.id} maxLength={48} onChange={e=>{const id=e.target.value;apply(pretty({...draft,id,page:{...draft.page,id}}));}}/></label>
        <label className="field-label">版本<input maxLength={32} value={draft.version} onChange={e=>apply(pretty({...draft,version:e.target.value}))}/></label></div>
        <ExtensionLayout board={draft.page} onChange={page=>apply(pretty({...draft,page}))}/>
      </>:<label className="field-label">扩展包 JSON<textarea aria-label="扩展包 JSON" className="extension-editor" spellCheck={false} value={text} onChange={e=>apply(e.target.value)}/></label>}
      <input hidden ref={picker} type="file" accept=".json,application/json" onChange={e=>{const f=e.target.files?.[0];e.target.value='';if(f)guardNavigation(()=>void run(async()=>{
        if(f.size>524288)throw Error('文件超过 512 KiB。');const content=await f.text();
        const pkg=parsePackage(content);
        if(session.id && pkg.id!==session.id)throw Error('请选择当前扩展的文件，或从扩展中心单独导入。');
        apply(content);setMode('json');
        if(desktopRuntime)setValidation(await command<ExtensionValidation>('validate_extension',{extension:pkg}));
      }));}}/>
      {stale&&<p role="status" className="notice">扩展库已更新。草稿仍保留，可复制 JSON 后重新打开最新版本。</p>}
      {error&&<p role="alert" className="inline-error">{error}</p>}
      {validation?.ok && validation.requiredCapabilities.length>0&&<div className="extension-permissions" role="note">
        使用范围：{validation.requiredCapabilities.map(id=>permissionLabels[id]??id).join('、')}
      </div>}
      {validation&&<p role="status" className={validation.ok?'field-help':'inline-error'}>{validation.ok?'校验通过':validation.errors.join(' · ')}{validation.warnings.length?' · '+validation.warnings.join(' · '):''}</p>}
      {preview?.ok&&<section><h3>示例预览</h3>{preview.scene?<Scene scene={preview.scene} label="设备卡片沙箱预览"/>:preview.svg?<img className="extension-diagram" src={'data:image/svg+xml;charset=utf-8,'+encodeURIComponent(preview.svg)} alt="桌面页面示例预览"/>:<p>该扩展没有可用预览。</p>}</section>}
      {!desktopRuntime&&<p className="field-help">浏览器演示可编辑草稿。校验、预览、保存和启用使用桌面版本机服务。</p>}
      <div className="modal-actions extension-save"><span>{busy?'处理中…':dirty?'有未保存的修改':session.id?'已保存版本':'尚未导入'}</span><button className="button" onClick={()=>picker.current?.click()}><FileUp size={15}/>选择文件</button>{(['validate','preview','save'] as const).map(a=><button key={a} disabled={!text.trim()||!desktopRuntime||(a==='save'&&stale)} className={'button'+(a==='save'?' primary':'')} onClick={()=>void run(()=>check(a))}>{{validate:'校验',preview:'预览',save:'保存扩展'}[a]}</button>)}</div>
    </fieldset></div>
  </Modal>;
}
