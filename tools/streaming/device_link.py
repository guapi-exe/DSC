"""Bound DSC identity, owned USB probes, and legacy mutual-TLS preparation.

No capture or display mutation is imported here. Authentication stays in stdin
and memory; neither command lines nor responses include the DSC bearer token.
"""
from contextlib import contextmanager
from datetime import datetime, timezone
import hashlib
import ipaddress
import json
import os
from pathlib import Path
import re
import socket
import subprocess
import sys
import tempfile
import urllib.error
import urllib.parse
import urllib.request


class SetupError(Exception):
    def __init__(self, message, action=None):
        super().__init__(message)
        self.action = action


def serial_ok(value):
    return isinstance(value, str) and re.fullmatch(r'[A-Za-z0-9._-]{1,128}', value) is not None and value not in ('.', '..')


def lan_ip(value, loopback=False):
    try:
        ip = ipaddress.IPv4Address(value)
    except ipaddress.AddressValueError:
        return False
    ranges = ('10.0.0.0/8', '172.16.0.0/12', '192.168.0.0/16', '169.254.0.0/16')
    return any(ip in ipaddress.IPv4Network(n) for n in ranges) or (loopback and ip.is_loopback)


def device_base(target):
    if not isinstance(target, dict) or not isinstance(target.get('deviceId'), str) or not 1 <= len(target['deviceId']) <= 128:
        raise SetupError('请先连接并配对桌面屏', 'connect-device')
    address = target.get('address', '')
    parsed = urllib.parse.urlsplit(address if '://' in address else 'http://' + address)
    if parsed.scheme not in ('http', 'https') or parsed.username or parsed.password or parsed.query or parsed.fragment or parsed.path not in ('', '/'):
        raise SetupError('已配对设备的地址无效，请重新连接', 'connect-device')
    if parsed.port not in (None, 17832):
        raise SetupError('已配对设备的管理端口无效', 'connect-device')
    host = parsed.hostname or ''
    if host == 'localhost':
        host = '127.0.0.1'
    elif host.endswith('.local'):
        try:
            candidates = [r[4][0] for r in socket.getaddrinfo(host, 17832, socket.AF_INET, socket.SOCK_STREAM)]
        except OSError:
            raise SetupError('暂时找不到已配对的桌面屏', 'connect-device')
        host = next((ip for ip in candidates if lan_ip(ip)), '')
    if not lan_ip(host, loopback=True):
        raise SetupError('串流需要已配对设备的局域网 IPv4 地址', 'connect-device')
    return f'{parsed.scheme}://{host}:17832', host


class NoRedirect(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, req, fp, code, msg, headers, newurl):
        raise SetupError('设备地址发生重定向，请重新配对', 'connect-device')


def http_json(base, path, token=None, payload=None, timeout=3):
    if path not in ('/v1/health', '/v1/display', '/v1/mode', '/v1/system'):
        raise SetupError('不支持的设备操作')
    headers = {'Content-Type': 'application/json'}
    if token:
        if not isinstance(token, str) or len(token) > 2048 or any(c in token for c in '\r\n\0'):
            raise SetupError('设备配对凭据无效', 'connect-device')
        headers['Authorization'] = 'Bearer ' + token
    request = urllib.request.Request(base + path, data=None if payload is None else json.dumps(payload).encode(), headers=headers,
                                     method='GET' if payload is None else 'POST')
    opener = urllib.request.build_opener(urllib.request.ProxyHandler({}), NoRedirect())
    try:
        with opener.open(request, timeout=timeout) as response:
            data = response.read(65537)
            if len(data) > 65536:
                raise SetupError('设备响应过大')
            return json.loads(data)
    except urllib.error.HTTPError as error:
        if error.code in (401, 403):
            raise SetupError('设备配对已失效，请重新配对', 'connect-device')
        if error.code in (400, 409, 501):
            raise SetupError('设备尚未启用副屏接收功能，请安装包含副屏支持的设备程序')
        raise SetupError('桌面屏暂时无法完成此操作')
    except (OSError, ValueError, urllib.error.URLError):
        raise SetupError('暂时无法连接桌面屏，请检查连接', 'connect-device')


