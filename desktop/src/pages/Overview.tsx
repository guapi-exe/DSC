import {useState,useRef,useEffect} from 'react';
import type {ReactNode,CSSProperties} from 'react';
import {ChevronRight,ChevronLeft,Check,LayoutGrid,RotateCw,Moon,Sun,SunMoon,Volume2,Timer,Settings,Monitor,GalleryHorizontalEnd,SlidersHorizontal,Network,Expand,Minimize2} from 'lucide-react';
import {useDesk} from '../context';
import type {PanelDirection} from '../context';
import DevicePreview,{orderedCards} from '../DevicePreview';
import CardThumbnail from '../CardThumbnail';
import {CardIcon,Toggle} from '../ui';
import ChoiceMenu from './ChoiceMenu';

function Option({icon:Icon,label,children}:{icon:typeof Sun;label:string;children:ReactNode}){
 return <div className="quick-option"><Icon size={18}/><span>{label}</span>{children}</div>;
}
function Slider({label,value,min=0,onChange,icon}:{label:string;value:number;min?:number;onChange:(v:number)=>void;icon:typeof Sun}){
 return <div className="quick-slider"><Option label={label} icon={icon}><strong>{value}%</strong></Option><input type="range" aria-label={label} value={value} min={min} max={100} style={{'--fill':(value-min)/(100-min)*100+'%'} as CSSProperties} onChange={e=>onChange(Number(e.target.value))}/></div>;
}
const times=(choices:number[],current:number)=>[...new Set([...choices,current])].sort((a,b)=>a-b).map(n=>({value:String(n),label:n===0?'关闭':n%60?n+' 秒':n/60+' 分钟'}));
function QuickSettings(){
 const {app,deviceSettings:d,editDeviceSettings:edit,orientation:o,editOrientation,navigate,notify}=useDesk();
 const hasImu=app.device.capabilities.includes('display.orientation');
 const fixed=[0,90,180,270].map(n=>({value:String(n),label:'锁定 '+n+'°'}));
 return <aside className="quick-controls" aria-label="快捷设置"><h2>显示模式</h2>
  <div className="desk-segments" role="group" aria-label="显示模式">{([['cards','卡片'],['wired','有线副屏'],['wireless','无线副屏']] as const).map(([mode,label])=><button type="button" key={mode} aria-pressed={d.mode===mode} onClick={()=>{
    if(mode!=='cards'&&!app.device.capabilities.includes('mode.'+mode)){notify('当前设备未提供该副屏模式。');return;}
    edit({mode});}}>{label}</button>)}</div>
  <Slider icon={Sun} label="屏幕亮度" min={5} value={d.brightness} onChange={brightness=>edit({brightness})}/>
  {d.speakerVolume!=null&&<Slider icon={Volume2} label="播放音量" value={d.speakerVolume} onChange={speakerVolume=>edit({speakerVolume})}/>}
  <div className="quick-group">
    <Option icon={RotateCw} label="屏幕方向">{hasImu&&!o?<span>等待设备</span>:<ChoiceMenu label="屏幕方向" value={o?(o.automatic?(o.landscapeOnly?'horizontal':'all'):String(o.locked)):String(d.rotation)}
      options={[...(o?.landscapeOnly!==undefined?[{value:'horizontal',label:'仅上下翻转'}]:[]),...(o?[{value:'all',label:'四向自动'}]:[]),...fixed]}
      onChange={v=>{if(!o)edit({rotation:Number(v) as PanelDirection});else if(v==='horizontal'||v==='all')editOrientation({automatic:true,...(o.landscapeOnly!==undefined?{landscapeOnly:v==='horizontal'}:{})});else editOrientation({automatic:false,locked:Number(v) as PanelDirection});}}/>}</Option>
    <Option icon={Moon} label="时钟屏保"><ChoiceMenu label="时钟屏保" value={d.idleClock.enabled?String(d.idleClock.idleSeconds):'0'} options={times([0,60,180,300,600],d.idleClock.idleSeconds)} onChange={v=>edit({idleClock:v==='0'?{enabled:false}:{enabled:true,idleSeconds:Number(v)}})}/></Option>
    <Option icon={SunMoon} label="屏幕外观"><ChoiceMenu label="屏幕外观" value={d.theme} options={[{value:'light',label:'浅色'},{value:'dark',label:'深色'}]} onChange={v=>edit({theme:v==='dark'?'dark':'light'})}/></Option>
  </div>
  <div className="quick-group"><Option icon={GalleryHorizontalEnd} label="自动轮播"><Toggle label="自动轮播" checked={d.carouselEnabled} onChange={carouselEnabled=>edit({carouselEnabled})}/></Option>
   {d.carouselEnabled&&<Option icon={Timer} label="间隔"><ChoiceMenu label="轮播间隔" value={String(d.carouselSeconds)} options={times([5,10,15,30,60,120],d.carouselSeconds)} onChange={v=>edit({carouselSeconds:Number(v)})}/></Option>}
  </div>
  <button type="button" className="quick-more" onClick={()=>navigate('settings')}><SlidersHorizontal size={17}/>更多设备设置<ChevronRight size={16}/></button>
 </aside>;
}
const dock=[['模式',LayoutGrid],['网络',Network],['亮度',Sun],['声音',Volume2],['屏保',Moon],['设置',Settings],['副屏',Monitor]] as const;
export default function Overview(){
 const {app,deviceSettings:d,orientation,editDeviceSettings:edit,navigate,notify}=useDesk();
 const [detail,setDetail]=useState(false),[large,setLarge]=useState(false),[index,setIndex]=useState(0);
 const drag=useRef<number|null>(null),strip=useRef<HTMLDivElement>(null);
 const rotation=orientation?(orientation.automatic?orientation.degrees:orientation.locked):d.rotation;
 const portrait=rotation===90||rotation===270;
 const model={...app,settings:{...d,rotation},device:portrait?{...app.device,width:app.device.height,height:app.device.width}:app.device};
 const all=orderedCards(model),cards=all.filter(c=>c.enabled),count=cards.length;
 const selected=Math.max(0,cards.findIndex(c=>c.manifest.id===d.activeCardId));
 const cycling=d.carouselEnabled&&!detail&&!large&&d.layout==='single'&&count>1;
 const current=count?(selected+(cycling?index:0))%count:0,card=cards[current];
 const hasDetail=d.layout==='single'&&card?.manifest.surfaces?.includes('detail')&&card.manifest.surfaces.includes('preview');
 const expanded=detail&&hasDetail;
 const small=hasDetail&&!expanded;
 const pick=(id:string)=>{setIndex(0);setDetail(false);edit({activeCardId:id});};
 const step=(delta:number)=>{if(count)pick(cards[(current+delta+count)%count].manifest.id);};
 useEffect(()=>{if(!cycling)return;const timer=setInterval(()=>{if(!document.hidden)setIndex(i=>(i+1)%count);},d.carouselSeconds*1000);return()=>clearInterval(timer);},[cycling,d.carouselSeconds,count,selected]);
 useEffect(()=>{const target=strip.current?.querySelector<HTMLElement>('[aria-pressed=true]');if(target&&strip.current){const p=strip.current;if(target.offsetLeft<p.scrollLeft||target.offsetLeft+target.offsetWidth>p.scrollLeft+p.clientWidth)p.scrollLeft=target.offsetLeft;}},[current]);
 useEffect(()=>{if(!large)return;const exit=(e:KeyboardEvent)=>{if(e.key==='Escape')setLarge(false);};window.addEventListener('keydown',exit);return()=>window.removeEventListener('keydown',exit);},[large]);
 const date=new Intl.DateTimeFormat('zh-CN',{timeZone:d.timeZone,year:'numeric',month:'long',day:'numeric',weekday:'short'}).format(new Date());
 const preview={...model,settings:{...model.settings,activeCardId:card?.manifest.id||'',carouselEnabled:false}};
 function reorder(from:string,to:string){const ids=all.map(c=>c.manifest.id),i=ids.indexOf(from),j=ids.indexOf(to);if(i<0||j<0||i===j)return;ids.splice(i,1);ids.splice(j,0,from);edit({cardOrder:ids});}
 return <div className="screen-hub"><section className={'hub-left'+(large?' is-large':'')}>
  <header className="hub-heading"><h2>本机预览</h2><div className="hub-actions">
    {hasDetail&&<button type="button" className="text-button" onClick={()=>{if(!detail&&index)pick(card.manifest.id);setDetail(!detail);}}>{expanded?'返回首页':'查看详情'}</button>}
    <button type="button" className="icon-button" aria-label={large?'缩小预览':'放大预览'} onClick={()=>{if(!large&&index)pick(card.manifest.id);setLarge(!large);}}>{large?<Minimize2 size={17}/>:<Expand size={17}/>}</button>
  </div></header>
  <div className="hub-stage" data-portrait={portrait}>
   <button className="hub-prev" aria-label="上一张卡片" disabled={count<2||d.layout==='grid'} onClick={()=>step(-1)}><ChevronLeft size={21}/></button>
   <div className="hub-frame" data-theme-screen={d.theme} data-small={!!small}
    onPointerDown={e=>{if(!expanded&&e.button===0&&d.layout==='single'){drag.current=e.clientX;e.currentTarget.setPointerCapture(e.pointerId);}}}
    onPointerCancel={()=>drag.current=null} onPointerUp={e=>{const x=drag.current;drag.current=null;if(x!==null&&Math.abs(e.clientX-x)>36)step(e.clientX<x?1:-1);}}
    onDoubleClick={()=>{if(small){if(index)pick(card.manifest.id);setDetail(true);}}}>
    <div className="hub-glass">
     {small&&<div className="hub-date"><strong>DSC</strong>{date}</div>}
     <div className="hub-scene" key={card?.manifest.id+String(expanded)}><DevicePreview app={preview} compact homeSurface={expanded?'detail':'preview'} onError={e=>notify(e,'error')}/></div>
     {small&&<><div className="hub-dots" aria-hidden="true">{cards.map((c,i)=><i key={c.manifest.id} data-active={i===current}/>)}</div><div className="hub-dock" aria-hidden="true">{dock.map(([name,Icon])=><span key={name}><Icon size={15}/>{name}</span>)}</div></>}
    </div>
   </div>
   <button className="hub-next" aria-label="下一张卡片" disabled={count<2||d.layout==='grid'} onClick={()=>step(1)}><ChevronRight size={21}/></button>
  </div>
  <header className="hub-heading"><h2>显示卡片</h2><button className="text-button" onClick={()=>navigate('cards')}>管理卡片<ChevronRight size={15}/></button></header>
  <div className="hub-strip" ref={strip} aria-label="显示卡片">{cards.map((c,i)=>{
    const id=c.manifest.id,sm=c.manifest.surfaces?.includes('preview');
    return <button key={id} draggable aria-pressed={d.layout==='single'&&current===i} className="hub-thumb" title={c.manifest.name+' · 拖动排序'} onClick={()=>{if(d.layout==='grid')edit({layout:'single',activeCardId:id});else pick(id);}}
      onDragStart={e=>e.dataTransfer.setData('application/x-dsc-card',id)} onDragOver={e=>e.preventDefault()} onDrop={e=>{e.preventDefault();reorder(e.dataTransfer.getData('application/x-dsc-card'),id);}}>
      <CardThumbnail theme={d.theme} id={id} name={c.manifest.name} surface={sm?'preview':undefined} width={sm?548:app.device.width} height={sm?322:app.device.height} revision={JSON.stringify([c.settings,c.manifest.version,d.timeZone,app.data.receivedAt])}/>
      <span><CardIcon card={c} size={16}/><span>{c.manifest.name}</span>{current===i&&d.layout==='single'&&<Check size={15}/>}</span>
    </button>;})}</div>
 </section><QuickSettings/></div>;
}
