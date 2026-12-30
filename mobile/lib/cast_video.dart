// Only the authenticated start response authorizes a variable-size stream.
Map<String, int> castVideoLimits(Map<String, dynamic> receiver) {
  final edge = receiver['videoMaxLongEdge'];
  if (edge is! int || edge < 640) return const {};
  final fast = receiver['videoFastPixels'];
  final pixels = receiver['videoMaxPixels'];
  return {
    'videoMaxLongEdge': edge.clamp(640, 2048).toInt(),
    if (fast is int && fast > 0)
      'videoFastPixels': fast.clamp(1, 2048 * 1024).toInt(),
    if (pixels is int) 'videoMaxPixels': pixels.clamp(1, 2048 * 1536).toInt(),
  };
}

String castVideoSummary(Map<String, dynamic> receiver) {
  final codec = switch (receiver['codec']) {
    'h265' => 'H.265',
    'h264' => 'H.264',
    _ => null,
  };
  if (codec == null) return '兼容模式投屏';
  final width = receiver['videoWidth'];
  final height = receiver['videoHeight'];
  if (width is int &&
      height is int &&
      width >= 256 &&
      height >= 256 &&
      width <= 2048 &&
      height <= 2048 &&
      width * height <= 2048 * 1536) {
    return '$codec · $width × $height';
  }
  return receiver['videoMaxLongEdge'] == null ? '$codec · 1280 × 960' : codec;
}

/// Actual video raster, receiver crop, and the phone's fitted content are
/// distinct. Never substitute the panel resolution or the negotiated ceiling.
class CastPicture {
  const CastPicture(
    this.width,
    this.height,
    this.contentWidth,
    this.contentHeight,
  );
  final int width, height, contentWidth, contentHeight;

  bool get padded => contentWidth < width || contentHeight < height;
  bool get pillarboxedPhone =>
      width > height &&
      contentWidth < contentHeight &&
      contentWidth * 2 < width &&
      contentHeight * 5 >= height * 4;

  static CastPicture? read(
    Map<String, dynamic> receiver, {
    required bool system,
    Object? geometry,
  }) {
    final w = receiver['videoWidth'], h = receiver['videoHeight'];
    if (w is! int || h is! int || w <= 0 || h <= 0 || w > 4096 || h > 4096) {
      return null;
    }
    final aw = receiver[system ? 'miracastActiveWidth' : 'activeWidth'];
    final ah = receiver[system ? 'miracastActiveHeight' : 'activeHeight'];
    var x = w, y = h;
    if (aw is int && ah is int && aw > 0 && ah > 0 && aw <= w && ah <= h) {
      x = aw;
      y = ah;
    }
    // Local geometry may already refer to the next encoder on a rotation.
    if (!system &&
        geometry is Map &&
        geometry['encodedWidth'] == w &&
        geometry['encodedHeight'] == h) {
      final sw = geometry['captureWidth'], sh = geometry['captureHeight'];
      if (sw is int &&
          sh is int &&
          sw > 0 &&
          sh > 0 &&
          sw <= 16384 &&
          sh <= 16384) {
        final scale = w * sh < h * sw ? w / sw : h / sh;
        x = (sw * scale).round().clamp(1, x);
        y = (sh * scale).round().clamp(1, y);
      }
    }
    return CastPicture(w, h, x, y);
  }
}

enum CastQuality {
  auto('自动', '按手机比例直投，自动选择分辨率和帧率'),
  detail('清晰', '按手机比例直投，优先保留文字细节，最高 30 帧/秒'),
  motion('流畅', '降低画面负担，优先提高帧率'),
  compatible('兼容', '旧设备或无法显示画面时使用');

  const CastQuality(this.label, this.note);
  final String label;
  final String note;
}

/// Presentation counters advance on confirmed frames, not every network ACK.
class CastMeter {
  int? _at, _count;
  String? _format;
  int? sample(Map<String, dynamic> state, int now) {
    final n = state['presented'];
    final last = _count;
    final elapsed = now - (_at ?? now);
    final format = castVideoSummary(state);
    final match = _format == format;
    _format = format;
    _at = now;
    _count = state['active'] == true && n is int && n >= 0 ? n : null;
    if (!match ||
        last == null ||
        _count == null ||
        elapsed < 500 ||
        elapsed > 6000 ||
        _count! < last) {
      return null;
    }
    final fps = ((_count! - last) * 1000 / elapsed).round();
    return fps <= 120 ? fps : null;
  }
}

String systemCastStatus(Map<String, dynamic> tv) {
  if (tv['supported'] == false) return '当前固件不支持系统投屏';
  if (tv['direct'] == true) return '请先在桌面屏关闭 P2P 热点';
  if (tv['closing'] == true) return '正在关闭接收页';
  if (tv['enabled'] != true) return '打开桌面屏的无线投屏页';
  final name = tv['name'] is String ? tv['name'] as String : '';
  return switch (tv['miracastState']) {
    'confirm' => '请在桌面屏点「允许」',
    'connecting' || 'address' => '手机与桌面屏正在连接',
    'stream' =>
      tv['playing'] == true && tv['visible'] == true ? '系统投屏中' : '正在接收第一帧',
    _ when tv['playing'] == true || tv['pending'] == true => '其他设备正在播放',
    'listening' when tv['miracast'] == true =>
      name.isEmpty ? '选择桌面屏开始投屏' : '在系统列表中选择 $name',
    _ => '正在准备接收',
  };
}