def identity(base, target, timeout=2):
    health = http_json(base, '/v1/health', timeout=timeout)
    if health.get('ok') is not True or health.get('model') != 't113-s3' or health.get('deviceId') != target['deviceId']:
        raise SetupError('连接到的设备与当前配对设备不同', 'connect-device')
    return health


def adb_command(adb, *args, timeout=3):
    result = subprocess.run([str(adb), *map(str, args)], capture_output=True, timeout=timeout,
                            creationflags=getattr(subprocess, 'CREATE_NO_WINDOW', 0))
    if result.returncode or len(result.stdout) > 65536:
        raise SetupError('USB 连接暂时不可用，请重新插接数据线', 'connect-usb')
    return result.stdout.decode('utf-8', errors='strict').strip()


def usb_serials(adb, *, diagnose=False):
    # The optional LAN control route tolerates unavailable USB. Only a caller
    # actually looking for a new USB connection needs actionable diagnostics.
    if not Path(adb).is_file():
        if diagnose:
            if sys.platform == 'win32':
                raise SetupError('USB 连接组件缺失，请修复安装。', 'repair-installation')
            help_text = ('把 Android SDK Platform-Tools 解压到个人目录，确认 ~/platform-tools/adb 可执行后重新检测。'
                         if sys.platform == 'darwin' else
                         '请用系统包管理器安装 adb，或把 Android SDK Platform-Tools 解压到 ~/platform-tools 后重新检测。')
            raise SetupError(help_text, 'check-usb')
        return []
    try:
        # A cold Windows daemon can need several seconds to enumerate USB.
        # Killing its client at 3s closes the startup ACK pipe and aborts adb.
        text = adb_command(adb, 'devices', timeout=12)
    except (OSError, subprocess.SubprocessError, SetupError, UnicodeError):
        if diagnose:
            raise SetupError('USB 连接服务无法启动或未响应，请检查 Platform-Tools 和执行权限。', 'check-usb') from None
        return []
    rows = [line.split() for line in text.splitlines()]
    serials = [row[0] for row in rows if len(row) >= 2 and row[1] == 'device' and serial_ok(row[0])][:4]
    if diagnose and not serials:
        # Never return raw daemon output, serial numbers, or account names.
        if any(row[1:3] == ['no', 'permissions'] for row in rows):
            hint = '，请检查 udev 规则和用户组后重新插接数据线。' if sys.platform.startswith('linux') else '，请确认系统已允许连接此配件。'
            raise SetupError('当前用户无权访问 USB 设备' + hint, 'check-usb')
        states = {row[1] for row in rows if len(row) >= 2 and serial_ok(row[0])}
        if 'unauthorized' in states:
            raise SetupError('检测到未授权的 USB 设备，请核对桌面屏并确认连接授权。', 'check-usb')
        if 'offline' in states:
            raise SetupError('检测到离线的 USB 设备，请重新插接数据线后再检测。', 'check-usb')
    return serials


@contextmanager
def usb_api(adb, serial):
    if not serial_ok(serial):
        raise SetupError('USB 设备身份无效')
    port = adb_command(adb, '-s', serial, 'forward', 'tcp:0', 'tcp:17832')
    if not port.isdigit() or not 1 <= int(port) <= 65535:
        raise SetupError('无法建立 USB 管理连接', 'connect-usb')
    try:
        yield 'http://127.0.0.1:' + port
    finally:
        # Remove only the exact tuple acquired here, never another tool's port.
        listed = adb_command(adb, '-s', serial, 'forward', '--list')
        if [serial, 'tcp:' + port, 'tcp:17832'] in [line.split() for line in listed.splitlines()]:
            adb_command(adb, '-s', serial, 'forward', '--remove', 'tcp:' + port)


