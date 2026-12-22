import { useEffect, useMemo, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import { Check, ChevronDown, Search } from 'lucide-react';
import { Modal } from './ui';
import { listZones, localZone, zoneGroups, zoneLabel, type ZoneId } from './zones';
import './time-zone.css';

type Props = { value: string; label: string; disabled?: boolean; onChange: (id: ZoneId) => void };

function ZoneDialog({ value, label, onChange, close }: Props & { close: () => void }) {
  const [query,setQuery] = useState('');
  const [group,setGroup] = useState(0);
  const [at,setAt] = useState(Date.now);
  const search = useRef<HTMLInputElement>(null);
  const list = useRef<HTMLDivElement>(null);
  const here = useMemo(localZone, []);
  const rows = useMemo(() => listZones(group, query, at), [group, query, at]);
  function choose(id: ZoneId) {
    if (id !== value) onChange(id);
    close();
  }
  useEffect(() => {
    const focus = requestAnimationFrame(() => search.current?.focus());
    const timer = setInterval(() => setAt(Date.now()), 10000);
    return () => { cancelAnimationFrame(focus); clearInterval(timer); };
  }, []);
  useEffect(() => { if (list.current) list.current.scrollTop = 0; }, [group, query]);
  return <Modal title={label} className="zone-dialog" onClose={close}>
    <div className="zone-tools">
      <div className="zone-search"><Search size={16}/>
        <input type="search" aria-label="搜索时区" placeholder="城市、国家或 UTC 偏移" ref={search}
          value={query} onChange={e=>setQuery(e.target.value)} onKeyDown={e=>{
            if (e.nativeEvent.isComposing) return;
            if (e.key==='Enter') { e.preventDefault(); if (rows.length) choose(rows[0].id); }
            if (e.key==='ArrowDown') { e.preventDefault(); list.current?.querySelector('button')?.focus(); }
          }}/>
      </div>
      {here && <button type="button" className="zone-here" title={zoneLabel(here,at)} onClick={()=>choose(here)}>使用本机时区</button>}
    </div>
    <div className="zone-areas" role="group" aria-label="地区">{zoneGroups.map((name,i)=>
      <button key={name} type="button" aria-pressed={!query.trim() && group===i} onClick={()=>{setQuery('');setGroup(i);}}>{name}</button>)}</div>
    <div className="zone-list" ref={list} onKeyDown={e=>{
      const row = e.target as HTMLElement;
      if (e.key==='ArrowUp' || e.key==='ArrowDown') {
        e.preventDefault();
        const next = e.key==='ArrowDown' ? row.nextElementSibling : row.previousElementSibling ?? search.current;
        if (next instanceof HTMLElement) next.focus();
      }
    }}>
      {rows.map(z=><button key={z.id} type="button" aria-pressed={z.id===value} title={z.id} onClick={()=>choose(z.id)}>
        <span className="zone-place"><b>{z.city}</b><span>{z.country}</span></span>
        <span>{z.utc}</span><time>{z.time}</time>{z.id===value && <Check size={16} strokeWidth={2.4}/>}
      </button>)}
      {!rows.length && <p role="status">没有匹配的时区</p>}
    </div>
  </Modal>;
}

export function TimeZonePicker(props: Props) {
  const [open,setOpen] = useState(false);
  return <>
    <button type="button" disabled={props.disabled} aria-label={props.label+'：'+zoneLabel(props.value)} aria-haspopup="dialog"
      aria-expanded={open} className="desk-choice-trigger zone-trigger" onClick={()=>setOpen(true)}>
      <span>{zoneLabel(props.value)}</span><ChevronDown size={15}/>
    </button>
    {open && createPortal(<ZoneDialog {...props} close={()=>setOpen(false)}/>, document.body)}
  </>;
}
