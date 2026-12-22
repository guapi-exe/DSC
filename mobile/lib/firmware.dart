import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:isolate';
import 'dart:math';
import 'dart:typed_data';
import 'package:crypto/crypto.dart';
import 'package:cryptography/cryptography.dart';
import 'device.dart';

const _key = 'eb7449530342dd67bdb15bbb6202510ca337eaba4cb5540c69f70cb55d027e3d';
const sources = ['dsc.mcschematic.top', 'dsc.mcstool.com'];
const _limit = 8 * 1024 * 1024;
const _path = 'bin/t113-desk';
void require(bool ok, String message) {
  if (!ok) throw DscError(message);
}

String digest(List<int> bytes) => sha256.convert(bytes).toString();
List<int> _decode(String hex) => [
  for (int i = 0; i < hex.length; i += 2)
    int.parse(hex.substring(i, i + 2), radix: 16),
];
final _hex = [
  for (int n = 0; n < 256; n++) n.toRadixString(16).padLeft(2, '0'),
];
String _encode(List<int> bytes) => bytes.map((n) => _hex[n]).join();
String _url(String host) => 'https://$host/v1/firmware/stable/';
Future<Json> signedCatalog(
  List<int> bytes,
  String host,
  DateTime now, {
  Json? previous,
}) async {
  require(bytes.length <= 1048576 && sources.contains(host), '更新源无效');
  final envelope = jsonDecode(utf8.decode(bytes)) as Json;
  final payload = envelope['payload'] as String, sig = envelope['signatureHex'];
  require(envelope['algorithm'] == 'ed25519' && hex(sig, 128), '更新目录未签名');
  final signed = utf8.encode('dsc-firmware-catalog-v1\n$payload');
  require(
    await Ed25519().verify(
      signed,
      signature: Signature(
        _decode(sig),
        publicKey: SimplePublicKey(_decode(_key), type: KeyPairType.ed25519),
      ),
    ),
    '更新目录签名不正确',
  );
  final v = jsonDecode(payload) as Json;
  final issued = DateTime.parse(v['issuedAt']),
      expires = DateTime.parse(v['expiresAt']);
  require(
    v['schemaVersion'] == 1 &&
        v['targetModel'] == 't113-s3' &&
        v['channel'] == 'stable' &&
        (v['releases'] as List).length <= 64,
    '目录与设备不匹配',
  );
  require(
    !issued.isAfter(now.add(const Duration(minutes: 5))) &&
        expires.isAfter(now) &&
        expires.isAfter(issued) &&
        expires.difference(issued) <= const Duration(days: 31),
    '更新目录已过期，请检查时间',
  );
  final stamp = issued.millisecondsSinceEpoch,
      hash = digest(
        utf8.encode(
          payload.replaceAll(
            'https://dsc.mcstool.com/',
            'https://dsc.mcschematic.top/',
          ),
        ),
      );
  if (previous != null) {
    require(
      stamp > previous['stamp'] ||
          stamp == previous['stamp'] && hash == previous['hash'],
      '拒绝过期或被替换的目录',
    );
  }
  return {
    ...v,
    'proof': {'stamp': stamp, 'hash': hash},
  };
}

class Release {
  final Json info;
  final String host;
  final DateTime expires;
  String get version => info['version'];
  int get size => info['archiveBytes'];
  String get hash => info['archiveSha256'];
  Release(this.info, this.host, this.expires) {
    final id = info['id'];
    require(
      sources.contains(host) &&
          id is String &&
          RegExp(r'^[a-zA-Z0-9_-][a-zA-Z0-9._-]{0,95}$').hasMatch(id) &&
          info['archiveUrl'] == '${_url(host)}$id/core.tar.gz' &&
          info['manifestUrl'] == '${_url(host)}$id/core.manifest.json',
      '更新地址无效',
    );
    require(
      info['targetModel'] == 't113-s3' &&
          info['kind'] == 'device-runtime' &&
          info['payloadMode'] == 'delta' &&
          size > 0 &&
          size <= _limit &&
          hex(hash, 64) &&
          hex(info['manifestSha256'], 64) &&
          version != info['baseVersion'] &&
          RegExp(r'^[0-9A-Za-z][0-9A-Za-z.+_-]{0,62}$').hasMatch(version),
      '固件版本或包类型无效',
    );
  }
  void compatible(Json caps, [int expanded = 0]) {
    require(expires.isAfter(DateTime.now()), '目录已过期，请重新检查');
    require(
      caps['available'] == true &&
          caps['rollbackSupported'] == true &&
          caps['protectedCore'] == true &&
          caps['model'] == 't113-s3',
      '此固件未启用加密升级和回滚',
    );
    require(caps['installedVersion'] == info['baseVersion'], '屏幕版本已变化，请重新检查');
    require(caps['provisioned'] != false, '屏幕未配置设备密钥');
    final compact =
        caps['coreStorage'] == 'sealed-replace-v1' &&
        caps['persistent'] == true &&
        caps['provisioned'] == true;
    // A verified sealed payload is replaced in place; the tar stays here.
    final needed = compact
        ? (expanded == 0 ? size : expanded)
        : size + expanded + (caps['rollbackBytes'] as num);
    require(
      (caps['availableBytes'] as num) >= needed + 1048576,
      '屏幕空间不足，无法留出回滚副本',
    );
  }
}

