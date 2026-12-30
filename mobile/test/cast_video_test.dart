import 'package:dsc_mobile/cast_video.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
  test(
    'effective portrait excludes local alignment, not another sender or a previous rotation',
    () {
      final stats = {
        'videoWidth': 1024,
        'videoHeight': 2048,
        'activeWidth': 1024,
        'activeHeight': 2048,
      };
      final shape = {
        'captureWidth': 1080,
        'captureHeight': 2296,
        'encodedWidth': 1024,
        'encodedHeight': 2048,
      };
      final pic = CastPicture.read(stats, system: false, geometry: shape)!;
      expect((pic.contentWidth, pic.contentHeight), (963, 2048));
      expect(pic.pillarboxedPhone, isFalse);
      expect(CastPicture.read(stats, system: false)!.padded, isFalse);
      expect(
        CastPicture.read(
          stats,
          system: false,
          geometry: {...shape, 'encodedWidth': 976},
        )!.padded,
        isFalse,
      );
      expect(
        CastPicture.read(
          {...stats, 'activeWidth': 950},
          system: false,
          geometry: shape,
        )!.contentWidth,
        950,
      );
      expect(
        CastPicture.read({
          'videoWidth': 9999,
          'videoHeight': 800,
        }, system: false),
        isNull,
      );
      final tv = {
        'videoWidth': 1920,
        'videoHeight': 1080,
        'miracastActiveWidth': 508,
        'miracastActiveHeight': 1080,
      };
      expect(CastPicture.read(tv, system: true)!.pillarboxedPhone, isTrue);
      expect(
        CastPicture.read({
          ...tv,
          'miracastActiveHeight': 520,
        }, system: true)!.pillarboxedPhone,
        isFalse,
      );
      expect(
        CastPicture.read({
          ...tv,
          'miracastActiveWidth': 1921,
        }, system: true)!.pillarboxedPhone,
        isFalse,
      );
    },
  );
  test('only an advertised receiver enables variable video sizes', () {
    expect(castVideoLimits({'h264': true}), isEmpty);
    expect(castVideoLimits({'videoMaxLongEdge': '2048'}), isEmpty);
    expect(castVideoLimits({'videoMaxLongEdge': 2048}), {
      'videoMaxLongEdge': 2048,
    });
    expect(
      castVideoLimits({'videoMaxLongEdge': 4096, 'videoMaxPixels': 10000000}),
      {'videoMaxLongEdge': 2048, 'videoMaxPixels': 3145728},
    );
    expect(
      castVideoLimits({'videoMaxLongEdge': 1920, 'videoMaxPixels': 2000000}),
      {'videoMaxLongEdge': 1920, 'videoMaxPixels': 2000000},
    );
  });
  test(
    'status uses the actual encoded dimensions, never the advertised limit',
    () {
      expect(castVideoSummary({'codec': 'h264'}), 'H.264 · 1280 × 960');
      expect(castVideoSummary({'codec': 'jpeg'}), '兼容模式投屏');
      final state = <String, dynamic>{
        'codec': 'h265',
        'videoMaxLongEdge': 2048,
      };
      expect(castVideoSummary(state), 'H.265');
      expect(
        castVideoSummary({...state, 'videoWidth': 928, 'videoHeight': 2048}),
        'H.265 · 928 × 2048',
      );
      expect(
        castVideoSummary({...state, 'videoWidth': 1280, 'videoHeight': 576}),
        'H.265 · 1280 × 576',
      );
      expect(
        castVideoSummary({...state, 'videoWidth': -1, 'videoHeight': 0}),
        'H.265',
      );
    },
  );
}
