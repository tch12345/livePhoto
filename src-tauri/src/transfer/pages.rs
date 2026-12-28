use super::send::SharedPayload;

pub(super) fn escape_html(input: &str) -> String {
    input
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

pub(super) fn url_encode_component(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for byte in input.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

pub(super) fn render_mobile_page(payload: &SharedPayload, base_url: &str) -> String {
    let title = escape_html(&payload.title);
    let manifest_param = url_encode_component(&format!("{}/manifest.json", base_url));
    let app_link = format!("livephotostudio://import?manifest={manifest_param}");
    format!(
        r#"<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1,viewport-fit=cover">
<title>{title} — LivePhoto Studio</title>
<style>
  :root {{
    color-scheme: light dark;
    --bg: #f3f5f9;
    --card: #ffffff;
    --border: rgba(15, 23, 42, 0.08);
    --text: #0f172a;
    --muted: #526071;
    --preview-bg: #e7ecf3;
    --sec-bg: #eef2f7;
    --sec-text: #0f172a;
    --tip-bg: #f6f8fb;
    --blue: #007aff;
    --green: #28b446;
    --green-text: #ffffff;
    --shadow: 0 12px 32px rgba(15, 23, 42, 0.08);
  }}
  @media (prefers-color-scheme: dark) {{
    :root {{
      --bg: #0c0e12;
      --card: #171b22;
      --border: rgba(255, 255, 255, 0.08);
      --text: #f5f7fa;
      --muted: #98a2b3;
      --preview-bg: #090b0f;
      --sec-bg: #242a35;
      --sec-text: #f5f7fa;
      --tip-bg: #1e232d;
      --blue: #0a84ff;
      --green: #30d158;
      --green-text: #06170b;
      --shadow: 0 16px 38px rgba(0, 0, 0, 0.45);
    }}
  }}
  * {{ box-sizing: border-box; }}
  body {{
    margin: 0;
    font-family: -apple-system, BlinkMacSystemFont, "SF Pro Text", "Segoe UI", sans-serif;
    background: var(--bg);
    color: var(--text);
    padding: 20px 16px 40px;
    -webkit-font-smoothing: antialiased;
  }}
  .card {{
    max-width: 460px;
    margin: 0 auto;
    background: var(--card);
    border: 1px solid var(--border);
    border-radius: 22px;
    padding: 20px;
    box-shadow: var(--shadow);
  }}
  h1 {{ font-size: 19px; line-height: 1.3; margin: 0 0 4px; word-break: break-word; }}
  .sub {{ font-size: 13px; color: var(--muted); margin: 0 0 16px; }}
  .preview {{
    width: 100%;
    max-height: 360px;
    object-fit: contain;
    border-radius: 14px;
    background: var(--preview-bg);
    display: block;
    margin-bottom: 16px;
  }}
  .actions {{ display: flex; flex-direction: column; gap: 10px; }}
  .section {{ display: flex; flex-direction: column; gap: 10px; }}
  .btn {{
    display: flex;
    align-items: center;
    justify-content: center;
    width: 100%;
    min-height: 48px;
    text-align: center;
    text-decoration: none;
    padding: 12px 16px;
    border-radius: 13px;
    font-weight: 600;
    font-size: 15px;
    line-height: 1.3;
    transition: opacity 0.15s ease, transform 0.12s ease;
  }}
  .btn:active {{ transform: scale(0.985); opacity: 0.9; }}
  .btn-ios {{ background: var(--blue); color: #ffffff; }}
  .btn-android {{ background: var(--green); color: var(--green-text); }}
  .btn-sec {{ background: var(--sec-bg); color: var(--sec-text); font-size: 14px; }}
  .row {{ display: grid; grid-template-columns: 1fr 1fr; gap: 10px; }}
  .tip {{
    background: var(--tip-bg);
    border: 1px solid var(--border);
    border-radius: 14px;
    padding: 12px 14px;
    font-size: 13px;
    line-height: 1.55;
    color: var(--muted);
  }}
  .tip b {{ color: var(--text); }}
  .tip ol {{ margin: 6px 0 0; padding-left: 18px; }}
  .tip li {{ margin-bottom: 4px; }}
  .platform-ios .section-ios {{ order: 1; }}
  .platform-ios .tip-ios {{ order: 2; }}
  .platform-ios .section-android {{ order: 3; }}
  .platform-ios .tip-android {{ display: none; }}
  .platform-ios .btn-android {{ background: var(--sec-bg); color: var(--sec-text); font-weight: 500; }}
  .platform-android .section-android {{ order: 1; }}
  .platform-android .tip-android {{ order: 2; }}
  .platform-android .section-ios {{ order: 3; }}
  .platform-android .tip-ios {{ display: none; }}
  .platform-android .btn-ios {{ background: var(--sec-bg); color: var(--sec-text); font-weight: 500; }}
  details.advanced {{
    margin-top: 14px;
    border-top: 1px solid var(--border);
    padding-top: 12px;
  }}
  details.advanced summary {{
    cursor: pointer;
    font-size: 13px;
    font-weight: 600;
    color: var(--muted);
    list-style: none;
    display: flex;
    align-items: center;
    justify-content: space-between;
  }}
  details.advanced summary::-webkit-details-marker {{ display: none; }}
  details.advanced summary::after {{ content: "+"; font-size: 16px; }}
  details.advanced[open] summary::after {{ content: "−"; }}
  .adv-body {{ margin-top: 10px; display: flex; flex-direction: column; gap: 10px; }}
  .adv-note {{ font-size: 12px; line-height: 1.5; color: var(--muted); margin: 0; }}
</style>
</head>
<body>
  <main class="card">
    <h1>{title}</h1>
    <p class="sub">LivePhoto Studio · Wi-Fi Direct Transfer / 局域网无损直传</p>
    <img class="preview" src="photo?preview=1" alt="{title}">

    <div class="actions">
      <div class="section section-ios">
        <a class="btn btn-ios" href="video">Save Live Video (.mov) / 保存高清实况视频</a>
        <div class="row">
          <a class="btn btn-sec" href="photo">Save Cover Photo / 保存封面图</a>
          <a class="btn btn-sec" href="livephoto.zip">Download .pvt.zip / 下载实况包</a>
        </div>
      </div>

      <div class="section section-android">
        <a class="btn btn-android" href="android.jpg">Save Motion Photo (.jpg) to Gallery / 安卓直接保存动态照片</a>
      </div>

      <div class="tip tip-ios">
        <b>iPhone / iPad Quick Steps · iPhone 保存步骤</b>
        <ol>
          <li>Tap <b>Save Live Video (.mov)</b> above → tap <b>Download</b>, then open Downloads in Safari and choose <b>Save Video</b> (or download <b>.pvt.zip</b> to keep the full bundle in Files).<br>
          点击上方 <b>保存高清实况视频</b> → 选择「下载」，在 Safari 下载列表中点分享并「存储视频」（或下载 <b>.pvt.zip</b> 实况包保存到「文件」）。</li>
          <li>For 1-click native Live Photo import without a Mac, see the optional companion app under <b>Advanced</b> below.<br>
          如需无 Mac 一键原生写入相册实况，请展开下方「高级选项」中的可选接收端 App。</li>
        </ol>
      </div>

      <div class="tip tip-android">
        <b>Android · 安卓保存说明</b><br>
        Tap the green button to save a standard XMP Motion Photo directly to your gallery (no app required).<br>
        点击绿色按钮即可直接下载标准动态照片（无需装 App，相册直接播放）。
      </div>
    </div>

    <details class="advanced">
      <summary>Optional: Open in LivePhoto Receiver Companion App (requires Xcode install) / 可选：接收端 App（需 Xcode 安装）</summary>
      <div class="adv-body">
        <p class="adv-note">
          Only use this if you have compiled and installed the optional LivePhoto Receiver iOS companion app via Xcode. Without it installed, Safari will report an invalid address.<br>
          仅在您已通过 Xcode 安装可选的 LivePhoto Receiver 接收端 App 时点击；未安装时 Safari 会提示地址无效。
        </p>
        <a class="btn btn-sec" href="{app_link}">Open in LivePhoto Receiver / 用接收端 App 打开</a>
      </div>
    </details>
  </main>
  <script>
    (function () {{
      const isIOS = /iPhone|iPad|iPod/i.test(navigator.userAgent);
      const isAndroid = /Android/i.test(navigator.userAgent);
      if (isIOS) {{
        document.body.classList.add('platform-ios');
      }} else if (isAndroid) {{
        document.body.classList.add('platform-android');
      }}
    }})();
  </script>
</body>
</html>"#
    )
}

pub(super) fn render_android_mobile_page(payload: &SharedPayload) -> String {
    let title = escape_html(&payload.title);
    format!(
        r#"<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1,viewport-fit=cover">
<title>{title} — Android Motion Photo</title>
<style>
  :root {{ color-scheme: light dark; --bg:#f3f5f9; --card:#fff; --text:#0f172a; --muted:#526071; --border:rgba(15,23,42,.08); --green:#28b446; }}
  @media (prefers-color-scheme: dark) {{
    :root {{ --bg:#0c0e12; --card:#171b22; --text:#f5f7fa; --muted:#98a2b3; --border:rgba(255,255,255,.08); --green:#30d158; }}
  }}
  * {{ box-sizing:border-box; }}
  body {{ margin:0; font-family:-apple-system,BlinkMacSystemFont,"Segoe UI",Roboto,sans-serif; background:var(--bg); color:var(--text); padding:20px 16px 36px; }}
  .card {{ max-width:440px; margin:0 auto; background:var(--card); border:1px solid var(--border); border-radius:22px; padding:22px 20px; }}
  h1 {{ margin:0 0 4px; font-size:18px; word-break:break-word; }}
  .sub {{ margin:0 0 16px; font-size:13px; color:var(--muted); }}
  .preview {{ width:100%; max-height:360px; object-fit:contain; border-radius:14px; background:#090b0f; display:block; margin-bottom:16px; }}
  .btn {{ display:block; width:100%; text-align:center; text-decoration:none; padding:14px 16px; border-radius:14px; font-weight:600; font-size:15px; background:var(--green); color:#05210c; }}
  .note {{ margin:14px 0 0; font-size:12.5px; line-height:1.55; color:var(--muted); }}
</style>
</head>
<body>
  <main class="card">
    <h1>{title}</h1>
    <p class="sub">Android Motion Photo (GCamera XMP + MP4) · 安卓动态照片</p>
    <img class="preview" src="photo?preview=1" alt="{title}">
    <a class="btn" href="android.jpg">Save Android Motion Photo (.jpg) / 保存安卓动态照片</a>
    <p class="note">
      Tap the green button to save the Motion Photo directly to your Android phone. Open it in Gallery or Google Photos to play the motion.<br><br>
      点上方绿色按钮直接保存至安卓手机，在系统相册或 Google Photos 中打开即可播放动态效果（无需安装任何 App）。
    </p>
  </main>
</body>
</html>"#
    )
}

pub(super) fn render_upload_page() -> &'static str {
    r#"<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1,viewport-fit=cover">
<title>Send to Computer — LivePhoto Studio</title>
<style>
  :root {
    color-scheme: light dark;
    --bg: #f3f5f9;
    --card: #ffffff;
    --border: rgba(15, 23, 42, 0.08);
    --text: #0f172a;
    --muted: #526071;
    --panel: #f6f8fb;
    --blue: #007aff;
    --green: #28b446;
    --red: #d93025;
    --shadow: 0 12px 32px rgba(15, 23, 42, 0.08);
  }
  @media (prefers-color-scheme: dark) {
    :root {
      --bg: #0c0e12;
      --card: #171b22;
      --border: rgba(255, 255, 255, 0.08);
      --text: #f5f7fa;
      --muted: #98a2b3;
      --panel: #1f242e;
      --blue: #0a84ff;
      --green: #30d158;
      --red: #ff453a;
      --shadow: 0 16px 38px rgba(0, 0, 0, 0.45);
    }
  }
  * { box-sizing: border-box; }
  body {
    margin: 0;
    font-family: -apple-system, BlinkMacSystemFont, "SF Pro Text", "Segoe UI", sans-serif;
    background: var(--bg);
    color: var(--text);
    padding: 20px 16px 40px;
    -webkit-font-smoothing: antialiased;
  }
  .card {
    max-width: 460px;
    margin: 0 auto;
    background: var(--card);
    border: 1px solid var(--border);
    border-radius: 22px;
    padding: 22px 20px;
    box-shadow: var(--shadow);
  }
  h1 { font-size: 20px; margin: 0 0 6px; }
  .sub { font-size: 13px; color: var(--muted); margin: 0 0 18px; line-height: 1.5; }
  .picker {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 6px;
    width: 100%;
    min-height: 112px;
    padding: 18px;
    border-radius: 16px;
    background: var(--blue);
    color: #ffffff;
    font-weight: 600;
    font-size: 16px;
    text-align: center;
    cursor: pointer;
    user-select: none;
  }
  .picker small { font-weight: 400; font-size: 12px; opacity: 0.9; }
  .picker input { display: none; }
  .progress-wrap {
    display: none;
    margin-top: 16px;
    background: var(--panel);
    border: 1px solid var(--border);
    border-radius: 14px;
    padding: 12px 14px;
  }
  .progress-wrap.visible { display: block; }
  .status-text { font-size: 13px; font-weight: 600; margin-bottom: 8px; }
  .bar-track {
    width: 100%;
    height: 8px;
    border-radius: 999px;
    background: var(--border);
    overflow: hidden;
  }
  .bar-fill {
    height: 100%;
    width: 0%;
    background: var(--blue);
    border-radius: 999px;
    transition: width 0.25s ease;
  }
  .list { list-style: none; padding: 0; margin: 14px 0 0; display: flex; flex-direction: column; gap: 8px; }
  .item {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 10px;
    background: var(--panel);
    border: 1px solid var(--border);
    border-radius: 12px;
    padding: 10px 12px;
    font-size: 13px;
  }
  .item-name { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font-weight: 500; }
  .item-state { flex-shrink: 0; font-size: 12px; font-weight: 600; color: var(--muted); }
  .item-state.ok { color: var(--green); }
  .item-state.err { color: var(--red); }
</style>
</head>
<body>
  <main class="card">
    <h1>Send to Computer / 发送到电脑</h1>
    <p class="sub">
      Select one or more videos or Live Photo files (.mov, .mp4, .heic, .jpg) to upload directly over local Wi-Fi at original quality.<br>
      从相册选择一个或多个视频或实况照片文件，局域网原画质直传至电脑。
    </p>
    <label class="picker">
      <span>Choose Videos or Photos / 选择视频或照片</span>
      <small>Supports 4K MOV / MP4 / Android Motion Photo (.jpg)</small>
      <input id="picker" type="file" accept="video/*,image/*,.mov,.mp4,.heic,.jpg" multiple>
    </label>
    <div style="margin-top:12px;padding:12px 14px;border-radius:14px;background:var(--panel);border:1px solid var(--border);font-size:12.5px;line-height:1.5;color:var(--muted);">
      <strong style="color:var(--text);">iPhone / iPad Tip · 苹果设备提示：</strong><br>
      Safari 会剥离实况照片里的视频，在网页里请直接选 <b>视频（MOV / MP4）</b>。<br>
      如需发送完整 <b>实况照片（.HEIC + .MOV）</b> 到电脑，请点下方按钮用本机 App 发送：<br>
      <a id="appUploadLink" href="" style="display:block;margin-top:10px;padding:10px 12px;border-radius:10px;background:var(--blue);color:#fff;text-decoration:none;text-align:center;font-weight:600;">在 LivePhoto Studio iOS/iPadOS App 中打开上传 / Open in App</a>
    </div>
    <div id="progressWrap" class="progress-wrap">
      <div id="statusText" class="status-text">Ready / 就绪</div>
      <div class="bar-track"><div id="barFill" class="bar-fill"></div></div>
    </div>
    <ul id="fileList" class="list"></ul>
  </main>
  <script>
    const picker = document.getElementById('picker');
    const progressWrap = document.getElementById('progressWrap');
    const statusText = document.getElementById('statusText');
    const barFill = document.getElementById('barFill');
    const fileList = document.getElementById('fileList');
    const appUploadLink = document.getElementById('appUploadLink');
    if (appUploadLink) {
      appUploadLink.href = 'livephotostudio://upload?url=' + encodeURIComponent(window.location.href);
    }

    function fmtBytes(n) {
      if (n < 1024) return n + ' B';
      if (n < 1024 * 1024) return (n / 1024).toFixed(1) + ' KB';
      if (n < 1024 * 1024 * 1024) return (n / (1024 * 1024)).toFixed(1) + ' MB';
      return (n / (1024 * 1024 * 1024)).toFixed(2) + ' GB';
    }

    picker.addEventListener('change', async () => {
      const files = Array.from(picker.files || []);
      if (!files.length) return;
      progressWrap.classList.add('visible');
      let done = 0;
      let failed = 0;

      for (let i = 0; i < files.length; i++) {
        const file = files[i];
        const li = document.createElement('li');
        li.className = 'item';
        const nameEl = document.createElement('span');
        nameEl.className = 'item-name';
        nameEl.textContent = file.name + ' (' + fmtBytes(file.size) + ')';
        const stateEl = document.createElement('span');
        stateEl.className = 'item-state';
        stateEl.textContent = 'Uploading… / 上传中…';
        li.appendChild(nameEl);
        li.appendChild(stateEl);
        fileList.prepend(li);

        statusText.textContent = `Uploading ${i + 1}/${files.length}: ${file.name}…`;
        barFill.style.width = Math.max(8, Math.round((i / files.length) * 100)) + '%';

        try {
          const res = await fetch('upload', {
            method: 'POST',
            headers: { 'X-Filename': encodeURIComponent(file.name) },
            body: file
          });
          if (!res.ok) throw new Error('HTTP ' + res.status);
          done++;
          stateEl.textContent = 'Sent ✓ / 已发送';
          stateEl.className = 'item-state ok';
        } catch (err) {
          failed++;
          stateEl.textContent = 'Failed / 失败';
          stateEl.className = 'item-state err';
        }
        barFill.style.width = Math.round(((i + 1) / files.length) * 100) + '%';
      }

      if (done > 0) {
        try { await fetch('done', { method: 'POST' }); } catch (_) {}
      }
      statusText.textContent = failed === 0
        ? `Uploaded ${done} file(s) ✓ / 已成功上传 ${done} 个文件`
        : `Uploaded ${done}, failed ${failed} / 成功 ${done}，失败 ${failed}`;
      picker.value = '';
    });
  </script>
</body>
</html>"#
}
