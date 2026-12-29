import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:math';

typedef Json = Map<String, dynamic>;

class DscError implements Exception {
  final String message;
  final int status;
  final bool unreachable;
  const DscError(this.message, [this.status = 0]) : unreachable = false;
  const DscError.transport(this.message) : status = 0, unreachable = true;
  @override
  String toString() => message;
}

String lanAddress(String input) {
  final host = input
      .trim()
      .replaceFirst(RegExp(r'^http://'), '')
      .replaceFirst(RegExp(r'(:17832)?/$'), '')
      .replaceFirst(RegExp(r':17832$'), '');
  final ip = InternetAddress.tryParse(host);
  if (ip != null && ip.type == InternetAddressType.IPv4 && ip.address == host) {
    final b = ip.rawAddress;
    if (b[0] == 10 ||
        (b[0] == 172 && b[1] >= 16 && b[1] <= 31) ||
        (b[0] == 192 && b[1] == 168) ||
        (b[0] == 169 && b[1] == 254)) {
      return host;
    }
  }
  throw const DscError('输入屏幕「无线网络」中显示的局域网 IPv4 地址');
}

bool validId(Object? id) =>
    id is String && RegExp(r'^[a-zA-Z0-9._-]{1,80}$').hasMatch(id);
bool hex(Object? value, int n) =>
    value is String &&
    value.length == n &&
    RegExp(r'^[a-fA-F0-9]+$').hasMatch(value);

const directAddress = '192.168.49.1';

class Screen {
  final String id, host, name, version;
  final bool direct;
  const Screen(
    this.id,
    this.host,
    this.name,
    this.version, {
    this.direct = false,
  });
  static Screen? fromReply(
    List<int> bytes,
    InternetAddress source,
    int port,
    String nonce,
  ) {
    if (bytes.length > 2048 || port != 17833) return null;
    try {
      final v = jsonDecode(utf8.decode(bytes));
      if (v is! Json ||
          v['type'] != 'dsc.device' ||
          v['version'] != 1 ||
          v['nonce'] != nonce ||
          v['port'] != 17832 ||
          !validId(v['id'])) {
        return null;
      }
      final name = v['name'], version = v['runtimeVersion'];
      if (name is! String ||
          name.isEmpty ||
          name.length > 80 ||
          version is! String ||
          version.length > 80) {
        return null;
      }
      return Screen(v['id'], lanAddress(source.address), name, version);
    } on FormatException {
      return null;
    } on DscError {
      return null;
    }
  }
}

class Grant {
  final Screen screen;
  final String token;
  final String? touchKey;
  const Grant(this.screen, this.token, {this.touchKey});
  Grant named(String label) => Grant(
    Screen(
      screen.id,
      screen.host,
      label,
      screen.version,
      direct: screen.direct,
    ),
    token,
    touchKey: touchKey,
  );
  String encode() => jsonEncode({
    'id': screen.id,
    'host': screen.host,
    'name': screen.name,
    'version': screen.version,
    if (screen.direct) 'direct': true,
    'token': token,
    if (touchKey != null) 'touchKey': touchKey,
  });
  static Grant decode(String s) {
    final v = jsonDecode(s);
    if (v is! Json || !validId(v['id']) || !hex(v['token'], 64)) {
      throw const DscError('请重新配对屏幕');
    }
    return Grant(
      Screen(
        v['id'],
        lanAddress(v['host']),
        v['name'],
        v['version'],
        direct: v['direct'] == true && v['host'] == directAddress,
      ),
      v['token'],
      touchKey: hex(v['touchKey'], 64) ? v['touchKey'] : null,
    );
  }
}

/// One encrypted vault item on both platforms. Newest successful connection
/// first; old releases wrote a single grant at the same key.
class SavedScreens {
  final List<Grant> items;
  const SavedScreens([this.items = const []]);
  Grant? find(String id, {bool? direct}) => items
      .where(
        (g) =>
            g.screen.id == id && (direct == null || g.screen.direct == direct),
      )
      .firstOrNull;
  SavedScreens without(String id) => SavedScreens([
    for (final g in items)
      if (g.screen.id != id) g,
  ]);
  SavedScreens select(Grant grant) => SavedScreens([
    grant,
    for (final g in items)
      if (g.screen.id != grant.screen.id ||
          g.screen.direct != grant.screen.direct)
        g,
  ]);
  String encode() => jsonEncode({
    'version': 2,
    'devices': [for (final g in items) jsonDecode(g.encode())],
  });
  factory SavedScreens.decode(String raw) {
    final obj = jsonDecode(raw);
    if (obj is! Json || obj['devices'] is! List) {
      return SavedScreens([Grant.decode(raw)]);
    }
    final saved = <String, Grant>{};
    for (final item in obj['devices']) {
      final g = Grant.decode(jsonEncode(item));
      saved.putIfAbsent('${g.screen.id}:${g.screen.direct}', () => g);
    }
    return SavedScreens(saved.values.toList());
  }
}

