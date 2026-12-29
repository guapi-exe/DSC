import { RollingValue } from '../RollingValue';
import {useCallback,useEffect,useMemo,useRef,useState} from 'react';
import {Archive,ArchiveRestore,Check,CheckSquare2,Edit3,FileText,Pin,Plus,RefreshCw,Search,Trash2,X} from 'lucide-react';
import {command,desktopRuntime} from '../bridge';
import {useDesk,useDirtyGuard} from '../context';
import PageActions from '../PageActions';
import {errorText,Modal} from '../ui';
import type {Note,NotesAction,NotesSnapshot} from '../../../protocol/notes';
import '../notes.css';

const filters=[['all','全部'],['pinned','置顶'],['tasks','待办'],['archive','归档']] as const;
const colors=[['gray','常规'],['blue','蓝色'],['amber','暖黄'],['green','绿色']] as const;
const size=(s:string)=>new TextEncoder().encode(s).length;
const copy=(n:Note)=>JSON.parse(JSON.stringify(n)) as Note;
export default function NotesPage(){
 const {app,connect,notify,guardNavigation}=useDesk();
 const online=desktopRuntime&&!app.demoMode&&app.device.connected;
 const paired=desktopRuntime&&!app.demoMode&&!!app.device.id;
 const [record,setRecord]=useState<NotesSnapshot|null>(null),[error,setError]=useState('');
 const [busy,setBusy]=useState(false),[query,setQuery]=useState(''),[filter,setFilter]=useState<string>('all');
 const [selected,setSelected]=useState(''),[draft,setDraft]=useState<Note|null>(null),[baseNote,setBaseNote]=useState<Note|null>(null);
 const [deleting,setDeleting]=useState<Note|null>(null);const reading=useRef(false),generation=useRef(0),locked=useRef(false);
 const read=useCallback(async()=>{
  if(!paired||reading.current||locked.current)return;reading.current=true;const id=generation.current;
  try{const v=await command<NotesSnapshot>('device_notes_state',{deviceId:app.device.id});if(id===generation.current){setRecord(v);setError('');}}
  catch(e){if(id===generation.current)setError(errorText(e));}finally{if(id===generation.current)reading.current=false;}
 },[paired,online,app.device.id]);
 useEffect(()=>{void read();const t=window.setInterval(()=>{if(!document.hidden)void read();},3000);return()=>{generation.current++;reading.current=false;window.clearInterval(t);};},[read]);
 useEffect(()=>{setRecord(null);setDraft(null);setSelected('');},[app.device.id]);
 useDirtyGuard(!!draft,app.device.id);
 const list=useMemo(()=>[...(record?.notes??[])].filter(n=>{
  const category=filter==='archive'?n.archived:!n.archived&&(filter==='all'||filter==='pinned'&&n.pinned||filter==='tasks'&&n.kind==='checklist');
  return category&&[n.title,n.body,...n.tasks.map(t=>t.text)].join('\n').toLocaleLowerCase().includes(query.toLocaleLowerCase());
 }).sort((a,b)=>Number(b.pinned)-Number(a.pinned)||(b.updatedAt??'').localeCompare(a.updatedAt??'')),[record,filter,query]);
 const note=draft??list.find(n=>n.id===selected)??list[0];
 const currentNote=record?.notes.find(n=>n.id===draft?.id)??null;
 const conflict=!!draft&&!!baseNote&&JSON.stringify(currentNote)!==JSON.stringify(baseNote);
 const valid=!!draft&&!!draft.title.trim()&&size(draft.title.trim())<=96&&size(draft.body)<=4096&&draft.tasks.every(t=>!!t.text.trim()&&size(t.text.trim())<=160);
 const change=(patch:Partial<Note>)=>setDraft(n=>n?{...n,...patch}:n);
 async function act(action:NotesAction,save=false){
  if(locked.current)return;locked.current=true;generation.current++;reading.current=false;setBusy(true);setError('');
  const id=action.type==='note.upsert'?action.note.id:action.noteId;
  const expected=save?baseNote:action.type==='note.remove'?deleting:record?.notes.find(n=>n.id===id);
  try{
   const value=await command<NotesSnapshot>('device_notes_action',{deviceId:app.device.id,action:{...action,expectedNote:expected}});
   setRecord(value);setDeleting(null);
   if(save){
    setDraft(null);setBaseNote(null);setSelected(id);setQuery('');
    setFilter(action.type==='note.upsert'&&action.note.archived?'archive':'all');
    notify(value.pendingIds?.includes(id)?'便签已保存，等待同步。':'便签已保存。','success');
   }
  }
  catch(e){setError(errorText(e));}finally{locked.current=false;setBusy(false);}
 }
 function add(){guardNavigation(()=>{setBaseNote(null);setDraft({id:'note-'+crypto.randomUUID(),title:'',body:'',kind:'note',color:'gray',pinned:false,archived:false,tasks:[]});});}
 function edit(){if(!note)return;setBaseNote(copy(note));setDraft(copy(note));setSelected(note.id);}
 const done=note?.tasks.filter(t=>t.done).length??0;
 const editable=paired&&!!record?.writable&&!busy;
 const addAllowed=editable&&record.notes.length<record.limits.notes;
 const openFilter=(id:string)=>{if(filter!==id)guardNavigation(()=>{setDraft(null);setFilter(id);setSelected('');});};
 const emptyText=query?'没有匹配的便签':!online&&record?'设备未连接，显示最近缓存':!record?(error?'暂时无法读取便签':'正在读取便签'):filter==='archive'?'暂无归档便签':filter==='pinned'?'暂无置顶便签':filter==='tasks'?'暂无待办清单':'暂无便签';
 const validation=draft&&(!draft.title.trim()?'填写标题后可同步。':size(draft.title.trim())>96?'标题超过 96 字节，请缩短标题。':size(draft.body)>4096?'正文超过 4096 字节，可拆分为多条便签。':!valid?'请填写待办内容，每项最多 160 字节。':'');
  const saveAction=draft?{type:'note.upsert' as const,note:{...draft,title:draft.title.trim(),tasks:draft.tasks.map(t=>({...t,text:t.text.trim()}))},expectedNote:baseNote,createOnly:!baseNote}:null;
 return <div className="notes-workspace">
  <PageActions>{draft?<><button className="button" disabled={busy} onClick={()=>setDraft(null)}>取消编辑</button><button className="button primary has-changes" disabled={!editable||!valid||!saveAction} onClick={()=>saveAction&&void act(saveAction,true)}><RefreshCw size={14}/>{online?'同步到设备':'加入同步队列'}</button></>:<button className="button primary" disabled={!addAllowed} onClick={add}><Plus size={15}/>新建便签</button>}</PageActions>
  {!online&&<div className="notes-notice"><span>{record?'离线编辑，重连后自动同步。':'首次连接后可在这里离线编辑便签。'}</span><button className="button" onClick={connect}>连接设备</button></div>}
  {error&&<div className="notes-notice" role="alert"><span>{error}</span><button className="button" disabled={busy} onClick={()=>void read()}>重新读取</button></div>}
  {record?.warnings.map(w=><p className="notes-notice" role="alert" key={w}>{w}</p>)}
  {conflict&&<div className="notes-notice" role="status"><span>屏幕端已修改这条便签。保存时会合并修改，冲突内容另存一份。</span><button className="button" onClick={()=>guardNavigation(()=>setDraft(null))}>查看屏幕版本</button></div>}
  <div className="notes-filters" role="group" aria-label="便签分类">
   {filters.map(([id,label])=><button key={id} aria-pressed={filter===id} onClick={()=>openFilter(id)}>{label}</button>)}
  </div>
  <div className="notes-layout">
   <aside className="notes-index" aria-label="便签列表">
    <label className="notes-search"><Search size={15}/><input aria-label="搜索便签" placeholder="搜索标题、正文或待办" value={query} onChange={e=>setQuery(e.target.value)}/>{query&&<button aria-label="清除搜索" onClick={()=>setQuery('')}><X size={13}/></button>}</label>
    <div className="notes-index-caption"><span>便签列表</span><span>{list.length}</span></div>
    <div className="notes-index-scroll">{list.map(n=><button className="notes-index-item" key={n.id} aria-pressed={note?.id===n.id} onClick={()=>guardNavigation(()=>{setDraft(null);setSelected(n.id);})}>
     <span className="notes-index-heading"><i data-color={n.color}/><strong>{n.title}</strong>{n.pinned&&<Pin size={12} aria-label="置顶"/>}</span>
     <span className="notes-excerpt">{n.kind==='checklist'?(n.tasks.find(t=>!t.done)?.text||(n.tasks.length?'待办已完成':'暂无待办')):(n.body||'暂无正文')}</span>
     <span className="notes-index-meta">{n.kind==='checklist'?<><CheckSquare2 size={12}/><RollingValue text={n.tasks.filter(t=>t.done).length}/> / <RollingValue text={n.tasks.length}/></>:<><FileText size={12}/>文字</>}<time>{(n.updatedAt??'').slice(0,10)}</time></span>
    </button>)}</div>
   </aside>
   <section className="notes-paper" aria-label="便签内容">
    {!note?<div className="notes-empty"><FileText size={30} strokeWidth={1.4}/><h2>{emptyText}</h2>{query?<button className="text-button" onClick={()=>setQuery('')}>清除搜索</button>:filter==='all'&&addAllowed?<p>点击右上角「新建便签」开始记录。</p>:null}</div>:<>
     <header className="notes-paper-tools">
      <span>{note.kind==='checklist'?<CheckSquare2 size={15}/>:<FileText size={15}/>} {draft?'正在编辑':note.kind==='checklist'?'待办清单':'文字便签'}{note.archived&&<small>已归档</small>}</span>
      {!draft&&<div><button className="notes-edit" disabled={!editable} aria-label="编辑便签" onClick={edit}><Edit3 size={14}/>编辑</button>
       <button className="icon-button" title={note.pinned?'取消置顶':'置顶便签'} aria-label={note.pinned?'取消置顶':'置顶便签'} aria-pressed={note.pinned} disabled={!editable} onClick={()=>void act({type:'note.pin',noteId:note.id,value:!note.pinned})}><Pin size={15}/></button>
       <button className="icon-button" title={note.archived?'恢复便签':'归档便签'} aria-label={note.archived?'恢复便签':'归档便签'} disabled={!editable} onClick={()=>void act({type:'note.archive',noteId:note.id,value:!note.archived})}>{note.archived?<ArchiveRestore size={15}/>:<Archive size={15}/>}</button>
       <button className="icon-button" title="删除便签" aria-label="删除便签" disabled={!editable} onClick={()=>setDeleting(note)}><Trash2 size={15}/></button></div>}
     </header>
     <div className="notes-content" key={note.id}>
      {draft?<>
       <input autoFocus className="notes-title-input" aria-label="便签标题" placeholder="便签标题" maxLength={96} value={draft.title} onChange={e=>change({title:e.target.value})}/>
       <div className="notes-editor-options"><div className="notes-type" role="group" aria-label="便签类型">{(['note','checklist'] as const).map(kind=><button key={kind} aria-pressed={draft.kind===kind} onClick={()=>change({kind})}>{kind==='note'?'文字':'待办'}</button>)}</div><div className="notes-colors" role="group" aria-label="标记颜色">{colors.map(([color,label])=><button key={color} data-color={color} title={label} aria-label={label} aria-pressed={draft.color===color} onClick={()=>change({color})}>{draft.color===color&&<Check size={13}/>}</button>)}</div></div>
       {draft.kind==='note'?<textarea className="notes-body-input" aria-label="便签正文" placeholder="写下正文…" value={draft.body} maxLength={4096} onChange={e=>change({body:e.target.value})}/>:<div className="notes-task-editor">
        {draft.tasks.map((task,i)=><div key={task.id}><button className="notes-check" aria-label={'标记第 '+(i+1)+' 项'} aria-pressed={task.done} onClick={()=>change({tasks:draft.tasks.map(t=>t.id===task.id?{...t,done:!t.done}:t)})}>{task.done&&<Check size={13}/>}</button><input aria-label={'待办 '+(i+1)} placeholder="待办内容" maxLength={160} value={task.text} onChange={e=>change({tasks:draft.tasks.map(t=>t.id===task.id?{...t,text:e.target.value}:t)})}/><button className="icon-button" aria-label={'移除第 '+(i+1)+' 项'} onClick={()=>change({tasks:draft.tasks.filter(t=>t.id!==task.id)})}><X size={14}/></button></div>)}
        <button className="notes-edit" disabled={draft.tasks.length>=(record?.limits.tasks??16)} onClick={()=>change({tasks:[...draft.tasks,{id:'task-'+crypto.randomUUID(),text:'',done:false}]})}><Plus size={14}/>添加待办</button></div>}
      </>:<>
       <h2 className="notes-heading">{note.title}</h2>
       <div className="notes-document-meta"><i data-color={note.color}/>{note.pinned&&<span>置顶</span>}{note.updatedAt&&<time>更新于 {note.updatedAt.slice(0,10)}</time>}</div>
       {note.kind==='note'?<div className="notes-body">{note.body||'暂无正文'}</div>:<>
        <div className="notes-progress"><span>{done} / {note.tasks.length} 已完成</span><progress aria-label="待办完成进度" max={note.tasks.length||1} value={done}/></div>
        <div className="notes-tasks">{note.tasks.map(t=><button key={t.id} aria-pressed={t.done} disabled={!editable} onClick={()=>void act({type:'task.toggle',noteId:note.id,taskId:t.id,done:!t.done})}><span className="notes-check">{t.done&&<Check size={13}/>}</span><span>{t.text}</span></button>)}{!note.tasks.length&&<p>暂无待办事项</p>}</div></>}
      </>}
     </div>
     <footer className="notes-paper-footer"><span>{draft?(validation||'正在编辑'):record?.pendingIds?.includes(note.id)?'等待同步':online?'已同步':'离线缓存'}</span><span>{note.kind==='note'?Array.from(note.body).length+' 字':note.tasks.length+' 项待办'}</span></footer>
    </>}
   </section>
  </div>
  {deleting&&<Modal title="删除这条便签？" className="notes-delete-modal" onClose={()=>setDeleting(null)}><div className="notes-delete-body"><p>「{deleting.title}」将从设备删除。需要保留时可先归档。</p><div className="modal-actions"><button className="button" disabled={busy} onClick={()=>setDeleting(null)}>取消</button><button className="button danger-button" disabled={busy} onClick={()=>void act({type:'note.remove',noteId:deleting.id})}>删除便签</button></div></div></Modal>}
 </div>;
}
