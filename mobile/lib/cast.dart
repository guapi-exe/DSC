import 'dart:async';
import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'cast_video.dart';
import 'cast_panel.dart';
import 'device.dart';

class CastPage extends StatefulWidget {
  const CastPage(this.grant, {super.key, this.client});
  final Grant grant;
  final DscApi? client;
  @override
  State<CastPage> createState() => _CastState();
}

class _CastState extends State<CastPage> with WidgetsBindingObserver {
  static const channel = MethodChannel('dsc/cast');
  late final api = widget.client ?? DscApi(widget.grant.screen.host);
  bool get android => defaultTargetPlatform == TargetPlatform.android;
  Grant get g => widget.grant;
  late final Timer timer;
  Json state = {};
  bool busy = false,
      checking = false,
      foreground = true,
      old = false,
      showPicker = false;
  bool stale = false, system = false, detailCapable = false;
  final watch = Stopwatch()..start();
  final meter = CastMeter();
  int? fps;
  Json tv = {};
  CastQuality quality = CastQuality.auto;
  bool get highPerformance => quality != CastQuality.compatible;
  bool touch = false;
  Json local = {};
  bool get another =>
      local['activeHost'] != null && local['activeHost'] != g.screen.host;
  bool get canControl =>
      android &&
      local['supported'] == true &&
      state['touchVersion'] == 1 &&
      state['touchAvailable'] == true;
  bool get needsPairing => state['touchPaired'] != true || g.touchKey == null;

  Future<Json> status() async {
    if (!android) return {};
    try {
      return await channel.invokeMapMethod<String, dynamic>('status') ?? {};
    } on PlatformException {
      return {};
    } on MissingPluginException {
      return {};
    }
  }

