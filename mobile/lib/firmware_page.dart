import 'dart:convert';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'device.dart';
import 'firmware.dart';

class FirmwarePage extends StatefulWidget {
  const FirmwarePage(this.grant, {super.key});
  final Grant grant;
  @override
  State<FirmwarePage> createState() => _FirmwareState();
}

class _FirmwareState extends State<FirmwarePage> {
  late final client = FirmwareClient(
    DscApi(widget.grant.screen.host),
    widget.grant,
  );
  static const prefs = MethodChannel('dsc/credentials');
  Json saved = {}, caps = {};
  Json? get job => saved['job'];
  Json all = {};
  List<Release> releases = [];
  bool busy = true;
  double? progress;
  String status = '正在读取设备', phase = '';
  String get key => widget.grant.screen.id;
  Future<void> save() async {
    all[key] = saved;
    await prefs.invokeMethod<void>('updateWrite', jsonEncode(all));
  }

  void show(String s, [double? value]) {
    if (mounted) {
      setState(() {
        status = s;
        progress = value;
      });
    }
  }

  @override
  void initState() {
    super.initState();
    run(check);
  }

  Future<void> run(Future<void> Function() work) async {
    setState(() {
      busy = true;
      progress = null;
    });
    try {
      await work();
    } catch (e) {
      show(e is DscError ? e.message : '连接中断或更新文件无效，请重新检查');
    } finally {
      if (mounted) setState(() => busy = false);
    }
  }

  Future<void> check() async {
    releases = [];
    phase = '';
    show('正在检查更新');
    all = jsonDecode(await prefs.invokeMethod<String>('updateRead') ?? '{}');
    saved = all[key] ?? <String, dynamic>{};
    if (job != null) {
      try {
        phase = await client.query(job!);
      } on DscError catch (e) {
        if (e.status != 404 || job!['sent'] == true) rethrow;
        phase = 'missing';
      }
      if (phase == 'activating' ||
          phase == 'complete' ||
          job!['sent'] == true && phase == 'ready') {
        await monitor();
        return;
      }
      if ({'failed', 'rolled-back'}.contains(phase)) {
        await finish(phase);
        return;
      }
    }
    final wasReady = phase == 'ready';
    phase = '';
    caps = await client.capabilities();
    if (caps['protectedCore'] == false) {
      show('当前是开发版固件。首次使用加密升级，需先安装带设备密钥的保护版基础固件。');
      return;
    }
    if (caps['provisioned'] == false) {
      show('这块屏幕还未配置设备密钥，请先完成出厂配置。');
      return;
    }
    if (caps['available'] != true ||
        caps['protectedCore'] != true ||
        caps['rollbackSupported'] != true ||
        caps['model'] != 't113-s3') {
      show('当前屏幕未开放受保护的在线升级，或正在更新');
      return;
    }
    final (proof, options) = await client.check(caps, saved['proof']);
    saved['proof'] = proof;
    await save();
    releases = options.reversed.toList();
    if (wasReady &&
        options.any(
          (r) => r.hash == job?['hash'] && r.version == job?['version'],
        )) {
      phase = 'ready';
      show('已通过设备校验，可以安装');
      return;
    }
    phase = '';
    show(releases.isEmpty ? '暂无适用于此版本的更新' : '已验证官方签名');
  }

  Future<void> stage(Release r) async {
    phase = '';
    r.compatible(caps);
    show('正在下载并校验 ${r.version}');
    final core = await client.download(r);
    if (!mounted) return;
    if (job?['hash'] != r.hash) {
      saved['job'] = {
        'id': FirmwareClient.jobId(),
        'version': r.version,
        'hash': r.hash,
      };
      await save();
    }
    await client.upload(
      r,
      core,
      job!,
      (v) => show(v == 1 ? '屏幕正在校验' : '正在传输 ${(v * 100).floor()}%', v),
    );
    phase = 'ready';
    show('已通过设备校验，可以安装');
  }

