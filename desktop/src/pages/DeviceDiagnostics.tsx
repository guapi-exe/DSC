import { useEffect, useRef, useState } from 'react';
import { AlertTriangle, CheckCircle2, CircleHelp, Download, RefreshCw, Stethoscope, XCircle } from 'lucide-react';
import { command } from '../bridge';
import { errorText } from '../ui';
import '../device-tools.css';
import './diagnostics.css';

const states = {
  ok: { label: '正常', icon: CheckCircle2 }, warning: { label: '需关注', icon: AlertTriangle },
  failed: { label: '异常', icon: XCircle }, manual: { label: '待确认', icon: CircleHelp },
};
type Check = { id: string; name: string; status: keyof typeof states; detail: string };
type Report = { schema: 1; version: string; uptimeSeconds: number;
  boot: { safeMode: boolean; supervised: boolean; failures: number }; checks: Check[] };

function download(report: Report, checkedAt: Date) {
  const json = JSON.stringify({ checkedAt: checkedAt.toISOString(), ...report }, null, 2);
  const url = URL.createObjectURL(new Blob([json], {type:'application/json'}));
  const link = document.createElement('a');
  link.href = url;
  link.download = 'DSC-diagnostics-' + checkedAt.toISOString().replace(/[:.]/g, '-') + '.json';
  document.body.append(link);
  link.click(); link.remove();
  window.setTimeout(() => URL.revokeObjectURL(url), 30000);
}

export default function DeviceDiagnostics({online}: {online: boolean}) {
  const [record, setRecord] = useState<{report:Report; at:Date} | null>(null);
  const [error, setError] = useState('');
  const [busy, setBusy] = useState(false);
  const generation = useRef(0);
  useEffect(() => () => { generation.current++; }, []);
  async function check() {
    if (!online || busy) return;
    const request = ++generation.current;
    setError(''); setBusy(true); setRecord(null);
    try {
      const report = await command<Report>('device_diagnostics');
      if (generation.current === request) setRecord({ report, at: new Date() });
    } catch (e) {
      if (generation.current === request) setError(errorText(e));
    } finally {
      if (generation.current === request) setBusy(false);
    }
  }
  const checks = record?.report.checks ?? [];
  const needs = checks.filter(c => c.status === 'failed' || c.status === 'warning').length;
  const manual = checks.filter(c => c.status === 'manual').length;
  const title = !online ? '连接屏幕后可以开始检测' : busy ? '正在读取硬件状态…' : record ?
    [checks.length + ' 项', needs + ' 项需关注', manual + ' 项待确认', record.at.toLocaleTimeString()].join(' · ') : '检查屏幕、存储、输入与连接状态';
  return <section className="device-tool-panel dsc-diagnosis" aria-label="硬件自检" aria-busy={busy}>
    <header className="device-tool-header">
      <div><h2><Stethoscope size={18}/>硬件自检</h2><small role="status">{title}</small></div>
      <div className="diag-actions">
        {record && <button className="button" onClick={() => download(record.report, record.at)}><Download size={15}/>导出报告</button>}
        <button className="button" disabled={!online || busy} onClick={check}><RefreshCw size={15}/>{busy ? '检测中' : record || error ? '重新检测' : '开始检测'}</button>
      </div>
    </header>
    {error && <p role="alert">{error}</p>}
    {record && <>
      <div className="diag-summary">固件 {record.report.version}　·　{record.report.boot.safeMode ? '启动恢复模式' : record.report.boot.supervised ? '启动保护已启用' : '未启用启动保护'}　·　之前连续启动失败 {record.report.boot.failures} 次</div>
      {checks.map(item => {
        const {icon: Icon, label} = states[item.status];
        return <div key={item.id} className="device-tool-row"><strong>{item.name}</strong><span>{item.detail}</span><b data-state={item.status}><Icon size={15}/>{label}</b></div>;
      })}
      <footer>屏幕纯色测试和恢复出厂设置请在实体屏的「设置 → 硬件自检」中操作。</footer>
    </>}
  </section>;
}