Future<List<Screen>> discover() async {
  final random = Random.secure();
  final nonce = List.generate(
    16,
    (_) => random.nextInt(256).toRadixString(16).padLeft(2, '0'),
  ).join();
  final msg = utf8.encode(
    jsonEncode({'type': 'dsc.discover', 'version': 1, 'nonce': nonce}),
  );
  final socket = await RawDatagramSocket.bind(InternetAddress.anyIPv4, 0);
  final devices = <String, Screen>{};
  try {
    socket.broadcastEnabled = true;
    socket.writeEventsEnabled = false;
    Object? failure;
    socket.listen(
      (e) {
        if (e == RawSocketEvent.read) {
          final packet = socket.receive();
          if (packet == null) return;
          final hit = Screen.fromReply(
            packet.data,
            packet.address,
            packet.port,
            nonce,
          );
          if (hit != null) devices[hit.id] = hit;
        }
      },
      onError: (Object err) {
        failure = err;
      },
    );
    for (var i = 0; i < 2; i++) {
      socket.send(msg, InternetAddress('255.255.255.255'), 17833);
      await Future<void>.delayed(const Duration(milliseconds: 1100));
    }
    if (failure != null && devices.isEmpty) {
      throw const DscError('无法扫描，请检查本地网络权限或手动输入地址');
    }
    return devices.values.toList();
  } finally {
    socket.close();
  }
}

class Challenge {
  final Screen screen;
  final String id;
  final DateTime expiry;
  const Challenge(this.screen, this.id, this.expiry);
}

class Snapshot {
  final Json settings, display, orientation;
  final Map<String, String> cards;
  final bool grid;
  const Snapshot(
    this.settings,
    this.display,
    this.orientation,
    this.cards,
    this.grid,
  );
  factory Snapshot.parse(
    Json sync,
    Json display,
    Json orientation,
    Set<String> caps,
  ) {
    final settings = sync['settings'], cards = sync['cards'];
    if (settings is! Json || cards is! Json || settings['brightness'] is! num) {
      throw const DscError('无法读取屏幕设置，请检查固件版本');
    }
    final result = <String, String>{};
    for (final k in {...?settings['cardOrder'] as List?, ...cards.keys}) {
      final card = cards[k];
      if (k is! String || card is! Json || card['enabled'] != true) continue;
      final title = card['manifest']?['name'];
      result[k] = title is String ? title : k;
    }
    return Snapshot(
      settings,
      display,
      orientation,
      result,
      caps.contains('home.grid.v1'),
    );
  }
}

class DscApi {
  final String host;
  final int _port;
  DscApi(String address) : host = lanAddress(address), _port = 17832;
  // For integration tests only; the address is always loopback.
  DscApi.loopback(this._port) : host = '127.0.0.1';
  Set<String> _caps = {};
  Future<Json> _request(
    String path, {
    String? token,
    String? castSession,
    Json? body,
    String? method,
  }) async {
    final http = HttpClient()
      ..connectionTimeout = const Duration(seconds: 4)
      ..findProxy = (_) => 'DIRECT';
    Future<Json> perform() async {
      final req = await http.openUrl(
        method ?? (body == null ? 'GET' : 'POST'),
        Uri(scheme: 'http', host: host, port: _port, path: '/v1/$path'),
      );
      req.followRedirects = false;
      if (token != null) req.headers.set('Authorization', 'Bearer $token');
      if (castSession != null) {
        req.headers.set('Authorization', 'DSC-Cast $castSession');
      }
      if (body != null) {
        final bytes = utf8.encode(jsonEncode(body));
        req.headers.contentType = ContentType.json;
        req.contentLength = bytes.length;
        req.add(bytes);
      }
      final response = await req.close();
      final status = response.statusCode;
      if (status != 200 && !(path == 'firmware/activate' && status == 202)) {
        throw DscError(switch (status) {
          401 => '配对已失效，请重新配对',
          403 => path.startsWith('cast') ? '没有本次反控权限，请检查配对设备' : '配对码不正确',
          404 => '此版本固件不支持这项操作',
          409 =>
            path.startsWith('firmware/')
                ? '当前固件版本、空间或升级任务已变化，请重新检查'
                : path.startsWith('cast')
                ? '投屏已结束或屏幕正忙，请返回卡片主页后重试'
                : path == 'pair/start'
                ? '先让屏幕回到卡片模式'
                : path == 'pair/complete'
                ? '已达到屏幕配对数量上限'
                : '屏幕设置刚刚改变，已刷新，请重试',
          410 => '配对码已过期，请重新获取',
          429 => '请求过于频繁，请稍后重试',
          _ => '屏幕未接受操作（$status）',
        }, status);
      }
      final bytes = <int>[];
      await for (final chunk in response) {
        if (bytes.length + chunk.length > 1048576) {
          throw const DscError('屏幕响应过大');
        }
        bytes.addAll(chunk);
      }
      final data = jsonDecode(utf8.decode(bytes));
      if (data is! Json) throw const DscError('设备响应格式不正确');
      return data;
    }

    try {
      return await perform().timeout(const Duration(seconds: 7));
    } on TimeoutException {
      throw const DscError.transport('连接超时，请确认屏幕和手机在同一网络');
    } on IOException {
      throw const DscError.transport('无法连接屏幕，请检查地址、Wi-Fi 和本地网络权限');
    } on FormatException {
      throw const DscError('该地址没有返回 DSC 数据');
    } finally {
      http.close(force: true);
    }
  }