class _Bounded implements Sink<List<int>> {
  final bytes = BytesBuilder(copy: false);
  @override
  void add(List<int> data) {
    require(bytes.length + data.length <= _limit + 65536, '固件解包超出限制');
    bytes.add(data);
  }

  @override
  void close() {}
}

// Only a sealed core is upgradable. Never extract filesystem paths from tar.
Uint8List verifyCore(Release release, Uint8List manifest, Uint8List archive) {
  require(
    archive.length == release.size &&
        digest(archive) == release.hash &&
        digest(manifest) == release.info['manifestSha256'],
    '下载内容校验失败',
  );
  final data = jsonDecode(utf8.decode(manifest)) as Json;
  require(
    data['schemaVersion'] == 1 &&
        [
          'version',
          'kind',
          'targetModel',
          'payloadMode',
          'baseVersion',
          'archiveSha256',
        ].every((k) => data[k] == release.info[k]) &&
        (data['files'] as List).length == 1,
    '固件清单不匹配',
  );
  final f = data['files'].single as Json;
  final n = f['bytes'] as int;
  require(f['path'] == _path && n > 8 && n <= _limit, '只允许加密的独立核心');
  final sink = _Bounded();
  gzip.decoder.startChunkedConversion(sink)
    ..add(archive)
    ..close();
  final tar = sink.bytes.takeBytes();
  require(
    tar.length % 512 == 0 &&
        tar.length >= 512 + ((n + 511) ~/ 512) * 512 + 1024,
    '固件包不完整',
  );
  String field(int offset, int count) => ascii.decode(
    tar.sublist(offset, offset + count).takeWhile((x) => x != 0).toList(),
  );
  final check = List.generate(
    512,
    (i) => i >= 148 && i < 156 ? 32 : tar[i],
  ).reduce((a, b) => a + b);
  require(
    data.length == 8 &&
        f.length == 3 &&
        tar.length == 1536 + ((n + 511) ~/ 512) * 512 &&
        n >= 184 &&
        field(0, 100) == 't113-desk/bin/t113-desk' &&
        field(124, 12) == n.toRadixString(8).padLeft(11, '0') &&
        field(148, 7) == check.toRadixString(8).padLeft(6, '0') &&
        tar[155] == 32 &&
        tar[156] == 48 &&
        field(257, 6) == 'ustar' &&
        tar.getRange(345, 500).every((b) => b == 0) &&
        tar.skip(512 + n).every((b) => b == 0),
    '固件归档结构异常',
  );
  final core = Uint8List.sublistView(tar, 512, 512 + n);
  require(
    field(512, 8) == 'DSCENC01' && digest(core) == f['sha256'],
    '加密核心校验失败',
  );
  return core;
}

class FirmwareClient {
  FirmwareClient(this.api, this.g);
  final DscApi api;
  final Grant g;
  Future<Json> capabilities() async {
    await api.identify(g.screen.id);
    return api.command(g, 'firmware');
  }

