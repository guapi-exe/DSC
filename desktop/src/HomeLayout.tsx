import {useEffect,useState} from 'react';
import {ChevronLeft,ChevronRight,GripVertical,ArrowUp,ArrowDown,Monitor} from 'lucide-react';
import {command} from './bridge';
import {useWindowVisible} from './visibility';
import {CardIcon,Modal,errorText} from './ui';
import Scene from './Scene';
import {tilePlan,type Span} from './tilePlan';
import type {CardScene,InstalledCard,DeviceSettings} from './types';
import './home-layout.css';

type LayoutProps={cards:InstalledCard[];all:InstalledCard[];settings:DeviceSettings;portrait:boolean;
  close:()=>void;apply:(patch:Partial<DeviceSettings>)=>void};
export function LayoutEditor({cards,all,settings,portrait,close,apply}:LayoutProps){
  const [mode,setMode]=useState(settings.layout);
  const [order,setOrder]=useState(()=>cards.map(c=>c.manifest.id));
  const [spans,setSpans]=useState(settings.cardSpans??{});
  const [selected,setSelected]=useState(settings.activeCardId);
  const sorted=order.flatMap(id=>cards.filter(c=>c.manifest.id===id));
  const plan=tilePlan(sorted,spans,portrait),grid=mode==='grid';
  const page=grid?plan.pageFor(selected):Math.max(0,order.indexOf(selected));
  const pages=grid?plan.pages:order.length;
  function move(id:string,to:number){
    const list=[...order],from=list.indexOf(id);if(from<0||to<0||to>=list.length||to===from)return;
    list.splice(from,1);list.splice(to,0,id);setOrder(list);setSelected(id);
  }
  function step(delta:number){const id=grid?plan.first(page+delta):order[(page+pages+delta)%pages];if(id)setSelected(id);}
  function done(){
    const ids=sorted.map(c=>c.manifest.id);
    if(!ids.length)return;
    apply({layout:mode,activeCardId:ids.includes(selected)?selected:ids[0],cardSpans:spans,
      cardOrder:[...ids,...all.map(c=>c.manifest.id).filter(id=>!ids.includes(id))]});close();
  }
  const resize=(id:string,span:Span)=>{setSpans({...spans,[id]:span});setSelected(id);};
  return <Modal title="桌面布局" className="layout-dialog" wide onClose={close}>
    <div className="layout-content">
      <section className="layout-stage">
        <div className="desk-segments" role="group" aria-label="布局类型">
          <button type="button" aria-pressed={!grid} onClick={()=>setMode('single')}>单卡</button>
          <button type="button" aria-pressed={grid} onClick={()=>setMode('grid')}>多卡</button>
        </div>
        <div className="layout-map" data-tall={portrait} style={{aspectRatio:'1024 / '+plan.height}}>
          {plan.tiles.filter(t=>grid?t.page===page:t.id===selected).map(t=>{
            const c=cards.find(item=>item.manifest.id===t.id)!;
            return <button type="button" key={t.id} data-active={selected===t.id} onClick={()=>setSelected(t.id)} draggable
              onDragStart={e=>e.dataTransfer.setData('application/x-dsc-card',t.id)} onDragOver={e=>e.preventDefault()}
              onDrop={e=>{e.preventDefault();move(e.dataTransfer.getData('application/x-dsc-card'),order.indexOf(t.id));}}
              style={grid?{left:t.x/10.24+'%',top:t.y/plan.height*100+'%',width:t.w/10.24+'%',height:t.h/plan.height*100+'%'}:{left:'16%',width:'68%',height:'55%',top:'18%'}}>
              <CardIcon card={c}/><span>{c.manifest.name}</span></button>;
          })}
          <div className="layout-dock"/>
        </div>
        <div className="layout-pages"><button type="button" className="icon-button" disabled={pages<2} onClick={()=>step(-1)} aria-label="上一页"><ChevronLeft size={16}/></button>
          <span>{page+1} / {pages}</span><button type="button" className="icon-button" disabled={pages<2} onClick={()=>step(1)} aria-label="下一页"><ChevronRight size={16}/></button>
        </div>
      </section>
      <section className="layout-order" aria-label="排列与尺寸">
        {sorted.map((card,i)=>{const id=card.manifest.id,name=card.manifest.name;return <div key={id} data-selected={selected===id} draggable
          onDragStart={e=>e.dataTransfer.setData('application/x-dsc-card',id)} onDragOver={e=>e.preventDefault()}
          onDrop={e=>{e.preventDefault();move(e.dataTransfer.getData('application/x-dsc-card'),i);}}>
            <button type="button" className="layout-pick" onClick={()=>setSelected(id)}><GripVertical size={16}/><span>{name}</span></button>
            {grid&&<div className="desk-segments" role="group" aria-label={name+'尺寸'}>{([1,2,4] as const).map(s=><button key={s} type="button" aria-pressed={(spans[id]??1)===s} onClick={()=>resize(id,s)}>{s===1?'小卡':s===2?'整行':'整页'}</button>)}</div>}
            <button type="button" className="icon-button" disabled={!i} aria-label={'上移'+name} onClick={()=>move(id,i-1)}><ArrowUp size={15}/></button>
            <button type="button" className="icon-button" disabled={i===sorted.length-1} aria-label={'下移'+name} onClick={()=>move(id,i+1)}><ArrowDown size={15}/></button>
          </div>})}
      </section>
    </div>
    <div className="layout-footer"><span>{portrait?'竖屏按单列排列，横屏保留原尺寸。':'拖动排序，选中卡片所在页作为首页。'}</span>
      <button type="button" className="text-button" onClick={close}>取消</button>
      <button type="button" className="layout-done" onClick={done} disabled={!cards.length}>应用布局</button>
    </div>
  </Modal>;
}

export function LiveHome({deviceId}:{deviceId:string}){
  const visible=useWindowVisible();
  const [frame,setFrame]=useState<CardScene|null>(null),[error,setError]=useState('');
  useEffect(()=>{
    let running=true,timer=0;
    async function tick(){
      try{
        const next=await command<CardScene>('get_home_frame');if(!running)return;
        setFrame(next);setError('');
      }catch(e){if(running){setFrame(null);setError(errorText(e));}}
      if(running)timer=window.setTimeout(tick,1000);
    }
    setFrame(null);setError('');if(visible)void tick();
    return()=>{running=false;window.clearTimeout(timer);};
  },[visible,deviceId]);
  return frame?<Scene scene={frame} label="设备实时主页"/>:<div className="live-empty" role="status"><Monitor size={23}/>{error||'读取屏幕…'}</div>;
}
