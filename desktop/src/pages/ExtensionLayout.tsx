import { useState } from 'react';
import { Plus } from 'lucide-react';
import type { DashboardBoard, DashboardWidget } from '../../../protocol/workspace';
import { useDesk } from '../context';
import { useBoardData, widgetFilter } from '../dashboard/data';
import { place, positionWidget } from '../dashboard/model';
import WidgetEditor from '../dashboard/WidgetEditor';
import WidgetFrame from '../dashboard/WidgetFrame';
import { WidgetContent } from '../dashboard/WidgetContent';
import { errorText } from '../ui';

type Props = {board:DashboardBoard; onChange:(board:DashboardBoard)=>void};
export default function ExtensionLayout({board,onChange}:Props) {
  const {app}=useDesk();
  const [editing,setEditing]=useState<DashboardWidget|'new'|null>(null);
  const [error,setError]=useState('');
  const {results,audio}=useBoardData(board,0,app.device.connected?app.device.address:null,app.data.usage.collectedAt);
  const sorted=[...board.widgets].sort((a,b)=>a.layout.y-b.layout.y||a.layout.x-b.layout.x);
  function put(widget:DashboardWidget,current=board.widgets) {
    try {
      onChange({...board,widgets:positionWidget(current,widget)});
      setError('');setEditing(null);
    }catch(e){setError(errorText(e));}
  }
  function move(id:string,x:number,y:number) {
    const item=board.widgets.find(w=>w.id===id);
    if(item)put({...item,layout:{...item.layout,x,y}});
  }
  const tools=['codex','claude','gemini','opencode','pi'];
  const rows=Object.values(results).flatMap(r=>typeof r==='object'?r.byModel:[]);
  const providers=[...new Set(rows.map(r=>r.provider).filter(Boolean))];
  const models=[...new Set(rows.map(r=>r.model).filter(Boolean))];
  return <section className="extension-layout"><div className="extension-layout-head"><h3>组件布局</h3><button type="button" className="button" disabled={sorted.length>=32} onClick={()=>setEditing('new')}><Plus size={15}/>添加组件</button></div>
    {error&&<p role="alert" className="inline-error">{error}</p>}
    {sorted.length===0&&<p className="field-help">此页面还没有组件。</p>}
    <div className="board-grid editing" onDragOver={e=>{if(e.dataTransfer.types.includes('application/x-t113-dashboard-widget'))e.preventDefault();}} onDrop={e=>{
      const id=e.dataTransfer.getData('application/x-t113-dashboard-widget');if(!id)return;e.preventDefault();
      const rect=e.currentTarget.getBoundingClientRect(),style=getComputedStyle(e.currentTarget);
      move(id,Math.floor((e.clientX-rect.left)/((rect.width+parseFloat(style.columnGap))/12)),Math.floor((e.clientY-rect.top)/(parseFloat(style.gridAutoRows)+parseFloat(style.rowGap))));
    }}>
    {sorted.map((w,i)=><WidgetFrame key={w.id} id={w.id} title={w.title} editing first={i===0} last={i===sorted.length-1} x={w.layout.x} y={w.layout.y} width={w.layout.w} height={w.layout.h}
      onMove={step=>{const to=sorted[i+step];if(to)put({...w,layout:{...w.layout,x:to.layout.x,y:to.layout.y}},board.widgets.map(other=>other.id===to.id?{...to,layout:{...to.layout,x:w.layout.x,y:w.layout.y}}:other));}}
      onResize={delta=>put({...w,layout:{...w.layout,w:w.layout.w+delta}})} onDropBefore={id=>move(id,w.layout.x,w.layout.y)}
      onConfigure={()=>setEditing(w)} onRemove={()=>onChange({...board,widgets:board.widgets.filter(other=>other.id!==w.id)})}>
      <WidgetContent app={app} widget={w} audio={audio} usage={results[JSON.stringify(widgetFilter(board,w))]}/>
    </WidgetFrame>)}</div>
    {editing&&<WidgetEditor initial={editing==='new'?null:editing} providers={providers} models={models} tools={tools} onClose={()=>setEditing(null)} onApply={w=>{
      try{put(editing==='new'?{...w,layout:place(w.layout,board.widgets.map(item=>item.layout))}:w);}catch(e){setError(errorText(e));}
    }}/>}
  </section>;
}
