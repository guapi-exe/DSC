import {useEffect,useState,useRef,type DragEvent} from 'react';
import {ArrowLeftRight,ChevronLeft,ChevronRight,Tablet,Plus,Undo2,Redo2,LayoutGrid,Sparkles,Volume2,Sun,Moon,Settings,GripVertical,ArrowUp,ArrowDown,Monitor} from 'lucide-react';
import {command} from './bridge';
import {useWindowVisible} from './visibility';
import {CardIcon,Modal,errorText} from './ui';
import Scene from './Scene';
import {useReflow} from './motion';
import {sameObject} from './equal';
import {resolveGrid,orderedCards} from './deviceDraft';
import CardThumbnail from './CardThumbnail';
import {tilePlan,orientationKey,tileRect,tileMask,place} from './tilePlan';
import type {CardScene,InstalledCard,DeviceSettings,HomeGrid,HomeSize,GridLayout} from './types';
import './home-layout.css';

type LayoutProps={cards:InstalledCard[];all:InstalledCard[];settings:DeviceSettings;portrait:boolean;
  close:()=>void;apply:(patch:Partial<DeviceSettings>)=>void};
type Draft={mode:DeviceSettings['layout'];gridLayout:GridLayout;order:string[];selected:string;side:boolean};
export function LayoutEditor({cards,all,settings,portrait,close,apply}:LayoutProps){
  const spans=useRef(settings.cardSpans??{});
  const initial=useRef<Draft>({mode:settings.layout,gridLayout:settings.gridLayout??{},order:cards.map(c=>c.manifest.id),
    selected:cards.some(c=>c.manifest.id===settings.activeCardId)?settings.activeCardId:cards[0]?.manifest.id??'',side:portrait});
  const [draft,set]=useState(initial.current),[undo,push]=useState<Draft[]>([]),[redo,queue]=useState<Draft[]>([]);
  const [dragged,drag]=useState(''),[hover,mark]=useState<number|null>(null),[peek,show]=useState<number|null>(null);
  const [placing,placeByTap]=useState(false);
  const {mode,order,side,selected}=draft;
  const {grid:gridLayout,patch,conflicts}=resolveGrid(initial.current.gridLayout,draft.gridLayout,settings.gridLayout??{});
  const grid=mode==='grid',axis=orientationKey(side),sorted=order.flatMap(id=>cards.filter(c=>c.manifest.id===id));
  const plan=tilePlan(sorted,settings.cardSpans,side,gridLayout),pages=grid?plan.pages:Math.max(1,order.length);
  const page=Math.min(pages-1,peek??(grid?plan.pageFor(selected):Math.max(0,order.indexOf(selected))));
  const current=plan.grid[selected],card=sorted.find(c=>c.manifest.id===selected);
  const dirty=JSON.stringify({...draft,side:portrait})!==JSON.stringify(initial.current);
  const changed=cards.length!==order.length||sorted.length!==order.length;
  const focus=(id:string)=>{
    if(placing&&grid){
      if(id!==selected&&plan.grid[id])drop(selected,plan.grid[id].cell);
      placeByTap(false);return;
    }
    set({...draft,selected:id});show(null);
  };
  function change(patch:Partial<Draft>){
    placeByTap(false);
    const next={...draft,...patch};if(JSON.stringify(next)!==JSON.stringify(draft)){
      push(prev=>[...prev.slice(-39),draft]);set(next);queue([]);
    }show(null);
  }
  const jump=(forward:boolean)=>{const history=forward?redo:undo;
    if(!history.length)return;placeByTap(false);
    (forward?push:queue)(old=>[...old,draft]);(forward?queue:push)(history.slice(0,-1));set(history.at(-1)!);show(null);
  };
  function assign(items:HomeGrid,active=selected){
    const keep=Object.entries(gridLayout[axis]??{}).filter(([id])=>!order.includes(id)&&all.some(c=>c.manifest.id===id));
    change({selected:active,mode:'grid',gridLayout:{...draft.gridLayout,[axis]:{...Object.fromEntries(keep),...items}}});
  }
  function drop(id:string,cell:number,shape?:HomeSize){
    const p=plan.grid[id];if(!p||changed)return;
    assign(place(order,plan.grid,side,id,cell,shape??p.size),id);
  }
  function move(id:string,to:number){
    const list=grid?plan.tiles.map(t=>t.id):[...order],from=list.indexOf(id);if(from<0||to<0||to>=list.length||to===from)return;
    if(grid){drop(id,plan.tiles[to].cell);return;}
    list.splice(from,1);list.splice(to,0,id);change({order:list,selected:id});
  }
  const step=(delta:number)=>{const next=(page+pages+delta)%pages;
    if(grid)show(next);else focus(order[next]);};
  const template=(kind:'small'|'lead'|'wide'|'full'|'auto')=>{
    if(kind==='auto'){assign({});return;}
    const groups:HomeGrid={};let cell=0;
    order.forEach((id,i)=>{
      const size:HomeSize=kind==='full'?'full':side||kind==='wide'||(kind==='lead'&&i%3===0)?'wide':'small';
      groups[id]={size,cell};cell+=size==='full'?4:size==='wide'?2:1;
    });assign(groups);
  };
  const finish=()=>{
    if(!order.length||conflict)return;
    const ids=orderedCards(all.map(c=>c.manifest.id),order);
    apply({layout:mode,activeCardId:order.includes(selected)?selected:order[0],
      ...(Object.keys(patch).length?{gridLayout:patch}:{}),cardOrder:ids});close();
  };
  const cancel=()=>{if(placing){placeByTap(false);return;}if(!dirty||confirm('放弃这次布局修改？'))close();};
  function begin(e:DragEvent,id:string){placeByTap(false);e.dataTransfer.effectAllowed='move';e.dataTransfer.setData('application/x-dsc-card',id);drag(id);}
  function release(){drag('');mark(null);}
  const receive=(cell:number)=>({onDragOver:(e:DragEvent)=>{if(dragged){e.preventDefault();mark(cell);}},onDrop:(e:DragEvent)=>{
    e.preventDefault();if(dragged)drop(dragged,cell);release();}});
  const rect=(cell:number,size:HomeSize)=>{const b=tileRect(cell,size,side);return {left:b.x/10.24+'%',top:b.y/plan.height*100+'%',width:b.w/10.24+'%',height:b.h/plan.height*100+'%'};};
  const choices:HomeSize[]=side?['wide','full']:['small','wide','tall','full'];
  const label={small:'小卡',wide:side?'半页':'横向',tall:'纵向',full:'整页'};
  const list=grid?plan.tiles.map(t=>sorted.find(c=>c.manifest.id===t.id)!):sorted;
  const speed=settings.appearance?.motion;
  const mapRef=useReflow<HTMLDivElement>(JSON.stringify([mode,side,page,plan.grid]),speed);
  const rowsRef=useReflow<HTMLDivElement>(JSON.stringify(list.map(c=>c.manifest.id)),speed);
  const conflict=changed||settings.layout!==initial.current.mode||cards.some((c,i)=>c.manifest.id!==initial.current.order[i])||
    conflicts.length>0||!sameObject(settings.cardSpans??{},spans.current);
  return <Modal title="桌面布局" className="layout-dialog layout-free" wide onClose={cancel}>
    <div className="arrange-wrap" data-placing={placing} onKeyDown={e=>{
      if((e.ctrlKey||e.metaKey)&&e.key.toLowerCase()==='z'){e.preventDefault();jump(e.shiftKey);}
    }}><section className="arrange-preview">
      <div className="arrange-tools"><div className="desk-segments" role="group" aria-label="布局类型">
        <button aria-pressed={!grid} onClick={()=>change({mode:'single'})}>单卡</button>
        <button aria-pressed={grid} onClick={()=>change({mode:'grid'})}>多卡</button>
      </div><div className="desk-segments" role="group" aria-label="编辑方向">
        <button aria-pressed={!side} onClick={()=>{placeByTap(false);set({...draft,side:false});show(null);}}><Monitor size={15}/>横屏</button>
        <button aria-pressed={side} onClick={()=>{placeByTap(false);set({...draft,side:true});show(null);}}><Tablet size={15}/>竖屏</button>
      </div></div>
      <div className="arrange-map-wrap"><div ref={mapRef} className="layout-map" data-tall={side} data-dark={settings.theme==='dark'} style={{aspectRatio:'1024 / '+plan.height}}>
        <div className="arrange-brand">DSC</div>
        {grid&&(side?[0,2]:[0,1,2,3]).map(offset=>{
          const cell=page*4+offset;
          if(plan.tiles.some(t=>t.page===page&&(tileMask(t)&(1<<offset))))return null;
          return <button key={cell} className="arrange-hole" aria-label={'移至空位 '+(offset+1)} style={rect(cell,side?'wide':'small')}
            {...receive(cell)} data-hover={hover===cell} onClick={()=>drop(selected,cell)}><Plus size={18}/></button>;
        })}
        {plan.tiles.filter(t=>grid?t.page===page:t.id===selected).map(t=>{
          const item=sorted.find(c=>c.manifest.id===t.id)!;
          return <button type="button" key={t.id} data-motion-key={t.id} title={item.manifest.name} aria-label={item.manifest.name+'预览'}
            className="arrange-tile" style={grid?rect(t.cell,t.size):{inset:'13% 12% 25%'}} data-active={t.id===selected}
            draggable={grid} onDragStart={e=>begin(e,t.id)} onDragEnd={release} data-hover={hover===t.cell} {...(grid?receive(t.cell):{})}
            onClick={()=>focus(t.id)}>
            <CardThumbnail card={item} revision={JSON.stringify([item.settings,item.manifest.version])}
              width={grid?t.w*2:1096} height={grid?t.innerHeight*2:644} surface="preview" theme={settings.theme}/>
          </button>;
        })}
        <div className="layout-dock" aria-hidden="true">{[LayoutGrid,Sparkles,Volume2,Sun,Moon,Settings,Monitor].map((Icon,i)=><Icon key={i}/>)}</div>
      </div></div>
      <div className="layout-pages">
        <button className="icon-button" aria-label="上一页" disabled={pages<2} onClick={()=>step(-1)}><ChevronLeft size={17}/></button>
        <span aria-live="polite">{page+1} / {pages}</span>
        <button className="icon-button" aria-label="下一页" disabled={pages<2} onClick={()=>step(1)}><ChevronRight size={17}/></button>
        {grid&&<button className="text-button arrange-swap" disabled={!current||order.length<2||conflict} aria-pressed={placing}
          onClick={()=>placeByTap(!placing)}><ArrowLeftRight size={15}/>{placing?'取消换位':'点选换位'}</button>}
        {grid&&<button className="text-button" disabled={pages>=order.length} {...receive(pages*4)} onClick={()=>drop(selected,pages*4)}><Plus size={15}/>移至新页</button>}
      </div>
    </section>
    <section className="arrange-sidebar">
      <div className="arrange-toolbar"><strong>卡片 · {list.length}</strong>
        {grid&&<select aria-label="套用布局" value="" onChange={e=>template(e.target.value as Parameters<typeof template>[0])}>
          <option disabled value="">套用布局</option>
          {!side&&<><option value="small">四格均分</option><option value="lead">上宽下双</option></>}
          <option value="wide">上下平分</option><option value="full">每页一张</option><option value="auto">按默认尺寸排列</option>
        </select>}
      </div>
      <div ref={rowsRef} className="layout-order">
        {list.map(({manifest:{id,name}},i)=><div data-selected={selected===id} key={id} data-motion-key={id}
          draggable onDragStart={e=>begin(e,id)} onDragEnd={release} onDragOver={e=>{if(dragged)e.preventDefault();}}
          onDrop={e=>{e.preventDefault();if(dragged)move(dragged,i);release();}}>
          <button type="button" className="layout-pick" aria-pressed={selected===id} onClick={()=>focus(id)}>
            <GripVertical size={14}/><CardIcon card={list[i]} size={17}/><span>{name}</span>
          </button>
          {grid&&<small>{plan.pageFor(id)+1} 页</small>}
          <button className="icon-button" disabled={!i} aria-label={'上移'+name} onClick={()=>move(id,i-1)}><ArrowUp size={15}/></button>
          <button className="icon-button" disabled={i===list.length-1} aria-label={'下移'+name} onClick={()=>move(id,i+1)}><ArrowDown size={15}/></button>
        </div>)}
      </div>
      {grid&&current&&card&&<div className="arrange-size"><strong>{card.manifest.name}</strong>
        <div className="desk-segments" role="group" aria-label="卡片尺寸">{choices.map(size=><button key={size} aria-pressed={current.size===size} onClick={()=>drop(selected,current.cell,size)}>{label[size]}</button>)}</div>
      </div>}
    </section></div>
    <div className="layout-footer">
      <button className="icon-button" aria-label="撤销布局" disabled={!undo.length} onClick={()=>jump(false)}><Undo2 size={17}/></button>
      <button className="icon-button" aria-label="重做布局" disabled={!redo.length} onClick={()=>jump(true)}><Redo2 size={17}/></button>
      <span role="status">{conflict?(conflicts.length===1?(conflicts[0]==='portrait'?'竖屏':'横屏'):'设备')+'布局已变化，请重新打开。':placing?'选择要与「'+card?.manifest.name+'」换位的卡片，可跨页。':grid?'拖动换位，或选中卡片后点空位。横竖屏分别排布。':'拖动排序，选中的卡片作为首页。'}</span>
      <button className="text-button" onClick={cancel}>取消</button>
      <button className="layout-done" onClick={finish} disabled={!order.length||conflict||placing}>应用布局</button>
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
  return frame?<Scene homeFrame scene={frame} label="设备实时主页"/>:<div className="live-empty" role="status"><Monitor size={23}/>{error||'读取屏幕…'}</div>;
}
