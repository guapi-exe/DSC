#!/usr/bin/env python3
"""只读采集 DSC 实板逐卡指标（Python 3.9+，仅标准库）。

  python tools/card_metrics.py --serial SERIAL --device-id DEVICE_ID --out run01
  python tools/card_metrics.py --lan 192.168.1.20 --device-id DEVICE_ID --count 60 --interval 2 --out run02

DEVICE_ID 必须是已知配对设备的 deviceId，不是 adb 序列号。令牌由隐藏输入或
DSC_PAIRING_TOKEN 提供。优先使用 USB；局域网 HTTP 仅用于可信网络，健康检查
能识别误连，不能认证冒充设备的主机。输出目录须为新目录。采样期间手动打开
要观察的卡片；本工具不切换页面、不重置计数器。
"""
import argparse
import csv
import getpass
import http.client
import ipaddress
import json
import math
import os
import re
import signal
import subprocess
import sys
import time
import warnings
from contextlib import contextmanager
from datetime import datetime, timezone
from pathlib import Path

PORT = 17832
LIMIT = 2 * 1024 * 1024
COUNTERS = ('samples', 'failures', 'cacheHits', 'cacheMisses', 'frameSamples', 'slowFrames')
FIELDS = ('version sourceHash refreshMs status preview ageMs hz nodes maxNodes nodeBudget '
          'heapBytes peakHeapBytes heapBudget compiledBytes cacheBytes sceneLastUs '
          'lastUs avgUs peakUs luaP95Us frameLastUs frameAvgUs framePeakUs frameP95Us '
          'frameBudgetUs cacheHitRate').split()
NOTES = '''snapshots/*.json：按序号保存 /v1/cards/metrics 原始响应。samples.csv：每次读取每卡一行，UTC 为主机读取时间。
summary.csv：每卡每个连续计数段一行；卡片消失后重现、版本或脚本变化、计数回退均另起一段。
end_* 为段末快照；samples、failures、cacheHits、cacheMisses、frameSamples、slowFrames 是设备累计计数，
avgUs、peakUs、frameAvgUs、framePeakUs、cacheHitRate(%)、maxNodes、peakHeapBytes 也是累计口径。
luaP95Us、frameP95Us 是设备最近至多 window 次相应观测的分位值，不是本次采集区间的 P95。
lastUs 为最近 Lua 耗时，sceneLastUs 为最近场景总耗时；hz 是脚本刷新率。整帧时间包含同时显示的其他卡片，
不能跨卡累加或当作物理显示帧率；preview 仅表示最后一次生成场景的类型。切换页面不会分割累计计数。
delta_* 为段末减段首，区间缓存命中率仅用命中和未命中的增量计算。单快照、缺失字段、无分母留空。
no_samples = 从未生成场景；baseline_only = 只有基线；no_new_lua = 区间无新 Lua 生成（仍可能有缓存或整帧活动）；active = 有新生成。
未出现在响应的卡片不推断为零。设备若在两次采集间重置且计数已追平，无法仅靠快照检测。
'''


class Failure(Exception):
    pass


def credential():
    token = os.environ.pop('DSC_PAIRING_TOKEN', '')
    if not token:
        with warnings.catch_warnings():
            warnings.simplefilter('error', getpass.GetPassWarning)
            try:
                token = getpass.getpass('DSC 配对令牌：')
            except (EOFError, getpass.GetPassWarning):
                raise Failure('需要支持隐藏输入的终端或 DSC_PAIRING_TOKEN。') from None
    if not re.fullmatch(r'[!-~]{1,272}', token):
        raise Failure('配对令牌格式无效。')
    return token


def adb(args, *parts):
    result = subprocess.run([args.adb, '-s', args.serial, 'forward', *parts],
                            capture_output=True, timeout=12, stdin=subprocess.DEVNULL,
                            creationflags=getattr(subprocess, 'CREATE_NO_WINDOW', 0))
    if result.returncode or len(result.stdout) > 65536:
        raise Failure('adb 转发操作失败，请核对目标序列号和 USB 连接。')
    return result.stdout.decode('utf-8').strip()


