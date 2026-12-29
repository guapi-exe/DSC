// Browser demo does not execute card Lua. Only simulate this bundled card.
import {zoneFormat} from './zones';
import type {CardScene,SceneNode,InstalledCard,DeviceSettings} from './types';
const dayMs=86400000;
let anchor='', selected='', pinned='', chooser=false, preferred=0;
const iso=(date:Date)=>date.toISOString().slice(0,10);
function shifted(date:Date,delta:number,day:number){
  const y=date.getUTCFullYear(),m=date.getUTCMonth()+delta;
  const limit=new Date(Date.UTC(y,m+1,0)).getUTCDate();
  return new Date(Date.UTC(y,m,Math.min(day,limit)));
}
export function calendarDemo(card:InstalledCard,settings:DeviceSettings,width:number,height:number,small:boolean,id?:string):CardScene {
  const now=zoneFormat(settings.timeZone,new Date(),{year:'numeric',month:'2-digit',day:'2-digit'},'sv-SE');
  if(anchor!==now || id==='today'){anchor=now;selected=now;preferred=Number(now.slice(-2));chooser=false;}
  if(id==='month-menu')chooser=!chooser;
  if(id==='back')chooser=false;
  if(id==='pin')pinned=pinned===selected?'':selected;
  if(id==='jump'&&pinned)id='day-'+pinned;
  if(id?.startsWith('day-')){selected=id.slice(4);preferred=Number(selected.slice(-2));chooser=false;}
  if(id==='next'||id==='previous')selected=iso(shifted(new Date(selected),(id==='next'?1:-1)*(chooser?12:1),preferred));
  if(id&&/^month-\d+$/.test(id)){
    const prev=new Date(selected);
    selected=iso(shifted(prev,Number(id.slice(6))-1-prev.getUTCMonth(),preferred));chooser=false;
  }
  const date=new Date(small?now:selected), year=date.getUTCFullYear(), month=date.getUTCMonth();
  const first=new Date(Date.UTC(year,month,1)),count=new Date(Date.UTC(year,month+1,0)).getUTCDate();
  const start=card.settings.sundayFirst?0:1, offset=(first.getUTCDay()+7-start)%7;
  const dark=settings.theme==='dark', fg=dark?'#F4F4F5':'#202125', sub=dark?'#AFB0B7':'#65666F', mint=dark?'#93D9BE':'#176D57';
  const panel=dark?'#232325':'#FFFFFF', soft=dark?'#323235':'#EEEEF1';
  const nodes:SceneNode[]=[],actions:NonNullable<CardScene['actions']>=[];
  const sx=width/(small?548:1024), sy=height/(small?322:768), unit=Math.min(sx,sy);
  const rect=(x:number,y:number,w:number,h:number)=>({x:x*sx,y:y*sy,width:w*sx,height:h*sy});
  function text(key:string,x:number,y:number,w:number,label:string,size:number,color=fg,center=false){
    nodes.push({type:'text',id:key,...rect(x,y,w,size*1.55),text:label,fontSize:size*unit,color,align:center?'center':'left'});
  }
  function button(key:string,x:number,y:number,w:number,h:number,label:string,fill=soft){
    if(fill)nodes.push({type:'rect',id:key+'-bg',...rect(x,y,w,h),color:fill,radius:12*unit});
    text(key,x,y+h/2-14,w,label,20,fg,true);
    actions.push({id:key,...rect(x,y,w,h),label,...(key==='back'&&!chooser?{navigation:'home' as const}:{})});
  }
  const weekday='日一二三四五六';
  const lunar=card.settings.showLunar!==false?new Intl.DateTimeFormat('zh-CN-u-ca-chinese',{month:'long',day:'numeric',timeZone:'UTC'}):null;
  const remaining=Math.round((Date.parse(pinned)-Date.parse(now))/dayMs);
  const distance=remaining===0?'今天':(remaining>0?'还有 ':'已过 ')+Math.abs(remaining)+' 天';
  const title=Array.from(String(card.settings.eventName||'重要日期')).slice(0,7).join('');
  const name=`${year} 年 ${month+1} 月`;
  const lx=small?25:54;
  text('month',lx,small?20:116,small?178:240,name,small?21:24);
  text('main-date',lx,small?57:155,small?168:244,String(date.getUTCDate()),small?90:112);
  text('weekday',lx,small?178:315,175,'星期'+weekday[date.getUTCDay()],24);
  if(lunar)text('lunar',lx,small?214:358,195,'农历'+lunar.format(date),small?16:19,sub);
  if(small){
    text('footer',25,276,500,pinned?`${title}   ${pinned}     ${distance}`:`本月已过 ${date.getUTCDate()} / ${count} 天`,17,sub);
  }else{
    button('back',18,12,96,44,'返回');text('title',134,16,118,'日历',26);
    button('month-menu',365,94,214,52,chooser?`${year} 年`:name);
    button('previous',757,94,60,52,'‹');button('today',827,94,92,52,'今天');button('next',929,94,60,52,'›');
    if(pinned){text('pinned',lx,486,246,title,21,mint);button('jump',lx,529,246,62,pinned);text('count',lx,598,246,distance,18,sub);}
    else text('count',lx,490,245,`本月进度   ${date.getUTCDate()} / ${count} 天`,20,sub);
    button('pin',lx,651,246,58,pinned===selected?'取消标记':pinned?'更换重要日期':'设为重要日期');
  }
  if(!small&&chooser){
    for(let i=0;i<12;i++)button('month-'+(i+1),365+i%3*212,180+Math.floor(i/3)*134,194,118,`${i+1} 月`,i===month?(dark?'#304D44':'#DBF1E9'):soft);
  }else{
    const x=small?205:362,w=small?45:90,rows=Math.max(5,Math.ceil((count+offset)/7)),h=(small?192:520)/rows;
    for(let i=0;i<7;i++){
      const wd=(start+i)%7;
      text('weekday-'+i,x+i*w,small?24:163,w,(small?'':'周')+weekday[wd],17,wd===0||wd===6?mint:sub,true);
    }
    for(let i=1;i<=count;i++){
      const k=i-1+offset,left=x+(k%7)*w,top=(small?54:205)+Math.floor(k/7)*h;
      const value=iso(new Date(Date.UTC(year,month,i))), key='day-'+value;
      const active=i===date.getUTCDate(),size=small?30:54;
      if(active)nodes.push({id:'selected',type:'rect',...rect(left+(w-size)/2,top+(h-size)/2,size,size),radius:unit*size/2,color:mint,motion:'selection'});
      text(key,left,top+h/2-(small?12:16),w,String(i),small?18:24,active?panel:value===now?mint:fg,true);
      if(!small)actions.push({id:key,...rect(left,top,w,h),label:value});
    }
  }
  return {width,height,nodes,actions,background:panel};
}
