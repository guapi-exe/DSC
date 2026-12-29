import 'dart:async';
import 'package:dsc_mobile/controls.dart';
import 'package:dsc_mobile/device.dart';
import 'package:dsc_mobile/main.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  final grant = Grant(
    const Screen('screen-a', '192.168.1.25', '书房', '1'),
    'a' * 64,
  );
  const data = Snapshot({'brightness': 80, 'mode': 'cards'}, {}, {}, {}, false);
  const vault = MethodChannel('dsc/credentials');
  Future<void> open(
    WidgetTester t,
    Future<Snapshot> Function(Grant) read,
  ) async {
    final messenger = t.binding.defaultBinaryMessenger;
    messenger.setMockMethodCallHandler(vault, (call) async => grant.encode());
    addTearDown(() => messenger.setMockMethodCallHandler(vault, null));
    await t.pumpWidget(MaterialApp(home: Remote(readSnapshot: read)));
    await t.pumpAndSettle();
  }

  testWidgets(
    'offline startup retries the same screen even without an initial snapshot',
    (t) async {
      final ids = <String>[];
      await open(t, (g) async {
        ids.add(g.screen.id);
        if (ids.length == 1) throw const DscError.transport('offline');
        return data;
      });
      expect(find.text('书房 暂时离线'), findsOneWidget);
      await t.pump(const Duration(seconds: 3));
      await t.pumpAndSettle();
      expect(ids, ['screen-a', 'screen-a']);
      expect(find.byType(Controls), findsOneWidget);
      expect(find.text('重试'), findsNothing);
      await t.pumpWidget(const SizedBox());
    },
  );
  testWidgets('switching to DIRECT invalidates an in-flight LAN retry', (
    t,
  ) async {
    final response = Completer<Snapshot>();
    var attempts = 0;
    await open(t, (_) async {
      if (++attempts == 1) throw const DscError.transport('offline');
      return response.future;
    });
    await t.pump(const Duration(seconds: 3));
    expect(attempts, 2);
    await t.tap(find.text('P2P 直连'));
    response.complete(data);
    await t.pumpAndSettle();
    await t.pump(const Duration(minutes: 1));
    expect(find.byType(Controls), findsNothing);
    expect(find.text('检测并连接'), findsOneWidget);
    expect(attempts, 2);
    await t.pumpWidget(const SizedBox());
  });
  testWidgets('invalid credentials do not create a reconnect loop', (t) async {
    var attempts = 0;
    await open(t, (_) async {
      attempts++;
      throw const DscError('重新配对', 401);
    });
    await t.pump(const Duration(minutes: 1));
    expect(attempts, 1);
    expect(find.text('重新配对'), findsOneWidget);
    await t.pumpWidget(const SizedBox());
  });
}