def find_usb(adb, target):
    for serial in usb_serials(adb, diagnose=True):
        try:
            with usb_api(adb, serial) as base:
                identity(base, target, timeout=0.8)
                return serial
        except (SetupError, OSError, subprocess.SubprocessError):
            pass
    return None


def credentials_ready(home, serial):
    if not serial_ok(serial):
        return False
    directory = Path(home) / serial
    return not directory.is_symlink() and all((directory / name).is_file() and not (directory / name).is_symlink()
                                              for name in ('ca.pem', 'host.crt', 'host.key', 'server.sha256'))


def read_bindings(state):
    path = Path(state) / 'streaming-devices.json'
    if not path.is_file() or path.is_symlink() or path.stat().st_size > 16384:
        return {}
    try:
        data = json.loads(path.read_text(encoding='utf-8'))
        return data if isinstance(data, dict) else {}
    except (ValueError, OSError):
        return {}


def paired_serial(home, state, target, host):
    bound = read_bindings(state).get(target['deviceId'], {})
    serial = bound.get('serial') if isinstance(bound, dict) else None
    if serial_ok(serial) and credentials_ready(channel_home(home, bound_channel(state, target, serial)), serial):
        return serial
    # Migrate a historical pairing only when its saved LAN address matches.
    candidates = []
    if Path(home).is_dir():
        for directory in list(Path(home).iterdir())[:64]:
            if not credentials_ready(home, directory.name):
                continue
            p = directory / 'host.json'
            try:
                if p.is_file() and not p.is_symlink() and p.stat().st_size <= 4096 and json.loads(p.read_text()).get('address') == host:
                    candidates.append(directory.name)
            except (ValueError, OSError):
                pass
    return candidates[0] if len(candidates) == 1 else None


def bind_serial(state, target, serial, host, channel=''):
    if not serial_ok(serial):
        raise SetupError('USB 设备身份无效')
    data = read_bindings(state)
    if len(data) >= 32 and target['deviceId'] not in data:
        raise SetupError('已记录的设备数量达到上限')
    prior = data.get(target['deviceId'])
    if host == '127.0.0.1' and isinstance(prior,dict) and prior.get('serial') == serial and lan_ip(prior.get('address','')):
        host = prior['address']
    binding = {'serial': serial, 'address': host}
    if channel:
        binding['channel'] = channel
    if data.get(target['deviceId']) == binding:
        return
    data[target['deviceId']] = binding
    path = Path(state) / 'streaming-devices.json'
    temporary = path.with_suffix('.new')
    with temporary.open('w', encoding='utf-8') as file:
        json.dump(data, file); file.flush(); os.fsync(file.fileno())
    os.replace(temporary, path)


@contextmanager
def bound_api(adb, target, serial=None):
    device_base(target)  # Validate target even when a USB path is available.
    if serial and serial in usb_serials(adb):
        with usb_api(adb, serial) as base:
            identity(base, target)
            yield base
        return
    base, _ = device_base(target)
    identity(base, target)
    yield base


def switch_mode(adb, target, serial, mode, profile=None, fps=None):
    if mode not in ('cards', 'wired', 'wireless'):
        raise SetupError('不支持的显示模式')
    with bound_api(adb, target, serial) as base:
        if not target.get('token'):
            raise SetupError('请先配对桌面屏', 'connect-device')
        body={'mode':mode}
        if mode!='cards':
            if profile is not None:
                if profile not in ('quality','balanced','fast','original'):raise SetupError('画质档位无效')
                body['profile']=profile
            if fps is not None:body['fpsLimit']=next(n for n in (30,45,60) if n>=min(60,max(1,fps)))
        http_json(base, '/v1/mode', target['token'], body, timeout=8)



