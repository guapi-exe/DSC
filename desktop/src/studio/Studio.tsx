import {useEffect,useMemo,useReducer,useRef,useState, type KeyboardEvent, type DragEvent} from 'react';
import {BoxSelect,Check,ChevronDown,Copy,FolderOpen,Grid2X2,Magnet,Moon,Play,Plus,Redo2,Sun,Trash2,Undo2,Upload} from 'lucide-react';
import {useDesk,useDirtyGuard} from '../context';
import PageActions from '../PageActions';
import {Modal,errorText} from '../ui';
import Scene from '../Scene';
import {desktopRuntime} from '../bridge';
import {useWindowVisible} from '../visibility';
import {readCard,savedRevision} from '../cardRevision';
import {sameObject} from '../equal';
import {AccessList} from '../CardPackageReview';
import {capacity,fit,freshId,kinds,limit,part,permissions,sizes,type Design,type Part,type Kind,type Surface} from './model';
import {compile,decode} from './compiler';
import Templates from './TemplateChooser';
import {design,type Template} from './templates';
import {allDrafts,begin,bookmarks,clonePart,discard,loadDraft,reduce,saveParts,writeDraft,type Draft} from './documents';
import {draw} from './render';
import {actionState} from './data';
import {example} from './example';
import {vacant,patchParts,translate,movable,bounds} from './geometry';
import {SelectionPanel} from './SelectionPanel';
import {readBlocks,storeBlocks,makeBlock,instantiate,type Block} from './blocks';
import {Properties} from './Properties';
import Palette,{dragFormat} from './Palette';
import Canvas from './Canvas';
import './studio.css';

