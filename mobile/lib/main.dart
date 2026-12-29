import 'dart:async';
import 'dart:io';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'device.dart';
import 'controls.dart';
import 'cast.dart';
import 'cast_panel.dart';
import 'layout.dart';
import 'firmware_page.dart';

void main() => runApp(const MobileDSC());

class MobileDSC extends StatelessWidget {
  const MobileDSC({super.key});
  ThemeData _theme(bool dark) {
    final panel = dark ? const Color(0xff222427) : Colors.white;
    final ink = dark ? const Color(0xffeef0f1) : const Color(0xff202429);
    final colors =
        ColorScheme.fromSeed(
          seedColor: ink,
          brightness: dark ? Brightness.dark : Brightness.light,
        ).copyWith(
          primary: ink,
          onPrimary: panel,
          surface: panel,
          onSurface: ink,
          outlineVariant: dark
              ? const Color(0xff373a3e)
              : const Color(0xffe4e6e9),
          secondaryContainer: dark
              ? const Color(0xff363b40)
              : const Color(0xffe9ecef),
          onSecondaryContainer: ink,
        );
    return ThemeData(
      useMaterial3: true,
      colorScheme: colors,
      scaffoldBackgroundColor: dark
          ? const Color(0xff17191c)
          : const Color(0xfff5f6f7),
      appBarTheme: AppBarTheme(
        backgroundColor: colors.surface,
        scrolledUnderElevation: 0,
        centerTitle: false,
      ),
      filledButtonTheme: FilledButtonThemeData(
        style: FilledButton.styleFrom(
          minimumSize: const Size(60, 50),
          shape: RoundedRectangleBorder(
            borderRadius: BorderRadius.circular(13),
          ),
        ),
      ),
      inputDecorationTheme: InputDecorationTheme(
        border: OutlineInputBorder(borderRadius: BorderRadius.circular(13)),
        filled: true,
        fillColor: panel,
      ),
    );
  }

  @override
  Widget build(BuildContext context) => MaterialApp(
    debugShowCheckedModeBanner: false,
    title: 'DSC',
    theme: _theme(false),
    darkTheme: _theme(true),
    home: const Remote(),
  );
}

class Remote extends StatefulWidget {
  const Remote({super.key, this.readSnapshot});
  final Future<Snapshot> Function(Grant grant)? readSnapshot;
  @override
  State<Remote> createState() => _RemoteState();
}

class _RemoteState extends State<Remote> with WidgetsBindingObserver {
  static const vault = MethodChannel('dsc/credentials');
  final address = TextEditingController(), pin = TextEditingController();
  late final Timer ticker;
  Challenge? challenge;
  List<Screen> screens = [];
  Grant? grant;
  SavedScreens saved = const SavedScreens();
  Snapshot? snapshot;
  String? error;
  bool directMode = false;
  bool loading = true, writing = false, scanning = false, foreground = true;
  int seconds = 0, elapsed = 0;
  Future<void>? polling;
  int recoveryFailures = 0, selection = 0;
  bool get recovering => recoveryFailures > 0;
  int get refreshInterval => switch (recoveryFailures) {
    0 => 8,
    1 => 3,
    2 => 6,
    3 => 12,
    _ => 30,
  };

  // Re-read a paired screen only. Never replay a write, start casting, or
  // submit a pairing challenge from a delayed callback.
  Future<Snapshot> readScreen(Grant g) =>
      widget.readSnapshot?.call(g) ?? DscApi(g.screen.host).read(g);

  void cancelRecovery() {
    selection++;
    recoveryFailures = elapsed = 0;
  }

