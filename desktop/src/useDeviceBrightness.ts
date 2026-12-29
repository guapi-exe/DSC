import { useEffect, useState, type ChangeEvent, type CSSProperties } from 'react';
import type { DisplayRuntimeState } from '../../protocol/screensaver';
import { command, desktopRuntime } from './bridge';
import { useDesk } from './context';

type Ceiling = { id: string; address: string; cap: number; reason?: string };

/** The brightness preference also applies when external power returns. Only
 * user input can edit it; neither a cap update nor a sleep fade changes it. */
export function useDeviceBrightness(visible = true) {
  const { app, deviceSettings, editDeviceSettings } = useDesk();
  const { id, address, connected, capabilities } = app.device;
  const enabled = desktopRuntime && !app.demoMode && connected && !!id && !!address &&
    capabilities.includes('display.idle-clock');
  const [reading, setReading] = useState<Ceiling | null>(null);

  useEffect(() => {
    if (!enabled) { setReading(null); return; }
    if (!visible) return;
    let active = true, pending = false;
    const refresh = async () => {
      if (!active || pending || document.hidden) return;
      pending = true;
      try {
        const display = await command<DisplayRuntimeState>('get_device_display', {
          deviceId: id, deviceAddress: address,
        });
        if (!active) return;
        const { brightnessCap, limitReason: reason } = display;
        const cap = typeof brightnessCap === 'number' && Number.isInteger(brightnessCap) &&
          brightnessCap >= 5 && brightnessCap <= 100 ? brightnessCap : 100;
        setReading(old => old && old.id === id && old.address === address && old.cap === cap && old.reason === reason
          ? old : { id, address, cap, reason });
      } catch { /* Keep the last limit for this connection during a brief timeout. */ }
      finally { pending = false; }
    };
    void refresh();
    const timer = window.setInterval(refresh, 3000);
    document.addEventListener('visibilitychange', refresh);
    return () => {
      active = false;
      window.clearInterval(timer);
      document.removeEventListener('visibilitychange', refresh);
    };
  }, [enabled, visible, id, address]);

  const live = enabled && reading?.id === id && reading.address === address ? reading : null;
  const min = 5, max = live?.cap ?? 100;
  const value = Math.min(max, Math.max(min, deviceSettings.brightness));
  const source = live?.reason === 'battery-only' ? '电池' : live?.reason === 'data-only' ? 'DATA' : '当前';
  const hint = max < 100 ? source + '上限 ' + max + '%' : '';
  const fill = (max === min ? 100 : (value - min) * 100 / (max - min)) + '%';
  const input = {
    type: 'range', min, max, value, disabled: max === min,
    'aria-label': '屏幕亮度', 'aria-valuetext': value + '%' + (hint ? '，' + hint : ''),
    style: { '--fill': fill, '--range-value': fill } as CSSProperties,
    onChange(event: ChangeEvent<HTMLInputElement>) {
      const next = Math.max(min, Math.min(max, event.currentTarget.valueAsNumber));
      if (Number.isFinite(next) && next !== value) editDeviceSettings({ brightness: next });
    },
  };
  return { input, hint };
}
