package com.livephotostudio.bridge.network

import com.livephotostudio.bridge.domain.TransferProtocol

/**
 * Bilingual (Chinese / English) responsive HTML pages served by [LocalHttpServer] so any
 * browser (iPhone Safari, PC Chrome/Edge, or another Android) can also download or upload
 * Motion Photos directly without requiring an app on the peer device.
 */
internal object TransferHtmlPages {

    fun downloadPage(title: String, filename: String): String {
        val safeTitle = TransferProtocol.escapeHtml(title)
        val safeFilename = TransferProtocol.escapeHtml(filename)
        return """
            <!DOCTYPE html>
            <html lang="zh-CN">
            <head>
            <meta charset="utf-8">
            <meta name="viewport" content="width=device-width,initial-scale=1,viewport-fit=cover">
            <title>$safeTitle — LivePhoto Bridge</title>
            <style>
              :root {
                color-scheme: light dark;
                --bg: #f3f5f9; --card: #ffffff; --border: rgba(15,23,42,0.08);
                --text: #0f172a; --muted: #526071; --blue: #007aff; --green: #28b446;
              }
              @media (prefers-color-scheme: dark) {
                :root {
                  --bg: #0c0e12; --card: #171b22; --border: rgba(255,255,255,0.09);
                  --text: #f5f7fa; --muted: #98a2b3; --blue: #0a84ff; --green: #30d158;
                }
              }
              * { box-sizing: border-box; }
              body { margin: 0; font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif;
                     background: var(--bg); color: var(--text); padding: 20px 16px 40px; }
              .card { max-width: 460px; margin: 0 auto; background: var(--card); border: 1px solid var(--border);
                      border-radius: 22px; padding: 20px; box-shadow: 0 12px 32px rgba(0,0,0,0.08); }
              h1 { font-size: 19px; margin: 0 0 6px; word-break: break-word; }
              .sub { font-size: 13px; color: var(--muted); margin: 0 0 16px; }
              img { width: 100%; max-height: 360px; object-fit: contain; border-radius: 14px;
                    background: rgba(127,127,127,0.12); display: block; margin-bottom: 16px; }
              .btn { display: block; width: 100%; text-align: center; text-decoration: none;
                     padding: 14px 16px; border-radius: 14px; font-weight: 600; font-size: 15px;
                     background: var(--blue); color: #ffffff; }
              .tip { margin-top: 14px; font-size: 13px; line-height: 1.55; color: var(--muted); }
            </style>
            </head>
            <body>
              <div class="card">
                <h1>$safeTitle</h1>
                <p class="sub">Android 动态照片 / Motion Photo ($safeFilename)</p>
                <img src="photo" alt="Preview">
                <a class="btn" href="android.jpg" download="$safeFilename">下载动态照片 / Download Motion Photo</a>
                <p class="tip">
                  • 安卓手机：下载后在系统相册中即可直接播放动态效果。<br>
                  • iPhone / 电脑：可用 LivePhoto Receiver 或 LivePhoto Studio 转为 iPhone 实况照片。
                </p>
              </div>
            </body>
            </html>
        """.trimIndent()
    }

    fun uploadPage(): String = """
        <!DOCTYPE html>
        <html lang="zh-CN">
        <head>
        <meta charset="utf-8">
        <meta name="viewport" content="width=device-width,initial-scale=1,viewport-fit=cover">
        <title>发送到安卓相册 / Send to Android — LivePhoto Bridge</title>
        <style>
          :root {
            color-scheme: light dark;
            --bg: #f3f5f9; --card: #ffffff; --border: rgba(15,23,42,0.08);
            --text: #0f172a; --muted: #526071; --blue: #007aff; --ok: #28b446; --err: #e53935;
          }
          @media (prefers-color-scheme: dark) {
            :root {
              --bg: #0c0e12; --card: #171b22; --border: rgba(255,255,255,0.09);
              --text: #f5f7fa; --muted: #98a2b3; --blue: #0a84ff; --ok: #30d158; --err: #ff5252;
            }
          }
          * { box-sizing: border-box; }
          body { margin: 0; font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif;
                 background: var(--bg); color: var(--text); padding: 20px 16px 40px; }
          .card { max-width: 460px; margin: 0 auto; background: var(--card); border: 1px solid var(--border);
                  border-radius: 22px; padding: 20px; box-shadow: 0 12px 32px rgba(0,0,0,0.08); }
          h1 { font-size: 19px; margin: 0 0 6px; }
          .sub { font-size: 13px; color: var(--muted); margin: 0 0 16px; line-height: 1.5; }
          input[type=file] { width: 100%; margin-bottom: 14px; }
          button { width: 100%; border: 0; border-radius: 14px; padding: 14px 16px; font-size: 15px;
                   font-weight: 600; background: var(--blue); color: #fff; cursor: pointer; }
          button:disabled { opacity: 0.55; }
          #status { margin-top: 14px; font-size: 13px; line-height: 1.5; white-space: pre-wrap; }
          .ok { color: var(--ok); } .err { color: var(--err); }
        </style>
        </head>
        <body>
          <div class="card">
            <h1>发送动态照片到安卓 / Send to Android</h1>
            <p class="sub">选择 MVIMG_*.jpg 动态照片上传，将自动保存到安卓相册 DCIM/LivePhotoStudio。<br>
               Select Motion Photo (.jpg) files to save directly to the Android Gallery.</p>
            <input id="picker" type="file" accept="image/jpeg,.jpg,.jpeg" multiple>
            <button id="sendBtn" onclick="uploadFiles()">上传并保存到相册 / Upload</button>
            <div id="status"></div>
          </div>
          <script>
            async function uploadFiles() {
              const picker = document.getElementById('picker');
              const btn = document.getElementById('sendBtn');
              const status = document.getElementById('status');
              const files = Array.from(picker.files || []);
              if (!files.length) { status.className = 'err'; status.textContent = '请先选择文件 / Please select a file.'; return; }
              btn.disabled = true; status.className = '';
              let okCount = 0;
              for (const file of files) {
                status.textContent = '正在上传 / Uploading: ' + file.name + '...';
                try {
                  const res = await fetch('upload', {
                    method: 'POST',
                    headers: { 'X-Filename': encodeURIComponent(file.name), 'Content-Type': 'application/octet-stream' },
                    body: file
                  });
                  const text = await res.text();
                  if (!res.ok) throw new Error(text || ('HTTP ' + res.status));
                  okCount++;
                } catch (e) {
                  status.className = 'err';
                  status.textContent = '上传失败 / Failed: ' + e.message;
                  btn.disabled = false;
                  return;
                }
              }
              await fetch('done', { method: 'POST' }).catch(() => {});
              status.className = 'ok';
              status.textContent = '已完成，共保存 ' + okCount + ' 张到安卓相册 / Saved ' + okCount + ' photo(s).';
              btn.disabled = false;
            }
          </script>
        </body>
        </html>
    """.trimIndent()
}
