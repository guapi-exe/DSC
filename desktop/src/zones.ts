import catalog from '../../protocol/time-zones.json';

export type ZoneId = keyof typeof catalog.zones;
export function isDeviceZone(id: string): id is ZoneId {
  return Object.prototype.hasOwnProperty.call(catalog.zones, id);
}
export const zoneGroups = catalog.groups;
const normalize = (s:string) => s.normalize('NFD').replace(/\p{M}/gu, '').toLowerCase().replace(/[_/,，\s]+/g, ' ').trim();
const entries = (Object.keys(catalog.zones) as ZoneId[]).map(id => {
  const z = catalog.zones[id];
  return {id, ...z, terms: normalize([z.city, z.country, id, z.keywords].join(' '))};
});
const featured = catalog.featured.map(id => entries.find(z => z.id === id)!);
const two = (n:number) => String(n).padStart(2,'0');

// The same UTC minute boundaries are used in the firmware, including DST.
function offset(id: ZoneId, at: number) {
  const transitions = catalog.rules[catalog.zones[id].rule];
  const minute = Math.floor(at / 60_000);
  let lo = 0, hi = transitions.length / 2;
  while (lo + 1 < hi) {
    const mid = (lo + hi) >> 1;
    if (transitions[mid * 2] <= minute) lo = mid;
    else hi = mid;
  }
  return transitions[lo * 2 + 1];
}
function utcLabel(minutes: number) {
  const abs = Math.abs(minutes);
  return 'UTC' + (minutes < 0 ? '−' : '+') + two(Math.floor(abs/60)) + ':' + two(abs%60);
}
export function zoneLabel(id: string, at = Date.now()) {
  if (!isDeviceZone(id)) return id;
  return catalog.zones[id].city + ' · ' + (id === 'UTC' ? id : utcLabel(offset(id, at)));
}
export function zoneTime(id: string, date: Date) {
  // Imported usage archives can contain legacy IANA aliases.
  if (!isDeviceZone(id) || date.getUTCFullYear() < 2020 || date.getUTCFullYear() >= 2100)
    return { date, timeZone: id || 'UTC' };
  return { date: new Date(+date + offset(id, +date) * 60_000), timeZone: 'UTC' };
}
export function zoneFormat(id: string, date: Date, options: Intl.DateTimeFormatOptions, locale = 'zh-CN') {
  const local = zoneTime(id, date);
  return new Intl.DateTimeFormat(locale, {...options, timeZone:local.timeZone}).format(local.date);
}
export function localZone() {
  const id = Intl.DateTimeFormat().resolvedOptions().timeZone;
  const aliases: Record<string,string> = {
    'Asia/Calcutta':'Asia/Kolkata', 'Asia/Katmandu':'Asia/Kathmandu', 'Europe/Kiev':'Europe/Kyiv',
    'Asia/Saigon':'Asia/Ho_Chi_Minh','America/Godthab':'America/Nuuk','Etc/UTC':'UTC',
    'Asia/Rangoon':'Asia/Yangon', 'Pacific/Truk':'Pacific/Chuuk',
  };
  const canonical = aliases[id] || id;
  return isDeviceZone(canonical) ? canonical : undefined;
}

export function listZones(group: number, query: string, at: number) {
  const key = normalize(query.normalize('NFKC').replace(/−/g, '-'));
  const byOffset = key.replace(/\s/g, '').match(/^(?:utc|gmt)?([+-]?)(\d{1,2})(?::?(\d{2}))?$/);
  const wanted = byOffset && (Number(byOffset[2]) * 60 + Number(byOffset[3] || '0')) * (byOffset[1] === '-' ? -1 : 1);
  const source = key ? entries.filter(z => wanted !== null ? offset(z.id,at) === wanted :
    key.split(' ').every(term => z.terms.includes(term))) :
    group === 0 ? featured : entries.filter(z => z.group === group);
  return source.map(z => {
    const delta = offset(z.id, at);
    const local = new Date(at + delta * 60_000);
    const time = two(local.getUTCHours()) + ':' + two(local.getUTCMinutes());
    return { ...z, time, utc: utcLabel(delta), delta };
  }).sort((a,b) => {
    if (!key && !group) return 0;
    const rank = (z:typeof a) => z.id.toLowerCase() === key || z.city === key ? 0 :
      z.terms.startsWith(key) || normalize(z.id.split('/').pop()!) === key ? 1 : 2;
    return (key && rank(a)-rank(b)) || a.delta-b.delta || a.city.localeCompare(b.city, 'zh-CN');
  });
}
