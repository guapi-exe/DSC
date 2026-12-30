import {useEffect, useId, useRef, useState} from 'react';
import {Search, X} from 'lucide-react';
import {hostPlatform} from '../bridge';
import {useDesk} from '../context';

export const groups=['显示与声音','卡片桌面','交互与地区','场景联动','系统维护'] as const;
export type Group=typeof groups[number];
type Link=[Group,string,string?];

export function SettingsFinder({select,weather,canExtend}:{canExtend:boolean;select:(group:Group,label:string)=>void;weather:boolean}){
  const {app,deviceSettings:s,orientation}=useDesk();
  const [query,setQuery]=useState(''),[index,setIndex]=useState(0),[focus,setFocus]=useState(false);
  const field=useRef<HTMLInputElement>(null),id=useId();
  const [display,cards,input,scene,system]=groups;
  const links:Link[]=[
    [display,'工作模式',canExtend?'USB 有线 无线 副屏 wifi':'卡片'],[display,'屏幕亮度','背光'],
    [display,'屏幕方向','旋转 重力 锁定 横屏 竖屏'],[display,'实体屏主题','外观 深色 浅色'],[display,'主页个性化','主题 壁纸 图片 背景 遮罩 动效 圆角 颜色'],
    [display,'屏保与唤醒','时段 休眠 息屏 时钟'],[display,'刷新帧率上限','流畅 FPS'],
    [cards,'显示布局','多卡 单卡'],[cards,'当前卡片','首页 默认'],[cards,'自动轮播'],[cards,'轮播间隔'],[cards,'显示状态栏'],
    [input,'反转滚轮方向','旋钮'],[input,'设备时区','城市 时间'],[input,'勿扰模式','静音 通知'],[input,'演示模式'],
    [scene,'快速场景','工作 夜间 打印监控 离开'],[scene,'打印完成','通知'],[scene,'AI 任务提醒','完成 通知 等待输入 授权 Codex Claude OpenCode'],[scene,'隐藏任务标题','隐私 AI 任务'],[scene,'下载完成','通知'],[scene,'屏幕快捷手势','三指 控制中心'],
    [system,'配置备份与恢复','还原 快照 导出'],[system,'固件管理','升级 更新 回退'],[system,'问题反馈','诊断包 导出'],
    [system,'屏幕存储','缓存 清理 空间 容量'],[system,'设备信息与能力','地址 IP ID 版本 平台 '+hostPlatform],
  ];
  if (weather) links.push([input,'天气城市','定位']);
  if(s.speakerVolume!=null) links.push([display,'播放音量','扬声器 喇叭 声音']);
  if(orientation&&app.device.capabilities.includes('display.orientation')) links.push([display,'副屏跟随方向']);
  if(canExtend) links.push([scene,'登录电脑后自动进入副屏','开机']);
  if(hostPlatform==='Windows'||hostPlatform==='Linux') links.push([scene,hostPlatform+' 通知']);
  links.push([scene,'脚本提醒','快捷指令 自动化 通知']);
  const words=query.toLowerCase().trim().split(/\s+/);
  const matches=links.filter(row=>words.every(q=>row.join(' ').toLowerCase().includes(q)));
  const open=focus&&!!query.trim(),cursor=Math.min(index,matches.length-1);
  const pick=([group,label]:Link)=>{setQuery('');setFocus(false);field.current?.blur();select(group,label);};
  useEffect(()=>{
    function shortcut(e:KeyboardEvent){
      if((e.ctrlKey||e.metaKey)&&e.key.toLowerCase()==='f'&&!e.altKey&&!document.querySelector('[role=dialog]')){
        e.preventDefault();field.current?.focus();field.current?.select();
      }
    }
    window.addEventListener('keydown',shortcut);return()=>window.removeEventListener('keydown',shortcut);
  },[]);
  useEffect(()=>{if(open)document.getElementById(`${id}-${cursor}`)?.scrollIntoView({block:'nearest'});},[cursor,open,id]);
  return <div className="settings-find" onBlur={e=>{if(!e.currentTarget.contains(e.relatedTarget))setFocus(false);}}>
    <Search size={16}/><input ref={field} role="combobox" aria-expanded={open} aria-controls={id} aria-autocomplete="list"
      aria-activedescendant={open&&cursor>=0?`${id}-${cursor}`:undefined} aria-label="搜索设备设置" placeholder="搜索设置"
      value={query} onChange={e=>{setQuery(e.target.value);setIndex(0);}} onFocus={()=>setFocus(true)} onKeyDown={e=>{
        if(e.nativeEvent.isComposing)return;
        if(e.key==='Escape'){setQuery('');e.preventDefault();}
        if(!open||cursor<0)return;
        if(e.key==='Enter'){e.preventDefault();pick(matches[cursor]);}
        if(e.key==='ArrowDown'||e.key==='ArrowUp'){e.preventDefault();setIndex((cursor+matches.length+(e.key==='ArrowUp'?-1:1))%matches.length);}
      }}/>
    {query?<button type="button" aria-label="清除搜索" onClick={()=>{setQuery('');field.current?.focus();}}><X size={14}/></button>:<kbd>{hostPlatform==='macOS'?'⌘ F':'Ctrl F'}</kbd>}
    {open&&<div role="listbox" id={id} aria-label="设置搜索结果">
      {!matches.length&&<p role="status">没有匹配的设置</p>}
      {matches.map((link,i)=><button type="button" key={link[1]} role="option" id={`${id}-${i}`} aria-selected={i===cursor} tabIndex={-1}
        onMouseDown={e=>e.preventDefault()} onClick={()=>pick(link)}><span>{link[1]}</span><small>{link[0]}</small></button>)}
    </div>}
  </div>;
}
