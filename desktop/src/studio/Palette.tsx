import type {Block} from './blocks';
import {useState} from 'react';
import {Activity,CalendarRange,ChartLine,ChartNoAxesCombined,CalendarClock,CalendarFold,ChartColumnStacked,ChartSpline,Grid3X3,PlusSquare,AlignLeft,ChartNoAxesColumn,CalendarDays,Clock3,Hash,Image,Layers3,LockKeyhole,EyeOff,Minus,Monitor,MousePointerClick,Square,Type,X} from 'lucide-react';
import {kinds,title,type Kind,type Part} from './model';
import {useReflow} from '../motion';
import type {ScreenAppearance} from '../types';

const icons={text:Type,metric:Hash,clock:Clock3,date:CalendarDays,progress:AlignLeft,bars:ChartNoAxesColumn,sparkline:Activity,icon:Image,rect:Square,line:Minus,counter:MousePointerClick,trace:ChartSpline,monitor:ChartLine,week:CalendarRange,month:CalendarFold,dayline:CalendarClock,tracker:PlusSquare,mix:ChartColumnStacked,daily:ChartNoAxesCombined,year:Grid3X3};
export const dragFormat='application/x-dsc-studio-widget';
interface Props {
  blocks:Block[];insert:(b:Block)=>void;forgetBlock:(b:Block)=>void;
  items:Part[];saved:Part[];selection:string[];pick:(id:string,append?:boolean)=>void;add:(what:Kind|Part)=>void;
  forget:(p:Part)=>void;motion?:ScreenAppearance['motion'];
}
export default function Palette({items,saved,blocks,insert,forgetBlock,selection,pick,add,forget,motion}:Props){
  const [layers,show]=useState(false);
  const ref=useReflow<HTMLDivElement>(items.map(it=>it.id).join()+layers,motion);
  return <div className="studio-library">
    <div className="studio-segments"><button aria-pressed={!layers} onClick={()=>show(false)}><Monitor/>组件</button><button aria-pressed={layers} onClick={()=>show(true)}><Layers3/>图层</button></div>
    {layers?<div ref={ref} className="studio-layers">
      {items.slice().reverse().map(p=>{
        const Icon=icons[p.kind];
        return <button key={p.id} data-motion-key={p.id} aria-pressed={selection.includes(p.id)} onClick={e=>pick(p.id,e.shiftKey||e.metaKey||e.ctrlKey)}><Icon/><span>{title(p)||kinds[p.kind]}</span>{p.locked&&<LockKeyhole/>}{p.hidden&&<EyeOff/>}</button>;
      })}
      {!items.length&&<small>还没有图层</small>}
    </div>:<>
      {blocks.length>0&&<div className="studio-favorites studio-blocks"><h3>我的组合</h3>{blocks.map(b=><div key={b.id}>
        <button draggable title={b.name+' · '+b.parts.length+' 个组件'} onDragStart={e=>{e.dataTransfer.effectAllowed='copy';e.dataTransfer.setData(dragFormat,b.id);}} onClick={()=>insert(b)}><Layers3/><span>{b.name}</span></button>
        <button title="移除组合" aria-label={'移除组合 '+b.name} onClick={()=>forgetBlock(b)}><X/></button></div>)}</div>}
      <div className="studio-widgets">{(Object.keys(kinds) as Kind[]).map(k=>{
        const Icon=icons[k];
        return <button key={k} draggable onDragStart={e=>{e.dataTransfer.setData(dragFormat,k);e.dataTransfer.effectAllowed='copy';}} onClick={()=>add(k)}><Icon/>{kinds[k]}</button>;
      })}</div>
      {saved.length>0&&<div className="studio-favorites"><h3>我的组件</h3>{saved.map(p=>{
        const Icon=icons[p.kind];
        return <div key={p.id}><button draggable onDragStart={e=>{e.dataTransfer.effectAllowed='copy';e.dataTransfer.setData(dragFormat,p.id);}} onClick={()=>add(p)}><Icon/><span>{title(p)||kinds[p.kind]}</span></button>
          <button title="移出组件库" aria-label={'移除收藏 '+title(p)} onClick={()=>forget(p)}><X/></button></div>;
      })}</div>}
    </>}
  </div>;
}
