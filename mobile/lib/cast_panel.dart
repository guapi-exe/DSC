import 'package:flutter/material.dart';
import 'cast_video.dart';

/// Compact shared selector, wrapping to two columns for small displays and large text.
class CastChoices<T> extends StatelessWidget {
  const CastChoices({
    super.key,
    required this.items,
    required this.value,
    required this.select,
  });
  final Map<T, String> items;
  final T value;
  final ValueChanged<T>? select;
  @override
  Widget build(BuildContext context) {
    final c = Theme.of(context).colorScheme;
    return LayoutBuilder(
      builder: (context, size) {
        final count = items.length;
        final min =
            MediaQuery.textScalerOf(context).scale(14) *
                (count > 2 ? 2.4 : 5.5) +
            16;
        final cols = size.maxWidth / count >= min
            ? count
            : size.maxWidth / 2 >= min
            ? 2
            : 1;
        return Material(
          color: c.onSurface.withValues(alpha: .055),
          borderRadius: BorderRadius.circular(15),
          child: Padding(
            padding: const EdgeInsets.all(4),
            child: Wrap(
              children: [
                for (final e in items.entries)
                  SizedBox(
                    width: (size.maxWidth - 8) / cols,
                    child: Semantics(
                      selected: e.key == value,
                      child: AnimatedContainer(
                        duration: const Duration(milliseconds: 155),
                        curve: Curves.easeOut,
                        decoration: BoxDecoration(
                          color: e.key == value
                              ? c.surface
                              : Colors.transparent,
                          borderRadius: BorderRadius.circular(11),
                          border: Border.all(
                            color: e.key == value
                                ? c.outlineVariant
                                : Colors.transparent,
                          ),
                        ),
                        child: TextButton(
                          style: TextButton.styleFrom(
                            minimumSize: const Size(0, 46),
                            padding: const EdgeInsets.symmetric(horizontal: 4),
                            foregroundColor: e.key == value
                                ? c.onSurface
                                : c.onSurfaceVariant,
                          ),
                          onPressed: select == null
                              ? null
                              : () => select!(e.key),
                          child: Text(
                            e.value,
                            textAlign: TextAlign.center,
                            style: TextStyle(
                              fontWeight: e.key == value
                                  ? FontWeight.w700
                                  : FontWeight.w500,
                            ),
                          ),
                        ),
                      ),
                    ),
                  ),
              ],
            ),
          ),
        );
      },
    );
  }
}

class CastSection extends StatelessWidget {
  const CastSection({super.key, required this.children, this.padding = 18});
  final List<Widget> children;
  final double padding;
  @override
  Widget build(BuildContext context) => Material(
    color: Theme.of(context).colorScheme.surface,
    borderRadius: BorderRadius.circular(20),
    clipBehavior: Clip.antiAlias,
    child: Padding(
      padding: EdgeInsets.all(padding),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: children,
      ),
    ),
  );
}

class QualityPicker extends StatelessWidget {
  const QualityPicker({
    super.key,
    required this.value,
    required this.adaptive,
    required this.select,
  });
  final CastQuality value;
  final bool adaptive;
  final ValueChanged<CastQuality>? select;
  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final active = adaptive || value == CastQuality.compatible
        ? value
        : CastQuality.auto;
    return CastSection(
      children: [
        Text(
          '画质偏好',
          style: theme.textTheme.titleMedium?.copyWith(
            fontWeight: FontWeight.w600,
          ),
        ),
        const SizedBox(height: 12),
        CastChoices<CastQuality>(
          items: adaptive
              ? {for (final x in CastQuality.values) x: x.label}
              : const {CastQuality.auto: '高性能', CastQuality.compatible: '兼容'},
          value: active,
          select: select,
        ),
        const SizedBox(height: 10),
        Text(
          !adaptive && active == CastQuality.auto ? '优先使用硬件视频编码' : active.note,
          style: theme.textTheme.bodyMedium?.copyWith(
            color: theme.colorScheme.onSurfaceVariant,
          ),
        ),
      ],
    );
  }
}

class CastOverview extends StatelessWidget {
  const CastOverview({
    super.key,
    required this.device,
    required this.route,
    required this.title,
    required this.active,
    required this.progress,
    this.note,
    this.metrics = const {},
  });
  final String device, route, title;
  final String? note;
  final Map<String, String> metrics;
  final bool active, progress;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context),
        c = theme.colorScheme,
        style = theme.textTheme;
    final color = theme.brightness == Brightness.dark
        ? const Color(0xff7ed8b4)
        : const Color(0xff177551);
    return CastSection(
      children: [
        Row(
          children: [
            Container(
              width: 48,
              height: 48,
              decoration: BoxDecoration(
                color: c.onSurface.withValues(alpha: .055),
                borderRadius: BorderRadius.circular(14),
              ),
              child: Icon(
                active ? Icons.cast_connected_rounded : Icons.cast_rounded,
                color: active ? color : c.onSurface,
              ),
            ),
            const SizedBox(width: 14),
            Expanded(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Text(
                    device,
                    maxLines: 2,
                    overflow: TextOverflow.ellipsis,
                    style: style.titleMedium?.copyWith(
                      fontWeight: FontWeight.w600,
                    ),
                  ),
                  Text(
                    route,
                    style: style.bodyMedium?.copyWith(
                      color: c.onSurfaceVariant,
                    ),
                  ),
                ],
              ),
            ),
          ],
        ),
        const SizedBox(height: 22),
        Row(
          children: [
            if (active || progress) ...[
              if (progress)
                const SizedBox.square(
                  dimension: 18,
                  child: CircularProgressIndicator(strokeWidth: 2),
                )
              else
                Icon(Icons.circle, size: 10, color: color),
              const SizedBox(width: 10),
            ],
            Expanded(
              child: Semantics(
                liveRegion: true,
                child: Text(
                  title,
                  style: style.headlineSmall?.copyWith(
                    fontWeight: FontWeight.w600,
                  ),
                ),
              ),
            ),
          ],
        ),
        if (note != null && note!.isNotEmpty) ...[
          const SizedBox(height: 8),
          Text(
            note!,
            style: style.bodyMedium?.copyWith(color: c.onSurfaceVariant),
          ),
        ],
        if (metrics.isNotEmpty) ...[
          const Divider(height: 32),
          LayoutBuilder(
            builder: (context, box) {
              final two =
                  box.maxWidth >= MediaQuery.textScalerOf(context).scale(242);
              return Wrap(
                runSpacing: 14,
                spacing: 12,
                children: [
                  for (final e in metrics.entries)
                    SizedBox(
                      width: two ? (box.maxWidth - 12) / 2 : box.maxWidth,
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        children: [
                          Text(
                            e.key,
                            style: style.bodyMedium?.copyWith(
                              color: c.onSurfaceVariant,
                            ),
                          ),
                          const SizedBox(height: 3),
                          Text(
                            e.value,
                            style: style.titleMedium?.copyWith(
                              fontWeight: FontWeight.w600,
                              fontFeatures: const [
                                FontFeature.tabularFigures(),
                              ],
                            ),
                          ),
                        ],
                      ),
                    ),
                ],
              );
            },
          ),
        ],
      ],
    );
  }
}
