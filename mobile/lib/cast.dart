import 'dart:async';
import 'dart:io';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'device.dart';

class CastPage extends StatefulWidget {
  const CastPage(this.grant, {super.key});
  final Grant grant;
  @override
  State<CastPage> createState() => _CastState();
}

class _CastState extends State<CastPage> with WidgetsBindingObserver {
  static const channel = MethodChannel('dsc/cast');
  late final api = DscApi(widget.grant.screen.host);
  Grant get g => widget.grant;
  late final Timer timer;
  Json state = {};
  bool busy = false,
      checking = false,
      foreground = true,
      old = false,
      showPicker = false;
  bool highPerformance = true;
  int epoch = 0;
  String? message;
  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
    poll();
    timer = Timer.periodic(const Duration(seconds: 2), (_) => poll());
  }

  @override
  void didChangeAppLifecycleState(AppLifecycleState s) {
    foreground = s == AppLifecycleState.resumed;
    if (foreground) poll();
  }

  @override
  void dispose() {
    timer.cancel();
    WidgetsBinding.instance.removeObserver(this);
    super.dispose();
  }

  Future<void> poll() async {
    if (busy || checking || !foreground || old) return;
    final ticket = epoch;
    checking = true;
    try {
      await api.identify(g.screen.id);
      final next = await api.command(g, 'cast');
      if (mounted && ticket == epoch) {
        setState(() {
          state = next;
          if (next['pending'] != true) showPicker = false;
          message = null;
        });
      }
    } on DscError catch (e) {
      if (mounted && ticket == epoch) {
        setState(() {
          old = e.status == 404;
          message = old ? '需要支持手机投屏的新版屏幕固件' : e.message;
        });
      }
    } finally {
      checking = false;
    }
  }

  Future<void> change(bool start) async {
    setState(() {
      busy = true;
      epoch++;
      message = null;
    });
    bool reserved = false;
    try {
      if (!start) {
        await channel.invokeMethod<void>('stop');
        showPicker = false;
      }
      await api.identify(g.screen.id);
      if (start) {
        final response = await api.command(g, 'cast/start', {});
        if (!hex(response['session'], 64) ||
            response['deviceId'] != g.screen.id) {
          throw const DscError('屏幕未确认投屏');
        }
        reserved = true;
        final ok =
            mounted &&
            await channel.invokeMethod<bool>('start', {
                  'host': g.screen.host,
                  'session': response['session'],
                  'h264': highPerformance && response['h264'] == true,
                  'h265': highPerformance && response['h265'] == true,
                }) ==
                true;
        if (!ok) throw const DscError('已取消投屏');
        showPicker = Platform.isIOS;
        state = {'pending': true};
      } else {
        state = await api.command(g, 'cast/stop', {});
      }
    } catch (e) {
      if (reserved) {
        try {
          await api.identify(g.screen.id);
          await api.command(g, 'cast/stop', {});
        } catch (_) {}
      }
      if (mounted) {
        ScaffoldMessenger.of(context).showSnackBar(
          SnackBar(content: Text(e is DscError ? e.message : '请检查系统录屏权限')),
        );
      }
    } finally {
      if (mounted) {
        setState(() => busy = false);
        await poll();
      }
    }
  }

  @override
  Widget build(BuildContext context) {
    final active = state['active'] == true,
        pending = state['pending'] == true,
        stop = active || pending;
    final theme = Theme.of(context);
    return Scaffold(
      appBar: AppBar(title: const Text('手机投屏')),
      body: SafeArea(
        child: Center(
          child: ConstrainedBox(
            constraints: const BoxConstraints(maxWidth: 500),
            child: ListView(
              padding: const EdgeInsets.all(18),
              children: [
                Material(
                  color: theme.colorScheme.surface,
                  borderRadius: BorderRadius.circular(18),
                  child: Padding(
                    padding: const EdgeInsets.symmetric(
                      vertical: 36,
                      horizontal: 16,
                    ),
                    child: Column(
                      children: [
                        Icon(
                          active ? Icons.cast_connected : Icons.cast,
                          size: 62,
                        ),
                        const SizedBox(height: 22),
                        Text(g.screen.name, style: theme.textTheme.titleLarge),
                        const SizedBox(height: 8),
                        Text(
                          message ??
                              (active
                                  ? state['codec'] == 'h265'
                                        ? 'H.265 · 1280 × 960'
                                        : state['codec'] == 'h264'
                                        ? 'H.264 · 1280 × 960'
                                        : '兼容模式投屏'
                                  : pending
                                  ? '等待分享画面'
                                  : state.isEmpty
                                  ? '正在连接'
                                  : state['available'] == true
                                  ? '可以投屏'
                                  : '请先返回屏幕卡片主页'),
                          textAlign: TextAlign.center,
                        ),
                        if (showPicker && pending) ...[
                          const SizedBox(height: 20),
                          const SizedBox(
                            width: 64,
                            height: 60,
                            child: UiKitView(viewType: 'dsc/broadcast'),
                          ),
                          const Text('点上方录屏按钮，选择开始直播'),
                        ],
                      ],
                    ),
                  ),
                ),
                const SizedBox(height: 20),
                if (!stop && (state['h265'] == true || state['h264'] == true)) ...[
                  SegmentedButton<bool>(
                    segments: const [
                      ButtonSegment(value: true, label: Text('高性能')),
                      ButtonSegment(value: false, label: Text('兼容模式')),
                    ],
                    selected: {highPerformance},
                    onSelectionChanged: busy
                        ? null
                        : (v) => setState(() => highPerformance = v.first),
                  ),
                  const SizedBox(height: 14),
                ],
                if (old)
                  OutlinedButton(
                    onPressed: () {
                      old = false;
                      poll();
                    },
                    child: const Text('重新检测'),
                  )
                else
                  FilledButton(
                    onPressed: busy || (!stop && state['available'] != true)
                        ? null
                        : () => change(!stop),
                    child: Text(
                      busy
                          ? '正在处理…'
                          : stop
                          ? '结束投屏'
                          : '开始投屏',
                    ),
                  ),
                const SizedBox(height: 18),
                Text(
                  '在可信的同一局域网中分享画面，声音保留在手机上。轻点实体屏或按下滚轮可退出。',
                  style: theme.textTheme.bodyMedium,
                ),
              ],
            ),
          ),
        ),
      ),
    );
  }
}
