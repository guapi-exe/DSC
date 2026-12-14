import { useWindowVisible } from './visibility';
import { useEffect, useRef, useState } from 'react';
import { ChevronLeft, ChevronRight, Circle, Monitor, MousePointer2, RotateCcw } from 'lucide-react';
import { command } from './bridge';
import type { AppState, CardEvent, CardScene, InstalledCard } from './types';
import Scene from './Scene';
import { errorText } from './ui';

export function orderedCards(app: AppState): InstalledCard[] {
  return [...app.cards].sort((a, b) => {
    const ai = app.settings.cardOrder.indexOf(a.manifest.id), bi = app.settings.cardOrder.indexOf(b.manifest.id);
    return (ai < 0 ? 999 : ai) - (bi < 0 ? 999 : bi);
  });
}

export default function DevicePreview({ app, activeCard, onActive, onError, compact = false, homeSurface }: { app: AppState; activeCard?: string; onActive?: (id: string) => void; onError?: (message: string) => void; compact?: boolean; homeSurface?: Surface }) {
  const visible = useWindowVisible();
  const [carouselId, setCarouselId] = useState('');
  const cards = orderedCards(app).filter(card => card.enabled);
  const cardKey = cards.map(card => card.manifest.id).join(',');
  const selectedId = activeCard || carouselId || app.settings.activeCardId;
  const selected = cards.find(c => c.manifest.id === selectedId) || cards[0];
  const grid = !activeCard && app.settings.layout === 'grid';
  useEffect(() => {
    setCarouselId('');
    if (!visible || homeSurface || activeCard || !app.settings.carouselEnabled || !cards.length) return;
    let index = Math.max(0, cards.findIndex(card => card.manifest.id === app.settings.activeCardId));
    const timer = window.setInterval(() => {
      index = (index + 1) % cards.length;
      setCarouselId(cards[index].manifest.id);
    }, app.settings.carouselSeconds * 1000);
    return () => window.clearInterval(timer);
  }, [visible, homeSurface, activeCard, app.settings.activeCardId, app.settings.carouselEnabled, app.settings.carouselSeconds, cardKey]);
  const selectNext = onActive ? (delta: number) => {
    if (!cards.length) return;
    const index = cards.findIndex(card => card.manifest.id === selected?.manifest.id);
    onActive(cards[(index + delta + cards.length) % cards.length].manifest.id);
  } : undefined;
  const shown = grid ? cards.slice(0, 4) : selected ? [selected] : [];
  const viewKey = (grid ? 'grid:' : 'card:') + shown.map(card => card.manifest.id).join(',');
  return <PreviewWorkspace key={viewKey} app={app} shown={shown} selected={selected} grid={grid}
    visible={visible} compact={compact} count={cards.length} index={selected ? cards.indexOf(selected) : -1}
    onStep={selectNext} onError={onError} homeSurface={homeSurface}/>;
}

type Surface = 'preview' | 'detail';
type PreviewProps = {
  app: AppState; shown: InstalledCard[]; selected?: InstalledCard; grid: boolean;
  visible: boolean; compact: boolean; count: number; index: number;
  homeSurface?:Surface; onStep?: (delta: number) => void; onError?: (message: string) => void;
};

