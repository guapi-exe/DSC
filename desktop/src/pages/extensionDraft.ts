import type { ExtensionKind, ExtensionPackage, DesktopPageExtension } from '../../../protocol/extensions';
import { widgets, metricsBySource } from '../dashboard/model';
import pageExample from '../../../examples/extensions/studio-overview.dsc.json';
import cardExample from '../../../examples/extensions/counter-card.dsc.json';

export function freshId(base:string, taken:Set<string>) {
  const stem=base.slice(0,40);
  let id=stem,index=2;
  while(taken.has(id))id=stem+'-'+index++;
  return id;
}
export function withIdentity(pkg:ExtensionPackage,id:string,name:string):ExtensionPackage {
  const copy=structuredClone(pkg);
  copy.id=id;copy.name=name;
  if(copy.kind==='desktop.page'){copy.page.id=id;copy.page.name=name;}
  else {copy.card.manifest.id=id;copy.card.manifest.name=Array.from(name).slice(0,48).join('');}
  return copy;
}
export function demoTemplate(kind:ExtensionKind,id:string,name:string) {
  return withIdentity((kind==='desktop.page'?pageExample:cardExample) as ExtensionPackage,id,name);
}
export function parsePackage(text:string):ExtensionPackage{
  if(new TextEncoder().encode(text).length>524288)throw Error('扩展 JSON 超过 512 KiB。');
  let value;
  try{value=JSON.parse(text);}catch{throw Error('JSON 语法有误，请检查逗号、引号和括号。');}
  if(value?.schemaVersion!==1||!['desktop.page','device.card'].includes(value.kind))throw Error('当前仅支持 v1 桌面页面与设备卡片。');
  if(typeof value.id!=='string'||typeof value.name!=='string')throw Error('请填写扩展 ID 与名称。');
  return value as ExtensionPackage;
}
// A browser demo cannot invoke the native validator. Check all shapes consumed by the visual editor.
export function visualPage(value:ExtensionPackage):DesktopPageExtension {
  if(value.kind!=='desktop.page')throw Error('设备卡片在高级 JSON 中编辑。');
  const board=value.page;
  if(!board||board.columns!==12||typeof board.name!=='string'||!board.filter||!Array.isArray(board.widgets)||board.widgets.length>32)throw Error('页面必须包含筛选配置、12 列布局和有效组件列表。');
  for(const list of [board.filter.providers,board.filter.models,board.filter.tools??[]]){
    if(!Array.isArray(list)||list.some(item=>typeof item!=='string'))throw Error('筛选配置应为字符串列表。');
  }
  const seen=new Set<string>();
  for(const w of board.widgets){
    if(!w||typeof w.id!=='string'||seen.has(w.id)||typeof w.title!=='string'||!Object.hasOwn(widgets,w.kind)||!w.binding||!Object.hasOwn(metricsBySource,w.binding.source)||!widgets[w.kind].sources.includes(w.binding.source)||!w.options||typeof w.options!=='object'||!w.layout)throw Error('组件类型、标识、数据绑定或布局无效。');
    const {x,y,w:width,h}=w.layout;
    if(![x,y,width,h].every(Number.isInteger)||x<0||y<0||width<1||h<1||x+width>12||y+h>200||h>12)throw Error('组件超出 12 列画布或行数上限。');
    if(w.options.text!==undefined&&typeof w.options.text!=='string')throw Error('文本组件的内容应为字符串。');
    seen.add(w.id);
  }
  return value;
}