  Future<void> install() async {
    final j = job!, version = j['version'];
    final confirmed = await showDialog<bool>(
      context: context,
      builder: (ctx) => AlertDialog(
        title: Text('安装 $version？'),
        content: Text('${widget.grant.screen.name} 将重启显示服务。请保持供电和网络连接。'),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(ctx),
            child: const Text('稍后'),
          ),
          FilledButton(
            onPressed: () => Navigator.pop(ctx, true),
            child: const Text('立即安装'),
          ),
        ],
      ),
    );
    if (!mounted || confirmed != true) return;
    phase = '';
    releases = [];
    show('正在复核版本');
    final latest = await client.capabilities();
    require(
      latest['available'] == true &&
          latest['protectedCore'] == true &&
          latest['provisioned'] != false &&
          latest['rollbackSupported'] == true &&
          latest['model'] == 't113-s3',
      '设备未准备好，请重新检查',
    );
    final (proof, options) = await client.check(latest, saved['proof']);
    require(
      options.any((r) => r.hash == j['hash'] && r.version == version),
      '此版本已撤回或不再适用',
    );
    saved['proof'] = proof;
    phase = 'activating';
    show('正在安装');
    j['sent'] = true;
    await save();
    try {
      await client.activate(j);
    } on DscError catch (e) {
      if (e.status != 0) {
        j.remove('sent');
        await save();
        rethrow;
      }
    }
    await monitor();
  }

  Future<void> monitor() async {
    phase = 'activating';
    show('等待屏幕重新连接');
    for (int i = 0; mounted && i < 36; i++) {
      try {
        final state = await client.query(job!);
        if ({'complete', 'failed', 'rolled-back'}.contains(state)) {
          await finish(state);
          return;
        }
        if (state == 'ready' && i >= 3) {
          job!.remove('sent');
          await save();
          phase = '';
          show('屏幕仍在等待安装，请重新检查');
          return;
        }
      } on DscError catch (e) {
        if (e.status != 0) rethrow;
      }
      await Future<void>.delayed(const Duration(seconds: 2));
    }
    show('尚未确认安装结果，请稍后重新检查');
  }

  Future<void> finish(String state) async {
    caps = await client.capabilities();
    if (state == 'complete') {
      require(caps['installedVersion'] == job!['version'], '任务已完成，但运行版本尚未确认');
    }
    saved.remove('job');
    await save();
    releases = [];
    phase = '';
    show(switch (state) {
      'complete' => '安装成功，已核对运行版本',
      'rolled-back' => '更新未通过自检，已回滚',
      _ => '安装失败，请检查屏幕状态',
    });
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final version = caps['installedVersion'] ?? widget.grant.screen.version;
    return PopScope(
      canPop: !busy || phase == 'activating',
      child: Scaffold(
        appBar: AppBar(title: const Text('固件升级')),
        body: SafeArea(
          child: Center(
            child: ConstrainedBox(
              constraints: const BoxConstraints(maxWidth: 540),
              child: ListView(
                padding: const EdgeInsets.all(18),
                children: [
                  Material(
                    color: theme.colorScheme.surface,
                    borderRadius: BorderRadius.circular(18),
                    child: Padding(
                      padding: const EdgeInsets.all(22),
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        children: [
                          const Icon(Icons.system_update_alt, size: 34),
                          const SizedBox(height: 26),
                          Text('当前版本 · 稳定版', style: theme.textTheme.bodyMedium),
                          const SizedBox(height: 4),
                          Text(
                            '$version',
                            style: theme.textTheme.headlineSmall,
                          ),
                          const SizedBox(height: 18),
                          Text(status),
                          if (busy) ...[
                            const SizedBox(height: 14),
                            LinearProgressIndicator(value: progress),
                          ],
                        ],
                      ),
                    ),
                  ),
                  if (!busy && phase == 'ready')
                    Padding(
                      padding: const EdgeInsets.only(top: 18),
                      child: FilledButton(
                        onPressed: () => run(install),
                        child: Text("安装 ${job!['version']}"),
                      ),
                    )
                  else if (!busy && phase.isEmpty)
                    for (final r in releases)
                      Padding(
                        padding: const EdgeInsets.only(top: 12),
                        child: ListTile(
                          tileColor: theme.colorScheme.surface,
                          shape: RoundedRectangleBorder(
                            borderRadius: BorderRadius.circular(16),
                          ),
                          title: Text(r.version),
                          subtitle: Text(
                            '${(r.size / 1048576).toStringAsFixed(2)} MiB',
                          ),
                          trailing: TextButton(
                            onPressed: () => run(() => stage(r)),
                            child: Text(
                              r.hash == job?['hash'] ? '继续传输' : '下载更新',
                            ),
                          ),
                        ),
                      ),
                  const SizedBox(height: 16),
                  if (!busy)
                    TextButton.icon(
                      onPressed: () => run(check),
                      icon: const Icon(Icons.refresh),
                      label: const Text('重新检查'),
                    ),
                ],
              ),
            ),
          ),
        ),
      ),
    );
  }
}
