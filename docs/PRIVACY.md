# zipbox Privacy Policy / 隐私政策

Last updated / 最后更新：2026-12-19

This policy covers the zipbox application and the official packages
published from this repository. / 本政策适用于 zipbox 程序以及本仓库发布的官方安装包。

## English

### What zipbox does not collect

zipbox is a local archive and file manager. It does not have accounts,
telemetry, analytics, advertising identifiers, usage statistics or
automatic crash reporting. It does not upload your files, archive
contents, file names or paths.

Settings, favorites, recent archives, nested-archive cache, crash logs
and temporary files stay on your device. They are stored in the
locations documented in the README and can be removed by deleting those
files.

### Network connections

- **Update checks.** The start-up check (enabled by default, at most once
  a day) and `Help > Check for Updates...` contact the public release APIs
  of Gitee and GitHub. Like any HTTPS request, these requests carry
  standard technical information such as your IP address and a user agent
  (`zipbox/<version>`). zipbox does not add file names, file contents or
  device identifiers to the request. A release package is downloaded only
  after you choose to update. Gitee and GitHub process their server logs
  under their own privacy policies.
- **Feedback.** `Help > Send Feedback...` builds a report on your device
  containing the zipbox version, install type, architecture, distribution
  name, desktop name, 7-Zip version and log file paths. It is not sent
  automatically. `Copy Report` only puts it on the clipboard, and the
  Gitee Issues / GitHub Issues buttons open your default browser; any
  information you post is handled by those issue trackers.
- **External links and files.** Opening a website, issue page or file
  outside zipbox hands the request to your system's default browser or
  application.

### Distribution platforms

The Snap Store, Flathub, package repositories and operating systems may
collect anonymous aggregate download or installation statistics and
server logs as part of distributing zipbox. zipbox does not control or
receive personal data from those platform services.

### Changes and contact

This policy may be updated when zipbox's features change; the date above
and the repository history show the current version. Questions can be
sent to <syukugai@hotmail.com> or opened in the
[Gitee](https://gitee.com/syukugai/zipbox/issues) or
[GitHub](https://github.com/syukugai/zipbox/issues) issue tracker.

## 中文

### zipbox 不收集什么

zipbox 是本地压缩包与文件管理器，没有账号、遥测、统计分析、广告标识、
使用统计或自动崩溃上报，不会上传你的文件、压缩包内容、文件名或路径。

设置、收藏夹、最近压缩包、嵌套压缩包缓存、崩溃日志和临时文件都保存在
你的设备上，位置见 README；删除对应文件即可清除。

### 联网行为

- **更新检查。** 启动时检查（默认开启，每天最多一次）以及
  `帮助 > 检查更新...` 会访问 Gitee 与 GitHub 的公开 Release API。
  和普通 HTTPS 请求一样，请求会携带 IP 地址、User-Agent
  （`zipbox/<版本号>`）等标准网络信息；zipbox 不会额外加入文件名、
  文件内容或设备标识符。只有你选择更新后才会下载发行包。Gitee 与 GitHub
  按其各自隐私政策处理服务器日志。
- **发送反馈。** `帮助 > 发送反馈...` 在本地生成环境报告，包含 zipbox
  版本、安装方式、架构、发行版、桌面、7-Zip 版本和日志路径；不会自动发送。
  `复制报告` 只把报告放入剪贴板，“Gitee Issues / GitHub Issues”按钮会打开
  默认浏览器，你提交的内容由对应问题跟踪平台处理。
- **外部链接与文件。** 打开 zipbox 之外的网站、问题页面或文件时，请求会交给
  系统默认浏览器或应用处理。

### 分发平台

Snap Store、Flathub、软件源和操作系统在分发 zipbox 时可能收集匿名的下载
或安装汇总统计以及服务器日志；zipbox 无法控制这些平台服务，也不会从中接收
个人数据。

### 变更与联系

功能变化时本政策可能更新，以上日期和仓库历史即当前版本。如有疑问，可发送邮件至
<syukugai@hotmail.com>，或在
[Gitee](https://gitee.com/syukugai/zipbox/issues) /
[GitHub](https://github.com/syukugai/zipbox/issues) 提交 issue。