  Future<Screen> identify([String? expected]) async {
    final v = await _request('health');
    final id = v['deviceId'];
    if (v['ok'] != true || !validId(id) || v['capabilities'] is! List) {
      throw const DscError('此地址不是 DSC 桌面屏');
    }
    if (expected != null && id != expected) {
      throw const DscError('该地址的屏幕已更换，请重新选择设备');
    }
    _caps = (v['capabilities'] as List).whereType<String>().toSet();
    return Screen(
      id,
      host,
      'DSC 桌面屏',
      v['runtimeVersion']?.toString() ?? '',
      direct: host == directAddress && _caps.contains('network.p2p.v1'),
    );
  }

  Future<Screen> verifyRoute(Screen saved) async {
    if (saved.host != host) throw const DscError('需要重新选择连接地址');
    final screen = await identify(saved.id);
    if (screen.direct != saved.direct) {
      throw const DscError('屏幕连接方式已改变，请重新选择网络');
    }
    return screen;
  }

  Future<Challenge> start([String? expected, bool? direct]) async {
    final screen = await identify(expected);
    if (direct != null && screen.direct != direct) {
      throw const DscError('请检查屏幕的直连网络');
    }
    if (!_caps.contains('pairing.code6')) throw const DscError('屏幕固件不支持六位码配对');
    final data = await _request('pair/start', body: {});
    if (data['deviceId'] != screen.id ||
        !hex(data['challengeId'], 32) ||
        data['codeLength'] != 6) {
      throw const DscError('屏幕身份或配对信息不匹配');
    }
    final now = DateTime.now(),
        expiry = DateTime.tryParse(data['expiresAt']?.toString() ?? '');
    // A board without network time may have a different wall clock.
    final limit = now.add(const Duration(minutes: 2));
    return Challenge(
      screen,
      data['challengeId'],
      expiry != null && expiry.isAfter(now) && expiry.isBefore(limit)
          ? expiry
          : limit,
    );
  }

  Future<Grant> complete(Challenge ch, String code, {Grant? previous}) async {
    if (ch.screen.host != host || DateTime.now().isAfter(ch.expiry)) {
      throw const DscError('配对码已过期，请重新获取', 410);
    }
    if (!RegExp(r'^[0-9]{6}$').hasMatch(code)) throw const DscError('请输入六位数字');
    final screen = await verifyRoute(ch.screen);
    final data = await _request(
      'pair/complete',
      body: {
        'challengeId': ch.id,
        'code': code,
        'name': Platform.isIOS ? 'DSC iOS' : 'DSC Android',
        if (Platform.isAndroid && _caps.contains('cast.touch.v1'))
          'touch': true,
        if (_caps.contains('cast.touch.v1') &&
            previous != null &&
            previous.screen.id == screen.id &&
            previous.screen.direct == screen.direct &&
            previous.screen.host == host)
          'replaceToken': previous.token,
      },
    );
    if (data['deviceId'] != screen.id ||
        !hex(data['clientId'], 32) ||
        !hex(data['token'], 64)) {
      throw const DscError('配对结果无效');
    }
    final linked = Grant(
      screen,
      data['token'],
      touchKey: hex(data['touchKey'], 64) ? data['touchKey'] : null,
    );
    return previous?.screen.id == screen.id
        ? linked.named(previous!.screen.name)
        : linked;
  }

  Future<Json> _sync(Grant grant) async {
    if (grant.screen.host != host) throw const DscError('需要重新选择连接地址');
    await verifyRoute(grant.screen);
    final data = await _request('sync', token: grant.token);
    if (data['deviceId'] != grant.screen.id) throw const DscError('当前设备已改变');
    return data;
  }

