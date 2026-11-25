# 给协作者/AI 的约定

## 版本号与发布

- **不要**在普通代码改动时修改 `Cargo.toml` 的版本号。
- **不要**自行创建 Gitee 发行版、打 tag、上传 deb/snap，或向 Snap Store 发布/更新渠道。
- 升级版本号、构建发布产物、发布到任何渠道，都必须等用户**明确提出**后再做。
- 日常改动的流程：`cargo fmt --check`、`cargo clippy --all-targets`、`cargo test`、
  release 构建、安装到 `/usr/bin/zipbox`，然后提交并推送到 gitee master。
  版本号保持不动。

## 其他既有约定

- 仅支持 Linux；界面 GTK4 + Relm4；7-Zip 引擎随包内置。
- 文档、帮助与手册必须和真实代码行为一致。
- 提交前跑完检查；一个改动一个提交。
