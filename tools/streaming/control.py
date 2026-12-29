"""Explicit historical board controls; standard library only, no capture imports.
One bounded JSON request on stdin, one JSON reply on stdout. Never provisions keys.
"""
import hashlib
import ipaddress
import json
from pathlib import Path
import re
import socket
import ssl
import subprocess

COMMANDS = ('left','right','click','back','usb','wifi','status','profile-quality','profile-balanced','profile-fast','cap-30','cap-45','cap-60','hud-off','hud-compact','hud-detail','alpha-30','alpha-60','alpha-85','profile-original')
ALLOWED = set(COMMANDS[4:])
LAN_NETWORKS = tuple(ipaddress.IPv4Network(n) for n in ('10.0.0.0/8','172.16.0.0/12','192.168.0.0/16','169.254.0.0/16'))

def exact(sock, count):
    data = b''
    while len(data) < count:
        chunk = sock.recv(count-len(data))
        if not chunk: raise ConnectionError('Truncated control response')
        data += chunk
    return data

def decode(reply):
    if len(reply) not in (8,13) or reply[:4] != b'SCOK': raise ValueError('Invalid control response')
    mode,page,focus,brightness = reply[4:8]
    if mode > 1 or brightness > 100: raise ValueError('Invalid board status')
    result = dict(mode=('usb','wifi')[mode],brightness=brightness)
    if len(reply)==13:
        profile,cap,hud,alpha,invert=reply[8:]
        if profile>3 or cap not in (30,45,60) or hud>2 or alpha not in (30,60,85) or invert>1:
            raise ValueError('Invalid CTL2 status')
        result.update(profile=profile,cap=cap,hud=hud,transparency=alpha)
    return result

def wifi(cfg, action, address):
    ctx=ssl.SSLContext(ssl.PROTOCOL_TLS_CLIENT)
    ctx.minimum_version=ssl.TLSVersion.TLSv1_2
    ctx.load_verify_locations(cafile=str(cfg/'ca.pem'))
    ctx.load_cert_chain(str(cfg/'host.crt'),str(cfg/'host.key'))
    pins=(cfg/'server.sha256').read_text(encoding='ascii').split()
    if not pins or any(not re.fullmatch('[0-9a-fA-F]{64}',p) for p in pins): raise ValueError('Invalid certificate pin file')
    def exchange(version, command):
        with socket.create_connection((address,49352),2) as raw:
            raw.settimeout(2)
            with ctx.wrap_socket(raw,server_hostname='t113-side-screen') as sock:
                if hashlib.sha256(sock.getpeercert(binary_form=True)).hexdigest() not in [p.lower() for p in pins]:
                    raise ssl.SSLError('Board certificate identity mismatch')
                sock.sendall(version+bytes([COMMANDS.index(command)]))
                return decode(exact(sock,13 if version==b'CTL2' else 8))
    version=b'CTL2'
    try: status=exchange(version,'status')
    except (ConnectionError, socket.timeout):
        version=b'CTL1';status=exchange(version,'status')
    if action!='status':
        if version==b'CTL1' and COMMANDS.index(action)>6: raise ValueError('Board requires CTL2 for this option')
        status=exchange(version,action)
    return dict(status,via='wifi',controlProtocol=version.decode())

def execute(request, adb_path, pairing_root):
    action=request.get('action','status')
    serial=request.get('serial','')
    via=request.get('transport','auto')
    if action not in ALLOWED or via not in ('auto','usb','wifi') or serial in ('.','..') or not re.fullmatch('[A-Za-z0-9._-]{1,128}',serial):
        raise ValueError('Invalid control arguments')
    adb=Path(adb_path)
    cfg=Path(pairing_root)/serial
    def run(*args):
        result=subprocess.run([str(adb),'-s',serial,*args],capture_output=True,timeout=10,
                              creationflags=getattr(subprocess,'CREATE_NO_WINDOW',0))
        if result.returncode: raise ConnectionError('ADB control failed')
        if len(result.stdout)>16384: raise ValueError('Oversized ADB response')
        return result.stdout.decode('utf-8',errors='strict').strip()
    if via=='auto':
        try: via='usb' if run('get-state')=='device' else 'wifi'
        except (OSError,subprocess.SubprocessError,ConnectionError): via='wifi'
    if via=='usb':
        response=run('shell','/mnt/UDISK/side-screen/side-screen','ctl',action)
        if action!='status':
            if response!='OK': raise ConnectionError('Board did not confirm control')
            response=run('shell','/mnt/UDISK/side-screen/side-screen','ctl','status')
        fields=dict(re.findall(r'([a-z_0-9]+)=([\w.]+)',response))
        if fields.get('mode') not in ('usb','wifi'): raise ValueError('Board control is not ready')
        return dict(fields,via='usb',controlProtocol='usb-cli')
    address=request.get('address','')
    if not address:
        address=json.loads((cfg/'host.json').read_text(encoding='utf-8'))['address']
    ip=ipaddress.IPv4Address(address)
    if not any(ip in network for network in LAN_NETWORKS): raise ValueError('Expected board LAN IPv4 address')
    return wifi(cfg,action,str(ip))
