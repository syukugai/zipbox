# 持续集成 / Continuous integration

仓库里的 CI 只做**检查**，不发布：格式化、clippy、单元测试、元数据校验、
release 构建和 GUI 冒烟。发布仍然是手工步骤（见 README 的打包说明）。

## 本地运行

```bash
# 代码检查 + 测试 + release 构建
bash ci/check.sh

# 连同 .deb 和 snap 一起打包（会下载 7-Zip 引擎）
PACKAGE=1 bash ci/check.sh

# GUI 冒烟：Xvfb + AT-SPI + 截图
bash ci/gui-smoke.sh

# 复用已经构建好的二进制
ZIPBOX_SKIP_BUILD=1 bash ci/gui-smoke.sh
```

`ci/check.sh` 依次执行：

1. `cargo fmt --all -- --check`
2. `cargo clippy --workspace --all-targets --locked -- -D warnings`
3. `cargo test --workspace --locked`
4. `appstreamcli validate --no-net packaging/com.github.syukugai.ZipBox.metainfo.xml`
5. `desktop-file-validate packaging/zipbox.desktop`
6. `groff -man -Tutf8 -ww -z packaging/zipbox.1`
7. `cargo build -p zs-gui --release --locked`

缺少某个元数据工具时只跳过对应检查并打印提示，不会误报成功。

## GUI 冒烟

`tests/gui/smoke.py` 启动真实的 `zipbox` 二进制，用一个临时生成的
`sample.zip` 打开窗口，然后通过 AT-SPI 检查：

- 窗口存在且不小于 1000×600；
- 六个菜单（File / Edit / View / Favorites / Tools / Help）在可访问树里；
- 归档条目 `alpha.txt`、`beta.txt`、`gamma.txt` 出现在列表里；
- 用 `ffmpeg` 抓图后，截图不是纯色（颜色数 ≥ 64，标准差 > 5）；
- 进程收到 SIGTERM 后正常退出。

产物写到 `target/gui-smoke/`：

| 文件 | 内容 |
|---|---|
| `screen.png` | 窗口截图 |
| `tree.txt` | AT-SPI 可访问树 |
| `app.log` | 程序的标准输出与标准错误 |

### 依赖

```bash
sudo apt-get install -y \
  xvfb dbus-x11 x11-utils ffmpeg \
  python3-gi gir1.2-atspi-2.0 at-spi2-core python3-pil \
  gnome-keyring p7zip-full
```

- 必须使用**系统 Python**（`/usr/bin/python3`）。pyenv / conda 的 Python
  通常没有 `gi` 和 `Atspi`。
- `at-spi2-core` 提供 `org.a11y.Bus` 无障碍总线；缺少它时 AT-SPI 客户端
  会直接 abort（退出码 133），脚本会在启动前给出明确提示。
- `gnome-keyring` 不是必需的，但强烈建议安装。无头会话里
  `xdg-desktop-portal` 会等待 secret service 25 秒，导致窗口迟迟不出现；
  启动 keyring 后启动时间在 1 秒内。
- `ffmpeg` / `python3-pil` 缺失时截图检查会降级或跳过，但窗口和条目的
  AT-SPI 检查仍然执行。
- 程序自己会按 `7zz`、`7z` 的顺序找引擎；CI 装 `p7zip-full` 即可。
  本机若已安装 `/usr/lib/zipbox/7zz`，脚本会通过
  `SEVENZIP_GUI_BINARY` 直接使用它。

### 已知输出

- `AT-SPI: Error in GetItems ... /org/a11y/atspi/cache` 是无害的
  dbind 警告，退出码不受影响。
- `xdg-desktop-portal` 的 `fusermount3: Permission denied` 在无头环境里
  很常见，同样不影响测试。

## 交互回归

```bash
bash ci/gui-interactions.sh
```

在 Xvfb + AT-SPI 下启动真实程序，验证需要点击、第二窗口或正在运行的任务的场景：

- 嵌套加密归档：双击内层归档后出现 `Password required`，并点名内层文件；
- 缺卷分卷集：出现 `Missing volume`，列出缺少的文件并提供 `Open Archive...`；
- 归档↔归档剪切：在左面板归档里剪切条目，粘贴到右面板打开的另一个归档，
  用 `7z l` 确认条目已移动、源归档其余条目仍在；
- 队列取消：假引擎让一次解压停在半途，再触发一次解压进入等待队列；
  点进度窗口的 Cancel 后，状态为 `Cancelling; 1 task(s) dropped`，假引擎
  只被调用一次，等待的任务没有开始。

剪贴板和队列命令通过 GTK 导出的 `org.gtk.Actions` 调用：裸 Xvfb 没有窗口
管理器，无法给窗口键盘焦点，合成的 Ctrl+X 收不到。

它比 `gui-smoke.sh` 更慢，单独运行；CI 在冒烟之后执行。

