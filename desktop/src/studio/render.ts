import {paint} from './widgets';
import {formatDay,metricValue,stampAt,usageWindow,type WindowData} from './data';
import {isAI,palette,sizes,type Design,type Part,type Surface} from './model';
import type {DataSnapshot,CardScene,SceneNode} from '../types';

function value(p:Part,d:DataSnapshot){
  const s=d.system,u=d.usage;
  if(isAI(p.field)&&['unconfigured','error'].includes(u.freshness))return null;
  switch(p.field){
    case 'cpu':return s.cpuPercent;
    case 'memory':return s.memoryTotalMb&&s.memoryUsedMb!=null?s.memoryUsedMb*100/s.memoryTotalMb:null;
    case 'storage':return s.dataTotalMiB&&s.dataUsedMiB!=null?s.dataUsedMiB*100/s.dataTotalMiB:null;
    case 'wifi':return s.wifiRssiDbm;
    case 'temp':return s.temperatureC;
    case 'tokens':return u.totalTokens;
    case 'requests':return u.requests;
    case 'today':return u.windows?.find(w=>w.period==='today')?.totalTokens;
    case 'custom':return p.value;
  }
}
function metric(p:Part,d:DataSnapshot,win:WindowData){
  const formatted=metricValue(p.field,d,win);if(formatted!==null)return formatted;
  const n=value(p,d);if(n==null||!Number.isFinite(n))return '—';
  if(isAI(p.field))for(const [k,label] of [[1e9,'B'],[1e6,'M'],[1e3,'K']] as const)if(n>=k)return (n/k).toFixed(1)+label;
  return String(Math.round(n))+(['cpu','memory','storage'].includes(p.field)?'%':p.field==='temp'?'°C':p.field==='wifi'?' dBm':'');
}
function history(p:Part,d:DataSnapshot){
  const s=d.system,u=d.usage;
  if(p.field==='tokens')return ['unconfigured','error'].includes(u.freshness)?[]:(u.history?.daily??u.daily).slice(-30).map(day=>day.totalTokens).filter(Number.isFinite);
  const rows=p.field==='temp'?s.temperatureHistory:p.field==='cpu'?s.cpuHistory:s.memoryHistory;
  return (rows??[]).slice(-60).filter(pt=>pt.ageSeconds>=0&&pt.ageSeconds<=60).sort((a,b)=>b.ageSeconds-a.ageSeconds)
    .map(pt=>'temperatureC'in pt?pt.temperatureC:pt.percent).filter(Number.isFinite);
}
export function draw(doc:Design,surface:Surface,d:DataSnapshot,light:boolean,zone:string,counts:Record<string,number>={},now=new Date(),output=sizes[surface]):CardScene{
  const template=sizes[surface],sx=output.w/template.w,sy=output.h/template.h,scale=Math.min(sx,sy);
  const theme=palette(doc,light),stamp=stampAt(now,zone),win=usageWindow(d.usage,counts);
  const day=doc.theme==='light'||(doc.theme==='system'&&light);
  const scene:CardScene={width:output.w,height:output.h,background:theme.base,nodes:[],actions:[]};
  function add(n:SceneNode,uniform=false){
    n.x*=sx;n.y*=sy;
    const w=n.width??0,h=n.height??0,icon=uniform||n.type==='icon';
    n.width=w*(icon?scale:sx);n.height=h*(icon?scale:sy);
    if(icon){n.x+=w*(sx-scale)/2;n.y+=h*(sy-scale)/2;}
    if(n.type==='text'){n.y+=h*(sy-scale)/2;n.height=h*scale;}
    if(n.cellGap)n.cellGap*=scale;if(n.strokeWidth)n.strokeWidth*=scale;
    if(n.radius)n.radius*=scale;if(n.fontSize)n.fontSize*=scale;
    scene.nodes.push(n);
  }
  const action=(a:NonNullable<CardScene['actions']>[number])=>scene.actions!.push({...a,x:a.x*sx,y:a.y*sy,width:a.width*sx,height:a.height*sy});
  if(surface==='detail'){
    add({type:'rect',id:'back-fill',x:20,y:14,width:92,height:40,radius:11,color:theme.panel});
    add({type:'text',id:'back-label',x:20,y:23,width:92,height:25,text:'‹ 返回',align:'center',color:theme.soft,fontSize:16});
    add({type:'text',id:'title',align:'left',x:133,y:15,width:851,height:44,text:doc.name,color:theme.ink,fontSize:27});
    scene.actions!.push({id:'back',x:18*sx,y:12*sy,width:96*sx,height:44*sy,navigation:'home',label:'返回'});
  }
  for(const p of doc[surface]){
    if(p.hidden)continue;
    const {x,y,w:width,h:height,id,kind,radius}=p;
    const color=theme[p.color as keyof typeof theme]??p.color;
    const n={id,x,y,width,height,color};
    if(kind==='icon')add({...n,type:'icon',icon:p.glyph,width:Math.min(width,height),height:Math.min(width,height)});
    else if(kind==='progress')add({...n,type:'progress',value:Math.min(1,Math.max(0,(value(p,d)??0)/100)),background:theme.panel,radius});
    else if(kind==='line'||kind==='rect')add({...n,type:'rect',radius:kind==='line'?0:radius});
    else if(kind==='sparkline'||kind==='bars'){
      const values=history(p,d);
      if(values.length<(kind==='bars'?1:2))add({...n,type:'text',color:theme.soft,fontSize:Math.min(18,height),text:'—',align:'center'});
      else add({...n,type:kind,values,radius,strokeWidth:2,...(kind==='sparkline'&&['cpu','memory'].includes(p.field)?{rangeMin:0,rangeMax:100}:{})});
    }else if(kind==='counter'){
      const fontSize=Math.min(p.font,height*.65);
      add({...n,id:id+'-base',type:'rect',color:theme.panel,radius});
      add({...n,type:'text',fontSize,align:'center',y:y+(height-fontSize*1.3)/2,height:fontSize*1.3,text:p.text+'  '+(counts[id]??0)});
      if(surface==='detail')scene.actions!.push({id,x:x*sx,y:y*sy,width:width*sx,height:height*sy,label:p.text});
    }else if(kind==='text'||kind==='date'||kind==='clock'||kind==='metric'){
      const text=kind==='metric'?metric(p,d,win)+p.text:kind==='date'?formatDay(stamp.date,p.text):kind==='clock'?
        (p.text==='seconds'?stamp.time.slice(-2):stamp.time.slice(0,p.text==='ss'?8:5)):p.text;
      add({...n,type:'text',fontSize:p.font,align:p.align,text:text||'—'});
    }else paint(p,color,{data:d,stamp,win,state:counts,day,theme,small:surface==='preview',add,action});
  }
  return scene;
}
