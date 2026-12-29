import { invoke, isTauri } from '@tauri-apps/api/core';


export const desktopRuntime = isTauri();
// Only a dedicated DSC virtual monitor may be shared without a foreground action.
const host = (import.meta.env.DSC_HOST || '').toLowerCase();
export const hostPlatform = !desktopRuntime ? '浏览器' :
  ['windows','win32'].includes(host) ? 'Windows' : ['macos','darwin'].includes(host) ? 'macOS' :
  host === 'linux' ? 'Linux' : '桌面端';
export const canAutoExtend = !desktopRuntime || hostPlatform === 'Windows';
export const canSendDesktop = canAutoExtend || hostPlatform === 'macOS' || hostPlatform === 'Linux';
export const trayName = hostPlatform === 'macOS' ? '菜单栏' : '系统托盘';

export async function command<T>(name: string, args: Record<string, unknown> = {}): Promise<T> {
  if (!desktopRuntime) {
    if (/^(?:get|save)_(?:application_settings|board_audio|dashboard_workspace|usage_config|usage_workspace)$/.test(name) ||
      ['refresh_native_usage','query_usage','reset_dashboard_workspace','import_dashboard','export_dashboard_json'].includes(name)) {
      const { workspaceDemo } = await import('./dashboard/demoWorkspace');
      return await workspaceDemo(name,args) as T;
    }
    const { demoInvoke } = await import('./demo');
    return demoInvoke<T>(name,args);
  }
  try { return await invoke<T>(name, args); }
  catch (error) {
    throw new Error(typeof error === 'string' ? error : error instanceof Error ? error.message : JSON.stringify(error));
  }
}

export async function chooseFile(kind: 'database' | 'card'): Promise<string | null> {
  if (!desktopRuntime) throw new Error('文件选择需要 Tauri 桌面应用。演示模式下可以手动输入路径。');
  const { open } = await import('@tauri-apps/plugin-dialog');
  const result = await open({ multiple: false, directory: false, title: kind === 'database' ? '选择 CC Switch 数据库' : '导入 DSC 卡片包', filters: kind === 'database' ? [{ name: 'SQLite 数据库', extensions: ['db', 'sqlite', 'sqlite3'] }] : [{ name: 'DSC 卡片包', extensions: ['zip'] }] });
  return typeof result === 'string' ? result : null;
}

export async function chooseExportPath(id: string): Promise<string | null> {
  if (!desktopRuntime) throw new Error('导出可安装的 ZIP 卡片包需要 Tauri 桌面应用。');
  const { save } = await import('@tauri-apps/plugin-dialog');
  return save({ title: '导出卡片包', defaultPath: `${id}.dsccard.zip`, filters: [{ name: 'DSC 卡片包', extensions: ['zip'] }] });
}
