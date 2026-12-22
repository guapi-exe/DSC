import 'package:flutter/material.dart';
import 'device.dart';
import 'controls.dart';

typedef Tile = ({String id, int page, int slot, int size});
// As in DSC's native 2-by-2 grid: never straddle a row or page.
List<Tile> planTiles(
  List<String> order,
  Map<String, int> spans, {
  required bool portrait,
  required bool grid,
}) {
  int cursor = 0;
  return order.map((id) {
    final size = !grid
        ? 4
        : switch (spans[id]) {
            4 => 4,
            2 => 2,
            _ => portrait ? 2 : 1,
          };
    cursor = (cursor + size - 1) ~/ size * size;
    final tile = (id: id, page: cursor ~/ 4, slot: cursor % 4, size: size);
    cursor += size;
    return tile;
  }).toList();
}

class LayoutPage extends StatefulWidget {
  const LayoutPage(this.grant, this.data, {super.key});
  final Grant grant;
  final Snapshot data;
  @override
  State<LayoutPage> createState() => _LayoutState();
}

class _LayoutState extends State<LayoutPage> {
  late final cards = widget.data.cards, original = widget.data.settings;
  late final order = cards.keys.toList();
  late final spans = <String, int>{
    for (final id in order)
      if ({1, 2, 4}.contains(original['cardSpans']?[id]))
        id: original['cardSpans'][id],
  };
  late bool grid = original['layout'] == 'grid';
  late String selected = cards.containsKey(original['activeCardId'])
      ? original['activeCardId']
      : order.first;
  bool saving = false, dirty = false;
  void edit(VoidCallback action) => setState(() {
    dirty = true;
    action();
  });
  void move(int from, int to) {
    if (from == to || to < 0 || to >= order.length) return;
    edit(() {
      selected = order.removeAt(from);
      order.insert(to, selected);
    });
  }

  Future<void> apply() async {
    setState(() => saving = true);
    try {
      await DscApi(widget.grant.screen.host).applyLayout(
        widget.grant,
        widget.data,
        order,
        spans,
        grid ? 'grid' : 'single',
        selected,
      );
      if (mounted) Navigator.pop(context, true);
    } catch (e) {
      if (mounted) {
        setState(() => saving = false);
        ScaffoldMessenger.of(context).showSnackBar(
          SnackBar(content: Text(e is DscError ? e.message : '无法应用布局')),
        );
      }
    }
  }