# A reflash or factory reset clears the receiver only. The serial is not a
# board identity (several T113 boards use the same value). Retain legacy
# folders and isolate replacement channels by their public client pin.
BOARD_DIR = '/mnt/UDISK/side-screen'
BOARD_FILES = ('ca.pem', 'board.crt', 'board.key', 'peer.sha256')


def channel_home(home, channel=''):
    if channel == '':
        return Path(home)
    if not isinstance(channel, str) or not re.fullmatch('[a-f0-9]{64}', channel):
        raise SetupError('串流配对记录无效，请重新连接设备', 'connect-device')
    links = Path(home) / 'links'
    root = links / channel
    if links.is_symlink() or root.is_symlink():
        raise SetupError('串流配对目录无效')
    return root


def bound_channel(state, target, serial):
    binding = read_bindings(state).get(target['deviceId'])
    if isinstance(binding, dict) and binding.get('serial') == serial:
        return binding.get('channel', '')
    return ''


def receiver_pin(adb, serial):
    # An unsuccessful adb shell can still exit 0 on Tina. Only an explicit
    # EMPTY is eligible for provisioning. Do not read the board private key.
    script = '''cd /mnt/UDISK/side-screen || exit 1
[ ! -L /mnt/UDISK/side-screen ] && [ -x ./side-screen ] || exit 1
count=0
for f in ca.pem board.crt board.key peer.sha256; do
    [ ! -L "$f" ] || exit 1
    if [ -e "$f" ]; then
        [ -f "$f" ] && [ -s "$f" ] || exit 1
        count=$((count+1))
    fi
done
if [ "$count" = 0 ]; then echo EMPTY
elif [ "$count" = 4 ]; then cat peer.sha256
else echo INCOMPLETE; fi'''
    result = adb_command(adb, '-s', serial, 'shell', script, timeout=5)
    if result == 'EMPTY':
        return None
    if re.fullmatch('[0-9a-f]{64}', result):
        return result
    raise SetupError('屏幕端副屏配对文件不完整，请检查 USB 连接或重新配对', 'connect-usb')


def matched_channel(home, serial, pin):
    from cryptography import x509
    from cryptography.hazmat.primitives import hashes
    for channel in (pin, ''):
        folder = channel_home(home, channel)
        if credentials_ready(folder, serial):
            try:
                cert = x509.load_pem_x509_certificate((folder / serial / 'host.crt').read_bytes())
            except (OSError, ValueError):
                continue
            if cert.fingerprint(hashes.SHA256()).hex() == pin:
                return channel
    raise SetupError('屏幕已绑定其他副屏凭据，请在原配对电脑上连接', 'connect-usb')


