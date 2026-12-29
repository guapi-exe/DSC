"""Compare two DSC /v1/renderer snapshots, or collect a pair without polling the render loop."""
import argparse
import getpass
import ipaddress
import json
import math
import sys
import time
from http.client import HTTPConnection, HTTPSConnection, HTTPException
from pathlib import Path
from urllib.parse import urlsplit

LIMIT = 256 * 1024
BUDGET = 1000 / 60
COUNTERS = ('scrollShifts', 'scrollRebinds', 'scrollRecycles', 'pageFlipFailures', 'wallpaperDecodes')


def count(node, field):
    value = node[field]
    if type(value) is not int or value < 0:
        raise ValueError('无效计数：' + field)
    return value


def read_json(stream):
    buf = stream.read(LIMIT + 1)
    if len(buf) > LIMIT:
        raise ValueError('响应过大')
    return json.loads(buf.decode('utf-8-sig'))


def load(path):
    with Path(path).open('rb') as stream:
        return read_json(stream)


def endpoint(address):
    url = urlsplit(address)
    if (not url.hostname or url.username is not None or url.password is not None or
            url.query or url.fragment or url.path not in ('', '/') or url.scheme not in ('http', 'https')):
        raise ValueError('请仅填写已配对设备的 HTTPS 地址或本地转发地址')
    if url.scheme == 'http' and not ipaddress.ip_address(url.hostname).is_loopback:
        raise ValueError('明文 HTTP 仅允许本机回环地址，请先通过 USB 转发端口')
    connector = HTTPSConnection if url.scheme == 'https' else HTTPConnection
    token = getpass.getpass('已配对客户端的访问令牌（隐藏输入）：').strip()
    if not token or not token.isascii() or not token.isprintable():
        raise ValueError('访问令牌无效')

    def fetch(route):
        conn = connector(url.hostname, url.port, timeout=6)
        try:
            conn.request('GET', '/v1/' + route, headers={'Authorization': 'Bearer ' + token})
            response = conn.getresponse()
            if response.status != 200:
                raise ValueError('读取失败（HTTP %d），请检查权限与固件版本' % response.status)
            return read_json(response)
        finally:
            conn.close()
    return fetch


def measure(before, after):
    timing = after['scrollTiming']
    window = count(timing, 'window')
    delta = {k: count(after, k) - count(before, k) for k in COUNTERS}
    if any(n < 0 for n in delta.values()) or any(before[k] != after[k] for k in ('canvasWidth', 'canvasHeight')):
        raise ValueError('渲染器计数回退或画布变化，请重新采样')
    if not 1 <= window <= 10000 or delta['scrollRecycles'] > delta['scrollRebinds']:
        raise ValueError('统计窗口或复用计数不一致')
    issues, missing, rows = [], [], []
    for key, title in [('shift', '窗口移动'), ('rebind', '补行重建'), ('coastInterval', '惯性间隔')]:
        stat = timing[key]
        n = count(stat, 'samples')
        if n > window:
            raise ValueError('采样数量超出窗口')
        if n == 0:
            rows.append(title + '：无样本')
        else:
            values = [stat[name] for name in ('p50Ms', 'p95Ms', 'maxMs')]
            if any(type(x) not in (int, float) or not math.isfinite(x) or x < 0 for x in values) or values != sorted(values):
                raise ValueError('耗时数据异常：' + key)
            rows.append('%s：%d 次 · P50 %.3f / P95 %.3f / 最大 %.3f ms' % (title, n, *values))
            if key != 'coastInterval' and values[1] >= BUDGET:
                issues.append(title + ' P95 超过单帧预算')
    shifts = count(timing['shift'], 'samples')
    binds = count(timing['rebind'], 'samples')
    samples = shifts + binds
    slow = count(timing, 'over60HzBudget')
    if samples > window or slow > samples or count(timing['coastInterval'], 'samples') > samples:
        raise ValueError('时间窗口计数不一致')
    if (samples < window or delta['scrollShifts']+delta['scrollRebinds'] < window or
            delta['scrollShifts'] < shifts or delta['scrollRebinds'] < binds):
        missing.append('移动不足一整窗，结果可能包含先前操作')
    if not shifts or not binds:
        missing.append('未覆盖移动与补行两条路径')
    if not timing['coastInterval']['samples']:
        missing.append('请快速甩动后松手，覆盖惯性滑行')
    if delta['pageFlipFailures']:
        issues.append('画面提交失败')
    if slow > .05 * samples:
        issues.append('超过 5% 的移动帧超出预算')
    if delta['wallpaperDecodes']:
        rows.append('本次有壁纸解码，请确认测试过程中是否换过壁纸。')
    rows.append('窗口超时 %d/%d · 本次移动 %d / 补行 %d / 复用 %d / 提交失败 %d' % (
        slow, samples, *(delta[k] for k in COUNTERS[:4])))
    if missing:
        rows.append('需要重测：' + '；'.join(missing))
        return 3, rows
    rows.append('需要排查：' + '；'.join(issues) if issues else '两条绘制路径的 P95 均在 16.67 ms 内。')
    return int(bool(issues)), rows


def main():
    parser = argparse.ArgumentParser(description='DSC 触摸纵向滚动诊断，报告渲染到提交的耗时，不是面板帧率。')
    source = parser.add_mutually_exclusive_group(required=True)
    source.add_argument('--files', nargs=2, metavar=('BEFORE', 'AFTER'), help='操作前、后的 /v1/renderer JSON')
    source.add_argument('--device', help='本地转发或 HTTPS 服务地址，不要附加令牌')
    parser.add_argument('--seconds', type=int, default=20, choices=range(5, 121), metavar='5..120')
    args = parser.parse_args()
    if args.files:
        before, after = map(load, args.files)
    else:
        if not sys.stdin.isatty():
            parser.error('在线检查需要交互终端，离线检查请用 --files')
        fetch = endpoint(args.device)
        angle = fetch('orientation')['degrees']
        if angle not in (0, 90, 180, 270):
            raise ValueError('无法读取方向')
        before = fetch('renderer')
        if 'scrollTiming' not in before:
            raise ValueError('请先切换至支持滚动统计的新版卡片桌面')
        print('方向 %d°，计时 %d 秒。只用手指在同一列表反复滑动、反向和甩动，勿转屏或操作滚轮。' % (angle, args.seconds), flush=True)
        time.sleep(args.seconds)
        after = fetch('renderer')
        if fetch('orientation')['degrees'] != angle:
            raise ValueError('屏幕方向已变化，请重新采样')
    code, rows = measure(before, after)
    print(*rows, '统计不包含触控采样或面板响应，惯性间隔单独列出。', sep='\n')
    return code


if __name__ == '__main__':
    try:
        sys.exit(main())
    except (OSError, ValueError, KeyError, TypeError, HTTPException, EOFError, RecursionError) as exc:
        print('无法检查：' + (str(exc) if isinstance(exc, (ValueError, KeyError)) else '连接失败或数据格式不支持'), file=sys.stderr)
        sys.exit(2)
