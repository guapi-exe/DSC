import 'package:flutter/material.dart';
import 'device.dart';

class Controls extends StatelessWidget {
  const Controls({
    super.key,
    required this.screen,
    required this.data,
    required this.change,
    this.open,
  });
  final void Function(String)? open;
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
    final head = group(context, [
      Padding(
        padding: const EdgeInsets.all(20),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Row(
              children: [
                const Icon(Icons.circle, color: Color(0xff36a273), size: 10),
                const SizedBox(width: 8),
                Expanded(child: Text(screen.name, style: style.titleMedium)),
              ],
            ),
            const SizedBox(height: 18),
            Text(
              status,
              style: style.headlineMedium?.copyWith(
                fontWeight: FontWeight.w600,
              ),
            ),
            const SizedBox(height: 6),
            Text(
              [
                screen.host,
                if (screen.version.isNotEmpty) screen.version,
              ].join('   ·   '),
              style: style.bodyMedium,
            ),
          ],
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
          padding: const EdgeInsets.symmetric(vertical: 8, horizontal: 4),
          child: Row(
            children: [
              for (final a in const [
                ('cast', '手机投屏', Icons.cast),
                ('layout', '编排卡片', Icons.dashboard_customize_outlined),
                ('firmware', '固件升级', Icons.system_update_alt),
              ])
                Expanded(
                  child: TextButton(
                    onPressed: () => open!(a.$1),
                    child: Column(
                      children: [
                        Icon(a.$3),
                        const SizedBox(height: 7),
                        Text(a.$2, textAlign: TextAlign.center),
                      ],
                    ),
                  ),
                ),
            ],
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
