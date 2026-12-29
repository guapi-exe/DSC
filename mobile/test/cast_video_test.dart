import 'package:dsc_mobile/cast_video.dart';
import 'package:flutter_test/flutter_test.dart';

void main() {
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
