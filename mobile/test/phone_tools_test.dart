import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:dsc_mobile/device.dart';
import 'package:dsc_mobile/firmware.dart';
import 'package:dsc_mobile/layout.dart';

const g = Grant(Screen('dsc-demo', '192.168.1.5', 'DSC', 'a'), 'test');
const sample = Snapshot(
  {
    'mode': 'cards',
    'layout': 'grid',
    'activeCardId': 'clock',
    'brightness': 70,
  },
  {},
  {'degrees': 0},
  {
    'clock': '时钟',
    'notes': '便签',
    'system': '设备状态',
    'weather': '天气',
    'pc-monitor': '电脑性能',
  },
  true,
);
// Stable catalogue signed by the production publisher. No device data.
const fixture =
    r'''{"algorithm":"ed25519","payload":"{\"schemaVersion\":1,\"targetModel\":\"t113-s3\",\"channel\":\"stable\",\"issuedAt\":\"2026-12-16T08:18:58.708Z\",\"expiresAt\":\"2026-12-23T08:18:58.708Z\",\"releases\":[]}","signatureHex":"80e6a92f8bd0fcb0a245a462273c9055ba640e7f8dab430b26444dc7f174209fbc8964d961dcb67f25455e68b713f6486cbb3f2332141b2f5b52fc8aae1f6d02"}''';

void main() {
  test('official Ed25519 catalogue, tampering and expiry', () async {
    final now = DateTime.utc(2026, 12, 17);
    final good = await signedCatalog(utf8.encode(fixture), sources.first, now);
    expect(good['releases'], isEmpty);
    await expectLater(
      signedCatalog(
        utf8.encode(fixture.replaceFirst('stable', 'beta')),
        sources.first,
        now,
      ),
      throwsA(isA<DscError>()),
    );
    await expectLater(
      signedCatalog(
        utf8.encode(fixture),
        sources.first,
        DateTime.utc(2026, 12, 24),
      ),
      throwsA(isA<DscError>()),
    );
  });
  test('compact upgrade is opt-in and still reserves recovery headroom', () {
    final r = release({'archiveBytes': 2301000});
    final board = {
      ...caps,
      'coreStorage': 'sealed-replace-v1',
      'provisioned': true,
      'persistent': true,
      'availableBytes': 5300000,
      'rollbackBytes': 2280000,
    };
    r.compatible(board, 2300000);
    for (final changes in <Json>[
      {'provisioned': false},
      {'persistent': false},
      {'coreStorage': null},
      {'availableBytes': 3348575},
      {'installedVersion': 'changed'},
    ]) {
      expect(
        () => r.compatible({...board, ...changes}, 2300000),
        throwsA(isA<DscError>()),
      );
    }
  });
  test('safe encrypted core path and archive integrity', () {
    final core = Uint8List(9001)..setAll(0, ascii.encode('DSCENC01'));
    final tar = Uint8List(1536 + ((core.length + 511) ~/ 512) * 512);
    void put(int i, String s) => tar.setAll(i, ascii.encode(s));
    put(0, 't113-desk/bin/t113-desk');
    put(124, core.length.toRadixString(8).padLeft(11, '0'));
    put(148, '        ');
    put(156, '0');
    put(257, 'ustar');
    put(
      148,
      tar.take(512).reduce((a, b) => a + b).toRadixString(8).padLeft(6, '0'),
    );
    tar[154] = 0;
    tar.setAll(512, core);
    final bytes = Uint8List.fromList(gzip.encode(tar));
    final meta = {
      'schemaVersion': 1,
      'baseVersion': 'a',
      'version': 'b',
      'payloadMode': 'delta',
      'targetModel': 't113-s3',
      'kind': 'device-runtime',
      'archiveSha256': digest(bytes),
      'files': [
        {'path': 'bin/t113-desk', 'bytes': core.length, 'sha256': digest(core)},
      ],
    };
    final manifest = utf8.encode(jsonEncode(meta));
    final r = release({
      ...meta,
      'manifestSha256': digest(manifest),
      'archiveBytes': bytes.length,
    });
    expect(verifyCore(r, manifest, bytes), core);
    bytes.last ^= 1;
    expect(() => verifyCore(r, manifest, bytes), throwsA(isA<DscError>()));
    expect(
      () => release({'archiveUrl': 'https://other.invalid/x'}),
      throwsA(isA<DscError>()),
    );
    expect(
      () => r.compatible({...caps, 'availableBytes': 15}),
      throwsA(isA<DscError>()),
    );
    expect(
      () => r.compatible({...caps, 'protectedCore': false}),
      throwsA(isA<DscError>()),
    );
  });
  test(
    'lost chunk ACK retries identical bytes; activation is never retried',
    () async {
      final endpoint = Receiver();
      final client = FirmwareClient(endpoint, g);
      final r = release({});
      final job = {
        'id': FirmwareClient.jobId(),
        'version': r.version,
        'hash': r.hash,
      };
      final core = Uint8List(8201);
      await client.upload(r, core, job, (_) {});
      expect(endpoint.blocks, [0, 0, 8192]);
      expect(endpoint.activated, 0);
      await expectLater(client.activate(job), throwsA(isA<DscError>()));
      expect(endpoint.activated, 1);
      endpoint.badAck = true;
      await expectLater(
        client.upload(r, core, job, (_) {}),
        throwsA(isA<DscError>()),
      );
      expect(endpoint.finishes, 1);
    },
  );
  test('landscape and portrait keep whole cards together', () {
    final order = sample.cards.keys.toList();
    for (final portrait in [false, true]) {
      final tiles = planTiles(
        order,
        {'notes': 2, 'weather': 4},
        portrait: portrait,
        grid: true,
      );
      expect(tiles.map((t) => t.slot), [0, 2, 0, 0, 0]);
      expect(tiles.map((t) => t.page), [0, 0, 1, 2, 3]);
      expect(tiles.first.size, portrait ? 2 : 1);
    }
    expect(planTiles(order, {}, portrait: false, grid: false).last.page, 4);
  });
  for (final w in [320.0, 390.0, 850.0]) {
    testWidgets('layout editor at $w', (t) async {
      t.view.devicePixelRatio = 1;
      t.view.physicalSize = Size(w, 840);
      addTearDown(t.view.resetPhysicalSize);
      addTearDown(t.view.resetDevicePixelRatio);
      await t.pumpWidget(const MaterialApp(home: LayoutPage(g, sample)));
      await t.tap(find.text('整页'));
      await t.pumpAndSettle();
      expect(find.text('第 1 / 2 页'), findsOneWidget);
      await t.tap(find.byTooltip('下一页'));
      await t.pumpAndSettle();
      expect(find.text('第 2 / 2 页'), findsOneWidget);
      await t.tap(find.text('单卡'));
      await t.pumpAndSettle();
      expect(find.text('第 2 / 5 页'), findsOneWidget);
      expect(t.takeException(), isNull);
    });
  }
}

