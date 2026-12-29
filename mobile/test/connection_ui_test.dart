import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:dsc_mobile/main.dart';

void main() {
  const vault = MethodChannel('dsc/credentials');
  testWidgets(
    'switching to direct keeps the LAN draft and isolates network actions',
    (tester) async {
      tester.view.physicalSize = const Size(340, 690);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.resetPhysicalSize);
      addTearDown(tester.view.resetDevicePixelRatio);
      final messenger = tester.binding.defaultBinaryMessenger;
      messenger.setMockMethodCallHandler(vault, (call) async => null);
      addTearDown(() => messenger.setMockMethodCallHandler(vault, null));
      await tester.pumpWidget(const MobileDSC());
      await tester.pumpAndSettle();
      await tester.enterText(find.byType(TextField), '192.168.1.36');
      await tester.tap(find.text('P2P 直连'));
      await tester.pumpAndSettle();
      expect(find.text('检测并连接'), findsOneWidget);
      expect(find.text('重新扫描'), findsNothing);
      expect(find.byType(TextField), findsNothing);
      expect(tester.takeException(), isNull);
      await tester.tap(find.text('局域网'));
      await tester.pumpAndSettle();
      expect(find.text('192.168.1.36'), findsOneWidget);
      await tester.pumpWidget(const SizedBox());
    },
  );
}
