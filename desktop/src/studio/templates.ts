import {freshId,part,type Kind,type Design,type Part,type Field} from './model';
export const templates={pulse:'设备脉搏',shift:'简约时钟',usage:'用量趋势',blank:'空白画布'};
export type Template=keyof typeof templates;
type Align=Part['align'];
const block=(kind:Kind,x:number,y:number,w:number,h:number,props:Partial<Part>={})=>part(kind,{x,y,w,h,...props});
const text=(x:number,y:number,w:number,text:string,font=18,color='ink',align:Align='left')=>block('text',x,y,w,Math.ceil(font*1.4),{text,font,color,align});
const metric=(x:number,y:number,w:number,field:Field,font=40,color='ink',align:Align='left')=>block('metric',x,y,w,Math.ceil(font*1.40),{field,font,color,align});
const icon=(x:number,y:number,s:number,glyph:Part['glyph'],color='soft')=>block('icon',x,y,s,s,{glyph,color});
const panel=(x:number,y:number,w:number,h:number)=>block('rect',x,y,w,h,{locked:true,radius:20});
const line=(x:number,y:number,w:number)=>block('line',x,y,w,1,{color:'rule',locked:true});
const date=(x:number,y:number,w:number,format:string,font:number,color='ink',align:Align='left')=>block('date',x,y,w,Math.ceil(font*1.4),{text:format,font,color,align});
const clock=(x:number,y:number,w:number,font:number,fmt='',color='ink',align:Align='left')=>block('clock',x,y,w,Math.ceil(font*1.4),{font,text:fmt,color,align});
export function design(template:Template,id=freshId()):Design{
  const doc:Design={id,name:templates[template],format:1,version:template==='blank'?'1.0.0':'1.1.0',theme:'system',accent:'#42B695',preview:[],detail:[]};
  const {preview,detail}=doc;
  switch(template){
    case 'pulse':{
      preview.push(icon(25,21,24,'activity','accent'),text(58,20,154,'设备脉搏',19),
        metric(242,21,281,'running',16,'soft','right'),
        line(25,61,498));
      const stats:[Field,string,Part['glyph'],string,Field][]=[['cpu','处理器','cpu','mint','frequency'],['memory','内存','memory-stick','blue','ram'],['temp','温度','thermometer','amber','tempPeak']];
      stats.forEach(([field,label,glyph,color,sub],i)=>{
        const x=26+i*171;
        preview.push(icon(x,83,19,glyph,color),text(x+26,80,116,label,16,'soft'),metric(x-1,104,154,field,39));
        const left=28+i*327;
        detail.push(panel(left,88,312,166),icon(left+23,109,24,glyph,color),text(left+58,106,210,label,21),metric(left+21,137,268,field,49),
          metric(left+24,209,270,sub,17,'soft'));
      });
      preview.push(block('trace',25,171,498,130,{field:'cpu'}));
      detail.push(block('monitor',29,276,966,288,{field:'cpu'}),line(29,583,966),
        icon(32,612,24,'hard-drive'),text(67,609,200,'数据分区',20),metric(29,650,293,'disk',25),
        block('progress',32,705,273,9,{field:'storage',radius:4}),
        icon(361,612,24,'wifi'),text(396,609,206,'无线网络',20),metric(358,650,294,'wifi',25),metric(359,693,283,'ip',18,'soft'),
        icon(687,612,24,'monitor'),text(722,609,218,'屏幕',20),metric(685,650,309,'screen',23),
        text(686,693,91,'已运行',18,'soft'),metric(769,693,224,'uptime',18));
      break;
    }
    case 'shift':{
      doc.accent='#E69340';
      preview.push(icon(25,21,24,'clock','amber'),text(58,20,153,'本地时间',19),date(232,21,290,'yearMonth',17,'soft','right'),
        clock(6,57,295,112,'','ink','right'),clock(311,112,73,50,'seconds','amber'),
        date(392,99,128,'weekday',24,'ink','right'),date(369,139,151,'monthDay',18,'soft','right'),
        line(25,219,498),block('week',22,233,504,75));
      detail.push(date(41,113,416,'long',25),clock(15,151,361,135,'','ink','right'),clock(388,217,90,62,'seconds','amber'),
        line(41,354,425),block('tracker',41,385,424,98,{text:'累计次数'}),
        panel(501,88,495,427),block('month',521,105,455,394),
        block('dayline',39,567,946,153));
      break;
    }
    case 'usage':{
      doc.accent='#699EF2';
      preview.push(icon(25,20,23,'layers','blue'),text(58,18,132,'AI 用量',19),metric(191,21,181,'usageStatus',14,'soft','right'),metric(377,21,146,'period',14,'soft','right'),
        metric(22,54,223,'periodTokens',49),text(255,56,116,'今日',15,'soft'),metric(254,80,130,'today',25),
        text(401,56,118,'日均',15,'soft'),metric(400,80,124,'periodAverage',25),
        block('mix',25,135,498,68),block('daily',25,219,498,84,{color:'blue'}));
      detail.push(metric(32,90,284,'period',20,'soft'),metric(27,121,300,'periodTokens',62),
        text(354,105,199,'今日 Token',19,'soft'),metric(350,142,203,'today',35),
        text(577,105,197,'日均 Token',19,'soft'),metric(574,142,198,'periodAverage',35),
        text(793,105,199,'请求次数',19,'soft'),metric(789,142,201,'periodRequests',35),
        panel(28,222,968,128),block('mix',52,242,920,88),
        block('daily',33,374,958,183,{color:'blue'}),line(33,580,958),block('year',33,601,958,141,{color:'blue'}));
      break;
    }
    case 'blank':doc.name='我的卡片';break;
  }
  return doc;
}
