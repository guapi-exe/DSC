import 'dart:async';
import 'package:dsc_mobile/cast.dart';
import 'package:dsc_mobile/cast_video.dart';
import 'package:dsc_mobile/device.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

const target = Screen('test', '192.168.1.9', '书房的桌面屏', '0.9');

class Endpoint extends DscApi {
  Endpoint() : super(target.host);
  Json state = {
    'available': true,
    'touchVersion': 1,
    'touchAvailable': true,
    'touchPaired': true,
    'h264': true,
    'h265': true,
    'videoMaxLongEdge': 2048,
    'videoMaxPixels': 3145728,
    'videoFastPixels': 2097152,
  };
  Json tv = {'supported': true, 'enabled': false};
  String? activeHost;
  bool offline = false;
  Completer<Json>? pending;
  final calls = <String>[];
  Json? nativeStart;
  @override
  Future<void> cancelCast(String session) async {
    calls.add('cancelCast');
  }

  @override
  Future<Screen> verifyRoute(Screen saved) async {
    if (offline) throw const DscError.transport('网络连接已断开');
    return saved;
  }

  @override
  Future<Json> command(Grant g, String path, [Json? body]) async {
    calls.add(body == null ? path : '$path/${body['action']}');
    if (path == 'tv') {
      if (body?['action'] == 'open') {
        tv = {
          'enabled': true,
          'supported': true,
          'miracast': true,
          'miracastState': 'listening',
          'name': 'DSC-AB12',
        };
      }
      return tv;
    }
    if (path == 'cast/start') {
      return {
        ...state,
        'videoMaxLongEdge': 1920,
        'deviceId': target.id,
        'session': '0' * 64,
      };
    }
    if (path == 'cast') return pending?.future ?? Future.value(state);
    throw StateError('unexpected $path');
  }
}