const freshFrame=(doc:Design,surface:Surface='preview')=>({doc,surface,selected:''});
const copyOf=(doc:Design):Design=>({...doc,id:freshId(),name:[...doc.name].slice(0,42).join('')+' · 副本',version:'1.0.0'});
function SurfaceChoice({value,change}:{value:Surface;change:(s:Surface)=>void}){
  return <div className="studio-segments" role="group" aria-label="设计视图"><button aria-pressed={value==='preview'} onClick={()=>change('preview')}>桌面小卡</button><button aria-pressed={value==='detail'} onClick={()=>change('detail')}>详情页</button></div>;
}
export default function Studio({initialId,create,onDocument}:{initialId?:string;create?:boolean;onDocument?:(id?:string)=>void}){
  // A route key opens a document once. Changing the active design must not reset its undo stack.
  const [{cardId,startNew}]=useState(()=>({cardId:initialId,startNew:create}));
  const {app,update,busy,notify,deviceSettings:settings,holdNavigation,editCard,exportCard,navigate}=useDesk();
  const [state,dispatch]=useReducer(reduce,null,()=>begin(freshFrame(design('pulse'))));
  const {doc,selected,surface}=state.current,items=doc[surface],box=sizes[surface];
  const [base,setBase]=useState<Design|null>(state.current.doc),[revision,stamp]=useState('absent');
  const [sample,setSample]=useState(true),[light,day]=useState(settings.theme==='light'),[snap,magnet]=useState(true);
  const [blocks,setBlocks]=useState(readBlocks);
  const [multiple,multiMode]=useState(false);
  const selection=state.current.selection??(selected?[selected]:[]);
  const chosen=items.filter(p=>selection.includes(p.id)&&movable(p));
  const [scratch,preview]=useState<Part[]|null>(null),[saved,setSaved]=useState(bookmarks);
  const [dialog,open]=useState<'files'|'preview'|'install'|null>(null),[previewSurface,display]=useState<Surface>('preview');
  const [counts,setCounts]=useState<Record<string,number>>({}),[tick,time]=useState(()=>new Date());
  const [drafts,setDrafts]=useState<Draft[]>([]),[loading,wait]=useState(true),[fault,fail]=useState('');
  const [saving,pending]=useState(false),[draftError,warn]=useState('');
  const holder=useRef<HTMLDivElement>(null),alive=useRef(true);
  const data=useMemo(()=>sample?example(app.data):app.data,[sample,app.data]);
  const visible=useWindowVisible();
  const isNew=revision==='absent',changed=useMemo(()=>!sameObject(doc,base),[doc,base]);
  const warning=capacity(items,surface).error;
  const sceneDoc=scratch?{...doc,[surface]:patchParts(items,scratch)}:doc;
  const active=(sceneDoc[surface] as Part[]).find(p=>p.id===selected);
  const scene=useMemo(()=>draw(sceneDoc,surface,data,light,settings.timeZone,{},tick),
    [sceneDoc,surface,data,light,settings.timeZone,tick]);
  const reset=(value:Design,original:Design|null,version='absent',where:Surface='preview')=>{
    multiMode(false);dispatch({type:'reset',frame:freshFrame(value,where)});setBase(original);stamp(version);warn('');open(null);preview(null);fail('');setCounts({});
  };
  async function load(id?:string,requested?:Draft,cancelled=()=>!alive.current){
    wait(true);
    try{
      const draft=requested??(id?loadDraft(id):allDrafts().find(d=>d.revision==='absent'));
      const target=id??draft?.doc.id;
      if(!target)return;
      const installed=app.cards.find(c=>c.manifest.id===target);
      if(!installed&&draft?.revision==='absent'){if(!cancelled())reset(draft.doc,null,'absent',draft.surface);return;}
      const source=installed?await readCard(target):null;
      if(cancelled())return;
      if(draft&&draft.revision!==source?.revision){
        reset(copyOf(draft.doc),null,'absent',draft.surface);
        notify('原卡片已更改，已将草稿打开为副本。','info');return;
      }
      if(!source)throw Error('这张卡片已移除。');
      const original=decode(source);
      reset(draft?.doc??original,original,source.revision,draft?.surface);
      if(draft)notify('已恢复本机草稿。','info');
    }catch(e){if(!cancelled())fail(errorText(e));}
    finally{if(!cancelled())wait(false);}
  }
  useEffect(()=>{
    alive.current=true;let cancelled=false;
    if(startNew){wait(false);openFiles();}
    else {
      const available=cardId&&(app.cards.some(c=>c.manifest.id===cardId)||loadDraft(cardId));
      void load(available?cardId:undefined,undefined,()=>cancelled);
    }
    return ()=>{cancelled=true;alive.current=false;};
  },[cardId,startNew]);
  useEffect(()=>{
    if(!loading&&!fault&&!saving&&!draftError)onDocument?.(isNew&&!changed?undefined:doc.id);
  },[loading,fault,saving,draftError,isNew,changed,doc.id]);
  useEffect(()=>{
    if(loading||fault||!visible)return;
    time(new Date());
    const id=window.setInterval(()=>time(new Date()),1000);return ()=>clearInterval(id);
  },[loading,fault,visible]);
  useEffect(()=>{
    if(loading||fault||saving)return;
    if(!changed){warn('');discard(doc.id);return;}
    try{writeDraft(doc,surface,revision);warn('');}
    catch(e){warn(e instanceof DOMException?'本机无法保存草稿':errorText(e));}
  },[doc,changed,revision,surface,loading,fault,saving]);
  useDirtyGuard(changed&&!!draftError);
  const select=(ids:string[],s=surface)=>{
    const usable=ids.length>1?ids.filter(id=>doc[s].some(p=>p.id===id&&movable(p))):ids;
    dispatch({type:'focus',surface:s,selected:usable.at(-1)??'',selection:usable});preview(null);
  };
  const pick=(id:string,s=surface)=>{multiMode(false);select(id?[id]:[],s);};
  const pickLayer=(id:string,append=false)=>{
    if((multiple||append)&&items.some(p=>p.id===id&&movable(p))){
      select(selection.includes(id)?selection.filter(k=>k!==id):[...selection,id]);
    }else if(!append)pick(id);
  };
  const setGroup=(list:Part[],ids:string[],group?:string)=>dispatch({type:'set',
    frame:{doc:{...doc,[surface]:list},surface,selected:ids.at(-1)??'',selection:ids},group,stamp:Date.now()});
  const commitGroup=(parts:Part[],group?:string)=>setGroup(patchParts(items,parts),parts.map(p=>p.id),group);
  const apply=(next:Design,id=selected,group?:string)=>dispatch({type:'set',frame:{doc:next,surface,selected:id},group,stamp:Date.now()});
  const setItems=(parts:Part[],id=selected,group?:string)=>apply({...doc,[surface]:parts},id,group);
  const commit=(next:Part,group?:string)=>setItems(items.map(p=>p.id===next.id?fit(next,surface):p),next.id,group);
  const patch=(props:Partial<Part>)=>{
    if(!active||active.locked&&!('locked'in props||'hidden'in props))return;
    commit({...active,...props},active.id+Object.keys(props).join());
  };
  const meta=(props:Partial<Design>)=>apply({...doc,...props},selected,'meta'+Object.keys(props).join());
  function add(thing:Part|Kind,x?:number,y?:number,dup=false){
    if(items.length>=limit[surface])return notify('此画布最多可放置 '+limit[surface]+' 个组件。','info');
    const p=typeof thing==='string'?part(thing):clonePart(thing);
    const shift=dup?14:items.length%4*10;
    const point={x:x!=null?x-p.w/2:dup?p.x+shift:(box.w-p.w)/2+shift,y:y!=null?y-p.h/2:dup?p.y+shift:(box.h-p.h)/2+shift};
    const next=x===undefined&&!dup?vacant(p,items,surface):fit({...p,...point},surface);
    setItems([...items,next],p.id);
  }
  function duplicate(){
    if(chosen.length<2){if(active)add(active,undefined,undefined,true);return;}
    if(items.length+chosen.length>limit[surface])return notify('当前画布没有足够的组件位置。','info');
    const rect=bounds(chosen),copies=chosen.map(clonePart);
    const offset=translate(copies,[],surface,rect.x+rect.w+14<=box.w?14:-14,rect.y+rect.h+14<=box.h?14:-14).parts;
    setGroup([...items,...offset],offset.map(p=>p.id));
  }
  function remove(){
    if(active&&!active.locked){const ids=new Set(chosen.length>1?chosen.map(p=>p.id):[active.id]);setItems(items.filter(p=>!ids.has(p.id)),'');}
  }
  function nudge(dx:number,dy:number){
    if(chosen.length>1)commitGroup(translate(chosen,items,surface,dx,dy).parts,'nudge:'+selection.join(':'));
    else if(active)patch({x:active.x+dx,y:active.y+dy});
  }
  const order=(delta:number)=>{
    if(!active||active.locked)return;
    const copy=items.slice(),index=copy.findIndex(p=>p.id===active.id);
    if(!copy[index+delta])return;
    [copy[index],copy[index+delta]]=[copy[index+delta],copy[index]];
    setItems(copy);
  };
  function insertBlock(block:Block,x?:number,y?:number){
    if(block.parts.length+items.length>limit[surface])return notify('组合需要 '+block.parts.length+' 个位置，当前还可放 '+(limit[surface]-items.length)+' 个。','info');
    const fresh=instantiate(block,items,surface,x,y);
    multiMode(false);setGroup([...items,...fresh],fresh.map(p=>p.id));
  }
  function saveBlock(name:string){
    try{
      const next=makeBlock(name,chosen);
      if(blocks.some(b=>b.name===next.name))throw Error('组件库已有同名组合，请换一个名称。');
      setBlocks(storeBlocks([next,...blocks]));notify('组合已存入本机组件库。','success');return true;
    }catch(e){notify(errorText(e),'error');return false;}
  }
  function forgetBlock(block:Block){
    if(!confirm('从组件库移除「'+block.name+'」？已添加到卡片的组件会保留。'))return;
    try{setBlocks(storeBlocks(blocks.filter(b=>b.id!==block.id)));}catch(e){notify(errorText(e),'error');}
  }
  function drop(e:DragEvent){
    const id=e.dataTransfer.getData(dragFormat);
    const widget=Object.hasOwn(kinds,id)?id as Kind:saved.find(p=>p.id===id);
    const bounds=holder.current?.querySelector('.studio-page-canvas')?.getBoundingClientRect();
    const block=blocks.find(b=>b.id===id);
    if(!bounds||(!widget&&!block))return;
    e.preventDefault();
    const x=(e.clientX-bounds.x)*box.w/bounds.width,y=(e.clientY-bounds.y)*box.h/bounds.height;
    if(block)insertBlock(block,x,y);else if(widget)add(widget,x,y);
  }
  function collect(p:Part,remove=false){
    try{
      const next=remove?saved.filter(v=>v.id!==p.id):[clonePart(p),...saved];
      setSaved(saveParts(next));if(!remove)notify('已存入我的组件。','success');
    }catch(e){notify(errorText(e),'error');}
  }
  function openPreview(){setCounts({});display(surface);open('preview');}
  function action(id:string){
    if(id==='back')display('preview');
    else setCounts(c=>actionState(doc.detail,c,id));
  }
  const checkForInstall=()=>{
    try{compile(doc);open('install');}catch(e){notify(errorText(e),'error');}
  };
  async function install(){
    if(busy||saving)return;
    const done=holdNavigation();pending(true);
    try{
      const bundle=compile(doc);
      const updated=await update('save_custom_card',{...bundle,expectedRevision:revision});
      if(!updated)return;
      const verified=await savedRevision(updated,doc.id,bundle.source,bundle.modules);
      setBase(doc);stamp(verified);discard(doc.id);open(null);
      notify('已保存到卡片库。同步到设备后即可独立运行。','success');
    }catch(e){notify(errorText(e),'error');}
    finally{pending(false);done();}
  }
  function openFiles(){setDrafts(allDrafts());open('files');}
  const newProject=(template:Template,where:Surface,daylight:boolean)=>{
    day(daylight);setSample(true);reset(design(template),null,'absent',where);
  };
  function loadDraftFile(draft:Draft){open(null);void load(draft.doc.id,draft);}
  function key(e:KeyboardEvent){
    if(dialog||scratch||saving||e.nativeEvent.isComposing||(e.target as HTMLElement).closest('input,textarea,select,[contenteditable=true]'))return;
    const cmd=e.ctrlKey||e.metaKey,k=e.key.toLowerCase(),step=e.shiftKey?10:1;
    if(cmd&&k==='z')dispatch({type:e.shiftKey?'redo':'undo'});
    else if(cmd&&k==='y')dispatch({type:'redo'});
    else if(cmd&&k==='a')select(items.filter(movable).map(p=>p.id));
    else if(cmd&&k==='d')duplicate();
    else if(cmd&&k==='s')checkForInstall();
    else if(k==='escape')pick('');
    else if(!active||active.locked)return;
    else if(k==='delete'||k==='backspace')remove();
    else if(k==='arrowleft'||k==='arrowright')nudge(k==='arrowleft'?-step:step,0);
    else if(k==='arrowup'||k==='arrowdown')nudge(0,k==='arrowup'?-step:step);
    else return;
    e.preventDefault();e.stopPropagation();
  }
  const [confirmRemove,askRemove]=useState('');
  if(loading)return <p className="muted" role="status">正在打开设计稿…</p>;
  if(fault)return <div className="studio-fault"><p>{fault}</p><button className="button" onClick={()=>navigate('cards')}>返回卡片库</button>{cardId&&<button className="button primary" onClick={()=>editCard(app.cards.find(c=>c.manifest.id===cardId))}>使用代码编辑器</button>}</div>;
  const widgetProps={surface,items:sceneDoc[surface],select,selection,multiple,scene,snap,editing:true,preview,commit:commitGroup,action,motion:settings.appearance?.motion};
  const buttonText=isNew?'安装卡片':'更新卡片';
  const render=(where:Surface)=>draw(doc,where,data,light,settings.timeZone,counts,tick);
  return <div className="studio" onKeyDown={key}>
    <PageActions>
      <button className="button" onClick={openPreview}><Play size={15}/>预览</button>
      <button className="button primary" disabled={busy||saving||(!changed&&!isNew)} onClick={checkForInstall}><Plus size={15}/>{buttonText}</button>
    </PageActions>
    <div className="studio-toolbar">
      <div className="studio-name"><button title="新建或打开草稿" aria-label="打开设计稿" onClick={openFiles} disabled={!!draftError}><FolderOpen/><ChevronDown/></button>
        <input aria-label="卡片名称" value={doc.name} onChange={e=>meta({name:e.target.value})} maxLength={48}/>
      </div>
      <SurfaceChoice value={surface} change={s=>pick('',s)}/>
      <div className="studio-actions">
        <button aria-label="撤销" title="撤销 · Ctrl Z" disabled={!state.past.length} onClick={()=>dispatch({type:'undo'})}><Undo2/></button>
        <button aria-label="重做" title="重做 · Ctrl Shift Z" disabled={!state.future.length} onClick={()=>dispatch({type:'redo'})}><Redo2/></button>
        <i/>
        <button aria-label="多选组件" title="多选组件 · 也可按 Shift 点选或在空白处框选" aria-pressed={multiple} onClick={()=>multiMode(!multiple)}><BoxSelect/></button>
        <button aria-label="自动吸附" title="自动吸附 · 按住 Alt 暂停" aria-pressed={snap} onClick={()=>magnet(!snap)}><Magnet/></button>
        <button aria-label="切换画布明暗" disabled={doc.theme!=='system'} title={doc.theme!=='system'?'在卡片属性中设置为跟随实体屏':light?'预览深色':'预览浅色'} onClick={()=>day(!light)}>{(doc.theme==='system'?light:doc.theme==='light')?<Moon/>:<Sun/>}</button>
        <button aria-label="另存副本" title="另存为新的卡片" disabled={!!draftError} onClick={()=>reset(copyOf(doc),null,'absent',surface)}><Copy/></button>
        {desktopRuntime&&!isNew&&!changed&&<button aria-label="导出卡包" title="导出卡包" onClick={()=>void exportCard(doc.id)}><Upload/></button>}
      </div>
    </div>
    <div className="studio-main">
      <Palette blocks={blocks} insert={insertBlock} forgetBlock={forgetBlock} items={items} saved={saved} selection={selection} pick={pickLayer} add={add} forget={p=>collect(p,true)} motion={settings.appearance?.motion}/>
      <div className="studio-stage">
        <div className="studio-caption"><span>{box.w} × {box.h}</span>
          <select aria-label="预览数据" value={sample?'sample':'current'} onChange={e=>setSample(e.target.value==='sample')}>
            <option value="sample">示例数据</option><option value="current">{app.data.demo?'演示快照':'当前数据'}</option>
          </select>
        </div>
        <div className="studio-holder" ref={holder} tabIndex={0} role="group" aria-label="编辑画布" onPointerDownCapture={e=>{holder.current?.focus({preventScroll:true});if(e.target===e.currentTarget)pick('');}}
          onDragOver={e=>{if(e.dataTransfer.types.includes(dragFormat)){e.preventDefault();e.dataTransfer.dropEffect='copy';}}} onDrop={drop}>
          <Canvas key={surface} {...widgetProps}/>
        </div>
        <div className="studio-caption"><span className={draftError||warning?'danger-text':''} role="status">{draftError||warning||(changed?'草稿已存本机':isNew?'新设计稿':'已安装')}</span>
          <button title="卡片属性" onClick={()=>pick('')}><Grid2X2/>{items.length} / {limit[surface]}</button>
        </div>
      </div>
      {chosen.length>1?<SelectionPanel key={selection.join(':')} save={saveBlock} parts={sceneDoc[surface].filter(p=>selection.includes(p.id)&&movable(p))} commit={commitGroup}
        clear={()=>pick('')} duplicate={duplicate} remove={remove} only={pick} canCopy={items.length+chosen.length<=limit[surface]}/>:
      <Properties doc={doc} surface={surface} item={active} light={light} patch={patch} meta={meta} duplicate={duplicate} remove={remove} order={order}
        clear={()=>pick('')} bookmark={()=>{if(active)collect(active);}}/>}
    </div>
    {dialog==='preview'&&<Modal title={doc.name||'卡片预览'} onClose={()=>open(null)} wide className="studio-preview-dialog">
      <div className="studio-preview-switch"><SurfaceChoice value={previewSurface} change={display}/><span>{sample?'示例数据':app.data.demo?'演示快照':'当前数据'}</span></div>
      <div className="studio-simulation">
        {previewSurface==='preview'?<button className="studio-sample-card" aria-label="进入详情" onClick={()=>display('detail')}><Scene scene={render('preview')}/></button>:
          <Canvas {...widgetProps} scene={render('detail')} surface="detail" items={doc.detail} editing={false}/>}
      </div>
    </Modal>}
    {dialog==='install'&&<Modal title={buttonText} subtitle={doc.name+' · v'+doc.version} onClose={()=>{if(!saving)open(null);}} className="studio-install-dialog">
      <div className="form-body"><div className="studio-proof"><Scene scene={render('preview')}/><Scene scene={render('detail')}/></div>
        <div><strong>数据权限</strong><AccessList list={permissions(doc)} previous={app.cards.find(c=>c.manifest.id===doc.id)?.manifest.permissions}/></div>
        <p className="field-help">{isNew?'安装后会在本机启用这张卡片。':'更新后保留当前启用状态和桌面位置。'}点击「同步到设备」发送到实体屏。</p>
        <div className="modal-actions"><button className="button" disabled={saving} onClick={()=>open(null)}>返回编辑</button>
          <button className="button primary" disabled={busy||saving} onClick={()=>void install()}><Check size={15}/>{saving?'校验中…':isNew?'确认安装':'确认更新'}</button></div>
      </div>
    </Modal>}
    {dialog==='files'&&<Modal title="新建或打开卡片" wide className="studio-projects" onClose={()=>{open(null);askRemove('');}}>
      <div className="studio-files">
        <Templates data={app.data} zone={settings.timeZone} light={light} create={newProject} time={tick}/>
        {drafts.length>0&&<><h3>本机草稿</h3><div className="studio-drafts">{drafts.map(d=><div key={d.doc.id}>
          <button onClick={()=>loadDraftFile(d)}><span>{d.doc.name}</span><small>{new Date(d.updated).toLocaleString()}</small></button>
          <button title="删除草稿" aria-label={'删除草稿 '+d.doc.name} onClick={()=>{
            if(confirmRemove!==d.doc.id){askRemove(d.doc.id);return;}
            discard(d.doc.id);setDrafts(allDrafts());askRemove('');
            if(doc.id===d.doc.id){const original=base??design('pulse');reset(original,original,base?revision:'absent');}
          }}>{confirmRemove===d.doc.id?'确认移除':<Trash2 size={16}/>}</button>
        </div>)}</div></>}
        <div className="modal-actions"><button className="button" onClick={()=>navigate('cards')}>查看已安装卡片</button></div>
      </div>
    </Modal>}
  </div>;
}
