# 部署说明

## 1. 直接运行静态二进制

```bash
cargo xtask dist
sudo install -m755 target/x86_64-unknown-linux-musl/release/yesplaymusic /usr/local/bin/yesplaymusic
sudo mkdir -p /var/lib/yesplaymusic
sudo YPM_DATA_DIR=/var/lib/yesplaymusic YPM_PORT=3000 /usr/local/bin/yesplaymusic
```

二进制内嵌前端与 API，除了可写的数据目录外不依赖任何文件。可用 `ldd` 验证：

```bash
ldd target/x86_64-unknown-linux-musl/release/yesplaymusic
# 预期输出：not a dynamic executable
```

### systemd 示例

```ini
[Unit]
Description=YesPlayMusic (Rust)
After=network-online.target
Wants=network-online.target

[Service]
ExecStart=/usr/local/bin/yesplaymusic
Environment=YPM_PORT=3000
Environment=YPM_DATA_DIR=/var/lib/yesplaymusic
Environment=RUST_LOG=info,reqwest=warn
Restart=on-failure
DynamicUser=true
StateDirectory=yesplaymusic

[Install]
WantedBy=multi-user.target
```

## 2. Docker（scratch 镜像）

仓库自带 `Dockerfile`，直接拷贝已构建的 musl 二进制到 `scratch`：

```bash
cargo xtask dist
docker build -t yesplaymusic-rust .
docker run --rm -p 3000:3000 -v ypm-data:/data yesplaymusic-rust
```

## 3. 反向代理与 HTTPS

- 建议通过 Nginx/Caddy 将 HTTPS 终止后转发到本服务。
- 同源部署时无需 CORS 配置。浏览器在 HTTPS 下更可靠地保存 Cookie，并允许 PWA Service Worker。
- 如需跨域访问 API，可将前端与 API 分别部署；但本项目默认推荐同源融合部署。

Nginx 片段：

```nginx
server {
    listen 443 ssl http2;
    server_name music.example.com;
    location / {
        proxy_pass http://127.0.0.1:3000;
        proxy_set_header Host $host;
        proxy_set_header X-Real-IP $remote_addr;
        proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;
        proxy_set_header X-Forwarded-Proto $scheme;
    }
}
```

## 4. 配置项

| 参数 | 环境变量 | 默认值 | 说明 |
|---|---|---|---|
| `--port` | `YPM_PORT` / `PORT` | `3000` | 监听端口 |
| `--host` | `YPM_HOST` | `0.0.0.0` | 监听地址 |
| `--data-dir` | `YPM_DATA_DIR` | `./data` | 保存 `anonymous_token` 与 `device_id` |
| `--no-bootstrap` | `YPM_NO_BOOTSTRAP` | 关 | 启动时不注册匿名 token（离线/测试用） |
| `--allow-client-overrides` | `YPM_ALLOW_CLIENT_OVERRIDES` | 关 | 允许 query 指定 `domain`/`proxy`，默认禁用 |
| `--dist-dir` | `YPM_DIST_DIR` | 内嵌 | 开发时从目录读取前端静态文件 |

其他环境变量：

- `NETEASE_COOKIE`：在客户端未携带 Cookie 时使用的兜底网易云 Cookie。
- `RUST_LOG`：日志过滤规则，默认 `info,reqwest=warn`。

## 5. 安全说明

- 默认**禁止**客户端通过 `domain` / `proxy` 查询参数改变上游地址或使用代理，避免 SSRF 与开放代理。
- 登录态保存在浏览器 Cookie（由服务端从网易云 `Set-Cookie` 清洗 `Domain` 后转发），也可由前端根据登录响应 `body.cookie` 写入 `MUSIC_U`。
- 对外暴露服务时建议放在 HTTPS 与限流/鉴权网关之后，并限制 `/api/scrobble`、写操作类接口的滥用。
- 匿名 token 与设备 ID 属于低敏感状态数据，可挂载临时卷；删除后会自动重新生成。

## 6. 升级与数据兼容

- 前端 localStorage 使用 `ypm.settings` / `ypm.player`；首次启动会尝试从旧 YesPlayMusic 的 `settings` 字段迁移主题与音质设置。
- API 与前端均在二进制内，升级只需替换可执行文件并重启。
