"""Generate protocol/time-zones.json offline with CPython 3.11+.
Install tzdata==2026.6 and Babel==2.19.0 when regenerating, not at runtime.
Offsets and UTC transition instants are measured in minutes, for 2020..2099.
"""
import json
from datetime import datetime, timezone
from pathlib import Path
from zoneinfo import ZoneInfo
from zoneinfo._common import load_data

import tzdata
from babel import Locale
from babel.core import get_global

ROOT = Path(tzdata.__file__).parent / 'zoneinfo'
OUT = Path(__file__).resolve().parents[1] / 'protocol' / 'time-zones.json'
START, END = 1577836800 // 60, 4102444800 // 60
GROUPS = ['常用', '亚洲', '欧洲', '北美', '南美', '非洲', '大洋洲', '其他']
FEATURED = ['Asia/Shanghai', 'Asia/Tokyo', 'Asia/Hong_Kong', 'Asia/Taipei',
            'Asia/Singapore', 'Asia/Seoul', 'Europe/London', 'Europe/Paris',
            'America/New_York', 'America/Los_Angeles', 'Australia/Sydney', 'UTC']
EXTRA = {
    'Asia/Shanghai': '北京 Beijing 上海 上海市 重庆 广州 深圳 杭州 南京 中国标准时间 CST',
    'Asia/Urumqi': '新疆 XJ', 'Asia/Taipei': '台湾', 'Asia/Tokyo': '大阪 京都 JST',
    'Asia/Seoul': '韩国 首尔 KST', 'Asia/Kolkata': '新德里 Delhi 孟买 Mumbai Calcutta',
    'Asia/Kathmandu': 'Katmandu', 'Europe/Kyiv': 'Kiev', 'Asia/Bangkok': '曼谷',
    'America/Los_Angeles': '旧金山 西雅图 San Francisco Seattle PST 美西',
    'America/New_York': '华盛顿 Washington 波士顿 Boston EST 美东',
    'Europe/Berlin': '法兰克福 慕尼黑 Munich', 'Europe/London': '英国 GMT',
    'Asia/Dubai': '阿布扎比', 'Australia/Sydney': '澳洲', 'UTC': '协调世界时 世界标准时间 GMT',
}

def region(code, zone):
    area = zone.split('/')[0]
    if area == 'America':
        return 4 if code in 'AR BO BR CL CO EC FK GF GY PE PY SR UY VE'.split() else 3
    return {'Asia':1, 'Europe':2, 'Africa':5, 'Australia':6, 'Pacific':6}.get(area, 7)


def transitions(path):
    # Explicit TZif boundaries include exceptional one-off changes. For the
    # recurring POSIX tail, bracket each seasonal transition, then bisect.
    with path.open('rb') as f:
        z = ZoneInfo.from_file(f)
        f.seek(0)
        _, times, _, _, _, tail = load_data(f)
    def offset(t):
        seconds = datetime.fromtimestamp(t * 60, timezone.utc).astimezone(z).utcoffset().total_seconds()
        assert seconds % 60 == 0
        return int(seconds) // 60
    row = [START, offset(START)]
    for seconds in times:
        minute = seconds // 60
        if START < minute < END and offset(minute) != row[-1]:
            assert seconds % 60 == 0
            row.extend([minute, offset(minute)])
    t = max(START, times[-1] // 60 if times else START)
    if tail and b',' in tail:
        while t < END - 1:
            later = min(t + 7 * 1440, END - 1)
            if offset(later) != row[-1]:
                a, b = t, later
                while b > a + 1:
                    m = (a + b) // 2
                    if offset(m) == row[-1]: a = m
                    else: b = m
                row.extend([b, offset(b)])
            t = later
    return tuple(row)


def main():
    zh, en = Locale.parse('zh_Hans_CN'), Locale.parse('en')
    aliases = get_global('zone_aliases')
    zones = {}
    rules = {}
    for line in (ROOT / 'zone.tab').read_text(encoding='utf8').splitlines() + ['ZZ 0 UTC']:
        if not line or line.startswith('#'): continue
        code, _, key, *_ = line.split()
        if key == 'UTC':
            city, country = '协调世界时', ''
        else:
            loc = zh.time_zones.get(key) or zh.time_zones.get(aliases.get(key), {})
            city, country = loc['city'], zh.territories[code]
        if key == 'Asia/Shanghai': city = '北京 / 上海'
        if key in ('Asia/Hong_Kong','Asia/Macau'): country = '中国'
        extra = ' '.join([code, en.territories.get(code, ''), EXTRA.get(key, '')]).strip()
        rule = transitions(ROOT / key)
        zones[key] = dict(city=city, country=country, group=region(code, key),
                          rule=rules.setdefault(rule, len(rules)), keywords=extra)
    assert all(z in zones for z in FEATURED)
    lines = ['{', '"version": ' + json.dumps(tzdata.IANA_VERSION) + ',',
             '"groups": ' + json.dumps(GROUPS, ensure_ascii=False) + ',',
             '"featured": ' + json.dumps(FEATURED) + ',', '"zones": {']
    lines.append(',\n'.join(json.dumps(k)+': '+json.dumps(zones[k], ensure_ascii=False) for k in sorted(zones)))
    lines += ['},', '"rules": [', ',\n'.join(json.dumps(r, separators=(',',':')) for r in rules), ']', '}', '']
    OUT.write_text('\n'.join(lines), encoding='utf8', newline='\n')
    print(tzdata.IANA_VERSION, len(zones), 'zones,', len(rules), 'distinct transition schedules')

if __name__ == '__main__': main()