  Future<Uint8List> _get(String url, int bound) async {
    final http = HttpClient()
      ..connectionTimeout = const Duration(seconds: 6)
      ..autoUncompress = false;
    Future<Uint8List> download() async {
      final req = await http.getUrl(Uri.parse(url));
      req.followRedirects = false;
      req.headers.set('Accept-Encoding', 'identity');
      req.headers.set(
        'X-DSC-Device',
        digest(
          utf8.encode('dsc-firmware-device-v1\n${g.screen.id}'),
        ).substring(0, 32),
      );
      final res = await req.close();
      require(
        res.statusCode == 200 && res.contentLength <= bound,
        '暂时无法下载更新（${res.statusCode}）',
      );
      final sink = BytesBuilder(copy: false);
      await for (final block in res) {
        require(sink.length + block.length <= bound, '文件超过大小限制');
        sink.add(block);
      }
      return sink.takeBytes();
    }

    try {
      return await download().timeout(
        Duration(seconds: bound <= 1048576 ? 15 : 90),
      );
    } finally {
      http.close(force: true);
    }
  }

  Future<(Json, List<Release>)> check(Json caps, Json? previous) async {
    for (final host in sources) {
      Uint8List bytes;
      try {
        bytes = await _get('${_url(host)}catalog.json', 1048576);
      } catch (_) {
        if (host == sources.last) rethrow;
        continue;
      }
      final cat = await signedCatalog(
        bytes,
        host,
        DateTime.now(),
        previous: previous,
      );
      final options = <Release>[
        for (final v in cat['releases'])
          if (v['baseVersion'] == caps['installedVersion'])
            Release(v, host, DateTime.parse(cat['expiresAt'])),
      ];
      return (cat['proof'] as Json, options);
    }
    throw const DscError('请检查互联网连接');
  }

  Future<Uint8List> download(Release r) async {
    final manifest = await _get(r.info['manifestUrl'], 16384);
    require(digest(manifest) == r.info['manifestSha256'], '固件清单校验失败');
    final archive = await _get(r.info['archiveUrl'], r.size);
    return Isolate.run(() => verifyCore(r, manifest, archive));
  }

  static String jobId() {
    final rng = Random.secure();
    return _encode(List.generate(16, (_) => rng.nextInt(256)));
  }

  Future<String> _state(String op, Json job, [Json? fields]) async {
    final result = await api.command(g, 'firmware/$op', {
      'jobId': job['id'],
      ...?fields,
    });
    require(
      result['jobId'] == job['id'] &&
          result['version'] == job['version'] &&
          result['state'] is String,
      '屏幕返回的任务不匹配',
    );
    return result['state'];
  }

  Future<String> query(Json job) async {
    await api.identify(g.screen.id);
    return _state('job', job);
  }

  Future<void> upload(
    Release r,
    Uint8List core,
    Json job,
    void Function(double) progress,
  ) async {
    final caps = await capabilities();
    r.compatible(caps, core.length);
    require(
      job['version'] == r.version && job['hash'] == r.hash,
      '升级任务与下载版本不一致',
    );
    final state = await _state('stage', job, {
      'version': r.version,
      'baseVersion': r.info['baseVersion'],
      'targetModel': 't113-s3',
      'archiveBytes': r.size,
      'files': [
        {'path': _path, 'bytes': core.length, 'sha256': digest(core)},
      ],
    });
    if (state == 'ready') return;
    require(state == 'staging', '屏幕未接受暂存任务');
    for (int i = 0; i < core.length; i += 8192) {
      final end = min(i + 8192, core.length);
      final payload = {
        'jobId': job['id'],
        'path': _path,
        'offset': i,
        'data': _encode(Uint8List.sublistView(core, i, end)),
      };
      Json ack;
      try {
        ack = await api.command(g, 'firmware/chunk', payload);
      } on DscError catch (e) {
        if (e.status != 0) rethrow;
        await api.identify(g.screen.id);
        ack = await api.command(g, 'firmware/chunk', payload);
      }
      require(
        ack['jobId'] == job['id'] &&
            ack['path'] == _path &&
            ack['nextOffset'] == end,
        '传输位置不一致，已停止',
      );
      progress(end / core.length);
    }
    require(await _state('finish', job) == 'ready', '屏幕未通过完整性校验');
  }

  Future<void> activate(Json job) async {
    require(await query(job) == 'ready', '当前任务尚未就绪');
    // Never retry activation: the service may have restarted before the ACK.
    require(
      {'activating', 'complete'}.contains(await _state('activate', job)),
      '需要重新查询安装状态',
    );
  }
}
