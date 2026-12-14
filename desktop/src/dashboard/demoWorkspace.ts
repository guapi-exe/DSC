import defaultWorkspace from '../../../protocol/dashboard-default.json';
import { defaultApplicationPreferences, defaultUsageFilter } from '../../../protocol/workspace';
import type { ApplicationPreferences, ApplicationSettingsState, DashboardBoard, DashboardWidget, DashboardWorkspace, UsageAnalysis, UsageConfig, UsageFilter, UsageSourceKind, UsageWorkspace } from '../../../protocol/workspace';
import type { UsageSummary } from '../types';
import { metricsBySource, newId, widgets } from './model';

const ns='t113.browser.workspace.v1.';
function read<T>(key:string,fallback:T):T {const value=localStorage.getItem(ns+key);return value?JSON.parse(value):structuredClone(fallback);}
function write(key:string,value:unknown){localStorage.setItem(ns+key,JSON.stringify(value));}
const initial=defaultWorkspace as DashboardWorkspace;
const sources:UsageSourceKind[]=['codex','claude','gemini','opencode','pi','openclaw','omp','qwen','kimi','cline','roo','hermes','copilot'];
const usageConfig:UsageConfig={sources:sources.map(kind=>({id:kind,kind,enabled:false,path:''})),timeZone:'UTC',lookbackDays:30};
const emptyTotals={requests:0,inputTokens:0,outputTokens:0,cacheReadTokens:0,cacheWriteTokens:0,totalTokens:0,costUsd:null,estimatedCost:false};
const warning='浏览器演示无法读取电脑上的用量记录。';
const summary:UsageSummary={...emptyTotals,source:'本机工具',scope:'本机',collectedAt:null,sourceLastEventAt:null,freshness:'unconfigured',period:'',timeZone:'UTC',models:[],daily:[],warnings:[warning]};
function getUsage():UsageWorkspace{const stored=read('usage',usageConfig);const config={...stored,sources:[...stored.sources,...usageConfig.sources.filter(s=>!stored.sources.some(old=>old.kind===s.kind))]};return {config,summary:{...summary,timeZone:config.timeZone},providers:[],sources:config.sources.map(s=>({id:s.id,status:s.enabled?'stale':'disabled',lastScanAt:null,lastEventAt:null,filesScanned:0,warning:s.enabled?warning:null}))};}
function getSettings(p:ApplicationPreferences):ApplicationSettingsState{return {preferences:{...defaultApplicationPreferences,...p},autostartActual:false,autostartError:null,windowVisible:true,trayAvailable:false};}
function assert(condition:unknown,message:string):asserts condition {if(!condition)throw new Error(message);}
function string(value:unknown,max:number,empty=false){return typeof value==='string'&&value.length<=max&&(empty||value.trim().length>0);}
function integer(value:unknown,min:number,max:number){return Number.isInteger(value)&&Number(value)>=min&&Number(value)<=max;}
function date(value:unknown){return value==null || (typeof value==='string'&&/^\d{4}-\d{2}-\d{2}$/.test(value)&&!Number.isNaN(Date.parse(value))&&new Date(value).toISOString().slice(0,10)===value);}
function dates(from:unknown,to:unknown){return date(from)&&date(to)&&(!from||!to||String(from)<=String(to));}
function checkBoard(b:DashboardBoard){
  assert(b&&string(b.name,80)&&string(b.id,80)&&string(b.description,1024,true)&&b.columns===12,'看板名称、说明或列数无效。');
  const f=b.filter;assert(f&&dates(f.from,f.to)&&['hour','day'].includes(f.granularity)&&[f.tools||[],f.providers,f.models].every(a=>Array.isArray(a)&&a.length<=64&&a.every(s=>string(s,240))),'看板筛选条件无效。');
  assert(Array.isArray(b.widgets)&&b.widgets.length<=32,'看板最多包含 32 个组件。');
  const ids=new Set<string>(),placed:DashboardWidget['layout'][]=[];
  for(const w of b.widgets){
    assert(w && string(w.id,80)&&!ids.has(w.id)&&string(w.title,128)&&Object.hasOwn(widgets,w.kind),'组件名称、类型或标识无效。');ids.add(w.id);
    const l=w.layout;assert(l&&integer(l.x,0,11)&&integer(l.y,0,199)&&integer(l.w,1,12)&&integer(l.h,1,12)&&l.x+l.w<=12&&l.y+l.h<=200,'组件超出网格范围。');
    assert(!placed.some(p=>p.x<l.x+l.w&&p.x+p.w>l.x&&p.y<l.y+l.h&&p.y+p.h>l.y),'组件位置重叠。');placed.push(l);
    const bnd=w.binding;assert(bnd&&widgets[w.kind].sources.includes(bnd.source)&&(!bnd.metric||metricsBySource[bnd.source].includes(bnd.metric))&&dates(bnd.from,bnd.to),'组件数据绑定无效。');
    for(const key of ['tool','provider','model'] as const)assert(bnd[key]==null||string(bnd[key],240),'限定条件无效。');
    const o=w.options;assert(o&&typeof o==='object'&&!Array.isArray(o)&&Object.keys(o).every(k=>['style','groupBy','rows','text','showSeconds','format','color'].includes(k)),'组件显示配置无效。');
    assert((o.style===undefined||['line','bar'].includes(o.style))&&(o.groupBy===undefined||['model','provider','tool'].includes(o.groupBy))&&(o.rows===undefined||integer(o.rows,1,50))&&(o.text===undefined||string(o.text,4000,true))&&(o.showSeconds===undefined||typeof o.showSeconds==='boolean')&&(o.format===undefined||['auto','number','tokens','usd','percent'].includes(o.format))&&(o.color===undefined||/^#[\da-f]{6}$/i.test(o.color)),'组件显示参数无效。');
  }
}
function save(ws:DashboardWorkspace,previous:DashboardWorkspace){
  assert(ws.schemaVersion===1&&Array.isArray(ws.boards)&&ws.boards.length>0&&ws.boards.length<=20,'看板数量或版本无效。');
  ws.boards.forEach(checkBoard);
  assert(new Set(ws.boards.map(b=>b.id)).size===ws.boards.length&&ws.boards.some(b=>b.id===ws.activeBoardId),'看板标识无效。');
  const next={...ws,revision:previous.revision+1};write('boards',next);return next;
}
export async function workspaceDemo(name:string,args:Record<string,unknown>):Promise<unknown>{
  if(name==='get_application_settings')return getSettings(read('preferences',defaultApplicationPreferences));
  if(name==='save_application_settings'){const p=args.preferences as ApplicationPreferences;write('preferences',p);return getSettings(p);}
  if(name==='get_usage_workspace'||name==='refresh_native_usage')return getUsage();
  if(name==='save_usage_config'){write('usage',args.config);return getUsage();}
  if(name==='query_usage'){const result:UsageAnalysis={filter:(args.filter as UsageFilter)||defaultUsageFilter,timeZone:getUsage().config.timeZone,collectedAt:null,sourceLastEventAt:null,freshness:'unconfigured',totals:emptyTotals,series:[],byModel:[],byProvider:[],byTool:[],warnings:[warning]};return result;}
  if(name==='get_board_audio'||name==='save_board_audio')throw new Error('板载麦克风需要已配对的桌面设备连接。');
  const current=read('boards',initial);
  if(name==='get_dashboard_workspace')return current;
  if(name==='reset_dashboard_workspace')return save(structuredClone(initial),current);
  if(name==='export_dashboard_json'){const board=current.boards.find(b=>b.id===args.id);assert(board,'找不到看板。');return JSON.stringify({schemaVersion:1,board},null,2);}
  assert(args.expectedRevision===current.revision,'工作区已修改，请重新读取后再保存。');
  if(name==='save_dashboard_workspace')return save(args.workspace as DashboardWorkspace,current);
  if(name==='import_dashboard'){
    assert(typeof args.text==='string'&&new Blob([args.text]).size<=262144,'文件过大或内容无效。');
    const data=JSON.parse(args.text);assert(data.schemaVersion===1,'不支持的看板版本。');checkBoard(data.board);
    const board:DashboardBoard={...data.board,id:newId(),widgets:data.board.widgets.map((w:DashboardWidget)=>({...w,id:newId()}))};
    return save({...current,activeBoardId:board.id,boards:[...current.boards,board]},current);
  }
  throw new Error('未知的工作区命令。');
}
