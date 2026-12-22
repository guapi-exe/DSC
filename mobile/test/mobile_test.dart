import 'dart:convert';
import 'dart:io';
import 'package:dsc_mobile/main.dart';
import 'package:dsc_mobile/device.dart';
import 'package:dsc_mobile/controls.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

const screen = Screen('dsc-a', '192.168.1.20', 'DSC 桌面屏', '0.9.2');
void main() {
  test('discovery only accepts the matching nonce and LAN sender address', () {
    final reply = utf8.encode(
      jsonEncode({
        'type': 'dsc.device',
        'id': screen.id,
        'name': screen.name,
        'version': 1,
        'runtimeVersion': '0.9.2',
        'nonce': 'fresh',
        'port': 17832,
        'host': '192.168.1.99',
      }),
    );
    final ip = InternetAddress(screen.host);
    expect(Screen.fromReply(reply, ip, 17833, 'fresh')?.host, screen.host);
    expect(Screen.fromReply(reply, ip, 17833, 'stale'), isNull);
    expect(
      Screen.fromReply(reply, InternetAddress('8.8.8.8'), 17833, 'fresh'),
      isNull,
    );
    for (final bad in [
      '192.168.1.20:80',
      '192.168.1.20@8.8.8.8',
      '10.2.3.4/v1',
      '127.0.0.1',
      'host.local',
      '172.32.0.1',
    ]) {
      expect(() => DscApi(bad), throwsA(isA<DscError>()));
    }
  });
  testWidgets('first run and invalid address', (t) async {
    const channel = MethodChannel('dsc/credentials');
    t.binding.defaultBinaryMessenger.setMockMethodCallHandler(
      channel,
      (_) async => null,
    );
    await t.pumpWidget(const MobileDSC());
    await t.pumpAndSettle();
    await t.enterText(find.byType(TextField), 'example.com');
    await t.tap(find.text('连接屏幕'));
    await t.pumpAndSettle();
    expect(find.textContaining('局域网 IPv4'), findsOneWidget);
    await t.pumpWidget(const SizedBox.shrink());
    t.binding.defaultBinaryMessenger.setMockMethodCallHandler(channel, null);
  });
  for (final width in [320.0, 390.0, 900.0]) {
    testWidgets('responsive controls at $width, release slider only once', (
      t,
    ) async {
      t.view.devicePixelRatio = 1;
      t.view.physicalSize = Size(width, 840);
      addTearDown(t.view.resetPhysicalSize);
      addTearDown(t.view.resetDevicePixelRatio);
      const data = Snapshot(
        {
          'mode': 'cards',
          'activeCardId': 'clock',
          'brightness': 45,
          'speakerVolume': 60,
          'theme': 'dark',
          'layout': 'grid',
          'carouselEnabled': true,
          'carouselSeconds': 15,
        },
        {'state': 'active'},
        {'automatic': true, 'landscapeOnly': true},
        {'clock': '时钟', 'weather': '天气'},
        true,
      );
      final sent = <String>[];
      await t.pumpWidget(
        MaterialApp(
          theme: width == 390 ? ThemeData.dark() : ThemeData.light(),
          home: Scaffold(
            body: MediaQuery(
              data: MediaQueryData(
                textScaler: TextScaler.linear(width == 320 ? 1.25 : 1),
              ),
              child: ListView(
                padding: const EdgeInsets.all(18),
                children: [
                  Controls(
                    screen: screen,
                    open: (key) => sent.add(key),
                    data: data,
                    change: (key, v) => sent.add(key),
                  ),
                ],
              ),
            ),
          ),
        ),
      );
      expect(t.takeException(), isNull);
      final drag = await t.startGesture(t.getCenter(find.byType(Slider).first));
      await drag.moveBy(const Offset(45, 0));
      await t.pump();
      await drag.moveBy(const Offset(-18, 0));
      await t.pump();
      expect(sent, isEmpty);
      await drag.up();
      await t.pumpAndSettle();
      expect(sent, ['brightness']);
      await t.ensureVisible(find.text('天气'));
      await t.pumpAndSettle();
      await t.tap(find.text('天气'));
      expect(sent.last, 'activeCardId');
      expect(t.takeException(), isNull);
    });
  }
}