@contextmanager
def target(args):
    if args.lan:
        yield args.lan, PORT
        return
    remote = f'tcp:{PORT}'
    raw = adb(args, 'tcp:0', remote)
    if not re.fullmatch('[0-9]{1,5}', raw) or not 1 <= int(raw) <= 65535:
        raise Failure('adb 未返回有效本机端口。')
    local = 'tcp:' + raw
    try:
        yield '127.0.0.1', int(raw)
    finally:
        try:
            rows = adb(args, '--list').splitlines()
            if any(line.split() == [args.serial, local, remote] for line in rows):
                adb(args, '--remove', local)
        except (Failure, OSError, subprocess.SubprocessError, UnicodeError):
            print(f'未能确认转发清理结果，请用 adb forward --list 核对 {local}。', file=sys.stderr)
            raise


def fetch(endpoint, token=None):
    # Direct numeric IPv4 only; neither proxy settings nor redirects are used.
    path = '/v1/cards/metrics' if token else '/v1/health'
    conn = http.client.HTTPConnection(*endpoint, timeout=5)
    try:
        conn.request('GET', path, headers={'Authorization': 'Bearer ' + token} if token else {})
        reply = conn.getresponse()
        if reply.status != 200:
            raise Failure(f'{path} 返回 HTTP {reply.status}，停止采集。')
        body = reply.read(LIMIT + 1)
        if len(body) > LIMIT or reply.length:
            raise Failure('设备响应过大或不完整。')
        data = json.loads(body)
        if not isinstance(data, dict):
            raise Failure('设备响应格式不正确。')
        return data, body
    finally:
        conn.close()


def snapshot(endpoint, device_id, token):
    health, _ = fetch(endpoint)
    if (health.get('ok') is not True or health.get('model') != 't113-s3'
            or health.get('deviceId') != device_id):
        raise Failure('设备身份不匹配，已停止，未向该目标发送令牌。')
    caps = health.get('capabilities', [])
    if not isinstance(caps, list) or 'simulator.headless' in caps:
        raise Failure('设备能力异常或目标为无屏模拟器，停止实板采集。')
    data, body = fetch(endpoint, token)
    if token.encode('ascii') in body:
        raise Failure('响应包含凭据，拒绝保存。')
    cards = data.get('cards')
    if not isinstance(cards, dict):
        raise Failure('设备未返回逐卡指标。')
    for card in cards.values():
        if not isinstance(card, dict) or 'samples' not in card or any(
                type(card[k]) is not int or card[k] < 0 for k in COUNTERS if k in card):
            raise Failure('设备返回的卡片计数异常。')
    return data, body


def csv_row(writer, values):
    # Do not interpret externally supplied card metadata as spreadsheet formulas.
    writer.writerow({k: "'" + v if isinstance(v, str) and v.lstrip().startswith(('=', '+', '-', '@')) else v
                     for k, v in values.items()})


def segment(segments, index, utc, key, card, window):
    history = segments.setdefault(key, [])
    prev = history[-1]['last'] if history else {}
    if (not history or history[-1]['end'] != index - 1
            or any(prev.get(k) != card.get(k) for k in ('sourceHash', 'version'))
            or any(card[k] < prev[k] for k in COUNTERS if k in prev and k in card)):
        history.append(dict(start=index, first=card, startUtc=utc))
    history[-1].update(end=index, last=card, endUtc=utc, window=window)
    return len(history)


def summarize(path, segments):
    columns = ['card', 'segment', 'start', 'end', 'startUtc', 'endUtc', 'state', 'window', 'delta_hitRatePct']
    columns += ['delta_' + k for k in COUNTERS] + ['end_' + k for k in [*COUNTERS, *FIELDS]]
    with path.open('x', newline='', encoding='utf-8-sig') as out:
        writer = csv.DictWriter(out, columns)
        writer.writeheader()
        for key, history in sorted(segments.items()):
            for number, item in enumerate(history, 1):
                first, last = item['first'], item['last']
                row = {k: item[k] for k in ('start', 'end', 'startUtc', 'endUtc', 'window')}
                row.update(card=key, segment=number)
                row.update({'end_' + k: last.get(k) for k in [*COUNTERS, *FIELDS]})
                if item['start'] != item['end']:
                    for k in COUNTERS:
                        if k in last and (k in first or first['samples'] == 0 or (k == 'slowFrames' and first.get('frameSamples') == 0)):
                            row['delta_' + k] = last[k] - first.get(k, 0)
                    hits, misses = row.get('delta_cacheHits'), row.get('delta_cacheMisses')
                    if hits is not None and misses is not None and hits + misses:
                        row['delta_hitRatePct'] = round(100 * hits / (hits + misses), 3)
                row['state'] = ('no_samples' if not last['samples'] else 'baseline_only' if 'delta_samples' not in row
                                else 'active' if row['delta_samples'] else 'no_new_lua')
                csv_row(writer, row)


