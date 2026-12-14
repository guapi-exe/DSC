import { useState } from 'react';
import type { ReactNode } from 'react';
import { ArrowLeft, ArrowRight, GripVertical, Maximize2, Minimize2, Settings2, Trash2 } from 'lucide-react';

interface FrameProps {
  id: string; title: string; cached?: boolean; x: number; y: number; width: number; height: number; editing: boolean;
  first: boolean; last: boolean; onMove: (delta: number) => void;
  onResize: (delta: number) => void; onConfigure: () => void; onRemove: () => void;
  onDropBefore: (id: string) => void; children: ReactNode;
}
const dragType = 'application/x-t113-dashboard-widget';

export default function WidgetFrame({ id, title, cached, x, y, width, height, editing, first, last, onMove, onResize, onConfigure, onRemove, onDropBefore, children }: FrameProps) {
  const [hover, setHover] = useState(false);
  return <article aria-label={title} className={`board-widget${hover ? ' drag-target' : ''}`}
    style={{ gridColumn: `${x+1} / span ${width}`, gridRow: `${y+1} / span ${height}` }}
    onDragOver={e => { if (editing && e.dataTransfer.types.includes(dragType)) { e.preventDefault(); setHover(true); } }}
    onDragLeave={e => { if (!e.currentTarget.contains(e.relatedTarget as Node | null)) setHover(false); }}
    onDrop={e => { setHover(false); const other = e.dataTransfer.getData(dragType); if (editing && other && other !== id) { e.preventDefault(); e.stopPropagation(); onDropBefore(other); } }}>
    <header><h2>{title}</h2>{cached&&<small className="widget-cache">缓存数据</small>}{editing && <span draggable onDragStart={e => { e.dataTransfer.setData(dragType, id); e.dataTransfer.effectAllowed = 'move'; }} title="拖动以调整顺序"><GripVertical size={16} /></span>}</header>
    <div className="board-widget-content">{children}</div>
    {editing && <div className="widget-toolbar" role="group" aria-label={`${title}的布局`}>
      <button className="icon-button" title="前移" aria-label={`前移${title}`} disabled={first} onClick={() => onMove(-1)}><ArrowLeft size={15} /></button>
      <button className="icon-button" title="后移" aria-label={`后移${title}`} disabled={last} onClick={() => onMove(1)}><ArrowRight size={15} /></button>
      <button className="icon-button" title="缩窄" aria-label={`缩窄${title}`} disabled={width <= 1} onClick={() => onResize(-1)}><Minimize2 size={14} /></button>
      <button className="icon-button" title="加宽" aria-label={`加宽${title}`} disabled={width >= 12} onClick={() => onResize(1)}><Maximize2 size={14} /></button>
      <button className="icon-button" title="组件设置" aria-label={`配置${title}`} onClick={onConfigure}><Settings2 size={15} /></button>
      <button className="icon-button danger-text" title="移除组件" aria-label={`移除${title}`} onClick={onRemove}><Trash2 size={14} /></button>
    </div>}
  </article>;
}
