# Flatpak

本目录是 Flathub 方向的 manifest：7-Zip 从源码构建，Rust 依赖用
`cargo-sources.json` 预取，构建时不需要网络。剩下的差异主要是
`--filesystem=host` 权限。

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

## 依赖与更新

- **7zz**：`7z2605-src.tar.xz` 从源码构建 `CPP/7zip/Bundles/Alone2`，
  7-Zip 按 LGPL-2.1+ 分发；发布包需附许可证。
- **Rust 依赖**：`cargo-sources.json` 由 `flatpak-cargo-generator.py`
  生成，`cargo-config.toml` 把 crates.io 指向 `cargo/vendor`。
  `Cargo.lock` 变化后要重新生成：

  ```bash
  uv run --with aiohttp --with toml     /path/to/flatpak-cargo-generator.py Cargo.lock     -o packaging/flatpak/cargo-sources.json
  ```

## 已知限制

- **文件访问**：已从 `host` 收窄为 `home` + `/media` + `/run/media`
  + `/mnt`，并加上 gvfs 的 D-Bus/套接字权限以支持网络挂载。Flathub 仍
  会要求说明为什么文件管理器需要家目录；如果审核更严格，下一步是改成
  portal 选择目录（会牺牲“浏览全盘”的体验）。
- **snap 对比**：Flatpak 沙盒内可以运行捆绑的 `7zz`，所以压缩/解压
  正常；snap 的严格沙盒不能运行外部程序。
- **更新**：Flatpak 版由 `flatpak update` / 软件中心更新，更新窗口
  只提示渠道，不会自行替换。
