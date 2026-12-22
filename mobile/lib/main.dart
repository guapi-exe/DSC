import 'dart:async';
import 'dart:io';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'device.dart';
import 'controls.dart';
import 'cast.dart';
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
  const Remote({super.key});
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
  Snapshot? snapshot;
  String? error;
  bool loading = true, writing = false, scanning = false, foreground = true;
  int seconds = 0, elapsed = 0;
  Future<void>? polling;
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
          snapshot != null &&
          !writing &&
          ++elapsed >= 8) {
        unawaited(refresh());
      }
    });
    unawaited(restore());
  }

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    foreground = state == AppLifecycleState.resumed;
    if (foreground && snapshot != null) unawaited(refresh());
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
      grant = Grant.decode(raw);
      address.text = grant!.screen.host;
      snapshot = await DscApi(address.text).read(grant!);
    } catch (e) {
      error = describe(e);
    } finally {
      if (mounted) {
        setState(() => loading = false);
        if (grant == null && Platform.isAndroid) unawaited(scan());
      }
    }
  }

  Future<void> scan() async {
    if (scanning || loading) return;
    setState(() {
      scanning = true;
      error = null;
    });
    try {
      screens = await discover();
    } catch (_) {
      if (challenge == null && !loading && snapshot == null) {
        error = '无法扫描，请输入屏幕 IP 地址';
      }
    } finally {
      if (mounted) setState(() => scanning = false);
    }
  }

  Future<void> connect({Screen? screen, bool fresh = false}) async {
    if (loading) return;
    FocusScope.of(context).unfocus();
    if (screen != null) address.text = screen.host;
    setState(() {
      loading = true;
      error = null;
    });
    try {
      final api = DscApi(address.text);
      if (!fresh &&
          grant?.screen.host == api.host &&
          (screen == null || grant!.screen.id == screen.id)) {
        try {
          snapshot = await api.read(grant!);
          return;
        } on DscError catch (e) {
          if (e.status != 401) rethrow;
        }
      }
      challenge = await api.start(screen?.id);
      seconds = challenge!.expiry.difference(DateTime.now()).inSeconds;
      if (mounted) pin.clear();
    } catch (e) {
      error = describe(e);
    } finally {
      if (mounted) setState(() => loading = false);
    }
  }

  Future<void> pair() async {
    if (loading || seconds <= 0) return;
    FocusScope.of(context).unfocus();
    setState(() {
      loading = true;
      error = null;
    });
    try {
      final api = DscApi(challenge!.screen.host);
      final linked = await api.complete(challenge!, pin.text);
      grant = linked;
      challenge = null;
      if (mounted) pin.clear();
      try {
        await vault.invokeMethod<void>('save', linked.encode());
      } on PlatformException {
        error = '已配对，但无法保存，下次需重新连接';
      }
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
    if (inTool || g == null || data == null) return;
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
      if (mounted && changed == true) {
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
        loading ||
        writing ||
        polling != null ||
        grant == null ||
        snapshot == null) {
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
    try {
      final data = await DscApi(linked.screen.host).read(linked);
      if (mounted && linked == grant && snapshot != null && !writing) {
        setState(() {
          snapshot = data;
          error = null;
        });
      }
    } catch (e) {
      if (mounted && linked == grant && snapshot != null && !writing) {
        setState(() {
          error = describe(e);
          if (e is DscError && e.status == 401) snapshot = null;
        });
      }
    }
  }

  Future<void> change(String key, dynamic value) async {
    if (writing || snapshot == null) return;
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
      if (e is DscError && e.status == 401) snapshot = null;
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
      await vault.invokeMethod<void>('clear');
      if (mounted) {
        setState(() {
          snapshot = null;
          grant = null;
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
                onSelected: (value) => value == 'forget' ? forget() : leave(),
                itemBuilder: (_) => [
                  if (linked)
                    const PopupMenuItem(value: 'switch', child: Text('切换屏幕')),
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
              if (error != null)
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
                              ? Controls(
                                  screen: grant!.screen,
                                  data: snapshot!,
                                  change: change,
                                  open: openTool,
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

  Widget pairing(BuildContext context) {
    final ch = challenge;
    final style = Theme.of(context).textTheme;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        const SizedBox(height: 12),
        Text(
          ch == null ? '连接桌面屏' : '输入配对码',
          style: style.headlineMedium?.copyWith(fontWeight: FontWeight.w600),
        ),
        const SizedBox(height: 8),
        Text(
          ch == null ? '手机和屏幕需连接同一局域网。' : '请查看屏幕上显示的 6 位数字。',
          style: style.bodyLarge,
        ),
        const SizedBox(height: 28),
        if (ch != null) ...[
          TextField(
            controller: pin,
            autofocus: true,
            enabled: seconds > 0,
            maxLength: 6,
            style: style.headlineSmall?.copyWith(letterSpacing: 8),
            textAlign: TextAlign.center,
            keyboardType: TextInputType.number,
            inputFormatters: [FilteringTextInputFormatter.digitsOnly],
            decoration: InputDecoration(
              labelText: ch.screen.host,
              counterText: '',
            ),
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
                ? pair
                : () => connect(screen: ch.screen, fresh: true),
            child: Text(seconds > 0 ? '配对并连接' : '重新获取配对码'),
          ),
        ] else ...[
          if (grant != null) ...[
            deviceRow(grant!.screen, '上次连接'),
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
            else if (screens.isEmpty)
              const Padding(
                padding: EdgeInsets.only(top: 8),
                child: Text('暂未发现设备，可通过 IP 地址连接。'),
              )
            else
              for (final item in screens) deviceRow(item, item.name),
            const SizedBox(height: 28),
          ],
          TextField(
            controller: address,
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
          if (grant != null)
            TextButton(
              onPressed: () => connect(fresh: true),
              child: const Text('使用新的配对码'),
            ),
        ],
      ],
    );
  }

  Widget deviceRow(Screen item, String title) => Card(
    elevation: 0,
    color: Theme.of(context).colorScheme.surface,
    margin: const EdgeInsets.symmetric(vertical: 4),
    child: ListTile(
      leading: const Icon(Icons.desktop_windows_outlined),
      title: Text(title),
      subtitle: Text(item.host),
      trailing: const Icon(Icons.chevron_right),
      onTap: () => connect(screen: item),
    ),
  );
}
