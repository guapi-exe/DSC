import { useCallback, useEffect, useRef, useState } from 'react';
import { Cast, RefreshCw } from 'lucide-react';
import { command } from '../bridge';
import { Modal, errorText } from '../ui';

const stages = {
  closed: ['未开启接收', '请让屏幕停在卡片桌面，然后打开无线投屏。'],
  closing: ['正在退出', '请稍候。'],
  hotspot: ['直连热点占用中', '先在屏幕的网络设置中关闭 P2P 直连热点。'],
  occupied: ['正在播放其他内容', '请先在屏幕上结束当前播放。'],
  listening: ['等待手机连接', '开启 Wi-Fi，在手机系统的「无线投屏」中选择上方设备。'],
  confirm: ['等待屏幕确认', '请在 DSC 屏幕上点「允许」，超时后需要从手机重新发起。'],
  connecting: ['正在连接手机', '请保持手机的投屏界面打开。'],
  address: ['正在建立直连网络', '手机与屏幕正在协商网络地址。'],
  buffering: ['等待画面', '手机已连接，正在接收第一帧。'],
  playing: ['手机正在投屏', '在手机上停止投屏，或按屏幕滚轮打开退出菜单。'],
  retry: ['暂时无法被发现', '请确认屏幕 Wi-Fi 已打开，等待系统重新广播。'],
  legacy: ['当前固件没有系统镜像状态', '请更新屏幕固件。视频应用的投屏列表与手机系统镜像不同。'],
} as const;

const inputStates = {
  unsupported: '本次投屏不支持',
  negotiating: '正在协商',
  disabled: '未启用',
  connecting: '正在连接',
  ready: '可用',
  failed: '连接失败，请在手机上操作',
} as const;

type Receiver = {
  phase: keyof typeof stages;
  mobile?: boolean;
  codec?: 'h265' | 'h264' | 'jpeg';
  name?: string | null;
  hint?: string | null;
  width?: number | null;
  height?: number | null;
  activeWidth?: number | null;
  activeHeight?: number | null;
  maxHeight?: number | null;
  selectedHeight?: number | null;
  selectedFps?: number;
  displayFps?: number;
  presented?: number;
  repairs?: number;
  reordered?: number;
  portrait?: boolean | null;
  input?: keyof typeof inputStates;
  inputEvents?: number | null;
};

function ReceiverDetails({ receiver }: { receiver: Receiver }) {
  const { phase, width, height, activeWidth, activeHeight, portrait, inputEvents } = receiver;
  const { maxHeight, selectedHeight } = receiver;
  // Before the first frame, a phone that has not advertised its control port yet reports “unsupported”.
  const input = phase === 'playing' ? receiver.input : undefined;
  const frame = phase === 'playing' && !!width && !!height;
  const active = frame && !!activeWidth && !!activeHeight;
  const orientation = portrait && <span> · 竖屏显示</span>;
  const codec = receiver.codec && { h265: 'H.265', h264: 'H.264', jpeg: 'JPEG' }[receiver.codec];
  if (!frame && !maxHeight && !selectedHeight && !input && !codec) return null;
  return (
    <dl className="phone-cast-details">
      {receiver.mobile && codec && (
        <>
          <dt>视频编码</dt>
          <dd>{codec}</dd>
        </>
      )}
      {frame && (
        <>
          <dt>视频分辨率</dt>
          <dd>
            <b>{width} × {height}</b>
            {receiver.displayFps != null && <span> · 实显 {receiver.displayFps} FPS</span>}
            {!active && orientation}
          </dd>
        </>
      )}
      {active && (
        <>
          <dt>有效内容</dt>
          <dd>
            <b>{activeWidth} × {activeHeight}</b>
            {activeWidth < width && <span> · 已去黑边</span>}
            {orientation}
          </dd>
        </>
      )}
      {!!selectedHeight && (
        <>
          <dt>协商档位</dt>
          <dd>{selectedHeight}p{receiver.selectedFps && <span> · {receiver.selectedFps} FPS</span>}</dd>
        </>
      )}
      {phase === 'playing' && (!!receiver.repairs || !!receiver.reordered) && (
        <>
          <dt>传输恢复</dt>
          <dd>{[receiver.repairs ? (receiver.mobile ? '解码恢复 ' : '请求关键帧 ') + receiver.repairs + ' 次' : '',
            receiver.reordered ? '重排 ' + receiver.reordered + ' 包' : ''].filter(Boolean).join(' · ')}</dd>
        </>
      )}
      {!!maxHeight && (
        <>
          <dt>接收上限</dt>
          <dd>{maxHeight}p</dd>
        </>
      )}
      {input && (
        <>
          <dt>触控反控</dt>
          <dd data-input={input}>
            {inputStates[input]}
            {input === 'ready' && !!inputEvents && (
              <span aria-live="off"> · 已发送 {inputEvents} 个触控事件</span>
            )}
          </dd>
        </>
      )}
    </dl>
  );
}