void main() {
  const cast = MethodChannel('dsc/cast');
  Future<Endpoint> page(
    WidgetTester t,
    double width,
    double scale, {
    bool dark = false,
  }) async {
    final d = Endpoint();
    t.view.physicalSize = Size(width, 750);
    t.view.devicePixelRatio = 1;
    addTearDown(t.view.resetPhysicalSize);
    addTearDown(t.view.resetDevicePixelRatio);
    final messenger = t.binding.defaultBinaryMessenger;
    messenger.setMockMethodCallHandler(cast, (c) async {
      if (c.method == 'status') {
        return {
          'adaptiveVideo': true,
          'supported': true,
          'enabled': true,
          'activeHost': d.activeHost,
        };
      }
      if (c.method == 'start') {
        d.nativeStart = Map<String, dynamic>.from(c.arguments as Map);
        return false;
      }
      d.calls.add(c.method);
      return null;
    });
    addTearDown(() => messenger.setMockMethodCallHandler(cast, null));
    await t.pumpWidget(
      MaterialApp(
        theme: dark ? ThemeData.dark() : ThemeData.light(),
        home: MediaQuery(
          data: MediaQueryData(
            size: Size(width, 750),
            textScaler: TextScaler.linear(scale),
          ),
          child: CastPage(
            const Grant(target, 'fixture', touchKey: 'paired'),
            client: d,
          ),
        ),
      ),
    );
    await t.pumpAndSettle();
    return d;
  }

  test('presentation meter discards pauses, rollbacks and codec changes', () {
    final meter = CastMeter();
    Json state(int n) => {
      'active': true,
      'codec': 'h265',
      'presented': n,
      'videoWidth': 928,
      'videoHeight': 2048,
    };
    expect(meter.sample(state(7), 1000), isNull);
    expect(meter.sample(state(127), 3000), 60);
    expect(meter.sample(state(127), 5000), 0);
    expect(meter.sample(state(3), 7000), isNull);
    expect(meter.sample({...state(63), 'codec': 'h264'}, 9000), isNull);
    expect(meter.sample({}, 9500), isNull);
    expect(meter.sample(state(3333), 11500), isNull);
    expect(meter.sample(state(5555), 19500), isNull);
    expect(
      castVideoLimits({
        'videoMaxLongEdge': 2048,
        'videoFastPixels': 99999999,
      })['videoFastPixels'],
      2097152,
    );
  });
  for (final dim in [(320.0, 1.55), (390.0, 1.0), (860.0, 1.2)]) {
    testWidgets(
      'cast controls, size changes and reconnect at width ${dim.$1}',
      (t) async {
        final d = await page(t, dim.$1, dim.$2, dark: dim.$1 == 390);
        expect(find.text('可以投屏'), findsOneWidget);
        expect(t.getBottomLeft(find.text('开始投屏')).dy, lessThan(751));
        await t.ensureVisible(find.text('清晰'));
        await t.tap(find.text('清晰'));
        await t.pumpAndSettle();
        expect(find.text(CastQuality.detail.note), findsOneWidget);
        d.state = {
          'active': true,
          'videoWidth': 928,
          'videoHeight': 2048,
          'codec': 'h265',
          'presented': 11,
          'activeWidth': 912,
          'activeHeight': 2048,
          'viewMode': 0,
        };
        await t.pump(const Duration(seconds: 2));
        await t.pumpAndSettle();
        expect(find.text('928 × 2048'), findsOneWidget);
        expect(find.text('912 × 2048'), findsOneWidget);
        expect(find.text('自动去黑边'), findsOneWidget);
        d.offline = true;
        await t.pump(const Duration(seconds: 2));
        await t.pumpAndSettle();
        expect(find.text('928 × 2048'), findsNothing);
        expect(find.text('912 × 2048'), findsNothing);
        expect(find.text('自动去黑边'), findsNothing);
        expect(find.text('连接中断'), findsOneWidget);
        d.offline = false;
        d.state = {'available': true, 'h264': true};
        await t.pump(const Duration(seconds: 2));
        await t.pumpAndSettle();
        expect(find.text('高性能'), findsOneWidget);
        expect(find.text('清晰'), findsNothing);
        expect(t.takeException(), isNull);
        await t.pumpWidget(const SizedBox());
      },
    );
  }
  testWidgets('reopening controls cannot stop a different sender', (t) async {
    final d = await page(t, 390, 1);
    d.state = {'active': true, 'codec': 'h264'};
    await t.pump(const Duration(seconds: 2));
    await t.pumpAndSettle();
    expect(find.text('结束投屏'), findsNothing);
    await t.tap(find.text('屏幕正在使用中'));
    await t.pump();
    expect(d.calls, isNot(contains('stop')));
    d.activeHost = target.host;
    await t.pump(const Duration(seconds: 2));
    await t.pumpAndSettle();
    await t.tap(find.text('结束投屏'));
    await t.pumpAndSettle();
    expect(d.calls.where((s) => s == 'stop').length, 1);
    expect(d.calls.where((s) => s.startsWith('cast/stop')), isEmpty);
    expect(t.takeException(), isNull);
    await t.pumpWidget(const SizedBox());
  });
  testWidgets(
    'a phone inside a landscape cast can select detail without taking over playback',
    (t) async {
      final d = await page(t, 320, 1.55);
      d.tv = {
        'enabled': true,
        'supported': true,
        'miracast': true,
        'miracastState': 'stream',
        'playing': true,
        'visible': true,
        'videoWidth': 1920,
        'videoHeight': 1080,
        'miracastActiveWidth': 508,
        'miracastActiveHeight': 1080,
      };
      await t.tap(find.text('系统投屏'));
      await t.pumpAndSettle();
      expect(find.text('508 × 1080'), findsOneWidget);
      expect(find.text('1920 × 1080'), findsOneWidget);
      final choose = find.text('切到 DSC 清晰模式');
      await t.ensureVisible(choose);
      await t.pumpAndSettle();
      await t.tap(choose);
      await t.pumpAndSettle();
      expect(find.text(CastQuality.detail.note), findsOneWidget);
      expect(d.calls.where((c) => c != 'tv' && c != 'cast'), isEmpty);
      expect(t.takeException(), isNull);
      await t.pumpWidget(const SizedBox());
    },
  );
  testWidgets(
    'share uses authenticated limits for both Android and ReplayKit',
    (t) async {
      final d = await page(t, 390, 1);
      await t.ensureVisible(find.text('清晰'));
      await t.tap(find.text('清晰'));
      await t.pumpAndSettle();
      await t.tap(find.text('开始投屏'));
      await t.pumpAndSettle();
      expect(d.nativeStart?['videoMode'], 'detail');
      expect(d.nativeStart?['videoMaxLongEdge'], 1920);
      expect(d.nativeStart?['videoMaxPixels'], 3145728);
      expect(d.nativeStart?['videoFastPixels'], 2097152);
      expect(d.calls.where((c) => c == 'cancelCast').length, 1);
      await t.pumpWidget(const SizedBox());
    },
    variant: TargetPlatformVariant(const {
      TargetPlatform.android,
      TargetPlatform.iOS,
    }),
  );
  testWidgets('wait for P2P LISTEN before opening Android discovery', (
    t,
  ) async {
    final d = await page(t, 390, 1);
    d.tv = {
      'enabled': true,
      'supported': true,
      'miracastState': 'retry',
      'miracast': false,
    };
    await t.tap(find.text('系统投屏'));
    await t.pumpAndSettle();
    await t.tap(find.text('打开系统投屏'));
    await t.pump();
    for (var i = 0; i < 9; i++) {
      await t.pump(const Duration(milliseconds: 500));
    }
    expect(d.calls, isNot(contains('castSettings')));
    d.tv = {...d.tv, 'miracastState': 'listening', 'miracast': true};
    await t.pump(const Duration(milliseconds: 500));
    await t.pumpAndSettle();
    expect(d.calls.where((s) => s == 'castSettings').length, 1);
    expect(d.calls, isNot(contains('tv/open')));
    await t.pumpWidget(const SizedBox());
  });
  testWidgets('unavailable radio times out without invoking the picker', (
    t,
  ) async {
    final d = await page(t, 390, 1);
    d.tv = {
      'enabled': true,
      'supported': true,
      'miracastState': 'retry',
      'miracast': false,
    };
    await t.tap(find.text('系统投屏'));
    await t.pumpAndSettle();
    await t.tap(find.text('打开系统投屏'));
    await t.pump();
    for (var i = 0; i < 22; i++) {
      await t.pump(const Duration(milliseconds: 500));
    }
    await t.pumpAndSettle();
    expect(find.textContaining('还未就绪'), findsOneWidget);
    expect(d.calls, isNot(contains('castSettings')));
    expect(t.takeException(), isNull);
    await t.pumpWidget(const SizedBox());
  });
  testWidgets(
    'late app response cannot replace native status or initiate approval',
    (t) async {
      final d = await page(t, 390, 1);
      d.pending = Completer<Json>();
      await t.tap(find.byTooltip('刷新'));
      await t.pump();
      await t.tap(find.text('系统投屏'));
      await t.pump();
      d.pending!.complete({
        'active': true,
        'videoWidth': 1920,
        'videoHeight': 1080,
      });
      await t.pumpAndSettle();
      expect(find.text('1920 × 1080'), findsNothing);
      await t.tap(find.text('准备并打开系统投屏'));
      await t.pumpAndSettle();
      expect(d.calls, containsAllInOrder(['tv/open', 'castSettings']));
      expect(find.text('在系统列表中选择 DSC-AB12'), findsOneWidget);
      d.tv = {'supported': true, 'enabled': true, 'miracastState': 'confirm'};
      await t.pump(const Duration(seconds: 2));
      await t.pumpAndSettle();
      expect(find.text('请在桌面屏点「允许」'), findsOneWidget);
      expect(d.calls.where((x) => x.contains('allow')), isEmpty);
      d.tv = {
        'enabled': true,
        'playing': true,
        'visible': true,
        'miracastState': 'stream',
        'miracastSelectedFps': 60,
        'miracastDisplayFps': 55,
        'videoWidth': 1920,
        'videoHeight': 1080,
        'miracastActiveWidth': 480,
        'miracastActiveHeight': 1080,
      };
      await t.pump(const Duration(seconds: 2));
      await t.pumpAndSettle();
      expect(find.text('480 × 1080'), findsOneWidget);
      expect(find.text('55 FPS'), findsOneWidget);
      expect(find.text('60 FPS'), findsOneWidget);
      await t.pumpWidget(const SizedBox());
    },
  );
}
