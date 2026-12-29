import type {CardAction,DataSnapshot,SceneNode} from '../types';
import {palette,type Field,type Part} from './model';
import {compact,dayISO,dayNumber,finite,samples,splitColors,splitLabels,validSplit,week,weekday,type StudioState,type WindowData} from './data';

type Brush=ReturnType<typeof palette>;
export interface WidgetContext {
  data:DataSnapshot;win:WindowData;stamp:{date:string;time:string};state:StudioState;theme:Brush;
  small:boolean;day:boolean;add:(n:SceneNode,uniform?:boolean)=>void;action:(a:CardAction)=>void;
}
// Logical component coordinates are local to their frame. Insets, labels and hit regions
// resize together. Only existing CardScene primitives leave this module.
export function paint(p:Part,color:string,ctx:WidgetContext){
  const {data,win,stamp,state,theme:t,small,day,add,action}=ctx;
  const {kind:k,id}=p;
  let sx=1,sy=1,s=1;
  function box(w:number,h:number){sx=p.w/w;sy=p.h/h;s=Math.min(sx,sy);}
  function at(tag:string,x:number,y:number,w:number,h:number){return {id:tag?id+'-'+tag:id,x:p.x+x*sx,y:p.y+y*sy,width:w*sx,height:h*sy};}
  function rect(tag:string,x:number,y:number,w:number,h:number,fill:string,r=0,opacity=1,move=false){
    add({...at(tag,x,y,w,h),type:'rect',color:fill,radius:r*s,opacity,...(move?{motion:'selection' as const}:{})});
  }
  // These marks have a fixed silhouette. Their invisible hit targets still fill the cell.
  function mark(tag:string,x:number,y:number,w:number,h:number,fill:string,r:number){
    const a=at(tag,x,y,w,h);
    a.x+=(a.width-w*s)/2;a.y+=(a.height-h*s)/2;
    add({...a,type:'rect',width:w*s,height:h*s,color:fill,radius:r*s},true);
  }
  function label(tag:string,x:number,y:number,w:number,value:string,font:number,fill=t.ink,align:Part['align']='left'){
    const height=font*1.36*s;
    add({type:'text',...at(tag,x,y-height/(2*sy),w,height/sy),text:value,color:fill,fontSize:font*s,align});
  }
  function icon(tag:string,x:number,y:number,size:number,glyph:SceneNode['icon'],fill=t.ink){
    add({type:'icon',...at(tag,x-size*s/(2*sx),y-size*s/(2*sy),size*s/sx,size*s/sy),icon:glyph,color:fill});
  }
  function hit(tag:string,x:number,y:number,w:number,h:number,name:string){
    if(!small)action({...at(tag,x,y,w,h),label:name});
  }
  function empty(reason:string){
    add({type:'text',id,x:p.x,y:p.y+p.h/2-Math.min(p.h/2,14),width:p.w,height:Math.min(28,p.h),text:reason,color:t.soft,fontSize:Math.min(17,p.w/11,p.h*.65),align:'center'});
  }
  if(k==='week'||k==='month'){
    const now=dayNumber(stamp.date);if(now===null)return empty('等待校时');
    const full=k==='month';box(full?455:504,full?394:75);
    const width=full?65:72,offset=full&&!small?Math.max(-120,Math.min(120,state[id]||0)):0;
    const [y,m]=stamp.date.split('-').map(Number);
    const first=Date.UTC(y,m-1+offset,1)/86400000,start=(full?first:now)-weekday(full?first:now);
    const month=new Date(first*86400000);
    if(full){
      const caption=month.getUTCFullYear()+' 年 '+(month.getUTCMonth()+1)+' 月';
      if(!small){
        icon('prev',27,26,22,'chevron-left',t.soft);icon('next',428,26,22,'chevron-right',t.soft);
        hit('prev',0,0,54,52,'上个月');hit('now',67,0,321,52,'回到本月');hit('next',401,0,54,52,'下个月');
      }
      label('title',56,26,343,caption,23,t.ink,'center');
      rect('line',9,100,437,1,t.rule);
    }
    for(let i=0;i<7;i++)label('weekday'+i,i*width,full?76:13,width,week[i],full?17:15,i===weekday(now)&&!offset?color:t.soft,'center');
    for(let i=0;i<(full?42:7);i++){
      const date=new Date((start+i)*86400000),x=(i%7+.5)*width,cy=full?128+Math.floor(i/7)*48:51;
      const active=start+i===now,other=full&&date.getUTCMonth()!==month.getUTCMonth();
      if(active)mark('active',x-21,cy-20,42,40,color,14);
      label('d'+i,x-width/2,cy,width,String(date.getUTCDate()),full?21:20,active?t.base:other?t.soft:t.ink,'center');

    }
    return;
  }
  if(k==='dayline'){
    const [hour,minute]=stamp.time.split(':').map(Number);
    if(!finite(hour)||!finite(minute))return empty('等待校时');
    box(946,153);
    const elapsed=hour*60+minute,left=1440-elapsed;
    label('label',0,19,460,'今日已过  '+Math.floor(elapsed/14.4)+'%',23);
    label('remaining',465,19,481,'还剩 '+Math.floor(left/60)+' 小时 '+left%60+' 分',20,t.soft,'right');
    const pos=9+928*elapsed/1440;
    for(let i=0;i<=48;i++){
      const x=9+i*928/48,h=i%6===0?38:i%2===0?24:13;
      rect('tick'+i,x-2,84-h/2,4,h,x<pos?color:t.rule,2);
      if(i%6===0)label('hr'+i,Math.min(914,Math.max(0,x-16)),134,32,String(i/2).padStart(2,'0'),17,t.soft,'center');
    }
    rect('now',pos-3,55,6,58,color,3);return;
  }
  if(k==='tracker'){
    box(424,98);
    rect('plate',0,0,424,98,t.panel,18);
    label('name',22,26,208,p.text||'累计次数',17,t.soft);
    label('',21,62,208,String(state[id]||0),34);
    mark('less-btn',261,20,58,58,t.base,17);mark('more-btn',341,20,58,58,color,17);
    icon('less-icon',290,49,24,'minus',state[id]?t.ink:t.soft);icon('more-icon',370,49,25,'plus',t.base);
    hit('',336,13,68,72,'增加一次');hit('less',256,13,68,72,'减少一次');return;
  }
  if(k==='trace'||k==='monitor'){
    const full=k==='monitor';box(full?966:498,full?288:130);
    const fields:Field[]=['cpu','memory','temp'],names=['处理器','内存','温度'];
    const selected=full&&!small&&state[id]?state[id]-1:fields.indexOf(p.field);
    const index=fields[selected]?selected:0,field=fields[index];
    const points=samples(data.system,field),values=points.map(v=>v.v);
    const tint=full?[t.mint,t.blue,t.amber][index]:color;
    const unit=(n:number)=>Math.round(n)+(field==='temp'?'°C':'%');
    if(full){
      if(!small){
        rect('track',0,0,336,50,t.panel,14);rect('selected',4+110*index,4,108,42,t.base,11,1,true);
        for(let i=0;i<3;i++){
          label('tab'+i,4+i*110,25,108,names[i],19,i===index?t.ink:t.soft,'center');
          hit(String(i+1),i*112,0,112,50,names[i]+'趋势');
        }
      }else label('name',0,25,330,names[index]+' · 近 60 秒',21);
      if(values.length){
        label('average',382,25,270,'均值  '+unit(values.reduce((a,b)=>a+b,0)/values.length),19,t.soft,'right');
        label('peak',671,25,291,'峰值  '+unit(Math.max(...values)),19,t.ink,'right');
      }
    }else{
      label('title',0,12,255,(index===0?'CPU':names[index])+' · 近 60 秒',15,t.soft);
      if(values.length)label('peak',267,12,231,'峰值  '+unit(Math.max(...values)),14,t.soft,'right');
    }
    const x=full?4:3,y=full?80:36,w=full?878:492,h=full?167:66;
    const max=field==='temp'&&values.length?Math.ceil(Math.max(...values)/5)*5+5:100;
    const min=field==='temp'&&values.length?Math.floor(Math.min(...values)/5)*5-5:0;
    if(values.length<2)label('wait',0,y+h/2,full?950:498,'等待采样',full?18:15,t.soft,'center');
    else{
      for(let i=0;i<3;i++){
        rect('line'+i,x,y+h*i/2,w,1,t.rule);
        if(full)label('level'+i,884,y+h*i/2,78,unit(max-(max-min)*i/2),16,t.soft,'right');
      }
      const xs=points.map(pt=>1-pt.t/60);
      add({type:'sparkline',...at('curve',x,y,w,h),values,xValues:xs,rangeMin:min,rangeMax:max,background:t.base,color:tint,strokeWidth:(full?3:2.4)*s});
      const cx=x+w*xs[xs.length-1],cy=y+h*(1-Math.max(0,Math.min(1,(values[values.length-1]-min)/(max-min))));
      const r=full?4:3;
      mark('latest',cx-r,cy-r,2*r,2*r,tint,r);
    }
    for(let i=0;i<=4;i+=full?1:2){
      const tx=i===0?0:i===4?x+w-83:x+w*i/4-42;
      label('time'+i,tx,full?274:119,83,i===4?'现在':(60-i*15)+' 秒前',full?16:13,t.soft,i===0?'left':i===4?'right':'center');
    }
    return;
  }
  if(k==='mix'){
    const wide=!small;box(wide?920:498,wide?88:68);
    const width=wide?920:498,cell=width/4,thick=wide?9:6;
    if(!win.split||!win.total)rect('track',0,0,width,thick,t.rule,3);
    let left=0;
    for(let i=0;i<4;i++){
      const accent=t[splitColors[i]],amount=win.split?.[i],ratio=amount&&win.total?amount/win.total:0;
      const x=i*cell;
      if(ratio>0){
        const len=width*ratio;
        rect('part'+i,left,0,Math.max(0,len-Math.min(1,len*.08)),thick,accent,1);left+=len;
      }
      const cy=wide?34:25;
      mark('key'+i,x,cy-3,7,7,accent,3);
      label('name'+i,x+13,cy,cell-14,splitLabels[i],wide?18:14,t.soft);
      label('value'+i,x,wide?68:52,cell-3,compact(amount),wide?26:19,accent);
      if(wide&&win.total&&win.split)label('ratio'+i,x+125,68,69,(Math.round(ratio*1000)/10).toFixed(1)+'%',16,t.soft,'right');
    }
    return;
  }
  if(k==='daily'){
    const full=!small;box(full?958:498,full?183:84);
    const peak=Math.max(0,...win.rows.map(v=>v?.totalTokens??0));
    const w=full?958:498,top=full?62:0,height=full?90:57;
    if(full){
      label('title',0,24,199,'每日用量',22);
      if(peak)label('peak',205,24,297,'单日峰值  '+compact(peak),17,t.soft);
      label('source',519,24,200,win.status,16,t.soft,'right');
      rect('track',746,0,212,48,t.panel,14);
      rect('selected',win.span===7?750:852,4,102,40,t.base,11,1,true);
      [7,30].forEach((span,i)=>{
        label('tab'+i,750+102*i,24,102,span+' 天',18,span===win.span?t.ink:t.soft,'center');
        hit(String(span),746+106*i,0,106,48,'近 '+span+' 天');
      });
    }
    if(!win.rows.some(Boolean)){
      label('empty',0,top+height*.6,w,win.unavailable?'等待同步用量':'暂无每日记录',full?18:15,t.soft,'center');return;
    }
    if(full)rect('guide',0,top+height/2,w,1,t.rule);
    const splits=win.rows.map(row=>row?validSplit(row.split,row.totalTokens):null);
    const layered=win.rows.every((row,i)=>!row||!row.totalTokens||splits[i]);
    const series=(layered?splitColors:['blue'] as const).map((key,j)=>({
      label:layered?splitLabels[j]:'Token',color:layered?t[key]:color,
      values:win.rows.map((row,i)=>row?(layered?splits[i]?.[j]??0:row.totalTokens)/Math.max(1,peak):-1),
    }));
    if(win.span===7){
      const step=w/7,bw=step*.55;
      for(let i=0;i<7;i++){
        let bottom=top+height;
        for(const [j,row] of series.entries()){
          const h=row.values[i]*height;
          if(h>0){bottom-=h;rect('bar'+i+'-'+j,step*(i+.5)-bw/2,bottom,bw,h,row.color);}
        }
        if(win.latest!==null)label('date'+i,i*step,full?170:73,step,dayISO(win.latest-6+i).slice(5).replace('-','/'),full?16:13,t.soft,'center');
      }
    }else add({type:'usage-chart',...at('bars',0,top,w,height),variant:'stacked',series,color});
    win.rows.forEach((row,i)=>{
      if(!row||row.totalTokens===0){
        const step=w/win.span;
        rect('gap'+i,(i+.2)*step,top+height-2,step*.6,2,row?color:t.rule,1);
      }
    });
    if(win.span!==7&&win.latest!==null)for(let i=0;i<=4;i+=full?1:2){
      const txt=dayISO(win.latest-win.span+1+Math.round((win.span-1)*i/4)).slice(5).replace('-','/');
      label('date'+i,Math.max(0,Math.min(w-76,w*i/4-38)),full?170:73,76,txt,full?16:13,t.soft,i===0?'left':i===4?'right':'center');
    }
    return;
  }
  if(k==='year'){
    box(958,141);
    const a=data.usage?.activityYear;
    if(win.unavailable||!a||a.coverage==='unknown'||!a.values.length||a.year<1970||a.year>9999)return empty('暂无年度活动');
    const jan=Date.UTC(a.year,0,1)/86400000,length=Date.UTC(a.year+1,0,1)/86400000-jan;
    const offset=weekday(jan),last=dayNumber(a.to)??win.latest;
    const peak=Math.max(1,...a.values.slice(0,length).filter(finite));
    const values=Array.from({length},(_,i)=>{
      const v=a.values[i];
      return last!==null&&jan+i>last?-2:!finite(v)||v<0?-1:v>0 ? .05+.95*Math.sqrt(v/peak):0;
    });
    const ramp=day?['#DFE5EF','#B5D0F1','#77AAE8','#447FCD',color]:['#333A45','#334F76','#426DA6','#5991CF',color];
    label('name',0,17,220,a.year+' 年活动',20);
    label('count',0,55,213,'活跃 '+values.filter(v=>v>0).length+' 天',18,t.soft);
    label('low',0,114,34,'少',14,t.soft);
    for(let i=0;i<5;i++)mark('key'+i,27+i*21,107,14,14,ramp[i],3);
    label('high',138,114,50,'多',14,t.soft);
    for(let i=0;i<12;i++){
      const day=Date.UTC(a.year,i,1)/86400000-jan;
      label('month'+i,205+Math.floor((day+offset)/7)*753/Math.ceil((length+offset)/7),15,53,(i+1)+'月',15,t.soft);
    }
    add({type:'heatmap',...at('grid',205,40,753,100),values,startWeekday:offset,color:t.soft,cellGap:2.7*s,palette:ramp});
  }
}