export default function PhoneCast({ deviceId, onClose }: { deviceId: string; onClose: () => void }) {
  const [receiver, setReceiver] = useState<Receiver>();
  const [error, setError] = useState('');
  const [busy, setBusy] = useState(false);
  const generation = useRef(0);
  const reading = useRef(false);
  const sample = useRef<{ count: number; at: number; format: string } | null>(null);
  const read = useCallback(
    async (open = false, quiet = false) => {
      if (reading.current) return;
      const rev = generation.current;
      reading.current = true;
      if (!quiet) setBusy(true);
      try {
        const data = await command<Receiver>('phone_cast', { deviceId, open });
        if (rev !== generation.current) return;
        const prev = sample.current;
        sample.current = null;
        if (data.mobile && data.phase === 'playing' && data.presented != null) {
          const now = performance.now();
          const format = [data.codec, data.width, data.height].join(':');
          sample.current = { count: data.presented, at: now, format };
          if (prev && prev.format === format && data.presented >= prev.count) {
            const dt = now - prev.at;
            const fps = Math.round(1000 * (data.presented - prev.count) / dt);
            if (dt >= 500 && dt <= 6000 && fps <= 120) data.displayFps = fps;
          }
        }
        setReceiver(data);
        setError('');
      } catch (e) {
        if (rev !== generation.current) return;
        sample.current = null;
        setReceiver(undefined);
        setError(errorText(e));
      } finally {
        if (rev === generation.current) {
          reading.current = false;
          setBusy(false);
        }
      }
    },
    [deviceId],
  );
  useEffect(() => {
    void read();
    return () => {
      sample.current = null;
      generation.current++;
      reading.current = false;
    };
  }, [read]);
  const phase = receiver?.phase;
  useEffect(() => {
    if (phase === 'legacy' || (!phase && !error)) return;
    const refresh = () => {
      if (!document.hidden) void read(false, true);
    };
    const timer = window.setInterval(refresh, !phase || phase === 'closed' ? 5000 : 2200);
    document.addEventListener('visibilitychange', refresh);
    return () => {
      window.clearInterval(timer);
      document.removeEventListener('visibilitychange', refresh);
    };
  }, [phase, read, error]);
  const [title, detail] = phase ? stages[phase] : [error ? '暂时无法读取' : '正在检查接收状态…', error];
  const showName =
    !!receiver?.name &&
    phase &&
    ['listening', 'confirm', 'connecting', 'address', 'buffering', 'playing'].includes(phase);
  return (
    <Modal title="手机投屏" subtitle="支持手机系统 Miracast 与 DSC 手机客户端" onClose={onClose}>
      <div className="phone-cast-body">
        <section aria-live="polite">
          <div className="phone-cast-status" data-live={phase === 'listening' || phase === 'playing'}>
            <Cast size={17} />
            {receiver?.mobile && phase === 'playing' ? 'DSC 手机端正在投屏' : title}
          </div>
          {showName && <strong>{receiver.name}</strong>}
          {receiver && <ReceiverDetails receiver={receiver} />}
          <p>{phase === 'retry' && receiver?.hint ? receiver.hint : detail}</p>
          {phase === 'listening' && receiver?.hint && <p>上次连接：{receiver.hint}</p>}
        </section>
        <div className="modal-actions">
          <button className="button" disabled={busy} onClick={() => void read()}>
            <RefreshCw size={14} />
            刷新状态
          </button>
          {phase === 'closed' && (
            <button className="button primary" disabled={busy} onClick={() => void read(true)}>
              打开无线投屏
            </button>
          )}
        </div>
      </div>
    </Modal>
  );
}