def collect(args, token):
    root = args.out
    root.mkdir(parents=True, exist_ok=False)
    (root / 'snapshots').mkdir()
    (root / 'README.txt').write_text(NOTES, encoding='utf-8')
    segments = {}
    headers = ['index', 'utc', 'card', 'segment', 'window', 'sharedLuaBytes', *COUNTERS, *FIELDS]
    try:
        with target(args) as endpoint, (root / 'samples.csv').open('x', newline='', encoding='utf-8-sig') as out:
            writer = csv.DictWriter(out, headers)
            writer.writeheader()
            for index in range(1, args.count + 1):
                if index > 1:
                    time.sleep(args.interval)
                data, body = snapshot(endpoint, args.device_id, token)
                utc = datetime.now(timezone.utc).isoformat(timespec='milliseconds')
                (root / 'snapshots' / f'{index:06}.json').write_bytes(body)
                for key, card in sorted(data['cards'].items()):
                    number = segment(segments, index, utc, key, card, data.get('window'))
                    row = {k: card.get(k) for k in [*COUNTERS, *FIELDS]}
                    row.update(index=index, utc=utc, card=key, segment=number,
                               window=data.get('window'), sharedLuaBytes=data.get('sharedLuaBytes'))
                    csv_row(writer, row)
                out.flush()
                n = len(data['cards'])
                empty = sum(not c['samples'] for c in data['cards'].values())
                print(f'{index}/{args.count}：{n} 张卡，{empty} 张无样本。', flush=True)
    finally:
        summarize(root / 'summary.csv', segments)


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    group = parser.add_mutually_exclusive_group(required=True)
    group.add_argument('--serial', help='adb 目标序列号')
    group.add_argument('--lan', help='可信局域网私有 IPv4 地址，不含端口')
    parser.add_argument('--adb', default='adb', help='adb 可执行文件路径')
    parser.add_argument('--device-id', required=True, help='已知设备 ID，用于每次采集前核对身份')
    parser.add_argument('--count', type=int, default=10, help='读取次数，默认 10')
    parser.add_argument('--interval', type=float, default=2, help='每次读取后等待秒数，默认 2')
    parser.add_argument('--out', type=Path, required=True, help='新建输出目录')
    args = parser.parse_args()
    if args.count < 1 or not math.isfinite(args.interval) or not 0.25 <= args.interval <= 86400:
        parser.error('次数须为正整数，间隔范围 0.25–86400 秒。')
    if not args.device_id.strip():
        parser.error('需要指定设备 ID。')
    if args.serial is not None and not re.fullmatch(r'[A-Za-z0-9_.:-]{1,128}', args.serial):
        parser.error('adb 序列号格式无效。')
    if args.lan is not None:
        try:
            addr = ipaddress.IPv4Address(args.lan)
        except ValueError:
            parser.error('请提供私网 IPv4 地址。')
        if not any(addr in ipaddress.ip_network(net) for net in ('10.0.0.0/8', '172.16.0.0/12', '192.168.0.0/16')):
            parser.error('仅允许 RFC 1918 私网 IPv4。')
    signal.signal(signal.SIGTERM, signal.default_int_handler)
    try:
        collect(args, credential())
    except KeyboardInterrupt:
        print('已中止采集。', file=sys.stderr)
        return 130
    except Failure as exc:
        print(exc, file=sys.stderr)
        return 1
    except FileExistsError:
        print('输出目录已存在，请指定新的目录。', file=sys.stderr)
        return 1
    except (OSError, ValueError, http.client.HTTPException, subprocess.SubprocessError, RecursionError):
        print('采集失败，请检查设备、adb、响应格式和输出目录。', file=sys.stderr)
        return 1
    return 0


if __name__ == '__main__':
    sys.exit(main())