  void readFailed(Object e) {
    elapsed = 0;
    if (e is DscError && (e.unreachable || e.status == 503)) {
      recoveryFailures++;
      error = null;
    } else {
      cancelRecovery();
      snapshot = null;
      error = describe(e);
    }
  }

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
    ticker = Timer.periodic(const Duration(seconds: 1), (_) {
      if (!foreground) return;
      if (challenge != null) {
        setState(
          () => seconds = challenge!.expiry
              .difference(DateTime.now())
              .inSeconds
              .clamp(0, 120),
        );
      } else if (!loading &&
          grant != null &&
          (snapshot != null || recovering) &&
          !writing &&
          polling == null &&
          !inTool &&
          ++elapsed >= refreshInterval) {
        unawaited(refresh());
      }
    });
    unawaited(restore());
  }

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    foreground = state == AppLifecycleState.resumed;
    if (foreground && (snapshot != null || recovering)) unawaited(refresh());
  }

  @override
  void dispose() {
    ticker.cancel();
    WidgetsBinding.instance.removeObserver(this);
    address.dispose();
    pin.dispose();
    super.dispose();
  }

  String describe(Object e) => e is DscError
      ? e.message
      : e is PlatformException
      ? '无法访问手机的安全存储'
      : '未能读取屏幕数据，请重试';
  Future<void> restore() async {
    try {
      final raw = await vault.invokeMethod<String>('read');
      if (raw == null || !mounted) return;
      saved = SavedScreens.decode(raw);
      grant = saved.items.firstOrNull;
      if (grant == null) return;
      directMode = grant!.screen.direct;
      if (!directMode) address.text = grant!.screen.host;
      snapshot = await readScreen(grant!);
    } catch (e) {
      if (grant == null) {
        error = describe(e);
      } else {
        readFailed(e);
      }
    } finally {
      if (mounted) {
        setState(() => loading = false);
        if (grant == null && Platform.isAndroid) unawaited(scan());
      }
    }
  }

  Future<void> remember(Grant linked) async {
    saved = saved.select(linked);
    grant = linked;
    try {
      await vault.invokeMethod<void>('save', saved.encode());
    } on PlatformException {
      error = '连接成功，但未能保存设备';
    }
  }

  Future<void> rename() async {
    final current = grant;
    if (current == null) return;
    var text = current.screen.name;
    final result = await showDialog<String>(
      context: context,
      builder: (c) => AlertDialog(
        title: const Text('屏幕备注'),
        content: TextFormField(
          initialValue: text,
          autofocus: true,
          maxLength: 24,
          onChanged: (v) => text = v,
          onFieldSubmitted: (v) => Navigator.pop(c, v.trim()),
          decoration: InputDecoration(helperText: current.screen.host),
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(c),
            child: const Text('取消'),
          ),
          FilledButton(
            onPressed: () => Navigator.pop(c, text.trim()),
            child: const Text('保存'),
          ),
        ],
      ),
    );
    if (!mounted || result == null || result.isEmpty || grant != current) {
      return;
    }
    await remember(current.named(result));
    if (mounted) setState(() {});
  }

  Future<void> scan() async {
    if (directMode || scanning || loading) return;
    setState(() {
      cancelRecovery();
      scanning = true;
      error = null;
    });
    try {
      screens = await discover();
    } catch (_) {
      if (!directMode && challenge == null && !loading && snapshot == null) {
        error = '无法扫描，请输入屏幕 IP 地址';
      }
    } finally {
      if (mounted) setState(() => scanning = false);
    }
  }

  Future<void> connect({
    Screen? screen,
    bool fresh = false,
    bool direct = false,
  }) async {
    if (loading) return;
    FocusScope.of(context).unfocus();
    cancelRecovery();
    final viaDirect = direct || screen?.direct == true;
    if (screen != null && !viaDirect) address.text = screen.host;
    directMode = viaDirect;
    setState(() {
      loading = true;
      error = null;
    });
    try {
      final api = DscApi(viaDirect ? directAddress : address.text);
      final target = await api.identify(screen?.id);
      if (viaDirect && !target.direct) {
        throw const DscError('请先加入屏幕显示的 DIRECT 网络，再连接');
      }
      directMode = target.direct;
      final known = saved.find(target.id, direct: target.direct);
      if (!fresh && known != null && known.screen.host == api.host) {
        try {
          snapshot = await api.read(known);
          await remember(known);
          return;
        } on DscError catch (e) {
          if (e.status != 401) rethrow;
        }
      }
      challenge = await api.start(target.id, target.direct);
      seconds = challenge!.expiry.difference(DateTime.now()).inSeconds;
      if (mounted) pin.clear();
    } catch (e) {
      error = viaDirect && e is DscError && e.unreachable
          ? '未找到直连屏幕。请在 Wi-Fi 中加入屏幕显示的 DIRECT 网络，选择保持连接。'
          : describe(e);
    } finally {
      if (mounted) setState(() => loading = false);
    }
  }

  Future<void> pair() async {
    if (loading || seconds <= 0 || pin.text.length != 6) return;
    FocusScope.of(context).unfocus();
    setState(() {
      loading = true;
      error = null;
    });
    try {
      final api = DscApi(challenge!.screen.host);
      final linked = await api.complete(
        challenge!,
        pin.text,
        previous: saved.find(
          challenge!.screen.id,
          direct: challenge!.screen.direct,
        ),
      );
      challenge = null;
      if (mounted) pin.clear();
      await remember(linked);
      snapshot = await api.read(linked);
    } catch (e) {
      error = describe(e);
      if (e is DscError && e.status == 410) {
        challenge = null;
      }
    } finally {
      if (mounted) setState(() => loading = false);
    }
  }

  bool inTool = false;
  Future<void> openTool(String key) async {
    final g = grant, data = snapshot;
    if (inTool || recovering || g == null || data == null) return;
    selection++;
    final blocked = key == 'layout' && (!data.grid || data.cards.isEmpty)
        ? '需要支持多卡布局的固件和已启用的卡片'
        : key != 'cast' && data.settings['mode'] != 'cards'
        ? '请先返回卡片模式'
        : null;
    if (blocked != null) {
      ScaffoldMessenger.of(
        context,
      ).showSnackBar(SnackBar(content: Text(blocked)));
      return;
    }
    inTool = true;
    try {
      final changed = await Navigator.push<bool>(
        context,
        MaterialPageRoute(
          builder: (_) => switch (key) {
            'cast' => CastPage(g),
            'layout' => LayoutPage(g, data),
            _ => FirmwarePage(g),
          },
        ),
      );
      if (mounted && changed == true && key == 'cast') {
        setState(() {
          snapshot = null;
        });
        await connect(screen: g.screen, fresh: true);
      } else if (mounted && changed == true) {
        ScaffoldMessenger.of(
          context,
        ).showSnackBar(const SnackBar(content: Text('屏幕布局已更新')));
      }
    } finally {
      inTool = false;
      if (mounted) await refresh();
    }
  }

  Future<void> refresh() async {
    if (inTool ||
        !foreground ||
        challenge != null ||
        loading ||
        writing ||
        polling != null ||
        grant == null ||
        (snapshot == null && !recovering)) {
      return;
    }
    elapsed = 0;
    polling = fetch(grant!);
    try {
      await polling;
    } finally {
      polling = null;
    }
  }

  Future<void> fetch(Grant linked) async {
    final ticket = selection;
    bool current() =>
        mounted &&
        foreground &&
        ticket == selection &&
        linked == grant &&
        !loading &&
        !writing &&
        !inTool &&
        challenge == null;
    try {
      final data = await readScreen(linked);
      if (!current()) return;
      setState(() {
        snapshot = data;
        recoveryFailures = elapsed = 0;
        error = null;
      });
    } catch (e) {
      if (current()) setState(() => readFailed(e));
    }
  }

  Future<void> change(String key, dynamic value) async {
    if (writing || recovering || snapshot == null) return;
    final linked = grant!, before = snapshot!;
    setState(() {
      writing = true;
      if (key == 'brightness' || key == 'speakerVolume') {
        snapshot = Snapshot(
          {...before.settings, key: value},
          before.display,
          before.orientation,
          before.cards,
          before.grid,
        );
      }
      error = null;
    });
    final api = DscApi(linked.screen.host);
    try {
      await polling;
      if (!mounted) return;
      switch (key) {
        case 'display':
          await api.display(linked, value);
        case 'orientation':
          await api.rotate(linked, value);
        default:
          await api.update(linked, before, key, value);
      }
      snapshot = await api.read(linked);
    } catch (e) {
      snapshot = before;
      error = describe(e);
      if (e is DscError &&
          (e.unreachable || e.status == 401 || e.status == 503)) {
        readFailed(e);
      }
      if (e is DscError && e.status == 409) {
        try {
          snapshot = await api.read(linked);
        } catch (_) {
          error = '设置有冲突，刷新后重试';
        }
      }
    } finally {
      elapsed = 0;
      if (mounted) setState(() => writing = false);
    }
  }

  Future<void> forget() async {
    final ok = await showDialog<bool>(
      context: context,
      builder: (c) => AlertDialog(
        title: const Text('忘记这块屏幕？'),
        content: const Text('仅移除本机保存的连接。下次连接需要重新输入配对码。'),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(c),
            child: const Text('取消'),
          ),
          TextButton(
            onPressed: () => Navigator.pop(c, true),
            child: const Text('忘记'),
          ),
        ],
      ),
    );
    if (ok != true || !mounted) return;
    try {
      cancelRecovery();
      final remaining = saved.without(grant!.screen.id);
      if (remaining.items.isEmpty) {
        await vault.invokeMethod<void>('clear');
      } else {
        await vault.invokeMethod<void>('save', remaining.encode());
      }
      if (mounted) {
        setState(() {
          snapshot = null;
          saved = remaining;
          grant = saved.items.firstOrNull;
          directMode = grant?.screen.direct ?? false;
          error = null;
          address.clear();
        });
      }
    } catch (e) {
      if (mounted) setState(() => error = describe(e));
    }
  }

  void leave() {
    setState(() {
      cancelRecovery();
      pin.clear();
      error = null;
      challenge = null;
      snapshot = null;
    });
    if (grant != null && Platform.isAndroid) unawaited(scan());
  }

  @override
  Widget build(BuildContext context) {
    final linked = snapshot != null;
    return PopScope(
      canPop: challenge == null,
      onPopInvokedWithResult: (didPop, result) {
        if (!didPop && !loading) leave();
      },
      child: Scaffold(
        appBar: AppBar(
          automaticallyImplyLeading: false,
          leading: challenge != null
              ? BackButton(onPressed: loading ? () {} : leave)
              : const Icon(Icons.desktop_windows_outlined),
          leadingWidth: 52,
          titleSpacing: 0,
          title: const Text(
            'DSC',
            style: TextStyle(fontWeight: FontWeight.w700, letterSpacing: -.6),
          ),
          actions: [
            if (linked)
              IconButton(
                onPressed: writing ? null : refresh,
                tooltip: '刷新',
                icon: const Icon(Icons.refresh),
              ),
            if (grant != null && challenge == null)
              PopupMenuButton<String>(
                enabled: !writing && !loading,
                onSelected: (value) => value == 'forget'
                    ? forget()
                    : value == 'rename'
                    ? rename()
                    : leave(),
                itemBuilder: (_) => [
                  if (linked)
                    const PopupMenuItem(value: 'switch', child: Text('切换屏幕')),
                  const PopupMenuItem(value: 'rename', child: Text('屏幕备注')),
                  const PopupMenuItem(value: 'forget', child: Text('忘记设备')),
                ],
              ),
          ],
        ),
        body: SafeArea(
          child: Column(
            children: [
              SizedBox(
                height: 2,
                child: loading || writing
                    ? const LinearProgressIndicator()
                    : null,
              ),
              if (recovering)
                Material(
                  color: Theme.of(context).colorScheme.surfaceContainerHigh,
                  child: ListTile(
                    leading: const Icon(Icons.wifi_off_rounded),
                    title: Text(
                      '${grant!.screen.name} 暂时离线',
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                    ),
                    subtitle: Text(linked ? '正在重连，显示上次数据' : '正在尝试恢复连接'),
                    trailing: TextButton(
                      onPressed: refresh,
                      child: const Text('重试'),
                    ),
                  ),
                )
              else if (error != null)
                Material(
                  color: Theme.of(context).colorScheme.errorContainer,
                  child: ListTile(
                    title: Text(error!),
                    trailing: IconButton(
                      onPressed: () => setState(() => error = null),
                      icon: const Icon(Icons.close),
                    ),
                  ),
                ),
              Expanded(
                child: IgnorePointer(
                  ignoring: writing || loading,
                  child: ListView(
                    key: ValueKey(
                      linked ? 'remote' : challenge?.id ?? 'select',
                    ),
                    padding: const EdgeInsets.fromLTRB(18, 20, 18, 32),
                    children: [
                      Center(
                        child: ConstrainedBox(
                          constraints: BoxConstraints(
                            maxWidth: linked ? 940 : 480,
                          ),
                          child: linked
                              ? AbsorbPointer(
                                  absorbing: recovering,
                                  child: Controls(
                                    screen: grant!.screen,
                                    online: !recovering,
                                    data: snapshot!,
                                    change: change,
                                    open: openTool,
                                  ),
                                )
                              : pairing(context),
                        ),
                      ),
                    ],
                  ),
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }

  Future<void> openWifi() async {
    try {
      await const MethodChannel('dsc/cast').invokeMethod<void>('wifiSettings');
    } on PlatformException {
      if (mounted) setState(() => error = '请从系统设置打开 Wi-Fi');
    } on MissingPluginException {
      if (mounted) setState(() => error = '请从系统设置打开 Wi-Fi');
    }
  }

  Widget directGuide(BuildContext context) {
    final theme = Theme.of(context);
    Widget step(IconData icon, String title, String hint, {Widget? action}) =>
        Row(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Icon(icon, size: 23),
            const SizedBox(width: 14),
            Expanded(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Text(
                    title,
                    style: theme.textTheme.titleMedium?.copyWith(
                      fontWeight: FontWeight.w600,
                    ),
                  ),
                  const SizedBox(height: 4),
                  Text(
                    hint,
                    style: theme.textTheme.bodyMedium?.copyWith(
                      color: theme.colorScheme.onSurfaceVariant,
                      height: 1.5,
                    ),
                  ),
                  ?action,
                ],
              ),
            ),
          ],
        );
    return Material(
      color: theme.colorScheme.surface,
      borderRadius: BorderRadius.circular(16),
      child: Padding(
        padding: const EdgeInsets.all(20),
        child: Column(
          children: [
            step(
              Icons.desktop_windows_outlined,
              '在桌面屏开启直连',
              '打开「无线网络 → P2P 直连」。',
            ),
            const Divider(height: 32),
            step(
              Icons.wifi_rounded,
              '手机加入 DIRECT 网络',
              '用系统相机扫码或在 Wi-Fi 中选择屏幕上的网络。提示无法上网时，选择保持连接。',
              action: Platform.isAndroid
                  ? TextButton.icon(
                      onPressed: openWifi,
                      icon: const Icon(Icons.open_in_new, size: 16),
                      label: const Text('打开 Wi-Fi 设置'),
                    )
                  : null,
            ),
            const Divider(height: 32),
            step(
              Icons.pin_outlined,
              '回到这里连接',
              '首次连接需要屏幕上的六位配对码。投屏前，请在桌面屏点「手机投屏」。',
            ),
          ],
        ),
      ),
    );
  }

  Widget pairing(BuildContext context) {
    final ch = challenge;
    final nearby = screens
        .where(
          (s) => !saved.items.any(
            (g) => g.screen.id == s.id && g.screen.host == s.host,
          ),
        )
        .toList();
    final style = Theme.of(context).textTheme;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        const SizedBox(height: 12),
        Text(
          ch == null ? '连接桌面屏' : '输入配对码',
          style: style.headlineMedium?.copyWith(fontWeight: FontWeight.w600),
        ),
        const SizedBox(height: 16),
        if (ch != null) ...[
          Text(
            '${ch.screen.direct ? 'P2P 直连' : '局域网'} · ${ch.screen.host}',
            style: style.labelLarge,
          ),
          const SizedBox(height: 8),
          Text('输入桌面屏上显示的 6 位数字。', style: style.bodyLarge),
          const SizedBox(height: 24),
          TextField(
            controller: pin,
            autofocus: true,
            enabled: seconds > 0,
            maxLength: 6,
            style: style.headlineSmall?.copyWith(letterSpacing: 8),
            textAlign: TextAlign.center,
            keyboardType: TextInputType.number,
            inputFormatters: [FilteringTextInputFormatter.digitsOnly],
            decoration: InputDecoration(labelText: '配对码', counterText: ''),
            onChanged: (_) => setState(() {}),
            onSubmitted: (_) => pair(),
          ),
          const SizedBox(height: 12),
          Text(
            seconds > 0 ? '有效时间：$seconds 秒' : '配对码已过期',
            textAlign: TextAlign.center,
          ),
          const SizedBox(height: 20),
          FilledButton(
            onPressed: seconds > 0
                ? (pin.text.length == 6 ? pair : null)
                : () => connect(screen: ch.screen, fresh: true),
            child: Text(seconds > 0 ? '配对并连接' : '重新获取配对码'),
          ),
        ] else ...[
          CastChoices<bool>(
            items: const {false: '局域网', true: 'P2P 直连'},
            value: directMode,
            select: loading
                ? null
                : (selection) {
                    if (directMode == selection) return;
                    FocusScope.of(context).unfocus();
                    setState(() {
                      cancelRecovery();
                      directMode = selection;
                      error = null;
                    });
                    if (!directMode && Platform.isAndroid) unawaited(scan());
                  },
          ),
          const SizedBox(height: 20),
          if (directMode) ...[
            directGuide(context),
            const SizedBox(height: 20),
            FilledButton.icon(
              icon: Icon(loading ? Icons.sync : Icons.cast, size: 20),
              label: Text(loading ? '正在检测…' : '检测并连接'),
              onPressed: loading ? null : () => connect(direct: true),
            ),
            if (saved.items.any((g) => g.screen.direct)) ...[
              const SizedBox(height: 24),
              Text('已配对', style: style.titleMedium),
              const SizedBox(height: 8),
              for (final g in saved.items.where((g) => g.screen.direct))
                deviceRow(g.screen, g.screen.name),
            ],
          ] else ...[
            if (saved.items.any((g) => !g.screen.direct)) ...[
              Text('已配对', style: style.titleMedium),
              const SizedBox(height: 8),
              for (final g in saved.items.where((g) => !g.screen.direct))
                deviceRow(g.screen, g.screen.name),
              const SizedBox(height: 16),
            ],
            if (!Platform.isIOS ||
                const bool.fromEnvironment('DSC_IOS_MULTICAST')) ...[
              Row(
                children: [
                  Expanded(child: Text('附近的屏幕', style: style.titleMedium)),
                  TextButton.icon(
                    onPressed: scanning ? null : scan,
                    icon: const Icon(Icons.refresh, size: 19),
                    label: Text(scanning ? '扫描中' : '重新扫描'),
                  ),
                ],
              ),
              if (scanning)
                const LinearProgressIndicator(minHeight: 2)
              else if (nearby.isEmpty)
                const Padding(
                  padding: EdgeInsets.only(top: 8),
                  child: Text('没有发现其他屏幕，可通过 IP 地址连接。'),
                )
              else
                for (final item in nearby)
                  deviceRow(
                    item,
                    saved.find(item.id)?.screen.name ?? item.name,
                  ),
              const SizedBox(height: 28),
            ],
            TextField(
              controller: address,
              onTap: () {
                if (recovering) setState(cancelRecovery);
              },
              onChanged: (_) {
                if (recovering) setState(cancelRecovery);
              },
              keyboardType: TextInputType.url,
              textInputAction: TextInputAction.go,
              autocorrect: false,
              decoration: const InputDecoration(
                labelText: '屏幕 IP 地址',
                hintText: '192.168.1.100',
                helperText: '在屏幕的「无线网络」中查看',
                helperMaxLines: 2,
              ),
              onSubmitted: (_) => connect(),
            ),
            const SizedBox(height: 20),
            FilledButton(onPressed: () => connect(), child: const Text('连接屏幕')),
            if (grant != null && !grant!.screen.direct)
              TextButton(
                onPressed: () => connect(fresh: true),
                child: const Text('使用新的配对码'),
              ),
          ],
        ],
      ],
    );
  }

  Widget deviceRow(Screen item, String title) => Card(
    elevation: 0,
    color: Theme.of(context).colorScheme.surface,
    margin: const EdgeInsets.symmetric(vertical: 4),
    child: ListTile(
      contentPadding: const EdgeInsets.symmetric(horizontal: 14, vertical: 4),
      shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(16)),
      leading: DecoratedBox(
        decoration: BoxDecoration(
          color: Theme.of(context).colorScheme.secondaryContainer,
          borderRadius: BorderRadius.circular(12),
        ),
        child: Padding(
          padding: const EdgeInsets.all(10),
          child: Icon(
            item.direct ? Icons.wifi_tethering : Icons.desktop_windows_outlined,
            color: Theme.of(context).colorScheme.onSurface,
            size: 22,
          ),
        ),
      ),
      title: Text(title, maxLines: 2, overflow: TextOverflow.ellipsis),
      subtitle: Text(item.direct ? 'P2P 直连 · ${item.host}' : item.host),
      trailing: const Icon(Icons.chevron_right),
      onTap: () => connect(screen: item),
    ),
  );
}
