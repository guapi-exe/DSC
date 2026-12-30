import { Printer3D } from './Printer3D';
import { useEffect, useId, useRef } from 'react';
import type { ReactNode } from 'react';
import { ListChecks, Github, Server, House, Layers, CalendarDays, Music, Activity, CloudSun, Monitor, AudioLines, ChartNoAxesCombined, Clock3, Cpu, FileCode2, MessageSquareText, Gauge, StickyNote, TrendingUp, X } from 'lucide-react';
import type { InstalledCard } from './types';

export function CardIcon({ card, size = 21 }: { card: InstalledCard; size?: number }) {
  const icons: Record<string, typeof Clock3> = { github: Github, servers: Server, 'smart-home': House, 'smart-slot': Layers, music: Music, clock: Clock3, calendar: CalendarDays, 'ai-usage': ChartNoAxesCombined, 'ai-tasks': ListChecks, conversations: MessageSquareText, stocks: TrendingUp, audio: AudioLines, system: Cpu, 'pc-monitor': Monitor, notes: StickyNote, printers: Printer3D, weather: CloudSun };
  const categoryIcons: Record<string, typeof Clock3> = { utility: Activity, ai: Gauge, finance: TrendingUp, audio: AudioLines, custom: FileCode2 };
  const custom: Record<string, typeof Clock3> = {activity: Activity, 'chart-column': ChartNoAxesCombined, 'calendar-days': CalendarDays, layers: Layers};
  const {id,icon,category}=card.manifest;
  const Icon=(Object.hasOwn(icons,id)&&icons[id]) || (category==='custom'&&Object.hasOwn(custom,icon)&&custom[icon]) || categoryIcons[category] || FileCode2;
  return <span className="card-icon"><Icon size={size} strokeWidth={1.65} /></span>;
}

export function Toggle({ checked, onChange, label, disabled = false }: { checked: boolean; onChange: (checked: boolean) => void; label: string; disabled?: boolean }) {
  return <button type="button" className={`toggle ${checked ? 'checked' : ''}`} role="switch" aria-checked={checked} aria-label={label} onClick={() => onChange(!checked)} disabled={disabled}><span /></button>;
}

export function Modal({ title, subtitle, children, onClose, wide = false, className = '' }: { title: string; subtitle?: string; children: ReactNode; onClose: () => void; wide?: boolean; className?: string }) {
  const titleId = useId();
  const subtitleId = useId();
  const ref = useRef<HTMLDivElement>(null);
  const closeRef = useRef(onClose);
  closeRef.current = onClose;
  useEffect(() => {
    const previous = document.activeElement as HTMLElement | null;
    const dialog = ref.current;
    dialog?.focus();
    const handler = (event: KeyboardEvent) => {
      const dialogs=document.querySelectorAll('[role="dialog"]');
      if(dialogs[dialogs.length-1]!==dialog)return;
      if (event.key === 'Escape') closeRef.current();
      if (event.key === 'Tab' && dialog) {
        const focusable = Array.from(dialog.querySelectorAll<HTMLElement>('button:not(:disabled), input:not(:disabled), textarea:not(:disabled), select:not(:disabled), a[href], [tabindex="0"]'))
          .filter(el => el.getClientRects().length > 0 && getComputedStyle(el).visibility !== 'hidden' && !el.closest('[inert], [hidden], [aria-hidden="true"]'));
        const first = focusable[0], last = focusable[focusable.length - 1];
        if (!first) { event.preventDefault(); return; }
        if (event.shiftKey && (document.activeElement === first || document.activeElement === dialog)) { event.preventDefault(); last.focus(); }
        else if (!event.shiftKey && (document.activeElement === last || document.activeElement === dialog)) { event.preventDefault(); first.focus(); }
      }
    };
    document.addEventListener('keydown', handler);
    return () => { document.removeEventListener('keydown', handler); previous?.focus(); };
  }, []);
  return <div className="modal-overlay" onMouseDown={e => { if (e.target === e.currentTarget) onClose(); }}><div ref={ref} tabIndex={-1} role="dialog" aria-modal="true" aria-labelledby={titleId} aria-describedby={subtitle ? subtitleId : undefined} className={`modal ${wide ? 'modal-wide' : ''} ${className}`}><div className="modal-header"><div><h2 id={titleId}>{title}</h2>{subtitle && <p id={subtitleId}>{subtitle}</p>}</div><button className="icon-button" onClick={onClose} aria-label="关闭对话框"><X size={20} /></button></div>{children}</div></div>;
}

export function Empty({ icon: Icon = Activity, title, description, action }: { icon?: typeof Activity; title: string; description: string; action?: ReactNode }) {
  return <div className="empty"><div className="empty-icon" aria-hidden="true"><Icon size={19} strokeWidth={1.7} /></div><h3>{title}</h3><p>{description}</p>{action}</div>;
}

export const formatNumber = (value: number | null | undefined) => value == null ? '—' : new Intl.NumberFormat('zh-CN', { notation: value >= 1e6 ? 'compact' : 'standard', maximumFractionDigits: 1 }).format(value);
export const formatDate = (value: string | null | undefined) => {
  if (!value) return '尚未同步';
  const date = new Date(value);
  return Number.isNaN(date.getTime()) ? value : new Intl.DateTimeFormat('zh-CN', { month: '2-digit', day: '2-digit', hour: '2-digit', minute: '2-digit' }).format(date);
};
export const errorText = (error: unknown) => error instanceof Error ? error.message : String(error);
