import { useWindowVisible } from '../visibility';
import { useEffect, useState } from 'react';
import { Clock3, Info, LoaderCircle, Monitor, Moon, Sun } from 'lucide-react';
import type { DisplayRuntimeState, IdleClockSettings } from '../../../protocol/screensaver';
import type { CardScene, DeviceSettings } from '../types';
import { command, desktopRuntime } from '../bridge';
import { useDesk } from '../context';
import Scene from '../Scene';
import { errorText, Toggle } from '../ui';

export default function ScreensaverPage() {
  const { app, deviceSettings, editDeviceSettings, busy, notify } = useDesk();
  const visible = useWindowVisible();
  const draft=deviceSettings.idleClock;
  const [scene, setScene] = useState<CardScene | null>(null);
  const [previewError, setPreviewError] = useState('');
  const [runtime, setRuntime] = useState<DisplayRuntimeState | null>(null);
  const [runtimeError, setRuntimeError] = useState('');
  const [controlling, setControlling] = useState(false);
  useEffect(() => {
    if (!visible) return;
    let active = true, pending = false;
    const refresh = async () => {
      if (pending || document.hidden) return;
      pending = true;
      try { const settings: DeviceSettings = { ...deviceSettings, idleClock: draft }; const next = await command<CardScene>('render_idle_preview', { settings, width: 640, height: Math.round(640 * app.device.height / app.device.width) }); if (active) { setScene(next); setPreviewError(''); } }
      catch (error) { if (active) setPreviewError(errorText(error)); }
      finally { pending = false; }
    };
    const delay = window.setTimeout(refresh, 150);
    const timer = window.setInterval(refresh, 1000);
    return () => { active = false; window.clearTimeout(delay); window.clearInterval(timer); };
  }, [visible, draft, deviceSettings, app.device.width, app.device.height]);
  useEffect(() => {
    if (!app.device.connected) { setRuntime(null); setRuntimeError(''); return; }
    if (!visible) return;
    let active = true, pending = false;
    const refresh = async () => { if (pending || document.hidden) return; pending = true; try { const result = await command<DisplayRuntimeState>('get_device_display'); if (active) { setRuntime(result); setRuntimeError(''); } } catch (error) { if (active) setRuntimeError(errorText(error)); } finally { pending = false; } };
    void refresh(); const timer = window.setInterval(refresh, 5000); return () => { active = false; window.clearInterval(timer); };
  }, [visible, app.device.connected]);
  const set = <K extends keyof IdleClockSettings>(key: K, value: IdleClockSettings[K]) => editDeviceSettings({idleClock:{[key]:value}});
  const deviceAction = async (action: 'sleep' | 'wake') => {
    if (app.device.connected && !app.device.capabilities.includes('display.idle-clock')) { notify('当前设备未声明时钟屏保能力，请更新板端运行时。', 'error'); return; }
    setControlling(true);
    try { const next = await command<DisplayRuntimeState>('set_device_display', { action }); setRuntime(next); setRuntimeError(''); notify(action === 'sleep' ? '设备已进入屏保，使用设备上已同步的设置。' : '设备已唤醒，恢复保存的亮度。', 'success'); }
    catch (error) { setRuntimeError(errorText(error)); notify(errorText(error), 'error'); }
    finally { setControlling(false); }
  };
  return <div className="screensaver-page"><div className="clock-layout">
    <section className="panel clock-preview-section"><div className="panel-heading"><h2>时钟预览</h2><span className="tag">{desktopRuntime ? '本机预览' : '浏览器示意'}</span></div><div className="clock-stage" style={{ "--preview-width": `${260 * app.device.width / app.device.height}px` } as React.CSSProperties}><div className="idle-preview" style={{ aspectRatio: `${app.device.width}/${app.device.height}` }}>{scene ? <Scene scene={scene} label="闲置时钟屏保预览" /> : <div className="preview-empty"><Clock3 size={28} /><span>{previewError || '正在生成预览…'}</span></div>}</div></div><div className="idle-preview-caption"><span>{deviceSettings.timeZone} · {draft.hourFormat === '24h' ? '24 小时制' : '12 小时制'}</span><span>亮度效果以设备为准</span></div>{previewError && <div className="editor-error"><Info size={15} />{previewError}</div>}
      <div className="clock-runtime"><h3>设备显示状态</h3>{runtime ? <div className="runtime-summary"><span>状态 <strong>{runtime.state === 'clock' ? '时钟屏保' : runtime.state === 'off' ? '已关闭显示' : '正常显示'}</strong></span><span>当前亮度 <strong>{runtime.effectiveBrightness}%</strong></span><span>目标亮度 <strong>{runtime.targetBrightness}%</strong></span><span>闲置 <strong>{runtime.idleSeconds} 秒</strong></span></div> : <p className="controls-note">{app.device.connected ? '正在读取设备状态。' : '设备未连接，尚无实际亮度数据。'}</p>}{runtimeError && <div className="inline-error">{runtimeError}</div>}{runtime?.warning && <div className="inline-error">{runtime.warning}</div>}<div className="printer-controls"><button className="button" disabled={controlling || busy || !app.device.connected} onClick={() => void deviceAction('sleep')}>{controlling ? <LoaderCircle size={14} className="spin" /> : <Moon size={14} />}立即屏保</button><button className="button" disabled={controlling || busy || !app.device.connected} onClick={() => void deviceAction('wake')}><Sun size={14} />唤醒设备</button></div><p className="controls-note">立即操作使用设备上已同步的设置；本机预览不会改变设备。</p></div>
    </section>
    <div className="clock-options"><section className="panel"><div className="panel-heading"><h2>闲置与唤醒</h2><Toggle label="启用时钟屏保" checked={draft.enabled} onChange={value => set('enabled', value)} /></div><div className="panel-body"><div className="settings-form-row"><div><label className="control-label" htmlFor="idle-seconds">闲置后进入屏保</label><p>从最后一次滚轮或按键操作开始计时。</p></div><div className="number-unit"><input id="idle-seconds" type="number" min={15} max={86400} step={1} value={draft.idleSeconds} onChange={e => set('idleSeconds', Number(e.target.value))} /><span>秒</span></div></div><div className="quick-choice">{[60, 180, 300, 600].map(value => <button key={value} aria-pressed={draft.idleSeconds === value} className={draft.idleSeconds === value ? 'selected' : ''} onClick={() => set('idleSeconds', value)}>{value / 60} 分钟</button>)}</div><div className="settings-form-row"><div><label className="control-label" htmlFor="idle-brightness">屏保亮度</label><p>不会超过正常亮度 {deviceSettings.brightness}%。操作后自动恢复。</p></div><div className="number-unit"><input id="idle-brightness" type="number" min={1} max={30} value={draft.brightness} onChange={e => set('brightness', Number(e.target.value))} /><span>%</span></div></div><div className="settings-form-row"><div><label className="control-label" htmlFor="fade-seconds">淡入淡出</label><p>0 秒为立即切换亮度。</p></div><div className="number-unit"><input id="fade-seconds" type="number" min={0} max={10} value={draft.fadeSeconds} onChange={e => set('fadeSeconds', Number(e.target.value))} /><span>秒</span></div></div></div></section>
      <section className="panel"><div className="panel-heading"><h2>时钟样式</h2></div><div className="panel-body"><div className="settings-form-row"><div><span className="control-label">样式</span></div><div className="segmented" role="group" aria-label="时钟样式">{([{id:'digital',name:'数字时钟'},{id:'minimal',name:'极简时钟'}] as const).map(style=><button key={style.id} aria-pressed={draft.style===style.id} className={draft.style===style.id?'selected':''} onClick={()=>set('style',style.id)}>{style.name}</button>)}</div></div><div className="settings-form-row"><span className="control-label">时间格式</span><div className="segmented"><button aria-pressed={draft.hourFormat === '24h'} className={draft.hourFormat === '24h' ? 'selected' : ''} onClick={() => set('hourFormat', '24h')}>24 小时</button><button aria-pressed={draft.hourFormat === '12h'} className={draft.hourFormat === '12h' ? 'selected' : ''} onClick={() => set('hourFormat', '12h')}>12 小时</button></div></div><div className="settings-form-row"><span className="control-label">显示秒数</span><Toggle label="屏保显示秒数" checked={draft.showSeconds} onChange={value => set('showSeconds', value)} /></div><div className="settings-form-row"><span className="control-label">显示日期</span><Toggle label="屏保显示日期" checked={draft.showDate} onChange={value => set('showDate', value)} /></div><div className="settings-form-row"><div><span className="control-label">位置缓慢移动</span><p>让时钟在小范围内定时调整位置。</p></div><Toggle label="屏保位置移动" checked={draft.positionDrift} onChange={value => set('positionDrift', value)} /></div></div></section>
      <div className="notice"><Monitor size={16} /><p>这是 LCD 低亮时钟，屏保期间背光仍开启。滚轮或按键操作可唤醒，并恢复设备设置中的正常亮度。</p></div>
    </div>
  </div></div>;
}