  Future<void> toggleTouch(bool on) async {
    if (!on) {
      setState(() => touch = false);
      return;
    }
    final enabled = local['enabled'] == true;
    final ok = await showDialog<bool>(
      context: context,
      builder: (c) => AlertDialog(
        title: const Text('允许这块屏幕控制手机？'),
        content: Text(
          '仅在本次整屏投屏期间，${g.screen.name}（${g.screen.host}）上的触摸可以操作手机上的其他应用。DSC 使用无障碍服务模拟手势，不读取窗口文字。可在通知栏随时结束。'
          '${enabled ? '' : '\n\n请在系统无障碍设置中开启「DSC 投屏反控」，返回后再打开此开关。'}',
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(c, false),
            child: const Text('取消'),
          ),
          FilledButton(
            onPressed: () => Navigator.pop(c, true),
            child: Text(enabled ? '仅本次允许' : '前往设置'),
          ),
        ],
      ),
    );
    if (!mounted || ok != true) return;
    if (!enabled) {
      try {
        await channel.invokeMethod<void>('accessibility');
      } on PlatformException {
        if (mounted) {
          ScaffoldMessenger.of(context).showSnackBar(
            const SnackBar(content: Text('请在系统无障碍设置中开启 DSC 投屏反控')),
          );
        }
      }
    } else if (canControl && !needsPairing && state['available'] == true) {
      setState(() => touch = true);
    }
  }

  int epoch = 0;
  String? message;
  String? ownSession;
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
      await api.verifyRoute(g.screen);
      if (!mounted || ticket != epoch) return;
      if (system) {
        final next = await api.command(g, 'tv');
        if (mounted && ticket == epoch) {
          setState(() {
            tv = next;
            if (stale || next['miracast'] == true || next['enabled'] != true) {
              message = null;
            }
            stale = false;
          });
        }
        return;
      }
      final next = await api.command(g, 'cast');
      final native = await status();
      if (mounted && ticket == epoch) {
        setState(() {
          state = next;
          fps = meter.sample(next, watch.elapsedMilliseconds);
          stale = false;
          local = native;
          detailCapable =
              native['adaptiveVideo'] == true &&
              (next['h264'] == true || next['h265'] == true) &&
              castVideoLimits(next).isNotEmpty;
          if (state['available'] != true ||
              !canControl ||
              needsPairing ||
              local['enabled'] != true ||
              another) {
            touch = false;
          }
          if (next['pending'] != true) {
            showPicker = false;
            if (next['active'] != true) ownSession = null;
          }
          message = null;
        });
      }
    } on DscError catch (e) {
      if (mounted && ticket == epoch) {
        setState(() {
          fps = meter.sample({}, watch.elapsedMilliseconds);
          old = e.status == 404;
          stale = true;
          touch = false;
          message = old
              ? (system ? '请更新桌面屏以使用系统投屏' : '需要支持手机投屏的新版屏幕固件')
              : e.message;
        });
      }
    } finally {
      checking = false;
      if (mounted && ticket != epoch && !busy) unawaited(poll());
    }
  }

  // A paired device can inspect a cast from another phone. Only a local
  // token or Android's running service proves that we can stop this one.
  bool get ownsCast =>
      ownSession != null || (android && local['activeHost'] == g.screen.host);

  Future<void> change(bool start) async {
    if (!start && !ownsCast) return;
    setState(() {
      busy = true;
      epoch++;
      message = null;
    });
    final control = start && touch;
    touch = false;
    String? reserved;
    try {
      if (!start) {
        await channel.invokeMethod<void>('stop', {'host': g.screen.host});
        showPicker = false;
      }
      await api.verifyRoute(g.screen);
      if (start) {
        if (another) throw const DscError('请先结束手机上的其他投屏');
        if (control &&
            (!canControl ||
                needsPairing ||
                (await status())['enabled'] != true)) {
          throw const DscError('反控授权已变化，请重新开启');
        }
        final response = await api.command(g, 'cast/start', {
          if (control) 'touch': true,
        });
        if (!hex(response['session'], 64) ||
            response['deviceId'] != g.screen.id) {
          throw const DscError('屏幕未确认投屏');
        }
        reserved = response['session'];
        if (control && response['touch'] != true) {
          throw const DscError('该屏幕暂未启用反控');
        }
        final ok =
            mounted &&
            await channel.invokeMethod<bool>('start', {
                  'host': g.screen.host,
                  if (control) 'touchKey': g.touchKey,
                  'session': response['session'],
                  'h264': highPerformance && response['h264'] == true,
                  'h265': highPerformance && response['h265'] == true,
                  if (highPerformance &&
                      (android ||
                          defaultTargetPlatform == TargetPlatform.iOS)) ...{
                    ...castVideoLimits(response),
                    'videoMode': quality.name,
                  },
                }) ==
                true;
        if (!ok) throw const DscError('已取消投屏');
        ownSession = reserved;
        showPicker = defaultTargetPlatform == TargetPlatform.iOS;
        state = {'pending': true};
      } else if (ownSession != null) {
        // Native teardown can win the race. Never stop another phone's new cast.
        try {
          await api.cancelCast(ownSession!);
        } on DscError catch (e) {
          if (e.status != 401) rethrow;
        }
        ownSession = null;
        state = await api.command(g, 'cast');
      } else {
        // Android's service posts its own session when its Activity is reopened.
        // A host-wide stop could terminate a new sender.
        state = await api.command(g, 'cast');
      }
    } catch (e) {
      if (reserved != null) {
        try {
          await api.verifyRoute(g.screen);
          await api.cancelCast(reserved);
        } catch (_) {}
      }
      if (mounted) {
        ScaffoldMessenger.of(context).showSnackBar(
          SnackBar(
            content: Text(
              e is DscError
                  ? e.message
                  : e is PlatformException
                  ? e.message ?? '请检查投屏权限'
                  : '请检查系统录屏权限',
            ),
          ),
        );
      }
    } finally {
      if (mounted) {
        setState(() => busy = false);
        await poll();
      }
    }
  }

  void selectMode(bool sys) {
    if (system == sys || busy) return;
    setState(() {
      system = sys;
      epoch++;
      stale = old = touch = false;
      message = null;
      tv = {};
      state = {};
      fps = null;
      meter.sample({}, watch.elapsedMilliseconds);
    });
    unawaited(poll());
  }

  Future<void> openSystem() async {
    if (!mounted || busy || !system || g.screen.direct || another) return;
    setState(() {
      busy = true;
      epoch++;
      message = null;
    });
    try {
      await api.verifyRoute(g.screen);
      var next = await api.command(g, 'tv');
      if (next['enabled'] == false && next['supported'] == true) {
        next = await api.command(g, 'tv', {'action': 'open'});
      }
      // Some boards need several seconds to re-enable P2P after station
      // mode. Opening Android's picker before LISTEN loses the first scan.
      const tick = Duration(milliseconds: 500);
      var attempts = 0;
      final deadline = watch.elapsed + const Duration(seconds: 10);
      while (mounted &&
          foreground &&
          ModalRoute.of(context)?.isCurrent == true) {
        setState(() {
          tv = next;
          stale = false;
        });
        if (next['enabled'] != true ||
            next['supported'] == false ||
            next['direct'] == true ||
            next['closing'] == true ||
            next['playing'] == true ||
            next['pending'] == true ||
            {
              'confirm',
              'address',
              'connecting',
              'stream',
            }.contains(next['miracastState'])) {
          return;
        }
        if (next['miracastState'] == 'listening' && next['miracast'] == true) {
          await channel.invokeMethod<void>('castSettings');
          return;
        }
        if (watch.elapsed >= deadline ||
            ++attempts >= 21 ||
            next['miracastState'] == null) {
          setState(() => message = '接收端还未就绪，请稍后重试或使用 DSC 投屏。');
          return;
        }
        await Future<void>.delayed(tick);
        if (!mounted || !foreground) return;
        next = await api.command(g, 'tv');
      }
    } on DscError catch (e) {
      if (mounted) {
        setState(() {
          stale = true;
          message = e.message;
        });
      }
    } on PlatformException catch (e) {
      if (mounted) {
        ScaffoldMessenger.of(
          context,
        ).showSnackBar(SnackBar(content: Text(e.message ?? '请打开手机的无线投屏')));
      }
    } finally {
      if (mounted) setState(() => busy = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    final active = state['active'] == true,
        pending = state['pending'] == true,
        stop = active || pending;
    final theme = Theme.of(context);
    final remote = stop && !ownsCast;
    final other = state['touchOther'] == true;
    final controlling = state['touchActive'] == true && !other;
    final ready = !stale && state['available'] == true;
    final canVideo = state['h265'] == true || state['h264'] == true;
    final adaptive =
        (defaultTargetPlatform == TargetPlatform.iOS ||
            android && local['adaptiveVideo'] == true) &&
        castVideoLimits(state).isNotEmpty;
    final nativeActive =
        tv['miracastState'] == 'stream' &&
        tv['playing'] == true &&
        tv['visible'] == true;
    final occupied =
        tv['playing'] == true ||
        tv['pending'] == true ||
        tv['closing'] == true ||
        {
          'confirm',
          'connecting',
          'address',
          'stream',
        }.contains(tv['miracastState']);
    final n = system ? tv : state;
    final waiting = n.isEmpty && !stale;
    final fresh = !stale && (system ? nativeActive : active);
    final messageText =
        message ??
        (system
            ? null
            : !active && !pending && !waiting && !ready
            ? state['mediaBusy'] == true
                  ? '请在桌面屏停止当前播放'
                  : g.screen.direct
                  ? '在桌面屏点「手机投屏」回到卡片主页'
                  : '请先返回桌面屏的卡片主页'
            : null);
    final view = system
        ? null
        : switch (n['viewMode']) {
            0 => '自动去黑边',
            1 => '等比裁切',
            2 => '拉伸铺满',
            3 => '原始画面',
            _ => null,
          };
    final sourceFps = system ? n['miracastDisplayFps'] : fps;
    final kbps = local['targetKbps'];
    final same = local['activeHost'] == g.screen.host;
    final picture = fresh
        ? CastPicture.read(
            n,
            system: system,
            geometry: same ? local['videoGeometry'] : null,
          )
        : null;
    final suggestPortrait =
        system &&
        picture?.pillarboxedPhone == true &&
        detailCapable &&
        android &&
        !g.screen.direct;
    final metrics = <String, String>{
      if (fresh) ...{
        if (picture != null && picture.padded)
          '有效画面': '${picture.contentWidth} × ${picture.contentHeight}',
        if (picture != null) '视频分辨率': '${picture.width} × ${picture.height}',
        if (sourceFps is int && sourceFps >= 0 && sourceFps <= 120)
          '实际显示': '$sourceFps FPS',
        if (!system) '视频编码': castVideoSummary(n).split(' · ').first,
        if (!system && same && kbps is int && kbps > 0)
          '目标码率': '${(kbps / 1000).toStringAsFixed(1)} Mbps',
        if (system &&
            n['miracastSelectedFps'] is int &&
            n['miracastSelectedFps'] > 0)
          '协商帧率': "${n['miracastSelectedFps']} FPS",
        '画面比例': ?view,
        if (system && n['miracastRepairs'] is int)
          '关键帧请求': "${n['miracastRepairs']} 次",
      },
    };
    final reason = state['touchVersion'] != 1
        ? '屏幕固件需要更新'
        : local['supported'] != true
        ? '需要 Android 8 或更新版本'
        : state['touchAvailable'] != true
        ? '未检测到触摸屏'
        : needsPairing
        ? '用六位码升级这块屏幕的配对'
        : local['enabled'] != true
        ? '首次使用需开启无障碍服务'
        : '仅本次投屏 · 共享整个屏幕';
    final locked = busy || another;
    final action = old || stale && (!stop || system)
        ? OutlinedButton.icon(
            onPressed: busy
                ? null
                : () {
                    old = false;
                    poll();
                  },
            icon: const Icon(Icons.refresh),
            label: const Text('重新检测'),
          )
        : system
        ? FilledButton.icon(
            onPressed:
                locked ||
                    waiting ||
                    occupied ||
                    tv['supported'] == false ||
                    tv['direct'] == true
                ? null
                : openSystem,
            icon: const Icon(Icons.cast_rounded),
            label: Text(
              busy
                  ? '正在准备…'
                  : nativeActive
                  ? '系统投屏中'
                  : occupied
                  ? '等待设备确认'
                  : tv['enabled'] == true
                  ? '打开系统投屏'
                  : '准备并打开系统投屏',
            ),
          )
        : FilledButton.icon(
            onPressed: locked || other || remote || (!stop && !ready)
                ? null
                : () => change(!stop),
            icon: Icon(stop ? Icons.stop_rounded : Icons.cast_rounded),
            label: Text(
              busy
                  ? '正在处理…'
                  : remote
                  ? '屏幕正在使用中'
                  : stop
                  ? '结束投屏'
                  : touch
                  ? '开始投屏并反控'
                  : '开始投屏',
            ),
          );
    final modeSwitch = android && !g.screen.direct && !stop;
    final overview = CastOverview(
      device: g.screen.name,
      route: g.screen.direct
          ? 'P2P 直连'
          : system
          ? 'Miracast'
          : '局域网 · ${g.screen.host}',
      active: fresh,
      progress: !stale && (waiting || pending || busy),
      title: stale
          ? '连接中断'
          : waiting
          ? '正在检测'
          : system
          ? systemCastStatus(tv)
          : remote
          ? '已有设备在投屏'
          : active
          ? '正在投屏'
          : pending
          ? '等待分享画面'
          : ready
          ? '可以投屏'
          : '屏幕暂不可用',
      note:
          messageText ??
          (fresh && !remote && view != null ? '按桌面屏滚轮可切换画面比例。' : null),
      metrics: metrics,
    );
    final extra = <Widget>[
      if (system) ...[
        CastSection(
          children: [
            Text(
              suggestPortrait ? '竖屏画面被压缩' : '使用手机自带的投屏',
              style: theme.textTheme.titleMedium?.copyWith(
                fontWeight: FontWeight.w600,
              ),
            ),
            const SizedBox(height: 8),
            Text(
              suggestPortrait
                  ? '手机把竖屏缩进了横向视频。先结束系统投屏，让桌面屏回到卡片主页，再用 DSC 按手机比例投屏。'
                  : nativeActive
                  ? '按桌面屏滚轮可调整画面比例或结束投屏。'
                  : '选择桌面屏后，在屏幕上点「允许」。画质由手机和屏幕协商。',
              style: theme.textTheme.bodyMedium,
            ),
            if (suggestPortrait) ...[
              const SizedBox(height: 12),
              OutlinedButton.icon(
                onPressed: locked
                    ? null
                    : () {
                        // Selecting a preset does not end a different phone's cast
                        // or bypass MediaProjection consent on this phone.
                        quality = CastQuality.detail;
                        selectMode(false);
                      },
                icon: const Icon(Icons.stay_current_portrait_rounded),
                label: const Text('切到 DSC 清晰模式'),
              ),
            ],
            if (!nativeActive) ...[
              const SizedBox(height: 8),
              const Text('系统列表没有设备时，可切回 DSC 投屏。'),
            ],
          ],
        ),
      ] else ...[
        if (!stop && canVideo) ...[
          QualityPicker(
            value: quality,
            adaptive: adaptive,
            select: locked || stale ? null : (q) => setState(() => quality = q),
          ),
          const SizedBox(height: 14),
        ],
        if (android && !old && state.isNotEmpty && !stop) ...[
          CastSection(
            padding: 4,
            children: [
              if (canControl && needsPairing)
                ListTile(
                  leading: const Icon(Icons.touch_app_outlined),
                  title: const Text('触摸反控'),
                  subtitle: Text(reason),
                  trailing: TextButton(
                    onPressed: locked || !ready
                        ? null
                        : () => Navigator.pop(context, true),
                    child: const Text('配对'),
                  ),
                )
              else
                SwitchListTile.adaptive(
                  title: const Text('触摸反控'),
                  subtitle: Text(reason),
                  value: touch,
                  onChanged: locked || !ready || !canControl
                      ? null
                      : toggleTouch,
                ),
            ],
          ),
          const SizedBox(height: 14),
        ],
        if (showPicker && pending) ...[
          const Center(
            child: SizedBox(
              width: 64,
              height: 60,
              child: UiKitView(viewType: 'dsc/broadcast'),
            ),
          ),
          const Text('点上方录屏按钮，选择开始直播'),
        ],
        if (other || another || controlling || state['menuOpen'] == true) ...[
          Text(
            other
                ? '这块屏幕正在控制另一台设备'
                : another
                ? '手机正在投屏到其他设备，请先从通知栏结束。'
                : state['menuOpen'] == true
                ? '桌面屏正在显示投屏选项'
                : local['touchReady'] == true && same
                ? '触摸反控已开启'
                : '正在等待整屏画面',
          ),
          const SizedBox(height: 12),
        ],
        Text(
          stop
              ? '按桌面屏滚轮可打开退出菜单。'
              : touch
              ? '分享整个屏幕后，可在 DSC 上操作手机。'
              : '只分享画面，声音保留在手机上。',
          style: theme.textTheme.bodyMedium?.copyWith(
            color: theme.colorScheme.onSurfaceVariant,
          ),
        ),
      ],
    ];
    return Scaffold(
      appBar: AppBar(
        title: const Text('手机投屏'),
        actions: [
          IconButton(
            onPressed: busy
                ? null
                : () {
                    old = false;
                    poll();
                  },
            icon: const Icon(Icons.refresh),
            tooltip: '刷新',
          ),
        ],
      ),
      body: SafeArea(
        child: Center(
          child: ConstrainedBox(
            constraints: const BoxConstraints(maxWidth: 860),
            child: LayoutBuilder(
              builder: (context, box) {
                final wide = box.maxWidth >= 680;
                return ListView(
                  padding: const EdgeInsets.fromLTRB(18, 16, 18, 22),
                  children: [
                    if (modeSwitch) ...[
                      CastChoices<bool>(
                        items: const {false: 'DSC 投屏', true: '系统投屏'},
                        value: system,
                        select: busy ? null : selectMode,
                      ),
                      const SizedBox(height: 16),
                    ],
                    if (wide)
                      Row(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        children: [
                          Expanded(child: overview),
                          const SizedBox(width: 18),
                          Expanded(
                            child: Column(
                              crossAxisAlignment: CrossAxisAlignment.stretch,
                              children: extra,
                            ),
                          ),
                        ],
                      )
                    else ...[
                      overview,
                      const SizedBox(height: 16),
                      ...extra,
                    ],
                  ],
                );
              },
            ),
          ),
        ),
      ),
      bottomNavigationBar: SafeArea(
        top: false,
        child: Align(
          heightFactor: 1,
          child: ConstrainedBox(
            constraints: const BoxConstraints(maxWidth: 540),
            child: Padding(
              padding: const EdgeInsets.fromLTRB(18, 8, 18, 14),
              child: ConstrainedBox(
                constraints: const BoxConstraints(
                  minWidth: double.infinity,
                  minHeight: 54,
                ),
                child: action,
              ),
            ),
          ),
        ),
      ),
    );
  }
}
