import {ArrowUpRight, LayoutGrid, Monitor} from 'lucide-react';
import type {ExtensionPackage} from '../../../protocol/extensions';
import usage from '../../../examples/extensions/token-stats.dsc.json';
import device from '../../../examples/extensions/panel-health.dsc.json';
import clock from '../../../examples/extensions/day-clock.dsc.json';
import counter from '../../../examples/extensions/counter-card.dsc.json';
import './starter-shelf.css';

const starters=[usage,device,clock,counter] as ExtensionPackage[];

// Schematic thumbnails only. Opening a template creates an unsaved copy.
function Thumbnail({id}:{id:string}) {
  if(id==='token-stats')return <svg viewBox="0 0 168 84" aria-hidden="true">
    {[18,25,16,38,24,33,54,41,29,47,62,42,55,38,31].map((h,i)=>
      <rect key={i} x={10+i*10} y={74-h} width="7" height={h} rx="2" fill="currentColor" opacity={i===10?1:.65}/>)}
  </svg>;
  if(id==='panel-health')return <svg viewBox="0 0 168 84" aria-hidden="true">
    {[105,70,127].map((w,i)=><g key={i} transform={`translate(12 ${16+i*23})`} fill="currentColor">
      <rect width="144" height="7" rx="3.5" opacity=".16"/><rect width={w} height="7" rx="3.5"/>
    </g>)}
  </svg>;
  return id==='day-clock'?<span className="starter-time">09:41</span>:<span className="starter-count">−<strong>24</strong>+</span>;
}
export default function StarterShelf({disabled,choose}:{disabled:boolean;choose:(pkg:ExtensionPackage)=>void}){
  return <div className="starter-shelf">{starters.map(pkg=>{
    const desktop=pkg.kind==='desktop.page',Icon=desktop?Monitor:LayoutGrid;
    return <button type="button" disabled={disabled} key={pkg.id} aria-label={'使用'+pkg.name+'模板'} onClick={()=>choose(pkg)}>
      <span className="starter-art" aria-hidden="true" data-design={pkg.id}><Thumbnail id={pkg.id}/></span>
      <span className="starter-title">{pkg.name}<ArrowUpRight size={16}/></span>
      <span className="starter-kind"><Icon size={14}/>{desktop?'桌面页面':'设备卡片'}</span>
    </button>;
  })}</div>;
}
