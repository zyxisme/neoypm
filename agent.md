# NeoYPM 开发与 Agent 指南

面向在本仓库中修改代码的开发者与 Coding Agent。用户使用与运行说明见 [README.md](README.md)。

## 项目约束与目标

- **一个 musl 静态二进制**：axum 服务端、网易云 API 与 Leptos/WASM 前端全部内嵌，运行时不需要 Node、Python 或动态库。
- **同源融合**：API 挂在 `/api/*`，前端与 API 同源部署，无跨域问题。
- **纯 Rust 前端**：Leptos 0.8 CSR + WASM，无 npm 构建链；仅测试脚本和构建工具需要 Node。
- **Chrome 99 兼容**：JS 通过 esbuild `--target=chrome99` 降级；WASM 只能启用 Chrome 99 支持的特性；构建时会扫描并拒绝 Chrome 99 之后才有的 JS 内置 API。
- **原版 UI 设计**：保留 YesPlayMusic v0.4.x 网易云版界面与交互。
- **Electron 专属功能不实现**：全局快捷键、MPRIS、Touch Bar、Discord RPC、本地音乐等不在 Web 版本范围内。

## 仓库结构

```
crates/
├── ncm-crypto/   网易云请求/响应加密：weapi / eapi / linuxapi / api（含裸 RSA 模幂、AES-CBC/ECB、MD5、gzip）
├── ncm-api/      HTTP 传输层（cookie/设备参数/状态码语义）+ 81 个 API 端点注册表
├── shared/       前后端共享 serde 模型（Track/Playlist/Album/UserProfile/Lyric）
├── web/          Leptos 0.8 CSR + WASM 前端（含静态资源与 PWA）
└── server/       axum 服务端：/api 路由、SPA fallback、rust-embed 内嵌资产、CLI
xtask/            构建编排：WASM → wasm-bindgen → wasm-opt → esbuild(chrome99) → musl 二进制
scripts/          冒烟与端到端测试脚本
docs/             API 支持与部署文档
```

### 关键技术约定

- **加密**：与 Node 版 `util/crypto.js` 逐字节对齐，测试夹具直接来自 Node 侧生成结果（`crates/ncm-crypto/tests/fixtures/golden.json`）。修改加密逻辑时不得破坏这些夹具。
- **传输**：默认 eapi，显式 weapi/linuxapi/api 均支持；保留 Node 版的特殊状态码映射、`Set-Cookie` 清洗、响应 `e_r` 解密等行为。
- **前端状态**：状态与缓存使用与 YesPlayMusic 兼容的 localStorage（`settings`、`data`、`player`），同时兼容旧版 `neoypm.settings` / `neoypm.player`。
- **歌曲下载缓存**：`crates/web/src/cache.rs` 把音频、曲目信息、歌词与封面写入 IndexedDB（固定库名 `neoypm`，`audio` / `meta` / `lyrics` / `covers` / `tasks` / `images` 六个 object store，schema 版本 2：v2 只新增了 `tasks`（未完成的下载任务）和 `images`（歌手头像）），`downloads.rs` 负责下载编排，`/downloads` 页面只读本地数据。下载入口有三处：歌曲右键菜单「下载」、播放栏下载按钮、歌单/专辑页「下载全部」。下载是用户数据而不是缓存：**不设 TTL、不做容量淘汰、不随构建版本变化**。Service Worker 只清理自己的 `neoypm-shell-*` Cache Storage，绝不能删除或按版本重命名这个数据库；`DB_VERSION` 只用于 schema 迁移，升版本时迁移只补建缺失的 store，不得重写或删除已有记录。改动 schema 时新增字段必须带 `#[serde(default)]`，并在 `list_downloads` 的 `normalize_meta` 中为旧记录补默认值（只在内存里补，不改写磁盘上的旧记录），保证升级后旧下载仍可播放。`open_db` 会合并并发的打开请求并在 `versionchange` 时关闭连接，否则泄漏的连接会阻塞其他标签页升级。试听片段（`freeTrialInfo`）不得存为下载。网易云音频/封面 CDN 返回 `Access-Control-Allow-Origin: *`，浏览器可直接 `fetch`，无需服务端代理。
- **静态资源缓存**：未带哈希的 JS/WASM URL 不得标记为跨版本 immutable；`xtask` 会把内容哈希版本写入 `index.html`、`sw.js` 与 `neoypm_bg.wasm?v=...`，避免浏览器/Service Worker 混用不同版本的 JS glue 与 WASM。
- **构建工具版本**：`wasm-bindgen` 预编译包应与 `Cargo.lock` 中版本一致（当前 0.2.130）；binaryen 需使用能正确保留 `__wbindgen_externrefs` externref table 的版本（CI 固定 120，Ubuntu 24.04 自带的 108 会破坏它）；esbuild 固定为 0.25.5（见 `.github/workflows/release.yml`）。
- **版本号**：由 `crates/server/build.rs` 在编译期写入：优先 `NEOYPM_VERSION`，否则 `git describe --tags --long --dirty --match 'v[0-9]*'`，最后退回 workspace 版本。`neoypm --version` 与 `/api/health` 使用同一版本。

