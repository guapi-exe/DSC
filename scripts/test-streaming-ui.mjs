// Offline UI regression. Only the native Tauri invocation is replaced. No device access.
import { createRequire } from 'node:module';
import { fileURLToPath, pathToFileURL } from 'node:url';
import path from 'node:path';
import fs from 'node:fs';
import assert from 'node:assert/strict';
const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const engine = process.env.DSC_BROWSER || 'chromium';
assert(['chromium', 'webkit'].includes(engine));
const here = path.join(root, 'output/playwright/streaming', engine);
const desk = path.join(root, 'desktop');
const temp = path.join(here, 'tmp');
fs.mkdirSync(temp, { recursive: true });
process.env.TEMP = process.env.TMP = process.env.TMPDIR = temp;
const req = createRequire(path.join(desk, 'package.json'));
const testReq = createRequire(path.join(root, 'scripts/streaming-ui/package.json'));
const browserType = testReq(process.env.DSC_PLAYWRIGHT || 'playwright')[engine];
const { build } = await import(pathToFileURL(req.resolve('vite')));
const mock = {
  name: 'dsc-offline-invoke',
  enforce: 'pre',
  transform(code, id) {
    if (id.endsWith('/src/bridge.ts'))
      return code
        .replace(
          "import { invoke, isTauri } from '@tauri-apps/api/core';",
          'const invoke=window.dsc.command, isTauri=()=>true;',
        )
        .replace('import.meta.env.DSC_HOST', 'window.dsc.platform');
    if (id.endsWith('/src/main.tsx'))
      return code.replace(
        "import App from './App';",
        `import Screen from './pages/StreamingPage';
 import {DeskContext} from './context';
 function App(){return <DeskContext.Provider value={window.dsc.ctx}><section className="workspace" style={{width:'auto',padding:24,overflow:'auto',height:'100vh'}}><div style={{display:'flex',justifyContent:'space-between'}}><h1>副屏</h1><div id="workspace-actions"/></div><Screen/></section></DeskContext.Provider>}`,
      );
  },
};
await build({
  root: desk,
  configLoader: 'runner',
  plugins: [mock],
  logLevel: 'error',
  build: { outDir: path.join(here, 'dist'), emptyOutDir: false },
});
function init(platform) {
  const win = platform === 'Windows',
    mac = platform === 'macOS';
  let saved = {
    displayId: 'primary',
    source: win ? 'extended' : 'mirror',
    transmitAudio: false,
    allowInput: false,
    autoStart: win,
    transport: 'auto',
    profile: 'balanced',
    codec: 'auto',
    fps: 60,
  };
  const qa = (window.dsc = {
    platform,
    log: [],
    ctx: {
      app: {
        demoMode: false,
        device: {
          id: 'DSC-qa',
          name: 'DSC 桌面屏',
          capabilities: [],
          address: 'localhost',
          connected: true,
          width: 2048,
          height: 1536,
        },
      },
      orientation: {
        secondary: true,
        degrees: 0,
        locked: 0,
        available: true,
        automatic: true,
        landscapeOnly: true,
      },
      registerDirty() {},
      holdNavigation: () => () => {},
      connect() {},
    },
    sources: [
      { id: 'primary', label: '主显示器', extended: false },
      { id: '78', label: '办公显示器', extended: true, autoStart: true },
      { id: 'virtual', label: '新建独立虚拟屏', virtual: true, extended: true, autoStart: !mac },
    ],
  });
  qa.command = async (n, args) => {
    if (n === 'phone_cast') {
      qa.log.push({ n, args });
      if (args.open) qa.cast = { phase: 'listening', name: 'DSC-02ab', maxHeight: 1200 };
      return qa.cast ?? { phase: 'closed' };
    }
    const cfg = args?.config ?? saved;
    qa.log.push({ n, cfg });
    if (n === 'request_streaming_input_access') qa.inputGranted = true;
    if (n === 'apply_streaming_config' || n === 'start_streaming') saved = cfg;
    const canStart = win || qa.sources.some((s) => s.id === cfg.displayId);
    return {
      config: cfg,
      savedConfig: saved,
      revision: 2,
      capabilities: {
        mirror: !win,
        extendedDesktop: true,
        input: !mac || !!qa.inputGranted,
        inputMessage: mac && !qa.inputGranted ? '请在系统设置中允许辅助功能。' : '',
        sources: win ? null : qa.sources,
        rotation: true,
      },
      senderProcess: { state: qa.rejected ? 'running' : 'stopped', exitCode: qa.stopped ? 23 : null },
      dependencies: [{ id: 'virtualDisplay', message: '屏幕采集可用' }],
      readiness: {
        action: canStart ? null : 'check-display',
        canStart,
        message: canStart ? '已准备' : '所选屏幕已断开',
      },
      connection: qa.rejected
        ? {
            state: 'receiving',
            framesAcknowledged: 12,
            inputState: 'unavailable',
            transport: 'wifi',
            contentFps: 30,
            videoWidth: 1280,
            videoHeight: 720,
          }
        : { state: 'idle' },
      board: {},
    };
  };
}
(async () => {
  const browser = await browserType.launch({
    executablePath: process.env.DSC_BROWSER_EXECUTABLE,
    headless: true,
    downloadsPath: temp,
  });
  try {
    for (const platform of ['macOS', 'Linux', 'Windows']) {
      const p = await browser.newPage({ viewport: { width: 1120, height: 828 } });
      p.setDefaultTimeout(15000);
      p.on('console', (msg) => {
        if (msg.type() === 'error') console.error(platform, msg.text().slice(0, 320));
      });
      p.on('crash', () => console.error(platform, engine, 'web process stopped'));
      p.on('requestfailed', (r) => console.error(platform, r.url(), r.failure()?.errorText));
      await p.route('**/*', (r) => {
        const u = new URL(r.request().url());
        return u.origin === 'https://dsc.local'
          ? r.fulfill({ path: path.join(here, 'dist', u.pathname === '/' ? 'index.html' : u.pathname) })
          : r.abort();
      });
      const errors = [];
      p.on('pageerror', (e) => {
        errors.push(e.message);
        console.error(platform, engine, e.message, e.stack?.slice(0, 380));
      });
      await p.addInitScript(init, platform);
      await p.goto('https://dsc.local');
      const button = (name) => p.getByRole('button', { name, exact: true });
      await p
        .locator('.stream-group')
        .first()
        .waitFor()
        .catch(async (e) => {
          console.error(platform, await p.locator('body').innerText());
          throw e;
        });
      const snap = async (s) => {
        const aria = await p.locator('body').ariaSnapshot();
        fs.writeFileSync(path.join(here, platform + '-' + s + '.yml'), aria);
        await p.screenshot({ path: path.join(here, platform + '-' + s + '.png') });
        return aria;
      };
      await button(platform === 'Windows' ? '切换到副屏' : '开始共享').waitFor();
      const initial = await snap('initial');
      await button('手机投屏').click();
      await button('打开无线投屏').click();
      const popup = p.getByRole('dialog', { name: '手机投屏' });
      await popup.getByText('DSC-02ab').waitFor();
      const checkCast = async (expected) => {
        const rows = await popup.locator('.phone-cast-details > *').allTextContents();
        assert.deepEqual(rows, Object.entries(expected).flat());
      };
      await checkCast({ 接收上限: '1200p' });
      await snap('miracast');
      await p.evaluate(() => (window.dsc.cast = { ...window.dsc.cast, phase: 'confirm' }));
      await popup.getByText('等待屏幕确认').waitFor();
      assert.equal(await popup.getByRole('button', { name: '允许' }).count(), 0);
      const refreshCast = async (state) => {
        await p.evaluate((update) => (window.dsc.cast = { name: 'DSC-02ab', ...update }), state);
        await button('刷新状态').click();
      };
      await refreshCast({ phase: 'buffering', maxHeight: 480, selectedHeight: null, input: 'unsupported' });
      await popup.getByText('等待画面').waitFor();
      await checkCast({ 接收上限: '480p' });
      const frame = { phase: 'playing', width: 1280, height: 720 };
      await refreshCast({
        ...frame,
        maxHeight: 1200,
        selectedHeight: 720,
        activeWidth: 336,
        activeHeight: 720,
        portrait: true,
        input: 'ready',
        inputEvents: 17,
      });
      await popup.getByText('手机正在投屏').waitFor();
      await checkCast({
        视频分辨率: '1280 × 720',
        有效内容: '336 × 720 · 已去黑边 · 竖屏显示',
        协商档位: '720p',
        接收上限: '1200p',
        触控反控: '可用 · 已发送 17 个触控事件',
      });
      await snap('miracast-playing');
      await refreshCast({
        phase: 'playing',
        width: 1200,
        height: 1920,
        activeWidth: 1200,
        activeHeight: 1920,
        portrait: true,
        maxHeight: 1200,
        selectedHeight: 1200,
      });
      await popup.getByText('已去黑边', { exact: false }).waitFor({ state: 'detached' });
      await checkCast({
        视频分辨率: '1200 × 1920',
        有效内容: '1200 × 1920 · 竖屏显示',
        协商档位: '1200p',
        接收上限: '1200p',
      });
      await snap('miracast-portrait');
      await refreshCast({
        phase: 'playing',
        mobile: true,
        width: 928,
        height: 2048,
        codec: 'h265',
        portrait: true,
        input: 'ready',
      });
      await popup.getByText('DSC 手机端正在投屏').waitFor();
      await checkCast({ 视频编码: 'H.265', 视频分辨率: '928 × 2048 · 竖屏显示', 触控反控: '可用' });
      await snap('phone-2k');
      await refreshCast({
        ...frame,
        maxHeight: 720,
        selectedHeight: null,
        portrait: false,
        input: 'unsupported',
      });
      await popup.getByText('本次投屏不支持').waitFor();
      await checkCast({ 视频分辨率: '1280 × 720', 接收上限: '720p', 触控反控: '本次投屏不支持' });
      await refreshCast(frame); // Older firmware only reports video dimensions.
      await popup.getByText('触控反控').waitFor({ state: 'detached' });
      await checkCast({ 视频分辨率: '1280 × 720' });
      await p.keyboard.press('Escape');
      await popup.waitFor({ state: 'detached' });
      const operations = await p.evaluate(() =>
        window.dsc.log.filter((r) => r.n === 'phone_cast').map((r) => r.args),
      );
      assert.equal(operations[0].open, false);
      assert.deepEqual(
        operations.filter((o) => o.open),
        [{ deviceId: 'DSC-qa', open: true }],
      );
      assert(operations.every((o) => o.deviceId === 'DSC-qa' && typeof o.open === 'boolean'));
      const requests = () =>
        p.evaluate(() => window.dsc.log.filter((r) => r.n === 'request_streaming_input_access').length);
      assert.equal(await requests(), 0);
      if (platform === 'macOS') {
        await snap('access');
        await button('授权触控').click();
        const back = p.getByRole('switch', { name: '触控回传' });
        await back.waitFor();
        assert.equal(await back.getAttribute('aria-checked'), 'false');
        assert.equal(await requests(), 1);
      } else assert.equal(await button('授权触控').count(), 0);
      if (platform === 'Windows') assert(!initial.includes('触控回传'));
      else {
        assert(!initial.includes('随设备自动连接'));
        await button('扩展').click();
        await button('扩展屏幕 · 新建独立虚拟屏').waitFor();
        const extend = await snap('extend');
        assert.equal(extend.includes('随设备自动连接'), platform === 'Linux');
        const toggle = (name) => p.getByRole('switch', { name, exact: true });
        await toggle('触控回传').click();
        await toggle('传输系统声音')
          .click()
          .catch(async (e) => {
            await snap('audio-error');
            throw e;
          });
        if (platform === 'Linux') await toggle('随设备自动连接').click();
        await button('应用修改').click();
        const last = () =>
          p.evaluate(() => window.dsc.log.filter((r) => r.n === 'apply_streaming_config').at(-1)?.cfg);
        let cfg = await last();
        assert(cfg.allowInput && cfg.transmitAudio && cfg.source === 'extended' && cfg.displayId === 'virtual');
        assert.equal(cfg.autoStart, platform === 'Linux');
        await button('镜像').click();
        await button('应用修改').click();
        cfg = await last();
        assert(cfg.source === 'mirror' && !cfg.autoStart && cfg.displayId === 'primary');
        await p.evaluate(() => (window.dsc.rejected = true));
        await p.getByText(/^仅共享画面。/).waitFor({ timeout: 6700 });
        await button('停止副屏').waitFor();
        await snap('permission');
        await p.evaluate(() => {
          window.dsc.rejected = false;
          window.dsc.stopped = true;
        });
        await button('开始共享').waitFor({ timeout: 6800 });
        await p.getByText(/^系统已结束共享/).waitFor();
        assert.equal(await p.evaluate(() => window.dsc.log.filter((r) => r.n === 'start_streaming').length), 0);
        await p.evaluate(() => (window.dsc.stopped = false));
        await button('扩展').click();
        await button('扩展屏幕 · 新建独立虚拟屏').click();
        await p.getByRole('menuitemradio', { name: '办公显示器' }).click();
        await button('扩展屏幕 · 办公显示器').waitFor();
        await p.evaluate(() => (window.dsc.sources = window.dsc.sources.filter((s) => s.id !== '78')));
        await button('有线').click();
        await button('重新检测').waitFor();
        assert(await button('应用修改').isDisabled());
        const missing = await snap('removed');
        assert(!missing.includes('切换到副屏') && missing.includes('原显示器不可用'));
        await button('镜像').click();
        await button('开始共享').waitFor();
        await p.addInitScript(() => {
          Object.defineProperty(HTMLElement.prototype, 'showPopover', { value: undefined });
        });
        await p.reload();
        const old = p.getByRole('combobox', { name: '共享屏幕' });
        await old.waitFor();
        await old.selectOption('78');
        await button('应用修改').click();
        assert.equal((await last()).displayId, '78');
        assert(!(await last()).autoStart);
        assert.equal(await p.evaluate(() => window.dsc.log.filter((r) => r.n === 'start_streaming').length), 0);
      }
      assert.deepEqual(errors, []);
      console.log(platform, engine, 'OK');
      await p.close();
    }
  } finally {
    await browser.close();
  }
})().catch((e) => {
  console.error(e);
  process.exitCode = 1;
});