  Future<void> leave() async {
    if (saving) return;
    final discard = await showDialog<bool>(
      context: context,
      builder: (c) => AlertDialog(
        title: const Text('放弃这次编排？'),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(c),
            child: const Text('继续编辑'),
          ),
          TextButton(
            onPressed: () => Navigator.pop(c, true),
            child: const Text('放弃'),
          ),
        ],
      ),
    );
    if (discard == true && mounted) Navigator.pop(context);
  }

  @override
  Widget build(BuildContext context) {
    final colors = Theme.of(context).colorScheme,
        portrait = {90, 270}.contains(widget.data.orientation['degrees']);
    final tiles = planTiles(order, spans, portrait: portrait, grid: grid);
    final page = tiles.firstWhere((t) => t.id == selected).page,
        pages = tiles.last.page + 1;
    void step(int n) => edit(
      () => selected = tiles
          .firstWhere((t) => t.page == (page + n + pages) % pages)
          .id,
    );
    final preview = ConstrainedBox(
      constraints: const BoxConstraints(maxHeight: 222),
      child: AspectRatio(
        aspectRatio: portrait ? 0.75 : 4 / 3,
        child: DecoratedBox(
          decoration: BoxDecoration(
            color: colors.secondaryContainer,
            borderRadius: BorderRadius.circular(18),
          ),
          child: LayoutBuilder(
            builder: (context, box) {
              final w = (box.maxWidth - 20) / 2, h = (box.maxHeight - 20) / 2;
              return Stack(
                children: [
                  for (final t in tiles.where((t) => t.page == page))
                    Positioned(
                      left: 10 + w * (t.slot % 2),
                      top: 10 + h * (t.slot ~/ 2),
                      width: t.size == 1 ? w : 2 * w,
                      height: t.size == 4 ? 2 * h : h,
                      child: Padding(
                        padding: const EdgeInsets.all(3),
                        child: Material(
                          color: t.id == selected
                              ? colors.primary
                              : colors.surface,
                          borderRadius: BorderRadius.circular(12),
                          clipBehavior: Clip.antiAlias,
                          child: InkWell(
                            onTap: () => edit(() => selected = t.id),
                            child: Center(
                              child: Padding(
                                padding: const EdgeInsets.all(6),
                                child: FittedBox(
                                  child: Text(
                                    cards[t.id]!,
                                    style: TextStyle(
                                      color: t.id == selected
                                          ? colors.onPrimary
                                          : colors.onSurface,
                                      fontWeight: FontWeight.w600,
                                    ),
                                  ),
                                ),
                              ),
                            ),
                          ),
                        ),
                      ),
                    ),
                ],
              );
            },
          ),
        ),
      ),
    );
    return PopScope(
      canPop: !dirty && !saving,
      onPopInvokedWithResult: (popped, _) {
        if (!popped) leave();
      },
      child: Scaffold(
        appBar: AppBar(title: const Text('编排卡片')),
        bottomNavigationBar: SafeArea(
          child: Padding(
            padding: const EdgeInsets.fromLTRB(18, 8, 18, 12),
            child: FilledButton(
              onPressed: saving || !dirty ? null : apply,
              child: Text(saving ? '正在应用…' : '应用到屏幕'),
            ),
          ),
        ),
        body: SafeArea(
          child: IgnorePointer(
            ignoring: saving,
            child: Center(
              child: ConstrainedBox(
                constraints: const BoxConstraints(maxWidth: 580),
                child: ReorderableListView.builder(
                  padding: const EdgeInsets.all(16),
                  buildDefaultDragHandles: false,
                  header: Column(
                    children: [
                      SegmentedButton<bool>(
                        segments: const [
                          ButtonSegment(
                            value: false,
                            label: Text('单卡'),
                            icon: Icon(Icons.crop_landscape),
                          ),
                          ButtonSegment(
                            value: true,
                            label: Text('多卡'),
                            icon: Icon(Icons.grid_view),
                          ),
                        ],
                        selected: {grid},
                        showSelectedIcon: false,
                        onSelectionChanged: (v) => edit(() => grid = v.first),
                      ),
                      const SizedBox(height: 16),
                      Row(
                        children: [
                          IconButton(
                            tooltip: '上一页',
                            onPressed: pages == 1 ? null : () => step(-1),
                            icon: const Icon(Icons.chevron_left),
                          ),
                          Expanded(child: Center(child: preview)),
                          IconButton(
                            tooltip: '下一页',
                            onPressed: pages == 1 ? null : () => step(1),
                            icon: const Icon(Icons.chevron_right),
                          ),
                        ],
                      ),
                      const SizedBox(height: 8),
                      Text('第 ${page + 1} / $pages 页'),
                      if (grid)
                        Padding(
                          padding: const EdgeInsets.only(top: 8),
                          child: Wrap(
                            alignment: WrapAlignment.center,
                            spacing: 8,
                            children: [
                              for (final size in const {
                                1: '小卡',
                                2: '整行',
                                4: '整页',
                              }.entries)
                                ChoiceChip(
                                  showCheckmark: false,
                                  label: Text(size.value),
                                  selected: (spans[selected] ?? 1) == size.key,
                                  onSelected: (_) =>
                                      edit(() => spans[selected] = size.key),
                                ),
                            ],
                          ),
                        ),
                      if (grid && portrait) const Text('竖屏时小卡按整行显示'),
                      const SizedBox(height: 16),
                      const Align(
                        alignment: Alignment.centerLeft,
                        child: Text('拖动排序 · 点选卡片设为首页'),
                      ),
                      const SizedBox(height: 10),
                    ],
                  ),
                  itemCount: order.length,
                  onReorderItem: move,
                  itemBuilder: (context, i) {
                    final id = order[i];
                    return Padding(
                      key: ValueKey(id),
                      padding: const EdgeInsets.only(bottom: 5),
                      child: Material(
                        borderRadius: BorderRadius.circular(13),
                        color: id == selected
                            ? colors.secondaryContainer
                            : colors.surface,
                        child: ListTile(
                          leading: Icon(
                            Controls.icons[id] ?? Icons.widgets_outlined,
                          ),
                          title: Text(
                            cards[id]!,
                            overflow: TextOverflow.ellipsis,
                          ),
                          onTap: () => edit(() => selected = id),
                          trailing: Row(
                            mainAxisSize: MainAxisSize.min,
                            children: [
                              Text('第 ${tiles[i].page + 1} 页'),
                              ReorderableDragStartListener(
                                index: i,
                                child: const Padding(
                                  padding: EdgeInsets.all(12),
                                  child: Icon(Icons.drag_handle),
                                ),
                              ),
                            ],
                          ),
                        ),
                      ),
                    );
                  },
                ),
              ),
            ),
          ),
        ),
      ),
    );
  }
}