## 开发与构建

环境要求：Rust 1.100.1+、`x86_64-unknown-linux-musl` 与 `wasm32-unknown-unknown` target、musl 交叉编译器、`wasm-bindgen`、`wasm-opt`、`esbuild`。

```bash
rustup target add x86_64-unknown-linux-musl wasm32-unknown-unknown
cargo install --version 0.2.130 wasm-bindgen-cli
# Debian/Ubuntu: apt-get install binaryen esbuild musl-tools

cargo xtask web      # 仅构建前端到 crates/web/dist
cargo xtask dist     # 构建前端 + musl 静态二进制并验证静态链接
cargo xtask check    # fmt + 测试 + clippy + wasm 类型检查
```

`cargo xtask web` 流程：构建 `web` WASM → `wasm-bindgen` → `wasm-opt`（启用 Chrome 99 支持的 wasm 特性）→ 校验 externref table 导出 → esbuild 降级 JS 到 Chrome 99 → Chrome 99 API 扫描 → 注入内容哈希版本 → 复制静态资源并替换 `__BUILD_VERSION__`。

开发前端时可用 `--dist-dir` 从磁盘读取 `crates/web/dist`，无需重新编译服务端：

```bash
./target/release/neoypm --dist-dir crates/web/dist
```

## 测试与校验

```bash
cargo xtask check      # fmt + 单元/集成测试 + clippy + wasm 类型检查
cargo test --workspace --exclude web
scripts/smoke.sh       # 启动 musl 二进制检查 API/SPA/内嵌资源
```

修改 Rust 服务端、API、加密或前端逻辑后至少运行 `cargo xtask check`；改动内嵌资产、构建流程或服务端路由后还需运行 `scripts/smoke.sh`。

### 真实 Chromium 99 冒烟测试

前端改动应尽量在真实 Chromium 99 中验证：

```bash
scripts/fetch-chrome99.sh          # 下载 Chromium 99 快照 (revision 961656)
cd /tmp/e2e && npm i ws            # 仅测试脚本需要 ws
CHROME_PATH=/tmp/chrome99/chrome-linux/chrome BASE_URL=http://127.0.0.1:3000 \
  node scripts/chrome99-e2e.js
```

脚本会遍历首页、搜索、播放、歌词、探索、歌单、专辑、歌手、登录、设置、音乐库、每日推荐，检查 DOM 数据与 JS 异常，并输出截图。在较新内核的 Linux 上运行旧版 Chromium 时如遇到 PartitionAlloc 崩溃，可使用 `setarch $(uname -m) -R` 关闭 ASLR（脚本已自动处理）。

## 发布流程

`.github/workflows/release.yml` 在推送 `v*` 标签时自动构建并发布 GitHub Release，也可以手动触发（Actions → Release → Run workflow）。

```bash
git tag -a v0.1.1 -m "NeoYPM v0.1.1"
git push origin v0.1.1
```

流水线使用 GitHub 托管的多架构原生 runner：

| 产物 | 目标 | Runner |
|---|---|---|
| `neoypm-linux-x86_64` | `x86_64-unknown-linux-musl`（静态） | `ubuntu-24.04` |
| `neoypm-linux-arm64` | `aarch64-unknown-linux-musl`（静态） | `ubuntu-24.04-arm` |
| `neoypm-windows-x86_64.exe` | `x86_64-pc-windows-msvc` | `windows-latest` |
| `neoypm-windows-arm64.exe` | `aarch64-pc-windows-msvc` | `windows-11-arm` |

前端 WASM 只需在 Ubuntu 上构建一次（`cargo xtask web`），产物作为 artifact 传递给各平台，与 Rust 服务端一起编译进单文件。Release 附带 `SHA256SUMS.txt` 与自动生成的更新说明；Linux 产物在发布前会验证静态链接并运行 `scripts/smoke.sh`。

## 参考文档

- [API 支持情况](docs/api-support.md)
- [部署说明](docs/deployment.md)
- [用户 README](README.md)

### 本地离线参考（已 gitignore，不提交）

- `docs/reference/YesPlayMusic/`：上游 [qier222/YesPlayMusic](https://github.com/qier222/YesPlayMusic) `v0.4.11`（v0.4.x 最新标签）的源码副本，用于原版界面与交互对照。
- `docs/reference/api-enhanced/`：由 `/root/api.tar.gz` 解压得到的 api-enhanced（NeteaseCloudMusicApi 增强版）源码及依赖，用于 API 行为对照。
