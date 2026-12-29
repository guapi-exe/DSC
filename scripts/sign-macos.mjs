// macOS release packaging: build first without platform credentials, then run this on macOS.
import assert from 'node:assert/strict';
import { randomBytes } from 'node:crypto';
import { mkdtempSync, readdirSync, writeFileSync, rmSync } from 'node:fs';
import { spawnSync } from 'node:child_process';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const desktop = fileURLToPath(new URL('../desktop/', import.meta.url));
export function validateApple(env) {
  for (const k of ['APPLE_API_KEY','APPLE_API_ISSUER','APPLE_API_PRIVATE_KEY_BASE64','APPLE_CERTIFICATE','APPLE_CERTIFICATE_PASSWORD','APPLE_TEAM_ID','APPLE_SIGNING_IDENTITY']) {
    assert(env[k]?.trim(),`Missing ${k}`);
  }
  assert(/^v\d+\.\d+\.\d+$/.test(env.GITHUB_REF_NAME), 'Expected a stable release tag');
  assert(/^[A-Z0-9]{10}$/.test(env.APPLE_TEAM_ID), 'Invalid Apple Team ID');
  const identity = env.APPLE_SIGNING_IDENTITY;
  assert(/^Developer ID Application: [^\r\n]+ \([A-Z0-9]{10}\)$/.test(identity) && identity.endsWith(`(${env.APPLE_TEAM_ID})`), 'Use a Developer ID Application certificate for the configured team');
  assert(/^[A-Z0-9]{10}$/.test(env.APPLE_API_KEY) && /^[0-9a-f]{8}-(?:[0-9a-f]{4}-){3}[0-9a-f]{12}$/i.test(env.APPLE_API_ISSUER), 'Invalid App Store Connect team API key ID or issuer');
  assert(Buffer.from(env.APPLE_API_PRIVATE_KEY_BASE64,'base64').toString().startsWith('-----BEGIN PRIVATE KEY-----'), 'Invalid App Store Connect key');
}
export function verifyIdentity(description, env, app) {
  const lines = description.split(/\r?\n/);
  assert(lines.includes('Authority=' + env.APPLE_SIGNING_IDENTITY) && lines.includes('TeamIdentifier=' + env.APPLE_TEAM_ID), 'Unexpected macOS signing identity');
  if (app) {
    assert(lines.includes('Identifier=io.t113.desk'), 'Unexpected bundle ID');
    assert(/flags=0x\w+\([^)]*runtime\)/.test(description), 'Hardened runtime missing');
  }
  assert(/^Timestamp=.+/m.test(description), 'Secure timestamp missing');
}
function run(tool, args, env) {
  // Never include argv or stderr in thrown errors: security import uses password arguments.
  const verbose = tool === 'npm';
  const result = spawnSync(tool, args, {env, cwd:desktop, encoding:'utf8',stdio:verbose ? 'inherit' : 'pipe',timeout:verbose ? 3600000 : 1800000});
  if (result.status !== 0) throw Error(`macOS: ${tool} ${args[0]} failed (${result.status ?? 'interrupted'})`);
  return (result.stdout || '') + (tool === 'codesign' ? result.stderr || '' : '');
}
function fileEndingIn(folder, suffix) {
  const files = readdirSync(folder).filter(f=>f.endsWith(suffix));
  assert.equal(files.length,1,'Expected one '+suffix);
  return join(folder,files[0]);
}
export function signMac(env = process.env, exec = run) {
  validateApple(env);
  const clean = {...env};
  for (const k of Object.keys(clean)) if (/^(APPLE_|TAURI_SIGNING_)/.test(k)) delete clean[k];
  const tool = (name,...args) => exec(name,args,clean);
  const sec = (...args) => tool('security',...args);
  const original = sec('list-keychains','-d','user').split(/\r?\n/).map(x=>x.trim().replace(/^"|"$/g,'')).filter(Boolean);
  assert(original.length && original.every(f=>f.startsWith('/')), 'Cannot snapshot user keychain search list');
  const temp = mkdtempSync(join(env.RUNNER_TEMP || tmpdir(), 'dsc-mac-'));
  const kc = join(temp, 'build.keychain-db');
  const cert = join(temp, 'sign.p12');
  const p8 = join(temp,`AuthKey_${env.APPLE_API_KEY}.p8`);
  const identity = env.APPLE_SIGNING_IDENTITY;
  let created = false;
  try {
    writeFileSync(cert,Buffer.from(env.APPLE_CERTIFICATE,'base64'),{mode:0o600,flag:'wx'});
    writeFileSync(p8,Buffer.from(env.APPLE_API_PRIVATE_KEY_BASE64,'base64'),{mode:0o600,flag:'wx'});
    const password = randomBytes(32).toString('hex');
    sec('create-keychain','-p',password,kc);
    created = true;
    sec('set-keychain-settings','-lut','7200',kc);
    sec('unlock-keychain','-p',password,kc);
    sec('import',cert,'-k',kc,'-P',env.APPLE_CERTIFICATE_PASSWORD,'-T','/usr/bin/codesign');
    sec('set-key-partition-list','-S','apple-tool:,apple:,codesign:','-s','-k',password,kc);
    sec('list-keychains','-d','user','-s',kc,...original);
    assert(sec('find-identity','-v','-p','codesigning',kc).includes(`"${identity}"`),'Matching private key and valid Developer ID certificate required');
    // Resources are not Tauri sidecars: sign their inner Mach-O files first.
    tool('python','-I','-B',join(desktop,'../scripts/verify-unix-streaming.py'),'sign','--identity',identity);
    // The Tauri bundler signs, notarizes and staples the app before making the updater archive.
    exec('npm',['run','tauri','--','bundle','--ci','--bundles','app,dmg','--config','{"bundle":{"macOS":{"hardenedRuntime":true}}}'],{
      ...clean, APPLE_SIGNING_IDENTITY:identity,APPLE_API_ISSUER:env.APPLE_API_ISSUER,
      APPLE_API_KEY:env.APPLE_API_KEY, APPLE_API_KEY_PATH:p8,
      TAURI_SIGNING_PRIVATE_KEY:env.TAURI_SIGNING_PRIVATE_KEY,
      TAURI_SIGNING_PRIVATE_KEY_PASSWORD:env.TAURI_SIGNING_PRIVATE_KEY_PASSWORD,
    });
    const bundles = join(env.CARGO_TARGET_DIR || join(desktop,'src-tauri','target'),'release','bundle');
    const app = fileEndingIn(join(bundles,'macos'),'.app');
    const dmg = fileEndingIn(join(bundles,'dmg'),'.dmg');
    tool('codesign','--verify','--deep','--strict',app);
    verifyIdentity(tool('codesign','--display','--verbose=4',app),env,true);
    tool('xcrun','stapler','validate',app);
    tool('spctl','--assess','--type','execute',app);
    // The DMG is an independent manual download. Don't modify the app updater archive.
    tool('codesign','--force','--sign',identity,'--timestamp',dmg);
    const response = JSON.parse(tool('xcrun','notarytool','submit',dmg,'--key',p8,'--key-id',env.APPLE_API_KEY,
      '--issuer',env.APPLE_API_ISSUER,'--wait','--timeout','25m','--output-format','json'));
    assert(response.status === 'Accepted', 'Apple rejected or did not finish DMG notarization: '+(response.id || 'no submission ID'));
    tool('xcrun','stapler','staple',dmg);
    tool('xcrun','stapler','validate',dmg);
    tool('codesign','--verify','--strict',dmg);
    verifyIdentity(tool('codesign','--display','--verbose=4',dmg),env,false);
    tool('spctl','--assess','--type','open','--context','context:primary-signature',dmg);
  } finally {
    try {
      if (created) {
        try { sec('list-keychains','-d','user','-s',...original); }
        finally { sec('delete-keychain',kc); }
      }
    } finally { rmSync(temp, {recursive:true,force:true}); }
  }
}
if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  assert.equal(process.platform,'darwin','Use the macOS runner for Developer ID signing');
  signMac();
  console.log('Verified Developer ID, timestamp, notarization and Gatekeeper for app and DMG.');
}
