import 'package:flutter/material.dart';
import 'device.dart';

class Controls extends StatelessWidget {
  const Controls({
    super.key,
    required this.screen,
    required this.data,
    required this.change,
    this.open,
    this.online = true,
  });
  final void Function(String)? open;
  final bool online;
  final Screen screen;
  final Snapshot data;
  final void Function(String key, dynamic value) change;
  Widget group(BuildContext c, List<Widget> rows) => Padding(
    padding: const EdgeInsets.only(bottom: 16),
    child: Material(
      clipBehavior: Clip.antiAlias,
      color: Theme.of(c).colorScheme.surface,
      borderRadius: BorderRadius.circular(18),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: rows,
      ),
    ),
  );
  Widget menu(
    BuildContext c,
    String key,
    IconData icon,
    String label,
    Map<String, String> choices,
    String value,
  ) => ListTile(
    leading: Icon(icon),
    title: Text(label),
    subtitle: Text(choices[value] ?? value),
    trailing: const Icon(Icons.chevron_right),
    onTap: () {
      showModalBottomSheet<void>(
        context: c,
        builder: (ctx) => SafeArea(
          child: ListView(
            shrinkWrap: true,
            children: [
              ListTile(
                title: Text(label, style: Theme.of(ctx).textTheme.titleMedium),
              ),
              for (final entry in choices.entries)
                ListTile(
                  title: Text(entry.value),
                  trailing: entry.key == value ? const Icon(Icons.check) : null,
                  onTap: () {
                    Navigator.pop(ctx);
                    change(
                      key,
                      key == 'carouselSeconds'
                          ? int.parse(entry.key)
                          : entry.key,
                    );
                  },
                ),
            ],
          ),
        ),
      );
    },
  );
  static const icons = {
    'clock': Icons.schedule,
    'ai-usage': Icons.auto_graph,
    'pc-monitor': Icons.memory,
    'system': Icons.dashboard_outlined,
    'weather': Icons.wb_sunny_outlined,
    'printers': Icons.view_in_ar_outlined,
    'notes': Icons.sticky_note_2_outlined,
  };
  @override
  Widget build(BuildContext context) {
    final settings = data.settings, o = data.orientation;
    final idle = data.display['state'];
    final mode = settings['mode'] == 'cards';
    final selected = settings['activeCardId'];
    final style = Theme.of(context).textTheme;
    final rotation = o['automatic'] == true
        ? (o['landscapeOnly'] == true ? 'horizontal' : 'auto')
        : o['locked'].toString();
    final status = switch (idle) {
      'off' => '已熄屏',
      'clock' => '时钟屏保',
      _ => mode ? data.cards[selected] ?? '卡片模式' : '副屏模式',
    };
    final colors = Theme.of(context).colorScheme;
    final icon = switch (idle) {
      'off' => Icons.power_settings_new,
      'clock' => Icons.schedule,
      _ =>
        mode
            ? icons[selected] ?? Icons.dashboard_outlined
            : Icons.cast_connected,
    };
    final head = group(context, [
      Padding(
        padding: const EdgeInsets.fromLTRB(18, 18, 18, 14),
        child: Row(
          children: [
            DecoratedBox(
              decoration: BoxDecoration(
                color: colors.secondaryContainer,
                borderRadius: BorderRadius.circular(14),
              ),
              child: Padding(
                padding: const EdgeInsets.all(13),
                child: Icon(icon, size: 27, color: colors.onSurface),
              ),
            ),
            const SizedBox(width: 14),
            Expanded(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Row(
                    children: [
                      Icon(
                        Icons.circle,
                        color: online
                            ? const Color(0xff36a273)
                            : colors.outline,
                        size: 8,
                      ),
                      const SizedBox(width: 6),
                      Expanded(
                        child: Text(
                          screen.name,
                          style: style.labelLarge?.copyWith(
                            color: colors.onSurfaceVariant,
                          ),
                          maxLines: 2,
                          overflow: TextOverflow.ellipsis,
                        ),
                      ),
                    ],
                  ),
                  const SizedBox(height: 4),
                  Text(
                    online ? status : '暂时离线',
                    style: style.headlineSmall?.copyWith(
                      fontWeight: FontWeight.w600,
                    ),
                    maxLines: 2,
                    overflow: TextOverflow.ellipsis,
                  ),
                ],
              ),
            ),
          ],
        ),
      ),
      Padding(
        padding: const EdgeInsets.fromLTRB(18, 0, 18, 14),
        child: Wrap(
          spacing: 10,
          runSpacing: 4,
          children: [
            Text(
              screen.direct ? 'P2P 直连' : '局域网',
              style: style.bodyMedium?.copyWith(color: colors.onSurfaceVariant),
            ),
            Text(
              screen.host,
              style: style.bodyMedium?.copyWith(color: colors.onSurfaceVariant),
            ),
            if (screen.version.isNotEmpty)
              Text(
                screen.version,
                style: style.bodyMedium?.copyWith(
                  color: colors.onSurfaceVariant,
                ),
              ),
          ],
        ),
      ),
      if (open != null)
        Padding(
          padding: const EdgeInsets.fromLTRB(16, 0, 16, 12),
          child: FilledButton.icon(
            icon: const Icon(Icons.cast, size: 21),
            label: const Text('手机投屏'),
            onPressed: online ? () => open!('cast') : null,
          ),
        ),
      if (mode)
        Padding(
          padding: const EdgeInsets.fromLTRB(12, 0, 12, 14),
          child: Row(
            children: [
              for (final a in const [
                ('wake', '唤醒', 'active', Icons.wb_sunny_outlined),
                ('sleep', '屏保', 'clock', Icons.schedule),
                ('off', '熄屏', 'off', Icons.power_settings_new),
              ])
                Expanded(
                  child: Padding(
                    padding: const EdgeInsets.symmetric(horizontal: 3),
                    child: TextButton(
                      style: TextButton.styleFrom(
                        backgroundColor: idle == a.$3
                            ? Theme.of(context).colorScheme.secondaryContainer
                            : null,
                        shape: RoundedRectangleBorder(
                          borderRadius: BorderRadius.circular(12),
                        ),
                      ),
                      onPressed: () => change('display', a.$1),
                      child: Column(
                        children: [
                          Icon(a.$4),
                          const SizedBox(height: 6),
                          Text(a.$2),
                        ],
                      ),
                    ),
                  ),
                ),
            ],
          ),
        ),
      if (open != null) ...[
        const Divider(height: 1, indent: 18, endIndent: 18),
        Padding(
          padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 4),
          child: LayoutBuilder(
            builder: (context, size) {
              final compact =
                  size.maxWidth <
                  MediaQuery.textScalerOf(context).scale(14) * 15 + 40;
              return Wrap(
                children: [
                  for (final a in const [
                    ('layout', '编排卡片', Icons.dashboard_customize_outlined),
                    ('firmware', '固件升级', Icons.system_update_alt),
                  ])
                    SizedBox(
                      width: size.maxWidth / (compact ? 1 : 2),
                      child: TextButton.icon(
                        onPressed: online ? () => open!(a.$1) : null,
                        icon: Icon(a.$3, size: 19),
                        label: Text(a.$2),
                      ),
                    ),
                ],
              );
            },
          ),
        ),
      ],
    ]);
    final display = group(context, [
      for (final field in const [
        ('brightness', '屏幕亮度', Icons.light_mode_outlined, 5.0),
        ('speakerVolume', '播放音量', Icons.volume_up_outlined, 0.0),
      ])
        if (settings[field.$1] is num)
          Level(
            label: field.$2,
            icon: field.$3,
            min: field.$4,
            value: (settings[field.$1] as num).round(),
            send: (v) => change(field.$1, v),
          ),
      if (settings['theme'] != null)
        menu(context, 'theme', Icons.contrast, '屏幕外观', const {
          'dark': '深色',
          'light': '浅色',
        }, settings['theme']),
      if (o.isNotEmpty)
        menu(context, 'orientation', Icons.screen_rotation, '屏幕方向', const {
          'horizontal': '仅上下翻转',
          'auto': '四向自动',
          '0': '正横屏 · 0°',
          '180': '倒横屏 · 180°',
          '90': '竖屏 · 90°',
          '270': '竖屏 · 270°',
        }, rotation),
    ]);
    final cards = group(context, [
      Padding(
        padding: const EdgeInsets.fromLTRB(18, 16, 18, 10),
        child: Text('显示卡片', style: style.titleMedium),
      ),
      for (final card in data.cards.entries)
        ListTile(
          leading: Icon(icons[card.key] ?? Icons.widgets_outlined),
          title: Text(card.value),
          trailing: card.key == selected ? const Icon(Icons.check) : null,
          onTap: () => change('activeCardId', card.key),
        ),
      if (data.cards.isEmpty) const ListTile(title: Text('请先在屏幕上启用卡片')),
      const Divider(height: 1, indent: 16, endIndent: 16),
      if (data.grid)
        menu(context, 'layout', Icons.grid_view, '卡片布局', const {
          'single': '单卡',
          'grid': '多卡',
        }, settings['layout'] ?? 'single'),
      if (settings['carouselEnabled'] is bool)
        SwitchListTile(
          title: const Text('自动轮播'),
          value: settings['carouselEnabled'],
          onChanged: (value) => change('carouselEnabled', value),
        ),
      if (settings['carouselEnabled'] == true)
        menu(
          context,
          'carouselSeconds',
          Icons.timer_outlined,
          '间隔',
          {
            for (final n in [5, 10, 15, 20, 30, 60, 120, 300]) '$n': '$n 秒',
          },
          settings['carouselSeconds'].toString(),
        ),
    ]);
    return LayoutBuilder(
      builder: (context, size) {
        if (!mode) {
          return Column(
            children: [
              head,
              group(context, [const ListTile(title: Text('在屏幕上退出副屏模式后可调节卡片'))]),
            ],
          );
        }
        if (size.maxWidth < 680) {
          return Column(children: [head, display, cards]);
        }
        return Row(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Expanded(child: Column(children: [head, display])),
            const SizedBox(width: 16),
            Expanded(child: cards),
          ],
        );
      },
    );
  }
}

class Level extends StatefulWidget {
  const Level({
    super.key,
    required this.label,
    required this.icon,
    required this.min,
    required this.value,
    required this.send,
  });
  final String label;
  final IconData icon;
  final double min;
  final int value;
  final ValueChanged<int> send;
  @override
  State<Level> createState() => _LevelState();
}

class _LevelState extends State<Level> {
  double? drag;
  @override
  Widget build(BuildContext c) {
    final value = drag ?? widget.value.toDouble().clamp(widget.min, 100.0);
    return Column(
      children: [
        ListTile(
          leading: Icon(widget.icon),
          title: Text(widget.label),
          trailing: Text('${value.round()}%'),
        ),
        Slider(
          value: value,
          min: widget.min,
          max: 100,
          onChanged: (v) => setState(() => drag = v),
          onChangeEnd: (v) {
            setState(() => drag = null);
            if (v.round() != widget.value) widget.send(v.round());
          },
        ),
      ],
    );
  }
}
