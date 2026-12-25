import Foundation

/// Self-contained mobile HTML/CSS/JS templates and HTTP response formatting helpers
/// served to Android browsers during zero-app direct transfers.
enum BridgeHTMLTemplates {
    // MARK: - Formatting Helpers

    /// Strips path components and unsafe header/HTML characters from an untrusted filename.
    static func sanitizeFilename(_ raw: String, fallback: String) -> String {
        let base = (raw as NSString).lastPathComponent
        let filtered = base.filter { ch in
            ch.isASCII && ch != "\"" && ch != "\\" && ch != "/" && ch != "\r" && ch != "\n"
        }
        return filtered.isEmpty ? fallback : filtered
    }

    /// Encodes a `{ "ok": Bool, "message": String }` JSON response body.
    static func makeJSONResult(ok: Bool, message: String) -> Data {
        let obj: [String: Any] = ["ok": ok, "message": message]
        if let data = try? JSONSerialization.data(withJSONObject: obj, options: []) {
            return data
        }
        return Data((ok ? "{\"ok\":true,\"message\":\"OK\"}" : "{\"ok\":false,\"message\":\"Error\"}").utf8)
    }

    // MARK: - Mode 1 Page: Android Download (`MVIMG_*.jpg`)

    static func androidDownloadPageHTML(filename: String) -> String {
        let safeName = sanitizeFilename(filename, fallback: "MVIMG_LivePhoto.jpg")
        return #"""
        <!doctype html>
        <html lang="zh-CN">
        <head>
          <meta charset="utf-8" />
          <meta name="viewport" content="width=device-width,initial-scale=1,viewport-fit=cover" />
          <title>保存安卓动态照片 · Save Motion Photo</title>
          <style>
            :root { color-scheme: light dark; }
            body {
              margin: 0; font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", Roboto, sans-serif;
              background: #0f1115; color: #f5f7fa;
              display: flex; min-height: 100vh; align-items: center; justify-content: center; padding: 20px; box-sizing: border-box;
            }
            .card {
              width: 100%; max-width: 420px; background: #1a1f29; border-radius: 22px;
              padding: 22px; box-shadow: 0 18px 48px rgba(0,0,0,0.45); text-align: center;
            }
            .badge {
              display: inline-block; padding: 4px 12px; border-radius: 999px; font-size: 12px; font-weight: 600;
              background: rgba(52,199,89,0.18); color: #5ce27f; margin-bottom: 12px;
            }
            h1 { margin: 0 0 6px; font-size: 20px; }
            p { margin: 0 0 16px; color: #9aa4b5; font-size: 13px; line-height: 1.5; }
            .preview {
              width: 100%; max-height: 320px; object-fit: contain; border-radius: 14px;
              background: #0d1016; margin-bottom: 18px;
            }
            .btn {
              display: block; width: 100%; padding: 15px 18px; border-radius: 14px; border: 0;
              background: #28c76f; color: #06210f; font-size: 16px; font-weight: 700;
              text-decoration: none; box-sizing: border-box;
            }
            .btn:active { opacity: 0.85; transform: scale(0.99); }
            .tip { margin-top: 14px; font-size: 12px; color: #7e889b; }
          </style>
        </head>
        <body>
          <div class="card">
            <div class="badge">iPhone → Android 直传 · No App Needed</div>
            <h1>安卓动态照片已就绪</h1>
            <p>Android Motion Photo Ready (MVIMG)<br/>下载后在相册 / Google 相册中可直接动态播放。</p>
            <img class="preview" src="photo" alt="Preview" />
            <a class="btn" href="android.jpg" download="\#(safeName)">一键保存安卓动态照片 (.jpg)<br/><span style="font-size:12px;font-weight:600;">Save Android Motion Photo</span></a>
            <div class="tip">文件：\#(safeName) · 原画无损直出</div>
          </div>
        </body>
        </html>
        """#
    }

    // MARK: - Mode 2 Page: Android Upload

    static func androidUploadPageHTML() -> String {
        return #"""
        <!doctype html>
        <html lang="zh-CN">
        <head>
          <meta charset="utf-8" />
          <meta name="viewport" content="width=device-width,initial-scale=1,viewport-fit=cover" />
          <title>发送动态照片到 iPhone · Send to iPhone</title>
          <style>
            :root { color-scheme: light dark; }
            body {
              margin: 0; font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", Roboto, sans-serif;
              background: #0f1115; color: #f5f7fa;
              display: flex; min-height: 100vh; align-items: center; justify-content: center; padding: 20px; box-sizing: border-box;
            }
            .card {
              width: 100%; max-width: 420px; background: #1a1f29; border-radius: 22px;
              padding: 24px 22px; box-shadow: 0 18px 48px rgba(0,0,0,0.45); text-align: center;
            }
            .badge {
              display: inline-block; padding: 4px 12px; border-radius: 999px; font-size: 12px; font-weight: 600;
              background: rgba(56,139,253,0.2); color: #6cb4ff; margin-bottom: 12px;
            }
            h1 { margin: 0 0 8px; font-size: 20px; }
            p { margin: 0 0 18px; color: #9aa4b5; font-size: 13px; line-height: 1.5; }
            .pick-label {
              display: block; width: 100%; padding: 16px 18px; border-radius: 14px;
              background: #2f81f7; color: #fff; font-size: 16px; font-weight: 700;
              cursor: pointer; box-sizing: border-box;
            }
            .pick-label.disabled { opacity: 0.55; pointer-events: none; }
            input[type="file"] { display: none; }
            .bar-wrap {
              margin-top: 16px; height: 8px; border-radius: 999px; background: #2a3140; overflow: hidden; display: none;
            }
            .bar { height: 100%; width: 0%; background: #28c76f; transition: width 0.15s ease; }
            .status {
              margin-top: 14px; font-size: 14px; line-height: 1.5; min-height: 24px; color: #c7d1e0;
            }
            .status.ok { color: #5ce27f; font-weight: 600; }
            .status.err { color: #ff7b72; font-weight: 600; }
            .tip { margin-top: 14px; font-size: 12px; color: #7e889b; }
          </style>
        </head>
        <body>
          <div class="card">
            <div class="badge">Android → iPhone 直传 · No App Needed</div>
            <h1>发送安卓动态照片到 iPhone</h1>
            <p>选择安卓相册中的动态照片（MVIMG / Live Photo .jpg）或短视频，iPhone 将自动转成原生实况照片存入相册。</p>
            <label id="pickBtn" class="pick-label" for="fileInput">
              选择动态照片并发送<br/>
              <span style="font-size:12px;font-weight:500;">Pick Android Motion Photo (.jpg)</span>
            </label>
            <input id="fileInput" type="file" accept="image/jpeg,.jpg,video/*" />
            <div id="barWrap" class="bar-wrap"><div id="bar" class="bar"></div></div>
            <div id="status" class="status"></div>
            <div class="tip">提示：请在文件选择器中选原图（不要选压缩图）。<br/>Tip: Choose the original MVIMG .jpg file.</div>
          </div>
          <script>
            const input = document.getElementById('fileInput');
            const btn = document.getElementById('pickBtn');
            const statusEl = document.getElementById('status');
            const barWrap = document.getElementById('barWrap');
            const bar = document.getElementById('bar');

            input.addEventListener('change', () => {
              const file = input.files && input.files[0];
              if (!file) return;
              btn.classList.add('disabled');
              statusEl.className = 'status';
              statusEl.textContent = '正在发送原图到 iPhone… / Uploading...';
              barWrap.style.display = 'block';
              bar.style.width = '5%';

              const xhr = new XMLHttpRequest();
              xhr.open('POST', 'upload', true);
              xhr.setRequestHeader('X-Filename', encodeURIComponent(file.name || 'MVIMG_Upload.jpg'));
              xhr.setRequestHeader('Content-Type', 'application/octet-stream');

              xhr.upload.onprogress = (ev) => {
                if (ev.lengthComputable) {
                  const pct = Math.min(95, Math.round((ev.loaded / ev.total) * 95));
                  bar.style.width = pct + '%';
                  statusEl.textContent = '正在发送 (' + pct + '%)… / Uploading (' + pct + '%)...';
                }
              };

              xhr.upload.onload = () => {
                bar.style.width = '98%';
                statusEl.textContent = 'iPhone 正在封装为原生实况照片… / Converting on iPhone...';
              };

              xhr.onload = () => {
                btn.classList.remove('disabled');
                input.value = '';
                let msg = '';
                let ok = xhr.status >= 200 && xhr.status < 300;
                try {
                  const json = JSON.parse(xhr.responseText || '{}');
                  ok = Boolean(json.ok);
                  msg = json.message || '';
                } catch (_) {
                  msg = xhr.responseText || ('HTTP ' + xhr.status);
                }
                if (ok) {
                  bar.style.width = '100%';
                  statusEl.className = 'status ok';
                  statusEl.textContent = '✓ ' + (msg || '已存入 iPhone 相册实况照片！/ Saved as iPhone Live Photo!');
                } else {
                  bar.style.width = '0%';
                  statusEl.className = 'status err';
                  statusEl.textContent = '✗ ' + (msg || '转换失败 / Conversion failed');
                }
              };

              xhr.onerror = () => {
                btn.classList.remove('disabled');
                input.value = '';
                bar.style.width = '0%';
                statusEl.className = 'status err';
                statusEl.textContent = '✗ 网络连接中断，请确认仍在同一 Wi-Fi 或热点下。/ Network error.';
              };

              xhr.send(file);
            });
          </script>
        </body>
        </html>
        """#
    }
}
