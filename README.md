# NeoYPM · Rust 全栈重写版

将 [YesPlayMusic](https://github.com/qier222/YesPlayMusic) 的前端体验与
[MFC-Creations/NeteaseCloudMusicApi](https://github.com/MFC-Creations/NeteaseCloudMusicApi)
融合，并以 **NeoYPM** 为名用 Rust 全栈重写：

- **一个 musl 静态二进制**：内嵌 axum 服务端、网易云 API 和 Leptos/WASM 前端，运行时不需要 Node、Python 或任何动态库。
- **同源融合**：API 统一挂载在 `/api/*`，与前端同源，无跨域问题。
- **原版 UI 设计**：前端界面完整保留 YesPlayMusic v0.4.x 网易云版设计（顶部导航、封面网格、底部播放器、全屏歌词、发现/搜索/歌单/专辑/歌手/音乐库/登录/设置等），仅将实现重写为 Rust/Leptos。
- **Chrome 99 目标**：JS 产物经 esbuild `--target=chrome99` 降级，WASM 只启用 Chrome 99 已支持的特性，并在真实 Chromium 99 中做过端到端冒烟测试。

## 特性

- 网易云登录：扫码 / 手机 / 邮箱，退出登录
- 发现音乐、推荐歌单、新歌速递、排行榜、新碟上架
- 搜索歌曲 / 歌单 / 专辑 / 歌手
- 歌单、专辑、歌手详情，歌曲播放队列
- 播放器：播放/暂停、上一首/下一首、进度、音量、静音、顺序/列表循环/单曲循环/随机
- 歌词：LRC 解析与逐行高亮
- 音乐库：我的歌单、喜欢的音乐、收藏专辑、关注歌手、音乐云盘
- 每日推荐、私人 FM、红心歌曲
- 深色/浅色主题、音质设置、PWA（manifest + service worker）
- 原生 HTTPS：内置 rustls（无需 OpenSSL），支持 ALPN/HTTP/2
- 兼容旧版 YesPlayMusic 的 `settings` localStorage 字段（外观 / 音质迁移）

Electron 专属能力（全局快捷键、MPRIS、Touch Bar、Discord RPC、本地音乐等）未包含在 Web 版本中。

## 快速开始

### 构建（需要 Rust 1.100.1+、musl 交叉编译器、wasm-bindgen、wasm-opt、esbuild）

```bash
rustup target add x86_64-unknown-linux-musl wasm32-unknown-unknown
cargo install --version 0.2.130 wasm-bindgen-cli   # 或下载官方预编译包
# Debian/Ubuntu: apt-get install binaryen esbuild musl-tools
cargo xtask dist
```

产物位于 `target/x86_64-unknown-linux-musl/release/neoypm`，单文件静态链接，可直接运行。版本号在编译时自动写入：优先使用 `NEOYPM_VERSION` 环境变量，否则取最近的 `v*` Git 标签（`git describe`），再退回 `Cargo.toml` 的 workspace 版本；`neoypm --version` 与 `/api/health` 均使用该版本。

```bash
./target/x86_64-unknown-linux-musl/release/neoypm --port 3000
```

然后打开 `http://localhost:3000`。

### 常用参数 / 环境变量

| 参数 | 环境变量 | 默认值 | 说明 |
|---|---|---|---|
| `--port` | `NEOYPM_PORT` / `PORT` | `3000` | 监听端口 |
| `--host` | `NEOYPM_HOST` | `0.0.0.0` | 监听地址 |
| `--data-dir` | `NEOYPM_DATA_DIR` | `./data` | `anonymous_token`、`device_id` 存放目录 |
| `--allow-client-overrides` | `NEOYPM_ALLOW_CLIENT_OVERRIDES` | 关闭 | 允许客户端通过 query 指定 `domain`/`proxy`（有 SSRF/开放代理风险，默认禁止） |
| `--dist-dir` | `NEOYPM_DIST_DIR` | 内嵌资源 | 开发时改为从磁盘读取前端产物 |
| `--no-bootstrap` | `NEOYPM_NO_BOOTSTRAP` | 关闭 | 跳过启动时的匿名 token 注册 |
| `--tls-cert` | `NEOYPM_TLS_CERT` | 无 | PEM 证书链文件路径；提供后启用原生 HTTPS |
| `--tls-key` | `NEOYPM_TLS_KEY` | 无 | PEM 私钥文件路径（需与 `--tls-cert` 同时提供） |

原生 HTTPS 示例：

```bash
./neoypm --port 3443 --tls-cert cert.pem --tls-key key.pem
# 启动日志：NeoYPM 已启动: https://0.0.0.0:3443
```

另外支持 `NETEASE_COOKIE` 环境变量作为兜底登录 Cookie；`RUST_LOG` 控制日志级别。

## 架构

```
crates/
├── ncm-crypto/   网易云请求/响应加密：weapi / eapi / linuxapi / api（含裸 RSA 模幂、AES-CBC/ECB、MD5、gzip）
├── ncm-api/      HTTP 传输层（cookie/设备参数/状态码语义）+ 81 个 API 端点注册表
├── shared/       前后端共享 serde 模型（Track/Playlist/Album/UserProfile/Lyric）
├── web/          Leptos 0.8 CSR + WASM 前端（含静态资源与 PWA）
└── server/       axum 服务端：/api 路由、SPA fallback、rust-embed 内嵌资产、CLI
xtask/            构建编排：WASM → wasm-bindgen → wasm-opt → esbuild(chrome99) → musl 二进制
```

- **加密**：与 Node 版 `util/crypto.js` 逐字节对齐，测试夹具直接来自 Node 侧生成结果（`crates/ncm-crypto/tests/fixtures/golden.json`）。
- **传输**：默认 eapi，显式 weapi/linuxapi/api 均支持；保留 Node 版的特殊状态码映射、`Set-Cookie` 清洗、响应 `e_r` 解密等行为。
- **前端**：全 Rust，无 npm 构建链；状态与缓存使用与 YesPlayMusic 兼容的 localStorage（`settings`、`data`、`player`），同时兼容旧版 `neoypm.settings` / `neoypm.player`。

API 支持情况见 [docs/api-support.md](docs/api-support.md)，部署说明见 [docs/deployment.md](docs/deployment.md)。

## 发布（GitHub Actions 自动 Release）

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

## 测试与校验

```bash
cargo xtask check      # fmt + 单元/集成测试 + wasm 类型检查
cargo test --workspace --exclude web
scripts/smoke.sh       # 启动 musl 二进制检查 API/SPA/内嵌资源
```

### 真实 Chromium 99 冒烟测试

```bash
scripts/fetch-chrome99.sh          # 下载 Chromium 99 快照 (revision 961656)
cd /tmp/e2e && npm i ws            # 仅测试脚本需要 ws
CHROME_PATH=/tmp/chrome99/chrome-linux/chrome BASE_URL=http://127.0.0.1:3000 \
  node scripts/chrome99-e2e.js
```

脚本会遍历首页、搜索、播放、歌词、探索、歌单、专辑、歌手、登录、设置、音乐库、每日推荐，检查 DOM 数据与 JS 异常，并输出截图。
在较新内核的 Linux 上运行旧版 Chromium 时如遇到 PartitionAlloc 崩溃，可使用
`setarch $(uname -m) -R` 关闭 ASLR（脚本已自动处理）。

## 许可证与致谢

- 本项目基于 MIT License，保留上游 YesPlayMusic 的版权声明。
- 网易云 API 行为与部分常量来自 MIT 许可的
  [MFC-Creations/NeteaseCloudMusicApi](https://github.com/MFC-Creations/NeteaseCloudMusicApi)（原作者 Binaryify）。
- 字体 Barlow 与图标资源来自原 YesPlayMusic 项目。