function PreviewWorkspace({ app, shown, selected, grid, visible, compact, count, index, onStep, onError, homeSurface }: PreviewProps) {
  const surfaces = selected?.manifest.surfaces;
  const dual = !grid && Boolean(surfaces?.includes('preview') && surfaces.includes('detail'));
  const [selectedSurface, setSurface] = useState<Surface>('preview');
  const surface = homeSurface ?? selectedSurface;
  const small = dual && surface === 'preview';
  const quarterTurn = !homeSurface && (app.settings.rotation === 90 || app.settings.rotation === 270);
  const logicalWidth = small ? 548 : quarterTurn ? app.device.height : app.device.width;
  const logicalHeight = small ? 322 : quarterTurn ? app.device.width : app.device.height;
  const frameWidth = quarterTurn ? logicalHeight : logicalWidth;
  const frameHeight = quarterTurn ? logicalWidth : logicalHeight;
  const width = grid ? Math.round(logicalWidth / 2) : logicalWidth;
  const height = grid ? Math.round(logicalHeight / 2) : logicalHeight;
  const requestedSurface = dual ? surface : undefined;
  const frameKey = [requestedSurface, width, height].join('/');
  const [frame, setFrame] = useState<{ key: string; scenes: CardScene[] }>({ key: '', scenes: [] });
  const [previewError, setPreviewError] = useState('');
  const [revision, setRevision] = useState(0);
  const sending = useRef(false);

  useEffect(() => {
    if (!visible) return;
    let active = true, rendering = false;
    async function refresh() {
      if (rendering || document.hidden) return;
      rendering = true;
      try {
        const scenes = await Promise.all(shown.map(card => command<CardScene>('render_card_preview', {
          id: card.manifest.id, width, height, theme: app.settings.theme, ...(requestedSurface ? { surface: requestedSurface } : {})
        })));
        if (active) { setFrame({ key: frameKey, scenes }); setPreviewError(''); }
      } catch (error) { if (active) setPreviewError(errorText(error)); }
      finally { rendering = false; }
    }
    void refresh();
    const timer = window.setInterval(refresh, 1000);
    return () => { active = false; window.clearInterval(timer); };
    // The workspace key tracks the displayed card IDs and their order.
  }, [visible, frameKey, requestedSurface, width, height, revision, app.settings.theme, app.settings.timeZone, app.cards, app.data]);

  const sendEvent = async (id: string, event: CardEvent, navigation?: 'home') => {
    if (sending.current) return;
    sending.current = true;
    try {
      await command<CardScene>('dispatch_card_event', { id, event });
      if (navigation === 'home') setSurface('preview');
      setRevision(value => value + 1);
    } catch (error) { onError?.(errorText(error)); }
    finally { sending.current = false; }
  };
  const legacyEvent = (event: CardEvent) => {
    if (selected) void sendEvent(selected.manifest.id, event);
  };
  const stageWidth = dual ? Math.min(548, 365 * frameWidth / frameHeight) : 245 * frameWidth / frameHeight;
  return <div className={`preview-shell ${compact ? 'compact' : ''}`}>
    <div className="preview-workspace">
      {dual && !homeSurface && <div className="segmented" role="group" aria-label="卡片预览界面">
        {(['preview', 'detail'] as const).map(value => <button key={value} type="button"
          aria-pressed={surface === value} className={surface === value ? 'selected' : ''} onClick={() => setSurface(value)}>
          {value === 'preview' ? '首页小卡' : '详情'}
        </button>)}
      </div>}
      <div className="device-object" style={{ '--preview-width': `${stageWidth}px` } as React.CSSProperties}>
        <div className="device-screen" style={{ aspectRatio: `${frameWidth}/${frameHeight}` }}>
          {previewError ? <div className="preview-empty"><Monitor size={30}/><span>卡片预览失败</span><small>{previewError}</small></div>
            : !shown.length ? <div className="preview-empty"><Monitor size={30}/><span>还没有启用的卡片</span><small>请启用至少一张卡片。</small></div>
            : <div className={grid ? 'screen-grid' : 'screen-single'} style={{ width: `${logicalWidth / frameWidth * 100}%`, height: `${logicalHeight / frameHeight * 100}%`,
              position: 'absolute', top: '50%', left: '50%', transform: `translate(-50%, -50%) rotate(${homeSurface?0:app.settings.rotation}deg)` }}>
              {frame.key === frameKey && frame.scenes.map((scene, i) => {
                const card = shown[i];
                return <Scene key={card.manifest.id} scene={scene} label={`${card.manifest.name}预览`}
                  onAction={grid || compact ? undefined : (id, navigation) => {
                    const action=scene.actions?.find(a=>a.id===id);
                    if(action?.notes){onError?.('便签内容操作请打开“桌面便签”页面。');return;}
                    if(action?.clock){onError?.('计时和闹钟操作请打开“时钟”页面。');return;}
                    void sendEvent(card.manifest.id, { type: 'action', id }, navigation);
                  }}/>;
              })}
              {!homeSurface && !small && app.settings.showStatusBar && <svg viewBox={`0 0 ${logicalWidth} 28`} className="preview-status-overlay" style={{ height: `${28 / logicalHeight * 100}%` }}><rect width={logicalWidth} height={28} fill="#101820"/><text x={12} y={4} dominantBaseline="text-before-edge" fill="#A0B0BC" fontSize={14} fontFamily="Segoe UI, sans-serif">DSC · 转动换卡 · 短按进入</text></svg>}
            </div>}
        </div>
      </div>
      {!homeSurface&&<div className="preview-spec"><span>{frameWidth} × {frameHeight}</span><span>{app.settings.fpsLimit} FPS 上限</span><span>{app.settings.rotation}°</span></div>}
    </div>
    {!compact && <div className="preview-footer">
      <div className="preview-card-name"><span>{grid ? '网格视图' : selected?.manifest.name || '无卡片'}</span><span className="muted">{app.settings.carouselEnabled ? '自动轮播' : '当前卡片'}</span></div>
      <div className="preview-pagination"><button className="icon-button" aria-label="上一张卡片" title="上一张卡片" disabled={!count || !onStep} onClick={() => onStep?.(-1)}><ChevronLeft size={18}/></button>
        <span>{index + 1} / {count}</span><button className="icon-button" aria-label="下一张卡片" title="下一张卡片" disabled={!count || !onStep} onClick={() => onStep?.(1)}><ChevronRight size={18}/></button></div>
    </div>}
    {!compact && dual && <p className="event-controls">可预览页面切换；便签与时钟操作请进入对应功能页。</p>}
    {!compact && !grid && !dual && selected && <details className="event-controls"><summary><MousePointer2 size={14}/>模拟设备滚轮与按键</summary><div>
      <button className="button button-small" onClick={() => legacyEvent({type:'rotate', delta:-1})}>向左旋转</button>
      <button className="button button-small" onClick={() => legacyEvent({type:'click'})}><Circle size={13}/>按下</button>
      <button className="button button-small" onClick={() => legacyEvent({type:'rotate', delta:1})}>向右旋转</button>
      <button className="button button-small" onClick={() => legacyEvent({type:'back'})}><RotateCcw size={13}/>返回</button>
    </div></details>}
  </div>;
}