## 基准

```bash
bash ci/bench.sh          # 1k + 10k 条目
bash ci/bench.sh --all    # 追加 100k
```

脚本在 `target/bench/` 缓存合成归档，调用
`crates/zs-engine/examples/bench.rs` 测列表、解压和峰值 RSS，输出
markdown 表格。基线数据与解读见 [benchmarks.md](benchmarks.md)。

性能门禁单独跑：

```bash
bash ci/bench-gate.sh
LIMIT_MS=1500 LIMIT_MB=200 bash ci/bench-gate.sh
```

默认上限是 10 万条目列表 2000 ms、峰值 RSS 300 MB。它不进普通 CI，
避免共享 runner 的噪声导致误报；放在夜间或发布前跑。

## 发布校验值

```bash
bash ci/checksums.sh          # 读取 dist/，写 dist/SHA256SUMS
bash ci/sign.sh               # 写 dist/SHA256SUMS.sig
bash ci/preflight-release.sh  # 上传前：验签 + 核对每个包的哈希
```

把 `SHA256SUMS`、`SHA256SUMS.sig` 和 `.deb` / `.snap` / `.AppImage` /
`.flatpak` 一起上传到 Gitee 与 GitHub 发行版。更新器同时查询两个镜像，先验证 `SHA256SUMS` 的 Ed25519 签名，
再按资产名找到对应哈希，下载后比较 SHA-256，不一致就拒绝安装。

私钥默认在 `~/.config/zipbox/release-signing/ed25519.pem`，用
`ZIPBOX_SIGNING_KEY` 可改；公钥内嵌在 `crates/zs-gui/src/update.rs`
的 `RELEASE_KEYS`。私钥必须离线备份：丢失后旧版本无法验证新发行版；
轮换时把新公钥加入 `RELEASE_KEYS`，先用旧私钥签一次，再换新私钥。

没有 `SHA256SUMS` 或 `.sig` 的发行版不会被自动安装；新发布必须两者齐全。
`ci/preflight-release.sh` 在本地先验签并核对所有包，避免传出不完整的发行版。

## 更新链端到端

```bash
bash ci/update-e2e.sh
```

对线上发行版（Gitee / GitHub 任一镜像）跑完整链路：读取 API → 下载 `SHA256SUMS` 与
`SHA256SUMS.sig` → 用内嵌公钥验签 → 下载本机 `.deb` 并核对 SHA-256 →
用 `dpkg-deb` 读包名、版本和架构。需要网络，不进普通 CI，发布前手工跑。

同一模块里还有不依赖网络的密钥轮换演练：旧密钥单独可用、轮换期间
新旧都在列表时两者都通过、轮换完成后旧签名被拒绝，以及无效密钥条
目不会挡住后面的有效密钥。这些随 `cargo test -p zs-gui` 一起跑。

## Gitee Go

仓库里有两份流水线配置：

- `.workflow/MasterPipeline.yml`：`master` 推送时运行；
- `.workflow/BranchPipeline.yml`：其它分支推送时运行。

两份都使用 `build@rust` 步骤，安装 GTK4 与测试依赖后执行
`ci/check.sh` 和 `ci/gui-smoke.sh`，并上传 `target/release/zipbox` 与
`target/gui-smoke` 作为制品。

**前置条件**

1. 在 Gitee 仓库页启用「流水线 / Gitee Go」。
2. Rust 构建环境必须带 **GTK 4.14 或更新**（`gtk4` crate 启用了
   `v4_14` feature）。Ubuntu 24.04 满足；Ubuntu 22.04 只有 GTK 4.6，
   会在 `cargo build` 阶段失败。
3. 如果 Gitee Go 的 Rust 镜像没有 `apt-get` 或版本过旧，改用下面的
   GitHub Actions（镜像仓库）或自建 runner。

流水线配置里的 `rustVersion` 与 `build@rust` 字段以 Gitee Go 当前
文档为准；若平台提示字段不识别，在可视化编辑器里重新选择 Rust
版本即可，`commands` 部分可以原样保留。

## GitHub Actions

`.github/workflows/ci.yml` 是等价的镜像配置，使用 `ubuntu-24.04`，
适合把仓库镜像到 GitHub 或使用 GitHub 的 macOS/Linux runner 时运行。
它和 Gitee Go 执行同一套 `ci/*.sh`，避免两套逻辑漂移。

## 不做什么

- 不在 CI 里发布 Gitee 发行版或 Snap Store。发布需要凭据，保持手工。
- 不在 CI 里跑需要真实桌面的交互测试（键盘焦点、窗口管理器行为）；
  AT-SPI 能覆盖的部分已经覆盖。
- 不把 `PACKAGE=1` 设为默认：打包要下载 7-Zip 引擎，且 snapcraft
  在普通容器里不可用。
