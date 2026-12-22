import { zoneLabel } from '../zones';
import { useWindowVisible } from '../visibility';
import { useEffect, useState } from 'react';
import { Clock3, Info, LoaderCircle, Monitor, MonitorOff, Moon, Power, Sun } from 'lucide-react';
import type { DisplayRuntimeState, IdleClockSettings } from '../../../protocol/screensaver';
import type { CardScene, DeviceSettings } from '../types';
import { command, desktopRuntime } from '../bridge';
import { useDesk } from '../context';
import { errorText, Toggle } from '../ui';
import Scene from '../Scene';
import SleepControls from './SleepControls';

const phases={disabled:'自动屏保已关闭',busy:'使用中，暂停计时',awake:'时段外，保持亮屏',waiting:'等待设备校时',counting:'正在计时',idle:'自动休眠中',manual:'手动休眠中',standby:'短按滚轮开机'};

export default function ScreensaverPage() {
  const { app, deviceSettings, editDeviceSettings, busy, notify } = useDesk();
  const visible = useWindowVisible();
  const draft=deviceSettings.idleClock;
  const off=draft.enabled&&deviceSettings.idlePolicy.action==='off';
  const [scene, setScene] = useState<CardScene | null>(null);
  const [previewError, setPreviewError] = useState('');
  const [runtime, setRuntime] = useState<DisplayRuntimeState | null>(null);
  const [runtimeError, setRuntimeError] = useState('');
  const standby = runtime?.idlePhase === 'standby';
  const [controlling, setControlling] = useState(false);
  useEffect(() => {
    if (!visible||off) return;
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
  }, [visible, off, draft, deviceSettings, app.device.width, app.device.height]);
  useEffect(() => {
    if (!app.device.connected) { setRuntime(null); setRuntimeError(''); return; }
    if (!visible) return;
    let active = true, pending = false;
    const refresh = async () => { if (pending || document.hidden) return; pending = true; try { const result = await command<DisplayRuntimeState>('get_device_display'); if (active) { setRuntime(result); setRuntimeError(''); } } catch (error) { if (active) setRuntimeError(errorText(error)); } finally { pending = false; } };
    void refresh(); const timer = window.setInterval(refresh, 5000); return () => { active = false; window.clearInterval(timer); };
  }, [visible, app.device.connected]);
  const set = <K extends keyof IdleClockSettings>(key: K, value: IdleClockSettings[K]) => editDeviceSettings({idleClock:{[key]:value}});
  const deviceAction = async (action: 'sleep' | 'off' | 'wake' | 'standby') => {
    if (app.device.connected && !app.device.capabilities.includes('display.idle-clock')) { notify('当前设备未声明时钟屏保能力，请更新板端运行时。', 'error'); return; }
    setControlling(true);
    try { const next = await command<DisplayRuntimeState>('set_device_display', { action }); setRuntime(next); setRuntimeError(''); notify(action === 'standby' ? '已软关机，短按滚轮或点击开机即可恢复。' : action === 'off' ? '背光已关闭，触摸或使用滚轮可唤醒。' : action === 'sleep' ? '设备已进入屏保，使用设备上已同步的设置。' : '设备已唤醒，恢复保存的亮度。', 'success'); }
    catch (error) { setRuntimeError(errorText(error)); notify(errorText(error), 'error'); }
    finally { setControlling(false); }
  };
  return <div className="screensaver-page"><div className="clock-layout">
    <section className="panel clock-preview-section"><div className="panel-heading"><h2>{off?'关屏预览':'时钟预览'}</h2><span className="tag">{desktopRuntime ? '本机预览' : '浏览器示意'}</span></div><div className="clock-stage" style={{ "--preview-width": `${260 * app.device.width / app.device.height}px` } as React.CSSProperties}><div className="idle-preview" style={{ aspectRatio: `${app.device.width}/${app.device.height}` }}>{off?<div className="preview-empty"><MonitorOff size={28}/><span>背光关闭</span></div>:scene ? <Scene scene={scene} label="闲置时钟屏保预览" /> : <div className="preview-empty"><Clock3 size={28} /><span>{previewError || '正在生成预览…'}</span></div>}</div></div><div className="idle-preview-caption"><span>{zoneLabel(deviceSettings.timeZone)} · {off?'仅关闭背光':draft.hourFormat === '24h' ? '24 小时制' : '12 小时制'}</span><span>亮度效果以设备为准</span></div>{!off && previewError && <div className="editor-error"><Info size={15} />{previewError}</div>}
      <div className="clock-runtime"><h3>设备显示状态</h3>{runtime ? <div className="runtime-summary"><span>状态 <strong>{standby ? '已软关机' : runtime.state === 'clock' ? '时钟屏保' : runtime.state === 'off' ? '已关闭显示' : '正常显示'}</strong></span><span>当前亮度 <strong>{runtime.effectiveBrightness}%</strong></span><span>目标亮度 <strong>{runtime.targetBrightness}%</strong></span><span>{runtime.idlePhase&&runtime.idlePhase!=='counting'?phases[runtime.idlePhase]:<>已闲置 <strong>{runtime.idleSeconds} 秒</strong></>}</span></div> : <p className="controls-note">{app.device.connected ? '正在读取设备状态。' : '设备未连接，尚无实际亮度数据。'}</p>}{runtimeError && <div className="inline-error">{runtimeError}</div>}{runtime?.warning && <div className="inline-error">{runtime.warning}</div>}<div className="printer-controls"><button className="button" disabled={standby || controlling || busy || !app.device.connected} onClick={() => void deviceAction(off?'off':'sleep')}>{controlling ? <LoaderCircle size={14} className="spin" /> : off?<MonitorOff size={14}/>:<Moon size={14} />}{off?'立即关屏':'立即屏保'}</button><button className="button" disabled={controlling || busy || !app.device.connected} onClick={() => void deviceAction('wake')}><Sun size={14} />{standby?'开机':'唤醒设备'}</button>
        {runtime?.canStandby && !standby && <button className="button" disabled={controlling || busy || !app.device.connected} onClick={() => void deviceAction('standby')}><Power size={14} />软关机</button>}
      </div><p className="controls-note">{runtime?.canStandby?'上电自动开机。按住滚轮 3 秒软关机，短按开机，闹钟仍可唤醒。':'立即操作使用设备上已同步的设置。'}</p></div>
    </section>
    <div className="clock-options">
      <SleepControls key={app.device.id}/>
      {!off&&<><section className="panel"><div className="panel-heading"><h2>亮度与过渡</h2></div><div className="panel-body"><div className="settings-form-row"><div><label className="control-label" htmlFor="idle-brightness">屏保亮度</label><p>不会超过正常亮度 {deviceSettings.brightness}%。操作后自动恢复。</p></div><div className="number-unit"><input id="idle-brightness" type="number" min={1} max={30} value={draft.brightness} onChange={e => set('brightness', Number(e.target.value))} /><span>%</span></div></div><div className="settings-form-row"><div><label className="control-label" htmlFor="fade-seconds">淡入淡出</label><p>0 秒为立即切换亮度。</p></div><div className="number-unit"><input id="fade-seconds" type="number" min={0} max={10} value={draft.fadeSeconds} onChange={e => set('fadeSeconds', Number(e.target.value))} /><span>秒</span></div></div></div></section>
      <section className="panel"><div className="panel-heading"><h2>时钟样式</h2></div><div className="panel-body"><div className="settings-form-row"><div><span className="control-label">样式</span></div><div className="segmented" role="group" aria-label="时钟样式">{([{id:'digital',name:'数字时钟'},{id:'minimal',name:'极简时钟'}] as const).map(style=><button key={style.id} aria-pressed={draft.style===style.id} className={draft.style===style.id?'selected':''} onClick={()=>set('style',style.id)}>{style.name}</button>)}</div></div><div className="settings-form-row"><span className="control-label">时间格式</span><div className="segmented"><button aria-pressed={draft.hourFormat === '24h'} className={draft.hourFormat === '24h' ? 'selected' : ''} onClick={() => set('hourFormat', '24h')}>24 小时</button><button aria-pressed={draft.hourFormat === '12h'} className={draft.hourFormat === '12h' ? 'selected' : ''} onClick={() => set('hourFormat', '12h')}>12 小时</button></div></div><div className="settings-form-row"><span className="control-label">显示秒数</span><Toggle label="屏保显示秒数" checked={draft.showSeconds} onChange={value => set('showSeconds', value)} /></div><div className="settings-form-row"><span className="control-label">显示日期</span><Toggle label="屏保显示日期" checked={draft.showDate} onChange={value => set('showDate', value)} /></div><div className="settings-form-row"><div><span className="control-label">位置缓慢移动</span><p>让时钟在小范围内定时调整位置。</p></div><Toggle label="屏保位置移动" checked={draft.positionDrift} onChange={value => set('positionDrift', value)} /></div></div></section>
      </>}
      <div className="notice"><Monitor size={16} /><p>触摸或使用滚轮即可唤醒。自动屏保仅适用于卡片桌面，手动关屏不会在时段结束时亮起。</p></div>
    </div>
  </div></div>;
}
