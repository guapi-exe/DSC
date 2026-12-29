import { createContext, useCallback, useContext, useEffect, useRef, useState } from 'react';
import type { ExtensionWorkspace, InstalledExtension } from '../../protocol/extensions';
import type { DashboardBoard } from '../../protocol/workspace';
import { command, desktopRuntime } from './bridge';
import { useDesk, type Page } from './context';
import { useBoardData, widgetFilter } from './dashboard/data';
import { WidgetContent } from './dashboard/WidgetContent';
import { useWindowVisible } from './visibility';
import PageActions from './PageActions';
import { errorText } from './ui';

const blank:ExtensionWorkspace={schemaVersion:1,revision:0,extensions:[]};
export function useRegistry(){
  const [registry,setRegistry]=useState(blank),[error,setError]=useState('');
  const requestedEditor=useRef<string|null>(null);
  const visible=useWindowVisible();
  const accept=useCallback((next:ExtensionWorkspace)=>{setRegistry(last=>next.revision>last.revision?next:last);setError('');},[]);
  const refresh=useCallback(async()=>{try{if(desktopRuntime)accept(await command<ExtensionWorkspace>('get_extension_workspace'));}catch(e){setError(errorText(e));}},[accept]);
  useEffect(()=>{
    if(!visible || !desktopRuntime)return;
    let stopped=false, timer=0, stamp='';
    const poll=async()=>{
      try {
        const current=await command<string>('get_extension_stamp');
        if(!stopped && current!==stamp){
          const next=await command<ExtensionWorkspace>('get_extension_workspace');
          if(!stopped){accept(next);stamp=current;}
        }
      } catch(e) { if(!stopped)setError(errorText(e)); }
      if(!stopped)timer=window.setTimeout(poll,2000);
    };
    void poll();
    return ()=>{stopped=true;window.clearTimeout(timer);};
  },[visible,accept]);
  return {registry,accept,refresh,error,requestedEditor};
}
export const RegistryContext=createContext<ReturnType<typeof useRegistry>|null>(null);
export function useExtensions(){const api=useContext(RegistryContext);if(!api)throw Error('Extension registry unavailable');return api;}
export function extensionPage(entry:InstalledExtension){return entry.enabled&&entry.package.kind==='desktop.page'?entry.package:null;}
export function BoardView({board,extensionId,links}:{board:DashboardBoard;extensionId:string;links:{target:Page;label:string}[]}){
  const {app,navigate}=useDesk();
  const {requestedEditor}=useExtensions();
  const {results,audio}=useBoardData(board,0,app.device.connected?app.device.address:null,app.data.usage.collectedAt);
  return <><PageActions>{links.map(link=><button type="button" className="button" key={link.target} onClick={()=>navigate(link.target)}>{link.label}</button>)}<button className="button" onClick={()=>{requestedEditor.current=extensionId;navigate('extensions');}}>编辑此页面</button></PageActions><div className="board-grid">{board.widgets.map(w=><section className="board-widget" key={w.id} style={{gridColumn:(w.layout.x+1)+' / span '+w.layout.w,gridRow:(w.layout.y+1)+' / span '+w.layout.h}}><header><h2>{w.title}</h2></header><div className="board-widget-content"><WidgetContent widget={w} usage={results[JSON.stringify(widgetFilter(board,w))]} audio={audio} app={app}/></div></section>)}</div></>;
}
