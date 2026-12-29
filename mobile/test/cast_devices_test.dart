import 'dart:convert';
import 'package:dsc_mobile/device.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  const a = Screen('dsc-a', '192.168.0.10', 'Work', '0.9');
  const b = Screen('dsc-b', '192.168.0.11', 'Home', '0.9');
  final old = Grant(a, '0' * 64);
  final second = Grant(b, '1' * 64, touchKey: '2' * 64);
  test(
    'P2P and LAN grants remain isolated across restart, rename and forget',
    () {
      final one = Grant(
        const Screen('dsc-a', directAddress, 'Office', '1', direct: true),
        'a' * 64,
      );
      final two = Grant(
        const Screen('dsc-b', directAddress, 'Home', '1', direct: true),
        'b' * 64,
      );
      final all = SavedScreens.decode(
        SavedScreens().select(old).select(two).select(one.named('屏幕')).encode(),
      );
      expect(all.items.length, 3);
      expect(all.find(a.id, direct: true)?.token, one.token);
      expect(all.find(a.id, direct: false)?.token, old.token);
      expect(all.without(a.id).items.single.token, two.token);
    },
  );
  test(
    'migrate a legacy device, retain other grants when changing the active display',
    () {
      final restored = SavedScreens.decode(old.encode());
      expect(restored.items.single.touchKey, isNull);
      final saved = SavedScreens.decode(restored.select(second).encode());
      expect(saved.items.first.screen.id, b.id);
      expect(saved.find(a.id)?.token, old.token);
      final again = SavedScreens.decode(
        saved.select(old.named('Studio')).encode(),
      );
      expect(again.items.length, 2);
      expect(again.items.first.screen.name, 'Studio');
      expect(again.find(b.id)?.touchKey, second.touchKey);
      expect(again.without(a.id).items.single.screen.id, b.id);
    },
  );
  test('different IP and re-pair only replace the matching screen ID', () {
    const next = Screen('dsc-a', '192.168.0.19', 'Work', '1');
    final updated = SavedScreens()
        .select(second)
        .select(old)
        .select(Grant(next, '3' * 64, touchKey: '4' * 64));
    expect(updated.items.length, 2);
    expect(updated.find(a.id)?.screen.host, next.host);
    expect(updated.find(a.id)?.token, '3' * 64);
    expect(updated.find(b.id)?.token, '1' * 64);
    final broken = jsonDecode(second.encode()) as Json;
    broken['touchKey'] = 'invalid';
    expect(Grant.decode(jsonEncode(broken)).touchKey, isNull);
  });
}
