// The signing job runs after Flutter. No release key enters Gradle or the checkout.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { copyFileSync, constants, existsSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = fileURLToPath(new URL('../', import.meta.url));
const id = 'top.mcschematic.dsc_mobile';
export function androidVersion(tag) {
  assert(/^v(?:0|[1-9]\d{0,3})\.(?:0|[1-9]\d{0,2})\.(?:0|[1-9]\d{0,2})$/.test(tag), 'Expected stable vMAJOR.MINOR.PATCH (each of minor/patch < 1000)');
  const version = tag.slice(1);
  const [major, minor, patch] = version.split('.').map(Number);
  const code = 1 + 1000000 * major + 1000 * minor + patch;
  assert(code > 3 && code <= 2100000000, 'Android versionCode out of range');
  return { version, code };
}

function fingerprint(value) {
  const clean = value?.trim().replaceAll(':','').toLowerCase();
  assert(/^[a-f0-9]{64}$/.test(clean), 'Expected DSC_ANDROID_CERT_SHA256 (64 hex digits)');
  return clean;
}
export function checkSigner(report, pin) {
  const sha = [...report.matchAll(/^Signer #\d+ certificate SHA-256 digest: ([0-9a-f:]+)\s*$/gmi)];
  assert(sha.length === 1 && /^Signer #1 certificate DN: .+/m.test(report), 'Expected exactly one APK signer');
  assert(!/CN\s*=\s*Android Debug/i.test(report), 'Debug certificate not allowed');
  assert(fingerprint(sha[0][1]) === fingerprint(pin), 'APK certificate SHA-256 mismatch');
  assert(/^Verified using v[23](?:\.\d+)? scheme .*: true\s*$/mi.test(report), 'Expected Android v2 or v3 signature');
}
export function checkPackage(badging, {version, code}) {
  const line = badging.split(/\r?\n/).find(row => row.startsWith('package: '));
  assert(line?.includes(`name='${id}'`) && line.includes(`versionName='${version}'`) && line.includes(`versionCode='${code}'`), 'Wrong production package or version');
  assert(!/^application-(?:debuggable|testOnly)\b/mi.test(badging), 'Test APK not allowed');
  const native = badging.split(/\r?\n/).find(row => row.startsWith('native-code: '));
  assert(['armeabi-v7a','arm64-v8a','x86_64'].every(abi => native?.includes(`'${abi}'`)), 'Missing ABI in universal APK');
}
function run(bin, args, env) {
  try { return execFileSync(bin, args, {env, encoding:'utf8', stdio:['ignore','pipe','pipe'], windowsHide:true, timeout:120000, maxBuffer:4194304}); }
  catch { throw Error(`Android signing step failed (${args[2] === 'sign' ? 'keystore/alias/password' : bin.split(/[\\/]/).pop()}).`); }
}
export function signAndroid(input, out, config = process.env) {
  const v = androidVersion(config.GITHUB_REF_NAME);
  const pin = fingerprint(config.DSC_ANDROID_CERT_SHA256);
  assert(!config.DSC_ANDROID_TEST_BUILD, 'Cannot sign a test build');
  for (const k of ['DSC_ANDROID_KEYSTORE_BASE64','DSC_ANDROID_STORE_PASSWORD','DSC_ANDROID_KEY_ALIAS','DSC_ANDROID_KEY_PASSWORD']) {
    assert(config[k]?.trim(), `Missing ${k}`);
  }
  const sdk = config.ANDROID_HOME || config.ANDROID_SDK_ROOT;
  assert(sdk && config.JAVA_HOME, 'Set ANDROID_HOME and JAVA_HOME');
  const dir = join(sdk, 'build-tools','36.0.0');
  const ext = process.platform === 'win32' ? '.exe' : '';
  const java = join(config.JAVA_HOME, 'bin', 'java'+ext);
  const jar = join(dir,'lib','apksigner.jar');
  const env = {...config};
  for (const k of Object.keys(env)) if (k.startsWith('DSC_ANDROID_')) delete env[k];
  const check = path => {
    checkPackage(run(join(dir,'aapt'+ext),['dump','badging',path],env),v);
    run(join(dir,'zipalign'+ext), ['-c','-P','16','4',path], env);
  };
  const dest = join(out, `DSC-${v.version}-android-universal.apk`);
  assert(!existsSync(dest), 'Refusing to replace an existing APK');
  check(input);
  const tmp = mkdtempSync(join(config.RUNNER_TEMP || tmpdir(), 'dsc-apk-'));
  try {
    const key = join(tmp,'release.keystore');
    const apk = join(tmp,'signed.apk');
    writeFileSync(key, Buffer.from(config.DSC_ANDROID_KEYSTORE_BASE64,'base64'), {mode:0o600,flag:'wx'});
    run(java, ['-jar',jar,'sign','--ks',key,'--ks-key-alias',config.DSC_ANDROID_KEY_ALIAS,
      '--ks-pass','env:DSC_STORE_PASS','--key-pass','env:DSC_KEY_PASS','--v4-signing-enabled','false','--out',apk,input],
      {...env, DSC_STORE_PASS:config.DSC_ANDROID_STORE_PASSWORD, DSC_KEY_PASS:config.DSC_ANDROID_KEY_PASSWORD});
    checkSigner(run(java,['-jar',jar,'verify','--verbose','--print-certs',apk],env),pin);
    check(apk);
    mkdirSync(out,{recursive:true});
    copyFileSync(apk,dest,constants.COPYFILE_EXCL);
    return dest;
  } finally { rmSync(tmp, {recursive:true,force:true}); }
}
if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const [mode,input,out] = process.argv.slice(2);
  if (mode === 'version') {
    const {version,code} = androidVersion(process.env.GITHUB_REF_NAME);
    console.log(`name=${version}\ncode=${code}`);
  } else if (mode === 'sign') {
    console.log('Verified:',signAndroid(resolve(input || join(root,'mobile/build/app/outputs/flutter-apk/app-release.apk')),resolve(out || join(root, 'artifacts'))));
  } else throw Error('Use version or sign [apk] [artifacts]');
}
