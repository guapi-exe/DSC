// Node standard library only. A tag is data; it never becomes a shell fragment.
import { readFileSync, writeFileSync, existsSync, readdirSync, mkdirSync, copyFileSync, statSync } from 'node:fs';
import { createHash } from 'node:crypto';
import { resolve, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { strict as assert } from 'node:assert';

const root = fileURLToPath(new URL('../', import.meta.url));
const dir = join(root, 'desktop');
const native = join(dir, 'src-tauri');
const downloads = 'https://github.com/guapi-exe/DSC/releases';
const read = path => readFileSync(path, 'utf8');
const save = (path, obj) => writeFileSync(path, JSON.stringify(obj, null, 2) + '\n');
const platforms = {
  'windows-x86_64': ['.exe'],
  'darwin-aarch64': ['.app.tar.gz', '.dmg'],
  'darwin-x86_64': ['.app.tar.gz', '.dmg'],
  'linux-x86_64': ['.AppImage', '.deb'],
};
const formats = {
  '.exe': ['nsis', '-setup.exe'], '.app.tar.gz': ['macos', '.app.tar.gz'],
  '.dmg': ['dmg', '.dmg'], '.AppImage': ['appimage', '.AppImage'], '.deb': ['deb', '.deb'],
};
const [mode, value, arg] = process.argv.slice(2);
const tag = process.env.GITHUB_REF_NAME;
const configPath = join(native, 'tauri.conf.json');
const config = JSON.parse(read(configPath));
function taggedVersion(tag = process.env.GITHUB_REF_NAME) {
  assert(tag && tag.length <= 64 && /^v(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)(?:-[a-zA-Z][a-zA-Z0-9-]*(?:\.(?:0|[1-9]\d*|[a-zA-Z][a-zA-Z0-9-]*))*)?$/.test(tag), 'Use v1.2.3 or v1.2.3-beta.1');
  return tag.slice(1);
}
function changeVersion(file, regex, version) {
  const original = read(file);
  assert.equal(original.match(regex)?.length, 1, 'Expected one desktop version in ' + file);
  writeFileSync(file, original.replace(regex, (_, prefix) => prefix + version + '"'));
}
function prepare() {
  const version = taggedVersion();
  const pkg = join(dir, 'package.json');
  const lock = join(dir, 'package-lock.json');
  const npm = JSON.parse(read(pkg)), deps = JSON.parse(read(lock));
  npm.version = deps.version = deps.packages[''].version = config.version = version;
  const pubkey = process.env.TAURI_SIGNING_PUBLIC_KEY?.trim();
  assert.equal(!!pubkey, !!process.env.TAURI_SIGNING_PRIVATE_KEY, 'Configure both desktop update signing keys');
  if (pubkey) {
    assert(Buffer.from(pubkey,'base64').toString().startsWith('untrusted comment:'), 'Expected a Tauri updater public key');
    config.bundle.createUpdaterArtifacts = true;
    config.plugins ??= {};
    config.plugins.updater = { pubkey, endpoints: [downloads + '/latest/download/latest.json'], windows: { installMode: 'passive' } };
  }
  const catalog = process.env.DSC_FIRMWARE_CATALOG_URL, key = process.env.DSC_FIRMWARE_PUBLIC_KEY;
  if (catalog || key) {
    assert(catalog && /^[0-9a-f]{64}$/i.test(key), 'Configure both firmware URL and Ed25519 public key');
    const uri = new URL(catalog);
    assert(uri.protocol === 'https:' && !uri.username && !uri.password && !uri.search && !uri.hash, 'Use a public HTTPS catalogue URL');
  }
  changeVersion(join(native, 'Cargo.toml'), /(^version = ")[^"\r\n]+"/gm, version);
  changeVersion(join(native, 'Cargo.lock'), /(^name = "t113-desk"\r?\nversion = ")[^"\r\n]+"/gm, version);
  save(configPath, config); save(pkg, npm); save(lock, deps);
}
function collect(platform, out, testBuild = false) {
  const formatsForOS = platforms[platform];
  const version = testBuild ? taggedVersion('v' + config.version) : taggedVersion();
  assert(formatsForOS && config.version === version);
  const local = (process.platform === 'win32' ? 'windows' : process.platform) + '-' + ({x64:'x86_64',arm64:'aarch64'}[process.arch]);
  assert.equal(local, platform, 'Mismatched runner architecture');
  const source = join(process.env.CARGO_TARGET_DIR || join(native, 'target'), 'release', 'bundle');
  const signed = config.bundle.createUpdaterArtifacts === true;
  mkdirSync(out, {recursive: true});
  for (const ext of formatsForOS) {
    if (!signed && ext === '.app.tar.gz') continue;
    const [folder, suffix] = formats[ext];
    const files = readdirSync(join(source, folder)).filter(p => p.endsWith(suffix));
    assert.equal(files.length, 1, 'Expected exactly one ' + suffix);
    const from = join(source, folder, files[0]);
    const to = join(out, 'DSC-' + config.version + '-' + platform + ext);
    copyFileSync(from, to);
    if (signed && ext === formatsForOS[0]) copyFileSync(from + '.sig', to + '.sig');
  }
  if (testBuild) writeChecksums(out, readdirSync(out));
}
function aggregate(out) {
  const version = taggedVersion();
  const targets = {};
  const wanted = new Set();
  // Android uses its own installation certificate; never advertise an APK to the desktop updater.
  if (!version.includes('-')) wanted.add(`DSC-${version}-android-universal.apk`);
  for (const [platform, [first, ...others]] of Object.entries(platforms)) {
    const base = 'DSC-' + version + '-' + platform;
    const file = base + first;
    if (existsSync(join(out, file + '.sig'))) {
      const signature = read(join(out, file + '.sig')).trim();
      assert(signature.length > 80 && /^[a-zA-Z0-9+/=]+$/.test(signature), 'Invalid signature encoding');
      wanted.add(file + '.sig');
      targets[platform] = {url: downloads + '/download/' + tag + '/' + file, signature};
    }
    if (first !== '.app.tar.gz' || targets[platform]) wanted.add(file);
    for (const ext of others) wanted.add(base + ext);
  }
  const signed = Object.keys(targets).length;
  assert(signed === 0 || signed === Object.keys(platforms).length, 'Incomplete set of update signatures');
  assert.deepEqual(readdirSync(out).sort(), [...wanted].sort(), 'Incomplete or unexpected release files');
  // One offline companion per release, outside the native updater matrix.
  const browser = 'DSC-USB.html';
  copyFileSync(join(root, 'tools', browser), join(out, browser));
  wanted.add(browser);
  if (signed) {
    save(join(out,'latest.json'), {version, notes: 'DSC ' + tag, pub_date: new Date().toISOString(), platforms: targets});
    wanted.add('latest.json');
  }
  writeChecksums(out, wanted);
}
function writeChecksums(out, files) {
  const checksums = [...files].sort().map(file => {
    const path = join(out, file);
    assert(statSync(path).size > 0, 'Empty artifact: ' + file);
    return createHash('sha256').update(readFileSync(path)).digest('hex') + '  ' + file;
  });
  writeFileSync(join(out, 'SHA256SUMS'), checksums.join('\n') + '\n');
}
if (mode === 'prepare') prepare();
else if (mode === 'collect' || mode === 'collect-test') collect(value, resolve(arg), mode === 'collect-test');
else if (mode === 'aggregate') aggregate(resolve(value));
else throw Error('Expected prepare, collect[-test] <platform> <out>, or aggregate <out>');
