import type {Permission, SceneNode} from '../types';

export const kinds={text:'文本',metric:'指标',clock:'时钟',date:'日期',progress:'进度条',bars:'柱状图',sparkline:'折线图',icon:'图标',rect:'色块',line:'分隔线',counter:'计数器',
  trace:'实时曲线',monitor:'性能趋势',week:'一周日期',month:'月历',dayline:'时间刻度',tracker:'步进计数',mix:'用量构成',daily:'每日趋势',year:'年度活动'} as const;
export type Kind=keyof typeof kinds;
export const bindings={cpu:'CPU 占用',memory:'内存占用',temp:'设备温度',storage:'存储占用',wifi:'Wi-Fi 信号',tokens:'累计 Token',today:'今日 Token',requests:'请求数',custom:'自定义数值',
  tempPeak:'温度峰值',frequency:'处理器频率',running:'已运行时长',uptime:'运行时长',ram:'内存用量',disk:'分区用量',screen:'屏幕参数',ip:'设备地址',
  period:'所选周期',periodTokens:'周期 Token',periodAverage:'周期日均',periodRequests:'周期请求',usageStatus:'采集状态',input:'未缓存输入',output:'输出',read:'缓存读取',write:'缓存写入'} as const;
export const glyphs=['clock','sun','moon','wifi','cpu','memory-stick','activity','thermometer','layers','printer-3d','bell','lightbulb','music','github','server','house','calendar-days','gauge','network','star','timer','monitor','file-text','wind','hard-drive','chevron-right','hourglass','circle-dot'] as const satisfies readonly SceneNode['icon'][];
export type Field=keyof typeof bindings;
export type Surface='preview'|'detail';
export const sizes={preview:{w:548,h:322},detail:{w:1024,h:768}};
export const limit={preview:24,detail:40};
export type Color='ink'|'soft'|'accent'|'panel'|'base'|string;
export type Frame={x:number;y:number;w:number;h:number};
export interface Part extends Frame {
  id:string;kind:Kind;text:string;field:Field;glyph:typeof glyphs[number];value:number;
  font:number;color:Color;align:'left'|'center'|'right';radius:number;locked:boolean;hidden:boolean;
}
export type Sheet=Record<Surface,Part[]>;
export interface Design extends Sheet {format:1;id:string;name:string;version:string;accent:string;theme:'system'|'light'|'dark'}
export const uid=()=> 'p'+Array.from(crypto.getRandomValues(new Uint8Array(6)),n=>n.toString(16).padStart(2,'0')).join('');
export const freshId=()=> 'studio-'+uid().slice(1);
export const dimensions:Record<Kind,[number,number]>={text:[160,36],metric:[168,66],clock:[244,91],date:[215,39],progress:[230,14],bars:[282,90],sparkline:[282,90],icon:[42,42],rect:[190,95],line:[220,2],counter:[144,50],
  trace:[410,100],monitor:[480,248],week:[490,84],month:[324,316],dayline:[460,94],tracker:[352,68],mix:[486,98],daily:[470,164],year:[492,128]};