const caps = {
  'available': true,
  'protectedCore': true,
  'rollbackSupported': true,
  'model': 't113-s3',
  'installedVersion': 'a',
  'availableBytes': 4000000,
  'rollbackBytes': 100,
};
Release release(Json fields) {
  const url = 'https://dsc.mcschematic.top/v1/firmware/stable/core-test/core';
  return Release(
    {
      'baseVersion': 'a',
      'version': 'b',
      'payloadMode': 'delta',
      'targetModel': 't113-s3',
      'kind': 'device-runtime',
      'id': 'core-test',
      'archiveBytes': 400,
      'archiveSha256': 'f' * 64,
      'manifestSha256': 'b' * 64,
      'manifestUrl': '$url.manifest.json',
      'archiveUrl': '$url.tar.gz',
      ...fields,
    },
    sources.first,
    DateTime.utc(2100),
  );
}

class Receiver extends DscApi {
  Receiver() : super(g.screen.host);
  bool badAck = false;
  int activated = 0, finishes = 0;
  final blocks = <int>[];
  @override
  Future<Screen> identify([String? expected]) async => g.screen;
  @override
  Future<Json> command(Grant g, String path, [Json? body]) async {
    if (path == 'firmware') return caps;
    final id = body!['jobId'];
    if (path == 'firmware/chunk') {
      final start = body['offset'] as int;
      blocks.add(start);
      if (blocks.length == 1) throw const DscError('interrupted');
      return {
        'jobId': id,
        'path': body['path'],
        'nextOffset': badAck ? 0 : start + (body['data'] as String).length ~/ 2,
      };
    }
    if (path == 'firmware/finish') finishes++;
    if (path == 'firmware/activate') {
      activated++;
      throw const DscError('lost');
    }
    return {
      'jobId': id,
      'version': 'b',
      'state': path == 'firmware/stage' ? 'staging' : 'ready',
    };
  }
}