def prepare_pairing(adb, home, serial):
    """Requires an authenticated management session on the same USB transport."""
    from cryptography import x509
    from cryptography.hazmat.primitives import hashes, serialization
    from cryptography.hazmat.primitives.asymmetric import ec
    from cryptography.x509.oid import NameOID, ExtendedKeyUsageOID
    if not serial_ok(serial):
        raise SetupError('USB 设备身份无效')
    def run(*args):
        return adb_command(adb, '-s', serial, *args, timeout=10)
    existing = receiver_pin(adb, serial)
    if existing:
        return matched_channel(home, serial, existing)
    name = lambda cn: x509.Name([x509.NameAttribute(NameOID.COMMON_NAME, cn)])
    start, end = datetime(1969, 12, 31, tzinfo=timezone.utc), datetime(2038, 1, 1, tzinfo=timezone.utc)
    def template(subject, issuer, public):
        return x509.CertificateBuilder().subject_name(subject).issuer_name(issuer).public_key(public).serial_number(x509.random_serial_number()).not_valid_before(start).not_valid_after(end)
    key = ec.generate_private_key(ec.SECP256R1()); ca_name = name('T113 paired display ' + serial)
    ca = template(ca_name, ca_name, key.public_key()).add_extension(x509.BasicConstraints(ca=True, path_length=0), True).add_extension(x509.KeyUsage(False, False, False, False, False, True, True, None, None), True).add_extension(x509.SubjectKeyIdentifier.from_public_key(key.public_key()), False).sign(key, hashes.SHA256())
    def leaf(cn, role):
        private = ec.generate_private_key(ec.SECP256R1())
        cert = template(name(cn), ca_name, private.public_key()).add_extension(x509.BasicConstraints(ca=False, path_length=None), True).add_extension(x509.ExtendedKeyUsage([role]), False).add_extension(x509.SubjectAlternativeName([x509.DNSName(cn)]), False).add_extension(x509.AuthorityKeyIdentifier.from_issuer_public_key(key.public_key()), False).add_extension(x509.SubjectKeyIdentifier.from_public_key(private.public_key()), False).sign(key, hashes.SHA256())
        return private, cert
    server_key, server = leaf('t113-side-screen', ExtendedKeyUsageOID.SERVER_AUTH)
    client_key, client = leaf('t113-computer', ExtendedKeyUsageOID.CLIENT_AUTH)
    pem = lambda cert: cert.public_bytes(serialization.Encoding.PEM)
    private_pem = lambda k: k.private_bytes(serialization.Encoding.PEM, serialization.PrivateFormat.PKCS8, serialization.NoEncryption())
    pin = client.fingerprint(hashes.SHA256()).hex()
    destination = channel_home(home, pin)
    location = destination / serial
    # Commit the complete PC side first, so a lost USB reply can be recovered
    # by pin even when streaming-devices.json has not yet been updated.
    location.mkdir(parents=True, exist_ok=False)
    local_files = {'ca.pem': pem(ca), 'host.crt': pem(client), 'host.key': private_pem(client_key),
                   'server.sha256': server.fingerprint(hashes.SHA256()).hex().encode()}
    for filename, data in local_files.items():
        with (location / filename).open('xb') as f:
            f.write(data); f.flush(); os.fsync(f.fileno())
    staging = BOARD_DIR + '/.pair-' + pin[:24]
    with tempfile.TemporaryDirectory(prefix='dsc-pair-', dir=home) as directory:
        local = Path(directory)
        contents = {'ca.pem': pem(ca), 'board.crt': pem(server), 'board.key': private_pem(server_key),
                    'peer.sha256': pin.encode()}
        if run('shell', 'umask 077; mkdir -m 700 ' + staging + ' && echo STAGED') != 'STAGED':
            raise SetupError('无法准备副屏安全通道，请检查设备存储', 'connect-usb')
        try:
            for filename, data in contents.items():
                (local / filename).write_bytes(data)
                run('push', str(local / filename), staging + '/' + filename)
            if receiver_pin(adb, serial) is not None:
                raise SetupError('副屏配对已变化，请重新连接设备', 'connect-usb')
            # Tina's md5sum checks transfer integrity only; authentication uses
            # the SHA-256 certificate pins. Do not replace an existing file.
            checks = '\n'.join(f'[ "$(md5sum {name})" = "{hashlib.md5(data, usedforsecurity=False).hexdigest()}  {name}" ] || exit 1'
                               for name, data in contents.items())
            script = f'''set -e
cd {staging}
chmod 600 ca.pem board.crt board.key peer.sha256
{checks}
created=""
for f in ca.pem board.crt board.key peer.sha256; do
    if ln "$f" "../$f"; then
        created="$created $f"
    else
        for linked in $created; do rm -f "../$linked"; done
        exit 1
    fi
done
sync
echo PAIRED'''
            if run('shell', script) != 'PAIRED' or receiver_pin(adb, serial) != pin:
                raise SetupError('屏幕未确认副屏配对，请检查 USB 连接', 'connect-usb')
        finally:
            run('shell', 'rm -f ' + ' '.join(staging + '/' + n for n in BOARD_FILES) + ' && rm -r ' + staging)
    return pin
