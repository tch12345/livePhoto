/* Demo data for looking at the page in a browser. It never runs inside the real app:
   `invokeCommand` in app.js calls it only when Tauri is absent. */

'use strict';

window.createMockBackend = (state) => {
  const mockStore = {
    history: [
      {
        id: 'demo-rec-1',
        asset_id: 'A7F2C91B-4E10-4D28-9B1A-84D2F019C812',
        created_at: '2026-12-24 14:20',
        source_name: 'Tokyo_Shibuya_Rain_4K60_HDR.mov',
        source_path: '/Users/demo/Movies/Tokyo_Shibuya_Rain_4K60_HDR.mov',
        image_path: '/Users/demo/Library/Application Support/LivePhotoStudio/outputs/demo-1.heic',
        video_path: '/Users/demo/Library/Application Support/LivePhotoStudio/outputs/demo-1.mov',
        pvt_path: '/Users/demo/Library/Application Support/LivePhotoStudio/outputs/demo-1.pvt',
        mode: 'passthrough',
        duration_sec: 2.4,
        width: 2160,
        height: 3840,
        fps: 60,
        wallpaper_ready: true,
        imported_to_photos: true,
        files_missing: false,
        source_missing: false,
      },
    ],
    settings: { schema_version: 1, export_dir: null, folder_name: 'name_first', default_export_dir: '/Users/demo/Pictures/LivePhoto Studio' },
    cache: { total_bytes: 46_400_000, imports_bytes: 45_300_000, staging_bytes: 1_100_000, file_count: 4 },
    devices: [
      {
        id: '00008140-001A45283C84001C',
        name: 'iPhone 16 Pro',
        model: 'iPhone',
        connection: 'USB',
        serial: '00008140-001A45283C84001C',
        vendor_id: '0x05ac',
        product_id: '0x12a8',
        ios_version: '18.3',
        marketing_name: 'iPhone 16 Pro',
      },
    ],
    iphoneVideos: [
      {
        id: 'IMG_4821.MOV',
        name: 'IMG_4821.MOV',
        size_bytes: 28_400_000,
        duration_sec: 4.2,
        created_at: '2026-12-24T13:15:00Z',
        device_name: 'iPhone 16 Pro',
      },
      {
        id: 'IMG_4819.MOV',
        name: 'IMG_4819.MOV',
        size_bytes: 16_900_000,
        duration_sec: 2.8,
        created_at: '2026-12-23T19:42:00Z',
        device_name: 'iPhone 16 Pro',
      },
    ],
  };

  function renderMockFrameDataUrl(timeSec) {
    const canvas = document.createElement('canvas');
    canvas.width = 540;
    canvas.height = 960;
    const ctx = canvas.getContext('2d');
    const shift = (timeSec % 6) / 6;

    const grad = ctx.createLinearGradient(0, 0, 540, 960);
    grad.addColorStop(0, `hsl(${215 + shift * 24}, 58%, 22%)`);
    grad.addColorStop(0.55, `hsl(${252 + shift * 20}, 48%, 34%)`);
    grad.addColorStop(1, `hsl(${28 + shift * 18}, 74%, 52%)`);
    ctx.fillStyle = grad;
    ctx.fillRect(0, 0, 540, 960);

    // Soft atmospheric orb that shifts gently with timeSec so scrubbing is visibly responsive
    const orbX = 270 + Math.sin(timeSec * 1.4) * 75;
    const orbY = 470 + Math.cos(timeSec * 1.1) * 48;
    const radial = ctx.createRadialGradient(orbX, orbY, 16, orbX, orbY, 220);
    radial.addColorStop(0, 'rgba(255, 224, 150, 0.72)');
    radial.addColorStop(0.5, 'rgba(255, 140, 120, 0.28)');
    radial.addColorStop(1, 'rgba(255, 140, 120, 0)');
    ctx.fillStyle = radial;
    ctx.fillRect(0, 0, 540, 960);

    // Horizon silhouette
    ctx.fillStyle = 'rgba(12, 14, 22, 0.65)';
    ctx.beginPath();
    ctx.moveTo(0, 720);
    ctx.quadraticCurveTo(160, 645 - Math.sin(timeSec) * 10, 320, 700);
    ctx.quadraticCurveTo(440, 738, 540, 678);
    ctx.lineTo(540, 960);
    ctx.lineTo(0, 960);
    ctx.closePath();
    ctx.fill();

    ctx.fillStyle = 'rgba(255, 255, 255, 0.78)';
    ctx.font = '600 18px -apple-system, BlinkMacSystemFont, sans-serif';
    ctx.fillText(`Demo Preview · t = ${timeSec.toFixed(2)}s`, 28, 922);

    return canvas.toDataURL('image/jpeg', 0.88);
  }

  // Mirrors crates/livephoto-core/src/wallpaper.rs, for previewing the UI in a browser only.
  function mockEvaluateWallpaper(source, startSec, durationSec, keyframeSec, edited = false, framed = edited, changesSpeed = false, keepOriginal = false, wakeFit = 'off', wakeTargetSec = 2.3) {
    const target = Math.max(1.5, Math.min(3.0, Number(wakeTargetSec) || 2.3));
    if (wakeFit === 'wake' || wakeFit === 'clip') {
      const coverFrame = Math.max(14, Math.round(target * 24) - 2);
      const outDur = wakeFit === 'wake' ? target : (durationSec > target + 0.01 ? target : durationSec);
      const outKf = wakeFit === 'wake'
        ? startSec + coverFrame / 24
        : startSec + Math.max(0, Math.min(outDur, (keyframeSec - startSec) / (durationSec / outDur)));
      const report = mockEvaluateWallpaper({ ...source, fps: 24 }, startSec, outDur, outKf, true, framed, false, false, 'off', target);
      const speed = wakeFit === 'wake'
        ? Math.max(1, Math.max(0, keyframeSec - startSec) / (14 / 24))
        : (outDur > 0 ? durationSec / outDur : 1);
      const status = speed > 8 ? 'fail' : speed > 4 ? 'warn' : 'pass';
      if (status === 'fail') report.score = Math.max(0, report.score - 40);
      else if (status === 'warn') report.score = Math.max(0, report.score - 15);
      report.checks.push({ id: 'condense', status });
      report.ready = !report.checks.some((c) => c.status === 'fail') && report.score >= 70;
      return report;
    }
    const long = Math.max(source.width, source.height);
    const limit = source.width * 4 < source.height * 3 ? 1920 : 2208;
    const tooLarge = !edited && long > limit;
    const scale = limit / long;
    const even = (side) => Math.round((side * scale) / 2) * 2;
    const adjustedFps = source.fps < 24 ? 30 : source.fps > 60.5 ? 60 : null;
    const tooHeavy = source.is_passthrough_compatible !== false && (Number(source.file_size_bytes) || 0) * 8 / source.duration_sec > 32e6;
    const resized = tooLarge && !keepOriginal;
    const autoFps = adjustedFps !== null && !keepOriginal;
    const metadata = edited
      ? { ...source, ...(framed ? { width: 884, height: 1920 } : long > limit ? { width: even(source.width), height: even(source.height) } : {}), fps: changesSpeed ? 60 : adjustedFps ?? source.fps, is_passthrough_compatible: true }
      : (resized || autoFps)
        ? {
            ...source,
            width: resized ? even(source.width) : source.width,
            height: resized ? even(source.height) : source.height,
            fps: adjustedFps ?? source.fps,
            is_passthrough_compatible: true,
          }
        : source;
    const duration = durationSec >= 1.5 && durationSec <= 3 ? 'pass'
      : durationSec >= 1 && durationSec <= 3.5 ? 'warn' : 'fail';
    const offset = keyframeSec - startSec;
    const kfInside = offset >= 0 && offset <= durationSec;
    const fpsStatus = metadata.fps >= 24 && metadata.fps <= 60.5 ? 'pass' : 'warn';
    const reasonId = edited ? 'edit' : resized ? 'resize' : autoFps ? 'autofix' : tooHeavy && !keepOriginal ? 'lighter' : 'codec';
    const checks = [
      { id: 'duration', status: duration },
      { id: reasonId, status: metadata.is_passthrough_compatible ? 'pass' : 'warn' },
      { id: 'fps', status: fpsStatus },
      { id: 'keyframe', status: kfInside ? 'pass' : 'fail' },
    ];
    let leadinPenalty = 0;
    if (kfInside) {
      const preFrames = offset * Math.max(1, metadata.fps);
      const leadinStatus = preFrames >= 13.5 ? 'pass' : preFrames >= 8 ? 'warn' : 'fail';
      leadinPenalty = leadinStatus === 'warn' ? 15 : 40;
      checks.push({ id: 'leadin', status: leadinStatus });
    }
    checks.push({ id: 'aspect', status: metadata.height >= metadata.width ? 'pass' : 'warn' });
    checks.push({ id: 'size', status: (tooLarge && keepOriginal) ? 'fail' : 'pass' });
    checks.push({ id: 'bitrate', status: tooHeavy && !edited && keepOriginal ? 'fail' : 'pass' });
    const fpsPenalty = metadata.fps > 60.5 ? 10 : 25;
    const penalty = { size: 50, bitrate: 50, duration: duration === 'warn' ? 15 : 40, codec: 10, fps: fpsPenalty, keyframe: 35, leadin: leadinPenalty, aspect: 0 };
    const score = checks.reduce((sum, c) => (c.status === 'pass' ? sum : sum - penalty[c.id]), 100);
    const recommended = Math.min(2.5, Math.max(0.5, metadata.duration_sec));
    return {
      ready: score >= 70 && checks.every((c) => c.status !== 'fail'),
      score: Math.max(0, score),
      recommended_start_sec: 0,
      recommended_duration_sec: recommended,
      recommended_keyframe_sec: recommended * 0.75,
      output_width: metadata.width,
      output_height: metadata.height,
      output_fps: metadata.fps,
      checks,
    };
  }

  // One transfer that goes well, step by step.
  let mockP2p = null;
  let mockDevices = [{ id: 'a1', name: 'iPhone', accepts_all: true }, { id: 'b2', name: 'Pixel 9 Pro', accepts_all: false }];
  function mockP2pStatus(transfer) {
    const digits = '482-913';
    if (transfer.device && transfer.step < 6) {
      transfer.step += 1;
      return { state: transfer.step < 4 ? 'waiting_for' : 'waiting_for_accept', device_name: transfer.device };
    }
    if (transfer.device) transfer.answer = true;
    if (transfer.isSending && transfer.answer === undefined) {
      transfer.step += 1;
      return transfer.step < 6
        ? { state: 'waiting', ticket: `lp-p2p:v1:${'Demo'.repeat(45)}`, expires_in_sec: 300 }
        : { state: 'pairing_request', device_name: 'iPhone', digits };
    }
    if (transfer.answer === false) return { state: 'failed', code: 'declined' };
    transfer.step += 1;
    if (!transfer.isSending && transfer.step < 6) return { state: 'waiting_for_sender', digits };
    transfer.done = (transfer.done || 0) + 0.2;
    const { count } = transfer;
    if (transfer.done > 1) return { state: 'completed', count };
    const item = Math.max(1, Math.ceil(transfer.done * count));
    return { state: 'transferring', bytes_done: transfer.done * 9e6, bytes_total: 9e6, item, count, link: 'direct' };
  }

  return async function mockCommand(cmd, args = {}) {
    await new Promise((r) => setTimeout(r, 120));
    switch (cmd) {
      case 'pick_video_file':
        return '/Users/demo/Movies/Kyoto_Evening_4K60_HDR.mov';
      case 'pick_video_files':
        return ['Kyoto_Evening.mov', 'Harbour_Walk.mp4', 'Cat_On_Roof.mov'].map((name) => `/Users/demo/Movies/${name}`);
      case 'pick_video_folder':
        return '/Users/demo/Movies';
      case 'list_videos':
        return { videos: args.paths.filter((path) => /\.(mov|mp4|m4v)$/i.test(path)), live_photos: 0 };
      case 'pick_live_photo_file':
        return '/Users/demo/Pictures/IMG_4821.HEIC';
      case 'pick_android_motion_photo':
        return '/Users/demo/Pictures/MVIMG_20260401_182000.jpg';
      case 'probe_video': {
        const path = args.path || '/Users/demo/Movies/Kyoto_Evening_4K60_HDR.mov';
        const fileName = path.split('/').pop() || 'Demo_Video.mov';
        const metadata = {
          path,
          file_name: fileName,
          file_size_bytes: 48_620_000,
          duration_sec: 8.5,
          width: 2160,
          height: 3840,
          fps: 60,
          codec: 'HEVC (hvc1)',
          is_passthrough_compatible: true,
          is_hdr: true,
          rotation_degrees: 0,
          has_audio: true,
        };
        const readiness = mockEvaluateWallpaper(metadata, 0, 2.4, 1.2);
        return { metadata, readiness, starting_settle: 0, has_date: true, has_place: true };
      }
      case 'evaluate_wallpaper':
        return mockEvaluateWallpaper(args.metadata, args.startSec, args.durationSec, args.keyframeSec, args.edited, args.framed, args.changesSpeed, args.keepOriginal, args.wakeFit, args.wakeTargetSec);
      case 'analyze_clip_motion':
        return { status: 'warn', total_frames: 150, frozen_frames: 19, jump_spikes: 0, penalty: 15, smoothed: { status: 'pass', penalty: 0, fps: 54.4 } };
      case 'export_from_live_photo':
        return { folder: '/Users/demo/Pictures/LivePhoto Studio/Demo', count: 38 };
      case 'pick_cover_picture':
        return null;
      case 'preview_playback':
        return args.path;
      case 'find_best_moment':
        return { start_sec: 4.25, duration_sec: 2.5, keyframe_sec: 6.1 };
      case 'extract_frame_preview':
        return {
          data_url: renderMockFrameDataUrl(args.timeSec ?? 0),
          actual_time_sec: args.timeSec ?? 0,
        };
      case 'convert_video': {
        const req = args.request;
        const assetId = crypto.randomUUID ? crypto.randomUUID().toUpperCase() : 'DEMO-ASSET-0001';
        const result = {
          asset_id: assetId,
          image_path: `/tmp/LivePhoto_${assetId.slice(0, 8)}.heic`,
          video_path: `/tmp/LivePhoto_${assetId.slice(0, 8)}.mov`,
          pvt_path: `/tmp/LivePhoto_${assetId.slice(0, 8)}.pvt`,
          mode: req.lossless_passthrough && !req.edit ? 'passthrough' : 'hevc',
          duration_sec: req.duration_sec,
          keyframe_offset_sec: Math.max(0, req.keyframe_sec - req.start_sec),
          width: req.edit ? 884 : state.readiness?.output_width || 1080,
          height: req.edit ? 1920 : state.readiness?.output_height || 1920,
          fps: state.metadata?.fps || 60,
          frame_count: Math.round(req.duration_sec * (state.metadata?.fps || 60)),
          dropped_frames: 0,
          copied_exactly: req.lossless_passthrough && !req.edit ? true : null,
        };
        const record = {
          id: `rec-${Date.now()}`,
          asset_id: assetId,
          created_at: new Date().toISOString().slice(0, 16).replace('T', ' '),
          source_name: state.metadata?.file_name || 'Demo_Video.mov',
          source_path: req.video_path,
          image_path: result.image_path,
          video_path: result.video_path,
          pvt_path: result.pvt_path,
          mode: result.mode,
          duration_sec: result.duration_sec,
          width: result.width,
          height: result.height,
          fps: result.fps,
          wallpaper_ready: state.readiness ? Boolean(state.readiness.ready) : true,
          wallpaper_score: state.readiness?.score ?? null,
          imported_to_photos: false,
          files_missing: false,
          source_missing: false,
        };
        mockStore.history.unshift(record);
        return { result, history_record: record };
      }
      case 'import_to_photos': {
        const found = mockStore.history.find((h) => h.asset_id === args.assetId);
        if (found) found.imported_to_photos = true;
        return {
          success: true,
          channel: 'photos_icloud',
        };
      }
      case 'airdrop_live_photo':
        return {
          success: true,
          channel: 'airdrop',
        };
      case 'get_platform_info': {
        const win = navigator.userAgent.includes('Windows');
        return {
          os: win ? 'windows' : 'macos',
          has_adb: false,
          icloud_photos_dir: win ? 'C:\\Users\\demo\\Pictures\\iCloud Photos\\Photos' : null,
        };
      }
      case 'start_phone_transfer':
        return {
          url: 'http://192.168.1.24:54321/demotoken/',
          manifest_url: 'http://192.168.1.24:54321/demotoken/manifest.json',
          host: '192.168.1.24',
          port: 54321,
          expires_in_sec: 600,
        };
      case 'stop_phone_transfer':
        return null;
      case 'get_phone_transfer_status':
        return { active: true, url: 'http://192.168.1.24:54321/demotoken/', downloads: 0 };
      case 'start_p2p_send':
      case 'start_p2p_receive':
        mockP2p = { isSending: cmd === 'start_p2p_send', count: args.items?.length || 1, step: 0, device: mockDevices.find((one) => one.id === args.deviceId)?.name };
        return null;
      case 'answer_p2p':
        if (mockP2p) mockP2p.answer = args.allow;
        return null;
      case 'stop_p2p':
        mockP2p = null;
        return null;
      case 'get_p2p_status':
        return mockP2p && mockP2pStatus(mockP2p);
      case 'list_p2p_devices':
        return mockDevices;
      case 'forget_p2p_device':
        mockDevices = mockDevices.filter((one) => one.id !== args.id);
        return mockDevices;
      case 'take_p2p_files':
        return { saved: [{ kind: 'video', name: 'Demo', history_record: null, path: '/Users/demo/Movies/demo.mov' }], problem: null };
      case 'set_p2p_accepts_all':
        mockDevices = mockDevices.map((one) => (one.id === args.id ? { ...one, accepts_all: args.acceptsAll } : one));
        return mockDevices;
      case 'open_p2p_inbox':
      case 'answer_p2p_inbox':
      case 'stop_p2p_inbox':
        return null;
      case 'start_phone_upload':
        return {
          url: 'http://192.168.1.24:54322/uploadtoken/',
          host: '192.168.1.24',
          port: 54322,
          expires_in_sec: 600,
          dest_dir: '/Users/demo/Library/Caches/com.livephotostudio.app/imports/demo',
        };
      case 'stop_phone_upload':
        return null;
      case 'get_phone_upload_status':
        return {
          active: true,
          url: 'http://192.168.1.24:54322/uploadtoken/',
          done: false,
          files: [],
        };
      case 'copy_to_icloud_photos':
        return {
          dest_dir: state.platform?.icloud_photos_dir || 'C:\\Users\\demo\\Pictures\\iCloud Photos\\Photos',
        };
      case 'push_to_android':
      case 'push_android_file':
        return { device_path: '/sdcard/DCIM/Camera/MVIMG_Demo.jpg', file_size_bytes: 1_850_000 };
      case 'start_android_file_transfer':
        return {
          url: 'http://192.168.1.24:54321/demoandroid/',
          manifest_url: 'http://192.168.1.24:54321/demoandroid/manifest.json',
          host: '192.168.1.24',
          port: 54321,
          expires_in_sec: 600,
        };
      case 'export_android_motion_photo':
      case 'convert_live_photo_to_android':
        return { output_path: '/Users/demo/Pictures/LivePhoto Studio/MVIMG_Demo.jpg', file_size_bytes: 1_850_000 };
      case 'convert_android_motion_photo_to_ios': {
        const assetId = crypto.randomUUID ? crypto.randomUUID().toUpperCase() : 'DEMO-AND2IOS-0001';
        const result = {
          asset_id: assetId,
          image_path: `/tmp/LivePhoto_${assetId.slice(0, 8)}.heic`,
          video_path: `/tmp/LivePhoto_${assetId.slice(0, 8)}.mov`,
          pvt_path: `/tmp/LivePhoto_${assetId.slice(0, 8)}.pvt`,
          mode: 'passthrough',
          duration_sec: 2.2,
          keyframe_offset_sec: 1.1,
          width: 1080,
          height: 1440,
          fps: 30,
          frame_count: 66,
          dropped_frames: 0,
        };
        const record = {
          id: `rec-${Date.now()}`,
          asset_id: assetId,
          created_at: new Date().toISOString().slice(0, 16).replace('T', ' '),
          source_name: (args.inputPath || 'MVIMG_Demo.jpg').split(/[\\/]/).pop(),
          source_path: result.video_path,
          image_path: result.image_path,
          video_path: result.video_path,
          pvt_path: result.pvt_path,
          mode: result.mode,
          duration_sec: result.duration_sec,
          width: result.width,
          height: result.height,
          fps: result.fps,
          wallpaper_ready: true,
          imported_to_photos: false,
          files_missing: false,
          source_missing: false,
        };
        mockStore.history.unshift(record);
        return { result, history_record: record };
      }
      case 'reveal_in_finder':
        return {
          success: true,
          channel: 'finder',
        };
      case 'open_photos_app':
        return null;
      case 'open_image_capture_app':
        return null;
      case 'check_permissions':
        return { photos: 'authorized', photos_ready: true, requires_gate: false };
      case 'request_photos_permission':
        return { photos: 'authorized', photos_ready: true, requires_gate: false };
      case 'open_privacy_settings':
        return { success: true, channel: 'settings' };
      case 'list_connected_iphones':
        return [...mockStore.devices];
      case 'list_iphone_videos':
        return [...mockStore.iphoneVideos];
      case 'pull_iphone_video':
        return { local_path: `/Users/demo/Movies/${args.itemName || 'IMG_4821.MOV'}` };
      case 'get_history':
        return [...mockStore.history];
      case 'delete_history_record':
        mockStore.history = mockStore.history.filter((r) => r.id !== args.id);
        return [...mockStore.history];
      case 'get_history_thumbnail':
        return renderMockFrameDataUrl(1);
      case 'get_settings':
        return { ...mockStore.settings };
      case 'pick_export_dir':
        mockStore.settings.export_dir = '/Users/demo/Desktop/Live Photos';
        return mockStore.settings.export_dir;
      case 'take_opened_files':
        return [];
      case 'check_for_update':
        return { current: '0.8.0', newer: null };
      case 'open_download_page':
        return null;
      case 'set_check_updates':
        mockStore.settings.check_updates = args.enabled;
        return null;
      case 'set_folder_name':
        mockStore.settings.folder_name = args.naming;
        return { ...mockStore.settings };
      case 'reset_export_dir':
        mockStore.settings.export_dir = null;
        return { ...mockStore.settings };
      case 'get_cache_summary':
        return { ...mockStore.cache };
      case 'clear_cache':
        mockStore.cache = { total_bytes: 0, imports_bytes: 0, staging_bytes: 0, file_count: 0 };
        return { ...mockStore.cache };
      case 'audit_live_photo':
        return {
          can_enable_settling: true,
          score: 100,
          mov_path: args.inputPath || '/tmp/LivePhoto_DEMO.mov',
          still_path: '/tmp/LivePhoto_DEMO.heic',
          width: 1080,
          height: 1920,
          fps: 60,
          duration_sec: 2.4,
          mvhd_timescale: 600,
          mov_asset_id: 'A7F2C91B-4E10-4D28-9B1A-84D2F019C812',
          still_asset_id: 'A7F2C91B-4E10-4D28-9B1A-84D2F019C812',
          still_time_sec: 1.8,
          timing_delta_ns: 0,
          pre_cover_frames: 108,
          total_frames: 144,
          hidden_preroll_frames: 0,
          flags: [
            { id: 'invalid_time_range', flag_name: 'settlingEffectInvalidTimeRange', is_apple: true, value: 0, status: 'pass', measured: 'elst [1080..1081]/600 covers frame PTS 1.800000s (delta 0 ns)', expected: 'still-image-time elst strictly covers exact cover frame PTS' },
            { id: 'keyframe_oob', flag_name: 'settlingEffectLivePhotoKeyFrameTimeOutOfBoundFailure', is_apple: true, value: 0, status: 'pass', measured: '1.800s within [0.000s, 2.400s]', expected: 'Within movie duration' },
            { id: 'frc_leadin', flag_name: 'settlingEffectFRCGatingFailure', is_apple: true, value: 0, status: 'pass', measured: '108 frames before cover', expected: '>= 14 frames before cover' },
            { id: 'metadata_integrity', flag_name: 'settlingEffectMetadataIntegrityFailure', is_apple: true, value: 0, status: 'pass', measured: 'All 3 Lock Screen atoms present · UUID matched', expected: 'All 3 QuickTime atoms + matching EXIF MakerApple[17]' },
            { id: 'resolution_gating', flag_name: 'appResolutionLimit', is_apple: false, value: 0, status: 'pass', measured: '1080x1920', expected: 'longest side <= 1920 for this shape' },
            { id: 'bitrate_gating', flag_name: 'appDataRateLimit', is_apple: false, value: 0, status: 'pass', measured: '24.0 Mbit/s', expected: '<= 32 Mbit/s' },
            { id: 'duration_gating', flag_name: 'appDurationRange', is_apple: false, value: 0, status: 'pass', measured: '2.40s', expected: '1.50s..3.00s' },
            { id: 'fps_gating', flag_name: 'appFrameRateRange', is_apple: false, value: 0, status: 'pass', measured: '60.00 fps (0 hidden pre-roll)', expected: '24..60 fps' },
            { id: 'video_quality_gating', flag_name: 'settlingEffectVideoQualityGatingFailure', is_apple: true, value: 0, status: 'pass', measured: '0 frozen, 0 hard cuts / 144 frames', expected: 'Continuous smooth motion' },
            { id: 'timestamp_integrity', flag_name: 'appCreationDate', is_apple: false, value: 0, status: 'pass', measured: 'mvhd=3881000000 · EXIF 2026:12:26 15:00:00', expected: 'Valid non-1979 creation timestamp' },
          ],
          apple_status_dump: 'attributes = {\n    settlingEffectStatus = {\n        settlingEffectInvalidTimeRange = 0;\n        settlingEffectLivePhotoKeyFrameTimeOutOfBoundFailure = 0;\n        settlingEffectFRCGatingFailure = 0;\n        settlingEffectMetadataIntegrityFailure = 0;\n        settlingEffectVideoQualityGatingFailure = 0;\n    };\n    appChecks = {\n        appResolutionLimit = 0;\n        appDurationRange = 0;\n        appFrameRateRange = 0;\n        appCreationDate = 0;\n    };\n    canEnableSettlingEffect = YES;\n};',
        };
      case 'send_via_bluetooth':
        return { success: true, channel: 'bluetooth_android' };
      case 'get_audio_waveform': {
        const count = Math.max(16, Math.min(360, Number(args.buckets) || 140));
        return Array.from({ length: count }, (_, i) => {
          const t = i / count;
          const wave = 0.25 + 0.45 * Math.abs(Math.sin(t * Math.PI * 7.5)) + 0.25 * Math.abs(Math.cos(t * Math.PI * 19));
          return Math.min(1, Number(wave.toFixed(3)));
        });
      }
      default:
        throw new Error(`Unknown command: ${cmd}`);
    }
  };
};