export function part(kind:Kind,props:Partial<Part>={}):Part{
  const [w,h]=dimensions[kind];
  return {id:uid(),kind,x:24,y:24,w,h,text:kind==='text'?'新文本':kind==='counter'?'计数':kind==='tracker'?'完成次数':'',value:72,field:'cpu',font:kind==='clock'?68:kind==='metric'?44:22,
    color:['text','metric','clock','date'].includes(kind)?'ink':kind==='rect'?'panel':kind==='line'?'soft':'accent',
    align:kind==='counter'?'center':'left',radius:kind==='rect'||kind==='counter'?15:kind==='progress'?7:3,glyph:'activity',locked:false,hidden:false,...props};
}
export const clamp=(n:number,min:number,max:number)=>Math.min(max,Math.max(min,Math.round(n)));
export function fit(item:Part,s:Surface):Part{
  const box=sizes[s],top=s==='detail'?72:0,w=clamp(item.w,12,box.w),h=clamp(item.h,item.kind==='line'?1:6,box.h-top);
  return {...item,w,h,x:clamp(item.x,0,box.w-w),y:clamp(item.y,top,box.h-h),font:clamp(item.font,9,160),radius:clamp(item.radius,0,99),value:clamp(item.value,0,100)};
}
export const fieldsFor=(k:Kind):Field[]=>k==='metric'?Object.keys(bindings) as Field[]:k==='progress'?['cpu','memory','storage','custom']:k==='bars'||k==='sparkline'?['cpu','memory','temp','tokens']:k==='trace'||k==='monitor'?['cpu','memory','temp']:[];
export const isAI=(field:Field)=>['tokens','today','requests','period','periodTokens','periodAverage','periodRequests','usageStatus','input','output','read','write'].includes(field);
export function permissions(doc:Design){
  const perms=new Set<Permission>();
  for(const p of [...doc.preview,...doc.detail]){
    if(p.hidden)continue;
    if(p.kind==='counter'||(doc.detail.includes(p)&&['tracker','month','monitor','daily'].includes(p.kind)))perms.add('storage.state');
    if(['clock','date','week','month','dayline'].includes(p.kind))perms.add('clock');
    if(['mix','daily','year'].includes(p.kind))perms.add('ai.usage');
    if(fieldsFor(p.kind).length&&p.field!=='custom')perms.add(isAI(p.field)?'ai.usage':'system.info');
  }
  return Array.from(perms).sort();
}
// Budget for the most populated state (all dates present, graph loaded, wheel active).
// Reserve the detail header and one floating focus outline; hidden layers do not render.
const cost:Partial<Record<Kind,[preview:number,detail:number,actions:number]>>={
  counter:[2,2,1],trace:[10,10,0],monitor:[16,20,3],week:[15,15,0],month:[52,54,3],
  dayline:[61,61,0],tracker:[7,7,2],mix:[16,20,0],daily:[35,44,2],year:[22,22,0],
};
export function capacity(items:Part[],surface:Surface){
  const detail=surface==='detail';let nodes=detail?4:0,actions=detail?1:0,motion=detail?1:0;
  for(const p of items){
    if(p.hidden)continue;
    const row=cost[p.kind];nodes+=row?.[detail?1:0]??1;
    if(detail){actions+=row?.[2]??0;if(p.kind==='daily'||p.kind==='monitor')motion++;}
  }
  const label=detail?'详情页':'桌面小卡';
  const error=nodes>256?label+'内容太多，请减少月历、时间刻度或图表。':actions>64?label+'操作区太多，请减少交互组件。':
    motion>12?label+'切换控件过多，请减少趋势图。':'';
  return {nodes,actions,motion,error};
}
export const hex=(c:unknown):c is string=>typeof c==='string'&&/^#[0-9a-fA-F]{6}$/.test(c);
export const swatches=['ink','soft','accent','panel','base','blue','purple','mint','amber','rule'];
export const swatchNames=['主文字','次文字','强调色','面板','背景','输入蓝','输出紫','读取绿','写入琥珀','分隔线'];
export function palette(doc:Design,light:boolean){
  const day=doc.theme==='system'?light:doc.theme==='light';
  return day?{ink:'#1E2227',soft:'#616972',base:'#FAFBFB',panel:'#ECEFF1',rule:'#D7DDE0',blue:'#235EA9',purple:'#7041AA',mint:'#126F58',amber:'#89580D',accent:doc.accent}:
    {ink:'#F4F5F5',soft:'#ABB1B7',base:'#1D1F22',panel:'#2A2D31',rule:'#393D42',blue:'#82B7FF',purple:'#C2A2FF',mint:'#67D5B4',amber:'#F0BE70',accent:doc.accent};
}
export function title(p:Part){return p.kind==='text'?p.text:fieldsFor(p.kind).length?bindings[p.field]+' · '+kinds[p.kind]:kinds[p.kind];}
export function check(input:unknown):Design{
  const doc=input as Design;
  if(!doc||doc.format!==1||typeof doc.id!=='string'||!/^[a-z][a-z0-9-]{1,47}$/.test(doc.id)||typeof doc.name!=='string'||!doc.name.trim()||[...doc.name].length>48||
    typeof doc.version!=='string'||!/^\d{1,5}\.\d{1,5}\.\d{1,5}$/.test(doc.version)||!hex(doc.accent)||!['system','light','dark'].includes(doc.theme))throw Error('请填写卡片名称，并使用 1.0.0 格式的版本号。');
  const ids=new Set<string>();
  function sheet(surface:Surface){
    const items=doc[surface];if(!Array.isArray(items)||items.length>limit[surface])throw Error('组件数量超出限制。');
    return items.map(p=>{
      if(!p||typeof p.id!=='string'||!/^p[a-z0-9]{1,24}$/.test(p.id)||ids.has(p.id)||typeof p.kind!=='string'||!Object.hasOwn(kinds,p.kind)||
        typeof p.text!=='string'||[...p.text].length>120||!Object.hasOwn(bindings,p.field)||!glyphs.includes(p.glyph)||
        ![p.x,p.y,p.w,p.h,p.value,p.font,p.radius].every(Number.isSafeInteger)||typeof p.locked!=='boolean'||typeof p.hidden!=='boolean'||
        !['left','center','right'].includes(p.align)||(!swatches.includes(p.color)&&!hex(p.color)))throw Error('组件数据不完整，请检查设计文件。');
      const choices=fieldsFor(p.kind);
      if(choices.length&&!choices.includes(p.field))throw Error('数据源与组件不匹配。');
      ids.add(p.id);
      const {id,kind,text,field,glyph,x,y,w,h,value,font,radius,color,align,locked,hidden}=p;
      return fit({id,kind,x,y,w,h,text,field,glyph,value,font,radius,color,align,locked,hidden},surface);
    });
  }
  return {format:1,id:doc.id,name:doc.name,version:doc.version,accent:doc.accent,theme:doc.theme,preview:sheet('preview'),detail:sheet('detail')};
}
