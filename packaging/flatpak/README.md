# Flatpak

本目录是 **本地开发用** 的 Flatpak manifest，不是 Flathub 提交版本。

## 构建

需要 `flatpak-builder`（可以安装 Flathub 的 `org.flatpak.Builder`）：

```bash
flatpak install -y flathub org.flatpak.Builder org.gnome.Platform//49 org.gnome.Sdk//49 \
  org.freedesktop.Sdk.Extension.rust-stable//25.08

flatpak run org.flatpak.Builder \
  --force-clean --user --install \
  --repo=build-flatpak/repo \
  --state-dir=build-flatpak/state \
  build-flatpak/build \
  packaging/flatpak/com.github.syukugai.ZipBox.yml

flatpak run com.github.syukugai.ZipBox
```

或系统装了 `flatpak-builder` 时：

```bash
flatpak-builder --force-clean --user --install \
  --repo=build-flatpak/repo --state-dir=build-flatpak/state \
  build-flatpak/build packaging/flatpak/com.github.syukugai.ZipBox.yml
```

## 已知限制

- **Cargo 网络**：manifest 给构建沙盒加了 `--share=network`，方便从
  git 检出直接构建。Flathub 不接受这种做法；提交前要用
  `flatpak-cargo-generator.py` 生成 `cargo-sources.json`，并把
  `build-args` 去掉。
- **7zz**：目前直接下载官方 Linux 二进制。Flathub 通常要求从源码
  构建；提交前需改成 7-Zip 源码模块并附许可证。
- **文件访问**：`--filesystem=host` 让文件管理器能浏览全盘，Flathub
  审核可能要求改成 portal 或只开放家目录。
- **snap 对比**：Flatpak 沙盒内可以运行捆绑的 `7zz`，所以压缩/解压
  正常；snap 的严格沙盒不能运行外部程序。
- **更新**：Flatpak 版由 `flatpak update` / 软件中心更新，更新窗口
  只提示渠道，不会自行替换。
