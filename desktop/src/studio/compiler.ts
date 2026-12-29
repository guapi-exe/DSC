import {check,capacity,permissions,type Design,type Kind} from './model';
import {sameObject} from '../equal';
import {runtime} from './runtime';
import {legacyRuntime} from './legacy';
import type {CardManifest} from '../types';

const marker='-- DSC-STUDIO:1 ';
export type Sources={manifest:CardManifest;source:string;modules:Record<string,string>;revision?:string};
/** Only checked primitives, arrays and records reach the Lua encoder. */
function lua(value:unknown):string{
  if(typeof value==='string')return '"'+value.replace(/[\x00-\x1f\x7f"\\]/g,ch=>'\\'+ch.charCodeAt(0).toString().padStart(3,'0'))+'"';
  if(typeof value==='number'||typeof value==='boolean')return String(value);
  if(Array.isArray(value))return '{\n'+value.map(item=>lua(item)).join(',\n')+'\n}';
  if(!value||typeof value!=='object')throw Error('设计字段不完整。');
  return '{'+Object.entries(value).map(([k,v])=>'['+lua(k)+']='+lua(v)).join(',')+'}';
}
export function compile(input:Design):Sources{
  const doc=check(input);
  const visible=(items:Design['preview'])=>items.filter(item=>!item.hidden);
  const preview=visible(doc.preview),detail=visible(doc.detail);
  if(!preview.length||!detail.length)throw Error('首页和详情请各放置至少一个可见组件。');
  const warning=capacity(preview,'preview').error||capacity(detail,'detail').error;
  if(warning)throw Error(warning);
  const scopes=permissions(doc);
  const has=(kind:Kind)=>detail.some(p=>p.kind===kind);
  const [icon,description]=has('monitor')?['activity','查看处理器、内存和温度的实时变化。']:
    has('daily')?['chart-column','按日查看 Token 用量，切换近 7 天或 30 天。']:
    has('month')?['calendar-days','查看月历，点击月份回到本月。']:['layers','使用 DSC Studio 设计的双视图卡片'];
  const manifest:CardManifest={schemaVersion:1,id:doc.id,name:doc.name,version:doc.version,description,author:'DSC Studio',category:'custom',
    icon,accent:doc.accent,entry:'card.lua',refreshMs:scopes.some(p=>p==='clock'||p==='system.info')?1000:10000,permissions:scopes,settings:[],surfaces:['preview','detail']};
  const source=marker+JSON.stringify(doc)+'\nlocal view = require("studio.view")\nreturn view(require("studio.layout"))\n';
  const modules={'studio.view':runtime,'studio.layout':'return '+lua({name:doc.name,theme:doc.theme,accent:doc.accent,preview,detail})+'\n'};
  if(new TextEncoder().encode(source+runtime+modules['studio.layout']).length>125*1024)throw Error('卡片超过安装大小限制，请精简文字或组件。');
  return {manifest,source,modules};
}
export function decode(card:Sources){
  if(!card.source.startsWith(marker))throw Error('这张卡片请使用代码编辑器。');
  const doc=check(JSON.parse(card.source.slice(marker.length).split('\n',1)[0]));
  const clean=compile(doc);
  // Only the original, known renderer can replace the current renderer here. All
  // design fields, permissions, manifest, entry and generated layout still have to match.
  if(card.modules['studio.view']===legacyRuntime){
    const original=['text','metric','clock','date','progress','bars','sparkline','icon','rect','line','counter'];
    const fields=['cpu','memory','temp','storage','wifi','tokens','today','requests','custom'];
    if([...doc.preview,...doc.detail].some(p=>!original.includes(p.kind)||!fields.includes(p.field)||
      (p.kind==='clock'&&p.text==='seconds')||(p.kind==='date'&&['monthDay','weekday','yearMonth','long'].includes(p.text))||
      ['blue','purple','mint','amber','rule'].includes(p.color)))throw Error('新版组件需要更新的 Studio 运行脚本。');
    clean.modules['studio.view']=legacyRuntime;
  }
  if(!sameObject(card.manifest,clean.manifest)||clean.source!==card.source||Object.keys(card.modules).length!==2||Object.entries(clean.modules).some(([name,value])=>card.modules[name]!==value))
    throw Error('源码已在 Studio 外修改，继续编辑请使用代码编辑器。');
  return doc;
}
