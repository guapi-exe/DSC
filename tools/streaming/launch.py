"""Owned Unix sender launcher and exact journal-based ADB cleanup. No shell."""
import json
import os
from pathlib import Path
import re
import subprocess
import time
import threading

LIMIT=32768
USB_PORTS=(49351,49352,49363)  # legacy video, touch, striped video

def checked_path(path):
    path=Path(path)
    if not path.is_absolute() or any(p.is_symlink() for p in (path,*path.parents)):
        raise ValueError('Unsafe journal path')
    if path.exists() and (not path.is_file() or path.stat().st_size>LIMIT):
        raise ValueError('Invalid journal file')
    return path

def validate_identity(nonce,serial):
    if not re.fullmatch('[a-zA-Z0-9-]{16,128}',nonce):raise ValueError('Invalid launch identity')
    if not re.fullmatch('[A-Za-z0-9._-]{1,128}',serial) or serial in ('.','..'):raise ValueError('Invalid serial')

def read_journal(path,nonce,serial):
    path=checked_path(path)
    data=json.loads(path.read_text(encoding='utf-8'))
    if not isinstance(data,dict) or set(data)!={'nonce','pid','serial','ports'} or data['nonce']!=nonce or data['serial']!=serial:
        raise ValueError('Journal identity mismatch')
    if not isinstance(data['pid'],int) or data['pid']<=0 or not isinstance(data['ports'],list) or len(data['ports'])>512:
        raise ValueError('Invalid journal')
    for item in data['ports']:
        if set(item)!=set(('local','remote')) or type(item['local']) is not int or not 1<=item['local']<=65535 or type(item['remote']) is not int or item['remote'] not in USB_PORTS:
            raise ValueError('Invalid mapping')
    return data

def write_journal(path,data,initial=False):
    path=checked_path(path)
    encoded=json.dumps(data,separators=(',',':')).encode()
    if len(encoded)>LIMIT:raise ValueError('Journal full')
    temp=path if initial else path.with_name(path.name+'.new')
    # Only unlink a file we exclusively created. A failed write (e.g. disk full)
    # must not poison all later retries with a leftover .new file.
    f=temp.open('xb')
    try:
        with f:
            f.write(encoded);f.flush();os.fsync(f.fileno())
        if not initial:os.replace(temp,path)
    except BaseException:
        temp.unlink(missing_ok=True)
        raise

def attach(module,path,nonce,serial,*,resume=False,adb=None):
    validate_identity(nonce,serial)
    # Keep ownership of USB mappings when the link changes.
    if resume:
        data=read_journal(path,nonce,serial)
        # A switch to Wi-Fi must not wait for an unplugged USB device. Retire
        # the old forwards on the next verified USB connection or final Stop.
        if adb is not None and data['ports'] and not _release_ports(data,serial,adb,subprocess.run):
            data['ports']=[]
        data['pid']=os.getpid()
        write_journal(path,data)
    else:
        data=dict(nonce=nonce,pid=os.getpid(),serial=serial,ports=[])
        write_journal(path,data,True)
    original=module.USB.endpoint
    lock=threading.Lock()
    def endpoint(instance):
        remote=getattr(instance,'remote_port',49351)
        if instance.serial!=serial or type(remote) is not int or remote not in USB_PORTS:
            raise ValueError('Unexpected sender mapping')
        result=original(instance)
        port=instance.port
        if type(port) is not int or not 1<=port<=65535:
            raise ValueError('Unexpected sender mapping')
        item=dict(local=port,remote=remote)
        # A USB instance only replaces its port after the old forward vanished.
        # The touch worker and the video thread share a single atomic journal.
        with lock:
            previous=getattr(instance,'_dsc_last_forward',None)
            if previous!=item:
                ports=[p for p in data['ports'] if p!=previous and p!=item]+[item]
                try:write_journal(path,dict(data,ports=ports))
                except Exception:
                    instance.close()
                    raise
                data['ports']=ports
                instance._dsc_last_forward=item
        return result
    module.USB.endpoint=endpoint

def cleanup(path,nonce,serial,adb,run=subprocess.run):
    validate_identity(nonce,serial)
    path=checked_path(path)
    if not path.exists():return [] # launcher never acquired a mapping
    data=read_journal(path,nonce,serial)
    warnings=_release_ports(data,serial,adb,run)
    if not warnings:path.unlink(missing_ok=True)
    return warnings


def _release_ports(data,serial,adb,run):
    warnings=[]
    deadline=time.monotonic()+8
    def command(*args):
        result=run([str(adb),'-s',serial,*args],capture_output=True,timeout=max(1,deadline-time.monotonic()),
                   creationflags=getattr(subprocess,'CREATE_NO_WINDOW',0))
        if result.returncode or len(result.stdout)>65536:raise RuntimeError('ADB cleanup failed')
        return result.stdout.decode('utf-8',errors='strict')
    def listed():
        return {tuple(line.split()) for line in command('forward','--list').splitlines()}
    # Old journals can contain hundreds of retired ports. Discard missing
    # tuples in one pass, then verify ownership again just before each removal.
    try:active=listed() if data['ports'] else set()
    except (OSError,RuntimeError,subprocess.SubprocessError,UnicodeError):
        return ['无法读取 USB 转发列表，保留本次记录供重试']
    for item in data['ports']:
        expected=(serial,'tcp:'+str(item['local']),'tcp:'+str(item['remote']))
        if expected not in active:continue
        if time.monotonic()>=deadline:
            warnings.append('USB 转发清理超时，保留本次记录供重试');break
        try:
            if expected in listed():command('forward','--remove',expected[1])
        except (OSError,RuntimeError,subprocess.SubprocessError,UnicodeError):
            warnings.append('无法清理本次 USB 转发端口 '+str(item['local']))
    return warnings