  Future<Snapshot> read(Grant g) async {
    final data = await _sync(g);
    final display = await _request('display', token: g.token);
    final orientation = _caps.contains('display.orientation')
        ? await _request('orientation', token: g.token)
        : <String, dynamic>{};
    return Snapshot.parse(data, display, orientation, _caps);
  }

  Future<void> cancelCast(String session) async {
    if (!hex(session, 64)) throw const DscError('投屏会话无效');
    await _request('cast/stop', castSession: session, body: {});
  }

  Future<Json> command(Grant g, String path, [Json? body]) {
    if (g.screen.host != host ||
        !{
          'firmware',
          'firmware/stage',
          'firmware/chunk',
          'firmware/finish',
          'firmware/activate',
          'firmware/job',
          'cast',
          'tv',
          'cast/start',
          'cast/stop',
        }.contains(path)) {
      throw const DscError('无效的设备操作');
    }
    return _request(path, token: g.token, body: body);
  }

  Future<void> applyLayout(
    Grant g,
    Snapshot before,
    List<String> order,
    Map<String, int> spans,
    String mode,
    String selected,
  ) async {
    final sync = await _sync(g), current = sync['settings'] as Json;
    final enabled = Snapshot.parse(sync, {}, {}, _caps).cards;
    if (current['mode'] != 'cards') throw const DscError('请先在屏幕退出副屏模式');
    if (!{'grid', 'single'}.contains(mode) ||
        !_caps.contains('home.grid.v1') ||
        order.length != order.toSet().length ||
        !order.contains(selected) ||
        spans.entries.any(
          (e) => !order.contains(e.key) || !{1, 2, 4}.contains(e.value),
        )) {
      throw const DscError('请检查卡片尺寸或固件版本');
    }
    if (order.length != enabled.length ||
        !enabled.keys.every(order.contains) ||
        ['layout', 'cardOrder', 'cardSpans'].any(
          (k) => jsonEncode(current[k]) != jsonEncode(before.settings[k]),
        )) {
      throw const DscError('桌面已被其他设备修改，请返回后重新编排', 409);
    }
    final all = (sync['cards'] as Json).keys;
    final merged = <String, dynamic>{
      ...?current['cardSpans'] as Json?,
      ...spans,
    }..removeWhere((k, v) => !all.contains(k));
    final value = {
      ...current,
      'layout': mode,
      'activeCardId': selected,
      'cardOrder': [...order, ...all.where((k) => !order.contains(k))],
      'cardSpans': merged,
    };
    final result = await _request(
      'sync/settings',
      token: g.token,
      body: {'expected': current, 'value': value},
    );
    if (result['layout'] != mode ||
        result['activeCardId'] != selected ||
        jsonEncode(result['cardOrder']) != jsonEncode(value['cardOrder']) ||
        merged.entries.any((e) => result['cardSpans']?[e.key] != e.value)) {
      throw const DscError('未能确认屏幕布局，请返回刷新');
    }
  }

  Future<void> update(
    Grant g,
    Snapshot before,
    String key,
    dynamic value,
  ) async {
    const keys = {
      'brightness',
      'speakerVolume',
      'theme',
      'activeCardId',
      'layout',
      'carouselEnabled',
      'carouselSeconds',
    };
    if (!keys.contains(key)) throw const DscError('设置项不可用');
    final v = await _sync(g);
    final current = v['settings'] as Json;
    if (current['mode'] != 'cards') throw const DscError('请先在屏幕退出副屏模式');
    if (key == 'activeCardId' && v['cards']?[value]?['enabled'] != true) {
      throw const DscError('卡片已被停用', 409);
    }
    if (current[key] == value) return;
    if (current[key] != before.settings[key] && key != 'activeCardId') {
      throw const DscError('这项设置已在其他设备修改，已刷新，请重试', 409);
    }
    final result = await _request(
      'sync/settings',
      body: {
        'expected': current,
        'value': {...current, key: value},
      },
      token: g.token,
    );
    if (result[key] != value) throw const DscError('屏幕没有确认这次更改');
  }

  Future<void> display(Grant g, String action) async {
    if (!{'wake', 'sleep', 'off'}.contains(action)) {
      throw const DscError('不支持此操作');
    }
    if (g.screen.host != host) throw const DscError('需要重新选择连接地址');
    await verifyRoute(g.screen);
    await _request('display', token: g.token, body: {'action': action});
  }

  Future<void> rotate(Grant g, String value) async {
    if (g.screen.host != host) throw const DscError('需要重新选择连接地址');
    await verifyRoute(g.screen);
    await _request(
      'orientation',
      token: g.token,
      method: 'PUT',
      body: switch (value) {
        'auto' || 'horizontal' => {
          'automatic': true,
          'landscapeOnly': value == 'horizontal',
        },
        _ => {'automatic': false, 'locked': int.parse(value)},
      },
    );
  }
}
