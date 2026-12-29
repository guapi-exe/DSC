import { useEffect, useRef, useState } from 'react';
import { Maximize2, X } from 'lucide-react';
import { useDesk } from '../context';
import { useWindowVisible } from '../visibility';
import { command } from '../bridge';
import type { CardScene } from '../types';
import { ServiceCanvas } from './ServiceCanvas';

const formats = [
  {label:'桌面', width:548, height:322, surface:'preview'},
  {label:'横屏', width:1024, height:768, surface:'detail'},
  {label:'竖屏', width:768, height:1024, surface:'detail'},
];

/** Always render the screen's saved snapshot; draft credentials stay out of the renderer. */
export default function ServicePreview({id,title,revision,dirty}:{id:string;title:string;revision:string;dirty:boolean}) {
  const {app,deviceSettings:{theme}}=useDesk();
  const [index,setIndex]=useState(0);
  const [result,setResult]=useState<{key:string;scene?:CardScene;error?:string}>();
  const [expanded,setExpanded]=useState(false);
  const view=useRef<Record<string,unknown>>({});
  const request=useRef(0);
  const positions=useRef<Record<string,Record<string,number>>>({});
  const [,repaint]=useState(0);
  const loading=useRef(0);
  const [message,setMessage]=useState('');
  const dialog=useRef<HTMLDialogElement>(null);
  const visible=useWindowVisible();
  const {width,height,surface}=formats[index];
  const key=[id,index,theme].join('/');
  // Action state lives only in this preview, even when a real device is paired.
  const offsets=positions.current[key]??(positions.current[key]={});
  async function draw(action?:string,scrolling=false){
    const current=++request.current;
    loading.current=scrolling?current:0;
    if(action==='back'){view.current={};setIndex(0);return;}
    try{
      const res=await command<{scene:CardScene;view:Record<string,unknown>}>('preview_service',{id,width,height,surface,theme,offsets:{...offsets},view:index?view.current:{},action:action??null});
      if(request.current!==current)return;
      if(index)view.current=res.view;
      loading.current=0;
      const w=res.scene.scroll;
      if(w){
        const y=Math.min(w.extent-w.height,offsets[w.key]??w.offset);
        offsets[w.key]=y;
        if(scrolling&&(y<w.minOffset||y>w.maxOffset))void draw(undefined,true);
      }
      setResult({key,scene:res.scene});setMessage('');
    }catch{
      if(request.current!==current)return;
      loading.current=0;
      if(action)setMessage('数据已更新，请重新选择');else setResult({key,error:'预览暂不可用'});
    }
  }
  useEffect(()=>{
    if(visible)void draw();
    return ()=>{request.current++;};
  },[key,id,theme,revision,visible,width,height,surface]);
  const scene=result?.key===key&&result.scene;
  const lane=scene&&scene.scroll;
  const offset=lane?offsets[lane.key]??lane.offset:0;
  const image=scene?<ServiceCanvas card={app.cards.find(c=>c.manifest.id===id)} scene={scene} label={title+formats[index].label+'预览'}
    offset={offset} select={action=>void draw(action)} move={y=>{
      if(!lane||offsets[lane.key]===y)return;
      offsets[lane.key]=y;repaint(i=>i+1);
      if(!loading.current&&(y<lane.minOffset||y>lane.maxOffset))void draw(undefined,true);
    }}/>:<span role="status">{result?.key===key&&result.error||'正在读取预览…'}</span>;
  const tabs=<div className="cs-format" aria-label="预览尺寸">{formats.map(({label},i)=><button key={label} aria-pressed={i===index} onClick={()=>{if(i===0)view.current={};setIndex(i);setMessage('');}}>{label}</button>)}</div>;
  return <section className="cs-preview" aria-label="预览已保存的卡片">
    <div className="cs-view-head"><h3>屏幕预览</h3>{tabs}<button className="icon-button" aria-label="放大预览" disabled={!scene} onClick={()=>{setExpanded(true);dialog.current?.showModal();}}><Maximize2 size={16}/></button></div>
    <div className={'cs-stage cs-format-'+index} style={{aspectRatio:`${width}/${height}`}}>{image}</div>
    {message&&<p role="status">{message}</p>}
    {dirty&&<p className="cs-hint">预览为上次保存的配置</p>}
    <dialog onClose={()=>setExpanded(false)} ref={dialog} className="cs-enlarged" aria-label={title+'预览'} onClick={e=>{if(e.target===dialog.current)dialog.current?.close();}}>
      {expanded&&<><div className="cs-view-head"><h3>{title}</h3>{tabs}<button className="icon-button" aria-label="关闭预览" onClick={()=>dialog.current?.close()}><X size={18}/></button></div>
      <div className="cs-stage" style={{aspectRatio:`${width}/${height}`,width:`min(${width}px, 84vw, ${76*width/height}vh)`}}>{image}</div></>}
    </dialog>
  </section>;
}
