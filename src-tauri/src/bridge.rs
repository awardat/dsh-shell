//! 0.3.0+ 的跨站栅栏（`Sec-Fetch-Site: cross-site` → 403 forbidden）与回环桥接页。
//!
//! dsh ≥ 0.3.0 的 client-connection 在请求授权前先做来源栅栏：
//! `isTrustedApiRequest` 拒绝 `Sec-Fetch-Site: cross-site` 的请求（403 "forbidden"）。
//! 壳的顶层页面在 `http://tauri.localhost/`，DSH UI 以 iframe 嵌入 `http://127.0.0.1:<port>/`，
//! 由顶层页发起的 iframe 导航必然是 cross-site → 403（浏览器直接打开是 top-level 导航、
//! 无跨站标记，所以正常）。WebView2 的 WebResourceRequested 改写该头无效（UA 之后会覆盖）。
//!
//! 解决：内置一个只监听回环、随机端口的极小静态页服务，壳的 iframe 先加载它（桥接页），
//! 再由桥接页（源 `http://127.0.0.1:<bridgePort>`，与 DSH 同属 127.0.0.1 = same-site）
//! 导航嵌入 DSH UI → 内层导航携带 `Sec-Fetch-Site: same-site`，通过栅栏。
//! 桥接页同时透传剪贴板权限委派（allow），内层 iframe 的 allow 在页面里声明。

use std::io::{Read, Write};
use std::net::TcpListener;

/// 启动桥接静态页服务（仅回环、随机端口、仅 GET /bridge 与 HEAD）。
/// 返回 (桥接页 base_url, 端口)。失败时返回 None（壳回退为直连 iframe）。
pub fn start() -> Option<(String, u16)> {
    let listener = TcpListener::bind(("127.0.0.1", 0)).ok()?;
    let port = listener.local_addr().ok()?.port();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut s) = stream else { continue };
            std::thread::spawn(move || {
                let _ = s.set_read_timeout(Some(std::time::Duration::from_millis(800)));
                let mut buf = [0u8; 4096];
                let n = s.read(&mut buf).unwrap_or(0);
                let head = String::from_utf8_lossy(&buf[..n]);
                let first = head.lines().next().unwrap_or("");
                let is_get = first.starts_with("GET /bridge");
                let is_head = first.starts_with("HEAD /bridge");
                if is_get || is_head {
                    let body = PAGE.as_bytes();
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\n\
                         Content-Type: text/html; charset=utf-8\r\n\
                         Cache-Control: no-store\r\n\
                         Referrer-Policy: no-referrer\r\n\
                         X-Content-Type-Options: nosniff\r\n\
                         Content-Length: {}\r\n\
                         Connection: close\r\n\r\n",
                        body.len()
                    );
                    let _ = s.write_all(resp.as_bytes());
                    if is_get {
                        let _ = s.write_all(body);
                    }
                } else {
                    let _ = s.write_all(
                        b"HTTP/1.1 404 Not Found\r\nCache-Control: no-store\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                    );
                }
                let _ = s.flush();
            });
        }
    });
    Some((format!("http://127.0.0.1:{port}/bridge"), port))
}

/// 桥接页：读取 `u` 查询参数（壳传入的 DSH 干净 URL），校验为 loopback http 后
/// 以 iframe 嵌入。`allow` 必须与壳侧 `#app-frame` 的 allow 一致，才能把剪贴板权限
/// 继续委派到底层 DSH 页面（否则「复制代码块」又会失效）。
const PAGE: &str = r##"<!doctype html>
<html lang="zh-CN">
<head>
<meta charset="utf-8">
<title>DeepSeek Harness</title>
<style>
html,body{margin:0;height:100%;overflow:hidden;background:#0d1117}
iframe{border:0;width:100%;height:100%;display:block}
</style>
</head>
<body>
<iframe id="f" title="DeepSeek Harness" allow="clipboard-read; clipboard-write"></iframe>
<script>
(function () {
  var raw = "";
  try { raw = new URLSearchParams(location.search).get("u") || ""; } catch (e) {}
  var target = null;
  try {
    var parsed = new URL(raw);
    if (parsed.protocol === "http:" && (parsed.hostname === "127.0.0.1" || parsed.hostname === "localhost")) {
      target = parsed;
    }
  } catch (e) {}
  if (target) {
    document.getElementById("f").src = target.href;
  } else {
    document.body.style.color = "#c9d1d9";
    document.body.style.font = "13px sans-serif";
    document.body.style.padding = "16px";
    document.body.textContent = "无效的服务地址";
  }
})();
</script>
</body>
</html>
"##;
