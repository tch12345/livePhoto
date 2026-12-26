/* ==========================================================================
   LivePhoto Studio — Frontend Controller (Vanilla ES2022, Zero Build Step)
   Integrates with Tauri v2 IPC + graceful browser mock fallback.
   ========================================================================== */

(() => {
  'use strict';

  const { t } = I18n;

  const VIEWS = ['studio', 'library', 'audit', 'devices'];

  const DEVICE_POLL_MS = 4000;

  // Same shape as `ClipEdit::CANVAS` in models.rs, so the preview shows what will be exported.
  const PHONE_SHAPE = 884 / 1920;
  const MAX_ZOOM = 3;
  const NO_EDIT = Object.freeze({ zoom: 1, offsetX: 0, offsetY: 0, blurredBackground: true, settle: 0 });

  const VIDEO_EXTENSIONS = new Set(['mov', 'mp4', 'm4v']);

  // =========================================================================
  // Tauri v2 IPC Bridge with Graceful Mock Fallback
  // =========================================================================

  const isTauri = () => Boolean(window.__TAURI__?.core?.invoke);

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
    settings: { schema_version: 1, export_dir: null, default_export_dir: '/Users/demo/Pictures/LivePhoto Studio' },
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
  function mockEvaluateWallpaper(source, startSec, durationSec, keyframeSec, edited = false, keepOriginal = false) {
    const long = Math.max(source.width, source.height);
    const short = Math.min(source.width, source.height);
    const tooLarge = !edited && (long > 1920 || short > 1440);
    const scale = Math.min(1920 / long, 1440 / short);
    const even = (side) => Math.round((side * scale) / 2) * 2;
    const adjustedFps = source.fps < 24 ? 30 : source.fps > 60.5 ? 60 : null;
    const resized = tooLarge && !keepOriginal;
    const autoFps = adjustedFps !== null && !keepOriginal;
    const metadata = edited
      ? { ...source, width: 884, height: 1920, fps: adjustedFps ?? source.fps, is_passthrough_compatible: true }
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
    const reasonId = edited ? 'edit' : resized ? 'resize' : autoFps ? 'autofix' : 'codec';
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
    const fpsPenalty = metadata.fps > 60.5 ? 10 : 25;
    const penalty = { size: 50, duration: duration === 'warn' ? 15 : 40, codec: 10, fps: fpsPenalty, keyframe: 35, leadin: leadinPenalty, aspect: 0 };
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

  async function invokeCommand(cmd, args = {}) {
    if (isTauri()) {
      return window.__TAURI__.core.invoke(cmd, args);
    }

    // Graceful browser mock mode for UI preview outside Tauri
    await new Promise((r) => setTimeout(r, 120));
    switch (cmd) {
      case 'pick_video_file':
        return '/Users/demo/Movies/Kyoto_Evening_4K60_HDR.mov';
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
        return { metadata, readiness };
      }
      case 'evaluate_wallpaper':
        return mockEvaluateWallpaper(args.metadata, args.startSec, args.durationSec, args.keyframeSec, args.edited, args.keepOriginal);
      case 'analyze_clip_motion':
        return { status: 'pass', total_frames: 72, frozen_frames: 0, jump_spikes: 0 };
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
          width: state.readiness?.output_width || 1080,
          height: state.readiness?.output_height || 1920,
          fps: state.metadata?.fps || 60,
          frame_count: Math.round(req.duration_sec * (state.metadata?.fps || 60)),
          dropped_frames: 0,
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
          wallpaper_ready: Boolean(state.readiness?.ready),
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
            { id: 'invalid_time_range', flag_name: 'settlingEffectInvalidTimeRange', value: 0, status: 'pass', measured: 'elst [1080..1081]/600 covers frame PTS 1.800000s (delta 0 ns)', expected: 'still-image-time elst strictly covers exact cover frame PTS' },
            { id: 'keyframe_oob', flag_name: 'settlingEffectLivePhotoKeyFrameTimeOutOfBound', value: 0, status: 'pass', measured: '1.800s within [0.000s, 2.400s]', expected: 'Within movie duration' },
            { id: 'frc_leadin', flag_name: 'settlingEffectFRCLeadInInsufficient', value: 0, status: 'pass', measured: '108 frames before cover', expected: '>= 14 frames before cover' },
            { id: 'metadata_integrity', flag_name: 'settlingEffectMetadataIntegrityFailure', value: 0, status: 'pass', measured: 'All 3 Lock Screen atoms present · UUID matched', expected: 'All 3 QuickTime atoms + matching EXIF MakerApple[17]' },
            { id: 'resolution_gating', flag_name: 'settlingEffectResolutionGatingFailure', value: 0, status: 'pass', measured: '1080x1920', expected: 'max <= 1920 and min <= 1440' },
            { id: 'duration_gating', flag_name: 'settlingEffectDurationGatingFailure', value: 0, status: 'pass', measured: '2.40s', expected: '1.50s..3.00s' },
            { id: 'fps_gating', flag_name: 'settlingEffectFPSGatingFailure', value: 0, status: 'pass', measured: '60.00 fps (0 hidden pre-roll)', expected: '24..60 fps' },
            { id: 'video_quality_gating', flag_name: 'settlingEffectVideoQualityGatingFailure', value: 0, status: 'pass', measured: '0 frozen, 0 hard cuts / 144 frames', expected: 'Continuous smooth motion' },
            { id: 'timestamp_integrity', flag_name: 'settlingEffectTimestampIntegrity', value: 0, status: 'pass', measured: 'mvhd=3881000000 · EXIF 2026:12:26 15:00:00', expected: 'Valid non-1979 creation timestamp' },
          ],
          apple_status_dump: 'attributes = {\n    settlingEffectStatus = {\n        settlingEffectInvalidTimeRange = 0;\n        settlingEffectLivePhotoKeyFrameTimeOutOfBound = 0;\n        settlingEffectFRCLeadInInsufficient = 0;\n        settlingEffectMetadataIntegrityFailure = 0;\n        settlingEffectResolutionGatingFailure = 0;\n        settlingEffectDurationGatingFailure = 0;\n        settlingEffectFPSGatingFailure = 0;\n        settlingEffectVideoQualityGatingFailure = 0;\n        settlingEffectTimestampIntegrity = 0;\n    };\n};\ncanEnableSettling = YES;\nscore = 100/100;',
        };
      case 'send_via_bluetooth':
        return { success: true, channel: 'bluetooth_android' };
      default:
        throw new Error(`Unknown command: ${cmd}`);
    }
  }

  // =========================================================================
  // Application State
  // =========================================================================

  const state = {
    view: 'studio',
    platform: { os: 'macos', has_adb: false, icloud_photos_dir: null },
    metadata: null,
    readiness: null,
    motion: null,
    motionScanning: false,
    motionReqId: 0,
    startSec: 0,
    durationSec: 2.4,
    keyframeSec: 1.2,
    losslessPassthrough: true,
    previewMode: 'original', // 'original' | 'iphone' | 'ipad'
    lockscreenMode: false,
    dockTab: 'timeline',
    activeFramingPreset: null,
    collageSlots: [null, null], // Video 2 & Video 3: { path, name, thumbUrl }
    fullscreenOpen: false,
    fullscreenHudVisible: true,
    auditReport: null,
    auditLoading: false,
    edit: { ...NO_EDIT },
    isConverting: false,
    lastResult: null,
    lastResultReady: false,
    lastResultScore: null,
    history: [],
    historyQuery: '',
    thumbnails: new Map(), // history ID -> data URL, or null when it could not be read
    settings: null,
    cache: null,
    isClearingCache: false,
    devices: [],
    frameReqId: 0,
    iphoneVideos: [],
    isLoadingIphoneVideos: false,
    pullingVideoId: null,
    permissionStatus: null,
    permissionBypassed: false,
    evalReqId: 0,
    autoAdjustSnapshot: null,
    autoAdjustChanges: [],
    transferMode: null,
    transferAndroidPath: null,
    transferInfo: null,
    transferDownloads: 0,
    uploadFilesCount: 0,
    transferHandledUpload: false,
    transferPollTimer: null,
  };

  // =========================================================================
  // DOM References
  // =========================================================================

  const $ = (id) => document.getElementById(id);

  const dom = {
    languageSelect: $('language-select'),
    navItems: document.querySelectorAll('.nav-item'),
    navHistoryCount: $('nav-history-count'),
    navDeviceDot: $('nav-device-dot'),

    viewTitle: $('view-title'),
    titleFilePill: $('title-file-pill'),
    librarySearchWrap: $('library-search-wrap'),
    librarySearchInput: $('library-search-input'),
    titleDevicePill: $('title-device-pill'),
    titleDeviceDot: $('title-device-dot'),
    titleDeviceText: $('title-device-text'),
    titleActionClose: $('title-action-close'),
    titleActionOpen: $('title-action-open'),
    titleActionRefresh: $('title-action-refresh'),

    views: {
      studio: $('view-studio'),
      library: $('view-library'),
      audit: $('view-audit'),
      devices: $('view-devices'),
    },

    studioEmpty: $('studio-empty'),
    studioDropzone: $('studio-dropzone'),
    btnEmptyOpen: $('btn-empty-open'),
    btnEmptyUploadPhone: $('btn-empty-upload-phone'),
    btnEmptyIosToAndroid: $('btn-empty-ios-to-android'),
    btnEmptyAndroidToIos: $('btn-empty-android-to-ios'),
    studioWorkspace: $('studio-workspace'),

    stageTimecode: $('stage-timecode'),
    btnModeOriginal: $('btn-mode-original'),
    btnModeLockscreen: $('btn-mode-lockscreen'),
    btnModeIpad: $('btn-mode-ipad'),
    btnModeFoldable: $('btn-mode-foldable'),
    btnFullscreenInspect: $('btn-fullscreen-inspect'),
    previewMediaWrap: $('preview-media-wrap'),
    previewImage: $('preview-image'),
    previewBackdrop: $('preview-backdrop'),
    previewVideo: $('preview-video'),
    collageStage: $('collage-stage'),
    btnPlayPreview: $('btn-play-preview'),
    previewLoading: $('preview-loading'),
    lockscreenOverlay: $('lockscreen-overlay'),
    lsDate: $('ls-date'),
    lsTime: $('ls-time'),

    valStartSec: $('val-start-sec'),
    valDurationSec: $('val-duration-sec'),
    valDurationTag: $('val-duration-tag'),
    valKeyframeSec: $('val-keyframe-sec'),
    valTotalDuration: $('val-total-duration'),
    btnApplyRecommended: $('btn-apply-recommended'),

    timelineTrack: $('timeline-track'),
    timelineClip: $('timeline-clip'),
    handleStart: $('handle-start'),
    handleEnd: $('handle-end'),
    handleKeyframe: $('handle-keyframe'),
    rangeStart: $('range-start'),
    rangeDuration: $('range-duration'),
    rangeKeyframe: $('range-keyframe'),

    specBadges: $('spec-badges'),
    specResolution: $('spec-resolution'),
    specFps: $('spec-fps'),
    specCodec: $('spec-codec'),
    specSize: $('spec-size'),

    readinessScore: $('readiness-score'),
    passVerdictBanner: $('pass-verdict-banner'),
    passVerdictIcon: $('pass-verdict-icon'),
    passVerdictTitle: $('pass-verdict-title'),
    passVerdictHint: $('pass-verdict-hint'),
    verdictIosPill: $('verdict-ios-pill'),
    verdictAndroidPill: $('verdict-android-pill'),
    iosConditionsList: $('ios-conditions-list'),
    screenFitCategories: $('screen-fit-categories'),
    btnFitForIphone: $('btn-fit-for-iphone'),
    readinessSummary: $('readiness-summary'),
    readinessChecks: $('readiness-checks'),
    autofixBar: $('autofix-bar'),
    btnAutoWallpaper: $('btn-auto-wallpaper'),
    autofixSummary: $('autofix-summary'),
    autofixList: $('autofix-list'),
    btnAutofixReset: $('btn-autofix-reset'),

    btnAdjustReset: $('btn-adjust-reset'),
    dockTabs: document.querySelectorAll('[data-dock-tab]'),
    dockPanes: document.querySelectorAll('[data-dock-pane]'),
    dockCollageBadge: $('dock-collage-badge'),
    collageSlot0: $('collage-slot-0'),
    collageThumb0: $('collage-thumb-0'),
    collageName0: $('collage-name-0'),
    collageSlot1: $('collage-slot-1'),
    collageThumb1: $('collage-thumb-1'),
    collageName1: $('collage-name-1'),
    btnCollagePick1: $('btn-collage-pick-1'),
    btnCollageRemove1: $('btn-collage-remove-1'),
    collageSlot2: $('collage-slot-2'),
    collageThumb2: $('collage-thumb-2'),
    collageName2: $('collage-name-2'),
    btnCollagePick2: $('btn-collage-pick-2'),
    btnCollageRemove2: $('btn-collage-remove-2'),
    btnCollageClear: $('btn-collage-clear'),
    framingPresetButtons: document.querySelectorAll('[data-frame-preset]'),
    btnCtaVerdict: $('btn-cta-verdict'),
    ctaVerdictDot: $('cta-verdict-dot'),
    ctaVerdictText: $('cta-verdict-text'),
    ctaVerdictScore: $('cta-verdict-score'),
    btnAdjustFill: $('btn-adjust-fill'),
    btnAdjustFit: $('btn-adjust-fit'),
    rangeZoom: $('range-zoom'),
    valZoom: $('val-zoom'),
    adjustBackgroundRow: $('adjust-background-row'),
    btnBackgroundBlur: $('btn-background-blur'),
    btnBackgroundBlack: $('btn-background-black'),
    rangeSettle: $('range-settle'),
    valSettle: $('val-settle'),
    motionXyPad: $('motion-xy-pad'),
    xypadReadout: $('xypad-readout'),
    xypadSafeZone: $('xypad-safe-zone'),
    xypadCurvePath: $('xypad-curve-path'),
    xypadCrossX: $('xypad-cross-x'),
    xypadCrossY: $('xypad-cross-y'),
    xypadPuck: $('xypad-puck'),
    btnXypadOriginal: $('btn-xypad-original'),
    btnXypadSmooth: $('btn-xypad-smooth'),
    btnXypadCinema: $('btn-xypad-cinema'),
    adjustNote: $('adjust-note'),

    togglePassthrough: $('toggle-passthrough'),
    btnConvert: $('btn-convert'),
    btnConvertLabel: $('btn-convert-label'),

    deliverySection: $('delivery-section'),
    resultVerdictPill: $('result-verdict-pill'),
    resultMeta: $('result-meta'),
    resultWarning: $('result-warning'),
    wallpaperWarning: $('wallpaper-warning'),
    wallpaperWarningTitle: $('wallpaper-warning-title'),
    wallpaperWarningText: $('wallpaper-warning-text'),
    btnFixWallpaper: $('btn-fix-wallpaper'),
    btnSendPhone: $('btn-send-phone'),
    btnAuditResult: $('btn-audit-result'),
    btnSendBluetooth: $('btn-send-bluetooth'),
    btnCopyIcloud: $('btn-copy-icloud'),
    btnPushAndroid: $('btn-push-android'),
    btnExportAndroid: $('btn-export-android'),
    btnImportPhotos: $('btn-import-photos'),
    btnAirdrop: $('btn-airdrop'),
    btnRevealFinder: $('btn-reveal-finder'),
    revealFinderTitle: $('reveal-finder-title'),
    revealFinderSub: $('reveal-finder-sub'),

    libraryEmpty: $('library-empty'),
    libraryList: $('library-list'),
    btnLibraryGotoStudio: $('btn-library-goto-studio'),

    btnAuditPick: $('btn-audit-pick'),
    btnAuditEmptyPick: $('btn-audit-empty-pick'),
    btnAuditLatest: $('btn-audit-latest'),
    btnAuditCopy: $('btn-audit-copy'),
    auditEmpty: $('audit-empty'),
    auditLoading: $('audit-loading'),
    auditReport: $('audit-report'),
    auditVerdictCard: $('audit-verdict-card'),
    auditSettlingBadge: $('audit-settling-badge'),
    auditFileName: $('audit-file-name'),
    auditFilePath: $('audit-file-path'),
    auditScorePill: $('audit-score-pill'),
    auditMetricsGrid: $('audit-metrics-grid'),
    auditFlagsList: $('audit-flags-list'),
    auditDumpPre: $('audit-dump-pre'),

    fullscreenModal: $('fullscreen-modal'),
    btnFsPlay: $('btn-fs-play'),
    fsTimecode: $('fs-timecode'),
    fsVerdictPill: $('fs-verdict-pill'),
    btnFsOriginal: $('btn-fs-original'),
    btnFsLockscreen: $('btn-fs-lockscreen'),
    btnFsIpad: $('btn-fs-ipad'),
    btnFsFoldable: $('btn-fs-foldable'),
    btnFsToggleHud: $('btn-fs-toggle-hud'),
    btnFsClose: $('btn-fs-close'),
    fsMediaWrap: $('fs-media-wrap'),
    fsBackdrop: $('fs-backdrop'),
    fsImage: $('fs-image'),
    fsVideo: $('fs-video'),
    fsCollageStage: $('fs-collage-stage'),
    fsLockscreenOverlay: $('fs-lockscreen-overlay'),
    fsLsDate: $('fs-ls-date'),
    fsLsTime: $('fs-ls-time'),
    fsHud: $('fs-hud'),
    fsHudSpecs: $('fs-hud-specs'),
    fsHudSummary: $('fs-hud-summary'),

    deviceList: $('device-list'),
    btnDevicesUploadPhone: $('btn-devices-upload-phone'),
    btnOpenPhotosApp: $('btn-open-photos-app'),
    btnOpenImageCapture: $('btn-open-image-capture'),
    labelOpenImageCapture: $('label-open-image-capture'),
    channelsTitle: $('channels-title'),
    channelsHint: $('channels-hint'),
    btnLoadIphoneVideos: $('btn-load-iphone-videos'),
    btnLoadIphoneVideosLabel: $('btn-load-iphone-videos-label'),
    iphoneVideoList: $('iphone-video-list'),

    permissionGate: $('permission-gate'),
    permissionDesc: $('permission-desc'),
    btnPermAllow: $('btn-perm-allow'),
    btnPermSettings: $('btn-perm-settings'),
    btnPermRecheck: $('btn-perm-recheck'),
    btnPermSkip: $('btn-perm-skip'),

    dragOverlay: $('drag-overlay'),
    btnShortcutsPopover: $('btn-shortcuts-popover'),
    shortcutsModal: $('shortcuts-modal'),
    btnSettings: $('btn-settings'),
    settingsModal: $('settings-modal'),
    btnCloseSettings: $('btn-close-settings'),
    settingsExportPath: $('settings-export-path'),
    btnChooseExport: $('btn-choose-export'),
    btnOpenExport: $('btn-open-export'),
    btnResetExport: $('btn-reset-export'),
    settingsCacheTotal: $('settings-cache-total'),
    settingsCacheImports: $('settings-cache-imports'),
    settingsCacheStaging: $('settings-cache-staging'),
    btnClearCache: $('btn-clear-cache'),
    transferModal: $('transfer-modal'),
    btnCloseTransfer: $('btn-close-transfer'),
    transferTitle: $('transfer-title'),
    transferSubtitle: $('transfer-subtitle'),
    transferQr: $('transfer-qr'),
    transferUrl: $('transfer-url'),
    btnCopyTransferUrl: $('btn-copy-transfer-url'),
    transferStatus: $('transfer-status'),
    transferAndroidActions: $('transfer-android-actions'),
    btnTransferPushAndroid: $('btn-transfer-push-android'),
    btnTransferReveal: $('btn-transfer-reveal'),
    transferTips: $('transfer-tips'),
    btnCloseShortcuts: $('btn-close-shortcuts'),
    toastContainer: $('toast-container'),
  };

  // =========================================================================
  // Utilities
  // =========================================================================

  function escapeHtml(str) {
    return String(str ?? '')
      .replaceAll('&', '&amp;')
      .replaceAll('<', '&lt;')
      .replaceAll('>', '&gt;')
      .replaceAll('"', '&quot;')
      .replaceAll("'", '&#39;');
  }

  function formatBytes(bytes) {
    if (!Number.isFinite(bytes) || bytes <= 0) return '—';
    const units = ['B', 'KB', 'MB', 'GB'];
    let val = bytes;
    let idx = 0;
    while (val >= 1024 && idx < units.length - 1) {
      val /= 1024;
      idx += 1;
    }
    return `${val.toFixed(idx >= 2 ? 1 : 0)} ${units[idx]}`;
  }

  function formatTimecode(sec) {
    const safe = Math.max(0, Number(sec) || 0);
    const mins = Math.floor(safe / 60);
    const rem = safe - mins * 60;
    const whole = Math.floor(rem);
    const hundredths = Math.floor((rem - whole) * 100);
    return `${String(mins).padStart(2, '0')}:${String(whole).padStart(2, '0')}.${String(hundredths).padStart(2, '0')}`;
  }

  function clamp(val, min, max) {
    return Math.min(Math.max(val, min), max);
  }

  function round2(val) {
    return Math.round(val * 100) / 100;
  }

  function debounce(fn, delayMs) {
    let timer = null;
    return (...args) => {
      if (timer) clearTimeout(timer);
      timer = setTimeout(() => fn(...args), delayMs);
    };
  }

  /** Turns { code, detail } from a Tauri command into a sentence in the current language. */
  function describeError(err) {
    console.error(err);
    const key = `problem.${err?.code}`;
    return I18n.has(key) ? t(key, { detail: err.detail }) : String(err?.message ?? err);
  }

  function showToast(message, type = 'info') {
    const el = document.createElement('div');
    el.className = `toast ${type}`;
    el.innerHTML = `<span class="toast-dot"></span><span>${escapeHtml(message)}</span>`;
    dom.toastContainer.appendChild(el);

    setTimeout(() => {
      el.classList.add('exiting');
      setTimeout(() => el.remove(), 220);
    }, 2800);
  }

  function updateLockScreenClock() {
    const now = new Date();
    const dateText = I18n.formatDate(now, { weekday: 'long', month: 'long', day: 'numeric' });
    const hh = String(now.getHours()).padStart(2, '0');
    const mm = String(now.getMinutes()).padStart(2, '0');
    const timeText = `${hh}:${mm}`;
    dom.lsDate.textContent = dateText;
    dom.lsTime.textContent = timeText;
    if (dom.fsLsDate) dom.fsLsDate.textContent = dateText;
    if (dom.fsLsTime) dom.fsLsTime.textContent = timeText;
  }

  // =========================================================================
  // Navigation & Top Bar Contextual Disclosure
  // =========================================================================

  function switchView(viewName) {
    if (!VIEWS.includes(viewName)) return;
    state.view = viewName;

    dom.navItems.forEach((btn) => {
      btn.classList.toggle('active', btn.dataset.view === viewName);
    });

    Object.entries(dom.views).forEach(([key, section]) => {
      const isTarget = key === viewName;
      section.hidden = !isTarget;
      section.classList.toggle('active', isTarget);
    });

    dom.viewTitle.textContent = t(`view.${viewName}`);
    updateTitleBarActions();

    if (viewName === 'library') {
      loadHistory();
    } else if (viewName === 'audit') {
      updateAuditToolbar();
    } else if (viewName === 'devices') {
      refreshDevices(false);
    }
  }

  function updateTitleBarActions() {
    const hasVideo = Boolean(state.metadata);

    dom.titleFilePill.hidden = !(state.view === 'studio' && hasVideo);
    if (hasVideo) {
      dom.titleFilePill.textContent = state.metadata.file_name;
      dom.titleFilePill.title = state.metadata.path;
    }

    dom.librarySearchWrap.hidden = state.view !== 'library';
    if (dom.titleActionClose) dom.titleActionClose.hidden = !(state.view === 'studio' && hasVideo);
    dom.titleActionOpen.hidden = !(state.view === 'studio' && hasVideo);
    dom.titleActionRefresh.hidden = state.view !== 'devices';
  }

  function closeCurrentVideo() {
    if (!state.metadata) return;
    closeFullscreenInspect();
    stopPreviewPlayback();
    state.metadata = null;
    state.readiness = null;
    state.motion = null;
    state.motionScanning = false;
    state.lastResult = null;
    state.lastResultReady = false;
    state.lastResultScore = null;
    state.autoAdjustSnapshot = null;
    state.autoAdjustChanges = [];
    state.activeFramingPreset = null;
    state.collageSlots = [null, null];
    state.edit = { ...NO_EDIT };
    dom.previewImage.removeAttribute('src');
    dom.previewBackdrop.removeAttribute('src');
    dom.previewVideo.removeAttribute('src');
    if (dom.collageStage) {
      dom.collageStage.hidden = true;
      dom.collageStage.innerHTML = '';
    }
    dom.deliverySection.hidden = true;
    dom.studioWorkspace.hidden = true;
    dom.studioEmpty.hidden = false;
    if (dom.btnCtaVerdict) dom.btnCtaVerdict.hidden = true;
    updateTitleBarActions();
    showToast(t('toast.videoClosed'), 'info');
  }

  function setDockTab(tabName) {
    const next = ['timeline', 'framing', 'curve'].includes(tabName) ? tabName : 'timeline';
    state.dockTab = next;
    dom.dockTabs?.forEach((btn) => {
      const active = btn.dataset.dockTab === next;
      btn.classList.toggle('active', active);
      btn.setAttribute('aria-selected', String(active));
    });
    dom.dockPanes?.forEach((pane) => {
      const active = pane.dataset.dockPane === next;
      pane.hidden = !active;
      pane.classList.toggle('active', active);
    });
    if (next === 'curve') {
      renderMotionXYPad();
    }
  }

  function activeCollagePaths() {
    return state.collageSlots.filter(Boolean).map((s) => s.path);
  }

  function renderCollageStage(container, mainThumbUrl) {
    if (!container) return;
    const extras = state.collageSlots.filter(Boolean);
    if (!state.metadata || extras.length === 0) {
      container.hidden = true;
      container.innerHTML = '';
      return;
    }
    const panels = [
      { path: state.metadata.path, thumbUrl: mainThumbUrl || dom.previewImage.src || '' },
      ...extras,
    ];
    container.hidden = false;
    container.innerHTML = panels.map((p, idx) => `
      <div class="collage-panel" data-collage-idx="${idx}">
        <img src="${escapeHtml(p.thumbUrl || '')}" alt="" draggable="false" />
        <video muted playsinline loop preload="auto" hidden></video>
      </div>
    `).join('');
  }

  function renderCollageUI() {
    const extras = activeCollagePaths();
    const hasCollage = extras.length > 0;
    if (dom.dockCollageBadge) {
      dom.dockCollageBadge.hidden = !hasCollage;
      dom.dockCollageBadge.textContent = String(1 + extras.length);
    }
    if (dom.btnCollageClear) dom.btnCollageClear.hidden = !hasCollage;
    if (dom.collageName0) {
      dom.collageName0.textContent = state.metadata?.file_name || '—';
    }
    if (dom.collageThumb0) {
      const src = dom.previewImage.src;
      dom.collageThumb0.hidden = !src;
      if (src) dom.collageThumb0.src = src;
    }

    [0, 1].forEach((idx) => {
      const slot = state.collageSlots[idx];
      const slotEl = idx === 0 ? dom.collageSlot1 : dom.collageSlot2;
      const thumbEl = idx === 0 ? dom.collageThumb1 : dom.collageThumb2;
      const nameEl = idx === 0 ? dom.collageName1 : dom.collageName2;
      const pickBtn = idx === 0 ? dom.btnCollagePick1 : dom.btnCollagePick2;
      const removeBtn = idx === 0 ? dom.btnCollageRemove1 : dom.btnCollageRemove2;
      if (!slotEl) return;
      slotEl.classList.toggle('filled', Boolean(slot));
      if (thumbEl) {
        thumbEl.hidden = !slot?.thumbUrl;
        if (slot?.thumbUrl) thumbEl.src = slot.thumbUrl;
      }
      if (nameEl) {
        nameEl.textContent = slot ? slot.name : t(idx === 0 ? 'collage.addSlot2' : 'collage.addSlot3');
      }
      if (pickBtn) {
        pickBtn.textContent = t(slot ? 'collage.replace' : 'collage.pick');
      }
      if (removeBtn) {
        removeBtn.hidden = !slot;
      }
    });

    renderCollageStage(dom.collageStage, dom.previewImage.src);
    if (state.fullscreenOpen) {
      renderCollageStage(dom.fsCollageStage, dom.previewImage.src);
    }
  }

  async function pickCollageVideo(slotIdx) {
    if (!state.metadata || state.isConverting) return;
    try {
      const selectedPath = await invokeCommand('pick_video_file', {
        title: t('empty.pickerTitle'),
        filterName: t('empty.pickerFilter'),
      });
      if (!selectedPath) return;
      const name = selectedPath.split(/[\\/]/).pop() || 'Video';
      let thumbUrl = '';
      try {
        const frame = await invokeCommand('extract_frame_preview', {
          path: selectedPath,
          timeSec: 0.5,
          maxWidth: 900,
        });
        thumbUrl = frame?.data_url || '';
      } catch (_) {}
      state.collageSlots[slotIdx] = { path: selectedPath, name, thumbUrl };
      state.activeFramingPreset = null;
      stopPreviewPlayback();
      discardLastResult();
      if (!state.lockscreenMode) setLockscreenMode(true);
      renderCollageUI();
      renderAdjust();
      debouncedEvaluateWallpaper();
      showToast(t('toast.collageAdded', { name }), 'success');
    } catch (err) {
      showToast(t('error.openVideo', { error: describeError(err) }), 'error');
    }
  }

  function removeCollageVideo(slotIdx) {
    if (!state.collageSlots[slotIdx]) return;
    state.collageSlots[slotIdx] = null;
    stopPreviewPlayback();
    discardLastResult();
    renderCollageUI();
    renderAdjust();
    debouncedEvaluateWallpaper();
  }

  function clearCollage() {
    if (activeCollagePaths().length === 0) return;
    state.collageSlots = [null, null];
    stopPreviewPlayback();
    discardLastResult();
    renderCollageUI();
    renderAdjust();
    debouncedEvaluateWallpaper();
    showToast(t('toast.collageCleared'), 'info');
  }

  // =========================================================================
  // Video Loading, Probing & Preview Extraction
  // =========================================================================

  async function openVideoDialog() {
    try {
      const selectedPath = await invokeCommand('pick_video_file', {
        title: t('empty.pickerTitle'),
        filterName: t('empty.pickerFilter'),
      });
      if (selectedPath) {
        await loadVideoPath(selectedPath);
      }
    } catch (err) {
      showToast(t('error.openVideo', { error: describeError(err) }), 'error');
    }
  }

  async function loadVideoPath(path) {
    if (!path) return;
    if (state.view !== 'studio') {
      switchView('studio');
    }

    try {
      dom.previewLoading.hidden = false;
      const response = await invokeCommand('probe_video', { path });
      const { metadata, readiness } = response;

      stopPreviewPlayback();
      state.metadata = metadata;
      state.readiness = readiness;
      state.motion = null;
      state.motionScanning = false;
      state.lastResult = null;
      state.lastResultReady = false;
      state.lastResultScore = null;
      state.autoAdjustSnapshot = null;
      state.autoAdjustChanges = [];
      state.activeFramingPreset = null;
      state.collageSlots = [null, null];
      // Too large or outside 24–60 fps: auto-adjusted unless the user asks to keep the original.
      state.losslessPassthrough = Boolean(metadata.is_passthrough_compatible)
        && !readiness.checks.some((check) => check.id === 'resize' || check.id === 'autofix');
      state.edit = { ...NO_EDIT };

      // Apply recommended clip window & keyframe from backend
      const total = Math.max(0.5, Number(metadata.duration_sec) || 0.5);
      const recStart = clamp(Number(readiness?.recommended_start_sec) || 0, 0, Math.max(0, total - 0.5));
      const maxDur = Math.min(3.0, total - recStart);
      const recDur = clamp(Number(readiness?.recommended_duration_sec) || Math.min(2.4, total), Math.min(0.5, total), Math.max(0.5, maxDur));
      const recKey = clamp(Number(readiness?.recommended_keyframe_sec) || recStart + recDur * 0.5, recStart, recStart + recDur);

      state.startSec = round2(recStart);
      state.durationSec = round2(recDur);
      state.keyframeSec = round2(recKey);

      dom.studioEmpty.hidden = true;
      dom.studioWorkspace.hidden = false;
      dom.deliverySection.hidden = true;

      updateTitleBarActions();
      renderSourceSpecs();
      renderReadiness();
      renderAdjust();
      syncTimelineUI();
      debouncedAnalyzeMotion();
      await requestFramePreview(state.keyframeSec);

      showToast(t('toast.loaded', { name: metadata.file_name }), 'success');
    } catch (err) {
      dom.previewLoading.hidden = true;
      showToast(t('error.readVideo', { error: describeError(err) }), 'error');
    }
  }

  async function requestFramePreview(timeSec) {
    if (!state.metadata) return;
    const reqId = ++state.frameReqId;
    dom.previewLoading.hidden = false;

    try {
      const res = await invokeCommand('extract_frame_preview', {
        path: state.metadata.path,
        timeSec,
        maxWidth: 1200,
      });
      if (reqId !== state.frameReqId) return;

      dom.previewImage.src = res.data_url;
      dom.previewBackdrop.src = res.data_url;
      dom.stageTimecode.textContent = formatTimecode(res.actual_time_sec ?? timeSec);
      renderCollageUI();
      if (state.fullscreenOpen) syncFullscreenPreview();
    } catch (err) {
      if (reqId === state.frameReqId) {
        showToast(t('error.extractFrame', { error: describeError(err) }), 'error');
      }
    } finally {
      if (reqId === state.frameReqId) {
        dom.previewLoading.hidden = true;
      }
    }
  }

  function stopPreviewPlayback() {
    dom.previewVideo.pause();
    dom.previewVideo.hidden = true;
    dom.collageStage?.querySelectorAll('video').forEach((v) => {
      v.pause();
      v.hidden = true;
    });
    dom.btnPlayPreview.classList.remove('playing');
  }

  /** Plays the selected clip once and settles on the cover frame, like a Live Photo. */
  async function playPreview() {
    if (!state.metadata || !isTauri()) return;
    if (dom.btnPlayPreview.classList.contains('playing')) {
      stopPreviewPlayback();
      return;
    }

    const extras = state.collageSlots.filter(Boolean);
    if (extras.length > 0 && dom.collageStage && !dom.collageStage.hidden) {
      const paths = [state.metadata.path, ...extras.map((s) => s.path)];
      const videos = Array.from(dom.collageStage.querySelectorAll('video'));
      const end = state.startSec + state.durationSec;
      try {
        await Promise.all(videos.map(async (v, idx) => {
          const src = window.__TAURI__.core.convertFileSrc(paths[idx]);
          if (v.src !== src) v.src = src;
          v.currentTime = idx === 0 ? state.startSec : 0;
          v.playbackRate = settleRate(0);
          await v.play();
          v.hidden = false;
        }));
        dom.btnPlayPreview.classList.add('playing');
      } catch (err) {
        if (err.name === 'AbortError') return;
        stopPreviewPlayback();
        showToast(t('error.playPreview'), 'error');
        return;
      }
      const primary = videos[0];
      const watchCollage = () => {
        if (!dom.btnPlayPreview.classList.contains('playing')) return;
        if (!primary || primary.ended || primary.currentTime >= end) {
          stopPreviewPlayback();
          return;
        }
        const rate = settleRate(primary.currentTime - state.startSec);
        videos.forEach((v) => { v.playbackRate = rate; });
        requestAnimationFrame(watchCollage);
      };
      watchCollage();
      return;
    }

    const video = dom.previewVideo;
    const src = window.__TAURI__.core.convertFileSrc(state.metadata.path);
    const end = state.startSec + state.durationSec;
    try {
      if (video.src !== src) video.src = src;
      video.currentTime = state.startSec;
      video.playbackRate = settleRate(0);
      await video.play();
      video.hidden = false;
      dom.btnPlayPreview.classList.add('playing');
    } catch (err) {
      if (err.name === 'AbortError') return; // stopped before it began
      console.error(err);
      stopPreviewPlayback();
      showToast(t('error.playPreview'), 'error');
      return;
    }
    const watch = () => {
      if (video.hidden) return;
      if (video.ended || video.currentTime >= end) {
        stopPreviewPlayback();
        return;
      }
      video.playbackRate = settleRate(video.currentTime - state.startSec);
      requestAnimationFrame(watch);
    };
    watch();
  }

  const debouncedFramePreview = debounce((timeSec) => {
    requestFramePreview(timeSec);
  }, 110);

  const debouncedEvaluateWallpaper = debounce(async () => {
    if (!state.metadata) return;
    const reqId = ++state.evalReqId;
    try {
      const readiness = await invokeCommand('evaluate_wallpaper', {
        metadata: state.metadata,
        startSec: state.startSec,
        durationSec: state.durationSec,
        keyframeSec: state.keyframeSec,
        edited: isEdited(),
        keepOriginal: state.losslessPassthrough,
      });
      if (reqId !== state.evalReqId) return;
      state.readiness = readiness;
      renderReadiness();
      updateRecommendedButtonVisibility();
    } catch (err) {
      // Non-fatal during scrubbing
      console.warn('evaluate_wallpaper failed:', err);
    }
  }, 90);

  const debouncedAnalyzeMotion = debounce(async () => {
    if (!state.metadata) return;
    const reqId = ++state.motionReqId;
    const path = state.metadata.path;
    const startSec = state.startSec;
    const durationSec = state.durationSec;
    state.motionScanning = true;
    renderReadiness();
    try {
      const analysis = await invokeCommand('analyze_clip_motion', {
        path,
        startSec,
        durationSec,
      });
      if (reqId !== state.motionReqId) return;
      state.motionScanning = false;
      state.motion = analysis && analysis.total_frames > 0 ? analysis : null;
      renderReadiness();
    } catch (err) {
      if (reqId !== state.motionReqId) return;
      state.motionScanning = false;
      state.motion = null;
      console.warn('analyze_clip_motion failed:', err);
      renderReadiness();
    }
  }, 320);

  // =========================================================================
  // Render Studio Inspector & Timeline
  // =========================================================================

  function renderSourceSpecs() {
    const m = state.metadata;
    if (!m) return;

    dom.specResolution.textContent = `${m.width} × ${m.height}`;
    dom.specFps.textContent = `${Number(m.fps).toFixed(m.fps % 1 === 0 ? 0 : 2)} fps`;
    dom.specCodec.textContent = m.codec || 'HEVC';
    dom.specSize.textContent = formatBytes(m.file_size_bytes);

    const badges = [];
    if (m.is_hdr) {
      badges.push('<span class="badge badge-gold">HDR</span>');
    }
    if (m.is_passthrough_compatible && state.losslessPassthrough) {
      badges.push(`<span class="badge badge-green">${t('badge.passthrough')}</span>`);
    } else {
      badges.push(`<span class="badge badge-orange">${t('badge.needsReencode')}</span>`);
    }
    dom.specBadges.innerHTML = badges.join('');
  }

  function checkIconSvg(status) {
    if (status === 'pass') {
      return `<svg width="15" height="15" viewBox="0 0 20 20" fill="none"><circle cx="10" cy="10" r="8" fill="currentColor" opacity="0.16"/><path d="M6.5 10.2L8.9 12.6L13.7 7.5" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/></svg>`;
    }
    if (status === 'warn') {
      return `<svg width="15" height="15" viewBox="0 0 20 20" fill="none"><path d="M10 3.2L17.4 16H2.6L10 3.2Z" stroke="currentColor" stroke-width="1.6" stroke-linejoin="round"/><path d="M10 8V11.5M10 13.8V14" stroke="currentColor" stroke-width="1.6" stroke-linecap="round"/></svg>`;
    }
    return `<svg width="15" height="15" viewBox="0 0 20 20" fill="none"><circle cx="10" cy="10" r="7.5" stroke="currentColor" stroke-width="1.6"/><path d="M7.5 7.5L12.5 12.5M12.5 7.5L7.5 12.5" stroke="currentColor" stroke-width="1.6" stroke-linecap="round"/></svg>`;
  }

  function renderReadiness() {
    if (!state.readiness || !state.metadata) return;
    const r = I18n.describeReadiness(state.readiness, state.metadata, state);
    const motion = state.motion && state.motion.total_frames > 0 ? state.motion : null;
    const motionFailed = motion?.status === 'fail';
    const motionWarned = motion?.status === 'warn';
    // Orientation ('aspect') is handled in its own Target Screen Fit section (iPhone vs iPad)
    // and never causes a false RISK warning for Lock Screen motion.
    const hasWarn = (r.checks || []).some((c) => c.id !== 'aspect' && c.status === 'warn') || motionWarned;
    const iosVerdict = (!r.ready || motionFailed) ? 'fail' : (r.score < 85 || hasWarn) ? 'risk' : 'pass';
    const androidPass = state.durationSec >= 0.5 && state.keyframeSec >= state.startSec && state.keyframeSec <= state.startSec + state.durationSec;

    dom.readinessScore.textContent = t('inspector.score', { score: r.score });
    dom.readinessScore.className = 'score-pill';
    if (iosVerdict === 'fail' || r.score < 60) {
      dom.readinessScore.classList.add('fail');
    } else if (iosVerdict === 'risk' || r.score < 85) {
      dom.readinessScore.classList.add('warn');
    }

    if (dom.passVerdictBanner) {
      dom.passVerdictBanner.hidden = false;
      dom.passVerdictBanner.className = `pass-verdict-banner ${iosVerdict}`;
      dom.passVerdictIcon.innerHTML = checkIconSvg(iosVerdict === 'risk' ? 'warn' : iosVerdict);
      dom.passVerdictTitle.textContent = t(
        iosVerdict === 'pass' ? 'verdict.pass' : iosVerdict === 'risk' ? 'verdict.risk' : 'verdict.fail',
      );
      dom.passVerdictHint.textContent = t(
        iosVerdict === 'pass' ? 'verdict.passHint' : iosVerdict === 'risk' ? 'verdict.riskHint' : 'verdict.failHint',
      );
      dom.verdictIosPill.className = `platform-pill ${iosVerdict}`;
      dom.verdictIosPill.textContent = t(
        iosVerdict === 'pass' ? 'verdict.iosPass' : iosVerdict === 'risk' ? 'verdict.iosRisk' : 'verdict.iosFail',
      );
      dom.verdictAndroidPill.className = `platform-pill ${androidPass ? 'pass' : 'fail'}`;
      dom.verdictAndroidPill.textContent = t(androidPass ? 'verdict.androidPass' : 'verdict.androidFail');

      if (dom.iosConditionsList) {
        const statusOf = (id, fallback = 'pass') => {
          const found = (r.checks || []).find((c) => c.id === id);
          return found ? found.status : fallback;
        };
        const outW = r.output_width ?? state.metadata.width;
        const outH = r.output_height ?? state.metadata.height;
        const outFps = Number(r.output_fps ?? state.metadata.fps);
        const offsetSec = Math.max(0, state.keyframeSec - state.startSec);
        const preFrames = Math.max(0, Math.round(offsetSec * Math.max(1, outFps)));
        const motionStatus = state.motionScanning
          ? 'warn'
          : (motion ? (motion.status === 'fail' ? 'fail' : motion.status === 'warn' ? 'warn' : 'pass') : 'pass');
        const motionValue = state.motionScanning
          ? t('iosGate.motionScanning')
          : motion
            ? (motion.status === 'pass'
                ? t('iosGate.motionOk', { frames: motion.total_frames })
                : t('iosGate.motionBad', { frozen: motion.frozen_frames, jumps: motion.jump_spikes }))
            : t('iosGate.motionUnmeasured');
        const iosRows = [
          { label: t('iosGate.duration'), status: statusOf('duration'), value: `${state.durationSec.toFixed(2)}s` },
          { label: t('iosGate.size'), status: statusOf('size'), value: `${outW}×${outH}` },
          { label: t('iosGate.fps'), status: statusOf('fps'), value: `${outFps.toFixed(outFps % 1 === 0 ? 0 : 1)} fps` },
          { label: t('iosGate.leadin'), status: statusOf('leadin', statusOf('keyframe')), value: `${preFrames}f` },
          { label: t('iosGate.keyframe'), status: statusOf('keyframe'), value: `+${offsetSec.toFixed(2)}s` },
          { label: t('iosGate.motion'), status: motionStatus, value: motionValue },
          { label: t('iosGate.meta'), status: 'pass', value: t('iosGate.metaReady') },
        ];
        dom.iosConditionsList.innerHTML = iosRows.map((row) => `
          <li class="ios-cond-row ${row.status}">
            <span class="ios-cond-dot ${row.status}" aria-hidden="true">${checkIconSvg(row.status)}</span>
            <span class="ios-cond-name">${escapeHtml(row.label)}</span>
            <span class="ios-cond-val mono">${escapeHtml(row.value)}</span>
          </li>
        `).join('');
      }
      renderScreenFit(r);
    }

    if (dom.tierExportDot) {
      dom.tierExportDot.className = `tier-status-dot ${iosVerdict}`;
    }
    if (dom.btnCtaVerdict) {
      dom.btnCtaVerdict.hidden = false;
      dom.btnCtaVerdict.className = `cta-verdict-bar ${iosVerdict}`;
      dom.ctaVerdictText.textContent = t(
        iosVerdict === 'pass' ? 'verdict.pass' : iosVerdict === 'risk' ? 'verdict.risk' : 'verdict.fail',
      );
      dom.ctaVerdictScore.textContent = t('inspector.score', { score: r.score });
    }
    if (state.fullscreenOpen) {
      syncFullscreenHud(iosVerdict, r);
    }

    dom.readinessSummary.textContent = r.summary || '';
    const effectiveWarning = r.warning || (motionFailed ? t('wallpaper.mayNotMove') : null);
    dom.wallpaperWarning.hidden = !effectiveWarning;
    dom.wallpaperWarningTitle.textContent = effectiveWarning || '';
    dom.wallpaperWarningText.textContent = motionFailed && !r.warning
      ? t('check.motion.fail.detail', {
          frames: motion.total_frames,
          frozen: motion.frozen_frames,
          jumps: motion.jump_spikes,
        })
      : (r.summary || '');
    const fix = wallpaperFix();
    dom.btnFixWallpaper.hidden = !fix;
    dom.autofixBar.hidden = !fix;
    renderAutofixSummary(r);

    const renderedChecks = [...(r.checks || [])].filter((c) => c.id !== 'aspect');
    if (state.motionScanning) {
      renderedChecks.push({
        status: 'warn',
        label: t('check.motion.scanning.label'),
        detail: t('check.motion.scanning.detail'),
      });
    } else if (motion) {
      const mStatus = motion.status === 'fail' ? 'fail' : motion.status === 'warn' ? 'warn' : 'pass';
      const labelKey = mStatus === 'pass'
        ? 'check.motion.pass.label'
        : mStatus === 'warn' ? 'check.motion.warn.label' : 'check.motion.fail.label';
      const detailKey = mStatus === 'pass'
        ? 'check.motion.pass.detail'
        : mStatus === 'warn' ? 'check.motion.warn.detail' : 'check.motion.fail.detail';
      renderedChecks.push({
        status: mStatus,
        label: t(labelKey),
        detail: t(detailKey, {
          frames: motion.total_frames,
          frozen: motion.frozen_frames,
          jumps: motion.jump_spikes,
        }),
      });
    }

    const items = renderedChecks.map((item) => {
      const status = item.status === 'pass' || item.status === 'warn' || item.status === 'fail'
        ? item.status
        : 'warn';
      return `
        <li class="check-item">
          <span class="check-icon ${status}" aria-hidden="true">${checkIconSvg(status)}</span>
          <div class="check-body">
            <span class="check-label">${escapeHtml(item.label)}</span>
            <span class="check-detail">${escapeHtml(item.detail)}</span>
          </div>
        </li>
      `;
    });
    dom.readinessChecks.innerHTML = items.join('');
    updateRecommendedButtonVisibility();
  }

  function renderScreenFit(r) {
    if (!state.metadata || !dom.screenFitCategories) return;
    const outW = r?.output_width ?? state.metadata.width;
    const outH = r?.output_height ?? state.metadata.height;
    const ratio = outW / Math.max(1, outH);

    // Broad device categories covering phones, landscape tablets, foldables/vertical tablets, and widescreen displays.
    const categories = [
      {
        id: 'iphone',
        title: t('screenFit.catPhone'),
        devices: t('screenFit.catPhoneDevices'),
        targetRatio: 884 / 1920,
      },
      {
        id: 'ipad',
        title: t('screenFit.catTablet'),
        devices: t('screenFit.catTabletDevices'),
        targetRatio: 4 / 3,
      },
      {
        id: 'foldable',
        title: t('screenFit.catFoldable'),
        devices: t('screenFit.catFoldableDevices'),
        targetRatio: 3 / 4,
      },
      {
        id: 'original',
        title: t('screenFit.catWide'),
        devices: t('screenFit.catWideDevices'),
        targetRatio: 16 / 9,
      },
    ];

    dom.screenFitCategories.innerHTML = categories.map((cat) => {
      const mismatch = Math.max(ratio / cat.targetRatio, cat.targetRatio / ratio);
      const isNative = mismatch <= 1.38;
      const isClose = mismatch <= 1.85;
      const badgeText = isNative
        ? t('screenFit.fullFit')
        : isClose ? t('screenFit.minimalCrop') : t('screenFit.cropSides');
      const badgeClass = isNative ? '' : 'info';
      const active = state.previewMode === cat.id;
      return `
        <button class="screen-fit-card ${active ? 'active' : ''}" type="button" data-preview-cat="${cat.id}">
          <div class="screen-fit-top">
            <span class="screen-fit-device">${escapeHtml(cat.title)}</span>
            <span class="screen-fit-badge ${badgeClass}">${escapeHtml(badgeText)}</span>
          </div>
          <div class="screen-fit-detail">${escapeHtml(cat.devices)}</div>
        </button>
      `;
    }).join('');
  }

  /** Computes all adjustments needed to bring a clip to full Lock Screen wallpaper readiness. */
  function wallpaperFix() {
    const r = state.readiness;
    if (!r || !state.metadata) return null;
    const m = state.metadata;
    const hasIssue = (id) => r.checks.some((c) => c.id === id && c.status !== 'pass');
    const needsResize = hasIssue('size');
    const needsFps = hasIssue('fps');
    const needsCodec = hasIssue('codec');
    // Never force landscape videos into portrait during Auto-adjust — landscape is native on iPad
    // Lock Screen and plays on iPhone Lock Screen too. Users reframe for iPhone via Target Screen Fit.
    const needsDuration = hasIssue('duration') && m.duration_sec >= 1.5;
    const needsKeyframe = hasIssue('keyframe') || hasIssue('leadin');

    const fix = {
      disablePassthrough: (needsResize || needsFps || needsCodec) && state.losslessPassthrough,
      framePortrait: false,
      startSec: state.startSec,
      durationSec: state.durationSec,
      keyframeSec: state.keyframeSec,
    };
    if (needsDuration) {
      fix.durationSec = round2(clamp(r.recommended_duration_sec, 1.5, Math.min(3.0, m.duration_sec)));
      fix.startSec = round2(clamp(state.startSec, 0, Math.max(0, m.duration_sec - fix.durationSec)));
    }
    if (needsKeyframe || fix.keyframeSec < fix.startSec || fix.keyframeSec > fix.startSec + fix.durationSec) {
      fix.keyframeSec = round2(clamp(fix.startSec + fix.durationSec * 0.75, fix.startSec, fix.startSec + fix.durationSec));
    }
    const changesClip = ['startSec', 'durationSec', 'keyframeSec'].some((key) => Math.abs(fix[key] - state[key]) > 0.01);
    return (fix.disablePassthrough || fix.framePortrait || changesClip) ? fix : null;
  }

  function renderAutofixSummary(r) {
    if (!dom.autofixSummary || !state.metadata) return;
    const m = state.metadata;
    const lines = [];
    const seen = new Set();
    const pushLine = (key, params) => {
      const text = t(key, params);
      if (!seen.has(text)) {
        seen.add(text);
        lines.push(text);
      }
    };

    // Report active automatic backend adjustments (even before clicking the button)
    const outFps = Number(r.output_fps ?? m.fps);
    if (Math.abs(outFps - m.fps) > 0.5) {
      pushLine('autofix.changeFps', { from: Number(m.fps).toFixed(1), to: outFps.toFixed(1) });
    }
    if (r.checks.some((c) => c.id === 'resize')) {
      pushLine('autofix.changeSize', { from: `${m.width}×${m.height}`, to: `${r.output_width}×${r.output_height}` });
    }
    for (const change of state.autoAdjustChanges) {
      pushLine(change.key, change.params);
    }
    if (lines.length > 0 && (r.checks.some((c) => ['resize', 'autofix', 'edit'].includes(c.id)) || !state.losslessPassthrough)) {
      pushLine('autofix.changeEncode');
    }

    dom.autofixSummary.hidden = lines.length === 0;
    dom.btnAutofixReset.hidden = !state.autoAdjustSnapshot;
    dom.autofixList.innerHTML = lines.map((line) => `<li>${escapeHtml(line)}</li>`).join('');
  }

  function applyWallpaperFix() {
    const fix = wallpaperFix();
    if (!fix || !state.metadata) return;
    const m = state.metadata;
    if (!state.autoAdjustSnapshot) {
      state.autoAdjustSnapshot = {
        startSec: state.startSec,
        durationSec: state.durationSec,
        keyframeSec: state.keyframeSec,
        losslessPassthrough: state.losslessPassthrough,
        lockscreenMode: state.lockscreenMode,
        edit: { ...state.edit },
      };
    }

    const changes = [...state.autoAdjustChanges];
    const addChange = (key, params) => {
      if (!changes.some((c) => c.key === key)) changes.push({ key, params });
    };

    if (Math.abs(fix.durationSec - state.durationSec) > 0.01) {
      addChange('autofix.changeDuration', { from: state.durationSec.toFixed(2), to: fix.durationSec.toFixed(2) });
    }
    if (Math.abs(fix.keyframeSec - state.keyframeSec) > 0.01) {
      addChange('autofix.changeKeyframe', { to: (fix.keyframeSec - fix.startSec).toFixed(2) });
    }
    if (fix.framePortrait) {
      addChange('autofix.changeAspect', { from: `${m.width}×${m.height}`, to: '884×1920' });
      state.edit = { zoom: fitZoom(), offsetX: 0, offsetY: 0, blurredBackground: true, settle: state.edit.settle };
      state.losslessPassthrough = false;
      dom.togglePassthrough.checked = false;
      setLockscreenMode(true);
      renderSourceSpecs();
    } else if (fix.disablePassthrough) {
      state.losslessPassthrough = false;
      dom.togglePassthrough.checked = false;
      renderSourceSpecs();
    }

    state.autoAdjustChanges = changes;
    setTimelineValues(fix, true);
    showToast(t('toast.wallpaperFixed'), 'success');
  }

  function resetWallpaperFix() {
    const snap = state.autoAdjustSnapshot;
    if (!snap) return;
    state.autoAdjustSnapshot = null;
    state.autoAdjustChanges = [];
    state.losslessPassthrough = snap.losslessPassthrough;
    state.edit = { ...snap.edit };
    setLockscreenMode(snap.lockscreenMode);
    renderSourceSpecs();
    setTimelineValues({
      startSec: snap.startSec,
      durationSec: snap.durationSec,
      keyframeSec: snap.keyframeSec,
    }, true);
    showToast(t('toast.autofixReset'), 'info');
  }

  function updateRecommendedButtonVisibility() {
    const r = state.readiness;
    if (!r || !state.metadata) {
      dom.btnApplyRecommended.hidden = true;
      return;
    }
    const diff =
      Math.abs(state.startSec - r.recommended_start_sec) > 0.08 ||
      Math.abs(state.durationSec - r.recommended_duration_sec) > 0.08 ||
      Math.abs(state.keyframeSec - r.recommended_keyframe_sec) > 0.08;
    dom.btnApplyRecommended.hidden = !diff;
  }

  function syncTimelineUI() {
    const m = state.metadata;
    if (!m) return;

    const total = Math.max(0.5, Number(m.duration_sec) || 0.5);
    const maxClipDur = Math.min(3.5, total);
    const minClipDur = Math.min(0.8, total);

    state.durationSec = round2(clamp(state.durationSec, minClipDur, maxClipDur));
    state.startSec = round2(clamp(state.startSec, 0, Math.max(0, total - state.durationSec)));
    state.keyframeSec = round2(clamp(state.keyframeSec, state.startSec, state.startSec + state.durationSec));

    const startPct = (state.startSec / total) * 100;
    const widthPct = (state.durationSec / total) * 100;
    const keyPct = (state.keyframeSec / total) * 100;

    dom.timelineClip.style.left = `${startPct}%`;
    dom.timelineClip.style.width = `${widthPct}%`;

    const inSweetSpot = state.durationSec >= 1.5 && state.durationSec <= 3.0;
    dom.timelineClip.classList.toggle('sweet-spot', inSweetSpot);
    dom.valDurationTag.textContent = t(inSweetSpot ? 'timeline.idealLength' : 'timeline.suggestedLength');
    dom.valDurationTag.classList.toggle('warn', !inSweetSpot);

    dom.handleKeyframe.style.left = `${keyPct}%`;

    dom.valStartSec.textContent = `${state.startSec.toFixed(2)}s`;
    dom.valDurationSec.textContent = `${state.durationSec.toFixed(2)}s`;
    dom.valKeyframeSec.textContent = `${state.keyframeSec.toFixed(2)}s`;
    dom.valTotalDuration.textContent = `${total.toFixed(1)}s`;
    dom.stageTimecode.textContent = formatTimecode(state.keyframeSec);

    dom.rangeStart.max = String(round2(Math.max(0, total - state.durationSec)));
    dom.rangeStart.value = String(state.startSec);

    dom.rangeDuration.min = String(round2(minClipDur));
    dom.rangeDuration.max = String(round2(maxClipDur));
    dom.rangeDuration.value = String(state.durationSec);

    dom.rangeKeyframe.min = String(state.startSec);
    dom.rangeKeyframe.max = String(round2(state.startSec + state.durationSec));
    dom.rangeKeyframe.value = String(state.keyframeSec);

    renderMotionXYPad();
    updateRecommendedButtonVisibility();
  }

  /** The finished Live Photo no longer matches the settings, so stop offering to send it. */
  function discardLastResult() {
    if (!state.lastResult) return;
    state.lastResult = null;
    dom.deliverySection.hidden = true;
  }

  function setTimelineValues({ startSec, durationSec, keyframeSec }, refreshFrame = false) {
    const windowChanged = (startSec !== undefined && Math.abs(startSec - state.startSec) > 0.01)
      || (durationSec !== undefined && Math.abs(durationSec - state.durationSec) > 0.01);
    if (startSec !== undefined) state.startSec = startSec;
    if (durationSec !== undefined) state.durationSec = durationSec;
    if (keyframeSec !== undefined) state.keyframeSec = keyframeSec;
    stopPreviewPlayback();

    discardLastResult();
    syncTimelineUI();
    debouncedEvaluateWallpaper();
    if (windowChanged) {
      debouncedAnalyzeMotion();
    }
    if (refreshFrame) {
      debouncedFramePreview(state.keyframeSec);
    }
  }

  function setupTimelineInteractions() {
    let dragMode = null; // 'clip' | 'start' | 'end' | 'keyframe'
    let dragOriginX = 0;
    let initStart = 0;
    let initDuration = 0;

    function clientXToSec(clientX) {
      const rect = dom.timelineTrack.getBoundingClientRect();
      const ratio = clamp((clientX - rect.left) / Math.max(1, rect.width), 0, 1);
      const total = Math.max(0.5, state.metadata?.duration_sec || 0.5);
      return ratio * total;
    }

    dom.handleKeyframe.addEventListener('pointerdown', (e) => {
      e.stopPropagation();
      dragMode = 'keyframe';
      dom.handleKeyframe.setPointerCapture(e.pointerId);
    });

    dom.handleStart.addEventListener('pointerdown', (e) => {
      e.stopPropagation();
      dragMode = 'start';
      initStart = state.startSec;
      initDuration = state.durationSec;
      dom.handleStart.setPointerCapture(e.pointerId);
    });

    dom.handleEnd.addEventListener('pointerdown', (e) => {
      e.stopPropagation();
      dragMode = 'end';
      initStart = state.startSec;
      initDuration = state.durationSec;
      dom.handleEnd.setPointerCapture(e.pointerId);
    });

    dom.timelineClip.addEventListener('pointerdown', (e) => {
      if (e.target === dom.handleStart || e.target === dom.handleEnd) return;
      e.stopPropagation();
      dragMode = 'clip';
      dragOriginX = e.clientX;
      initStart = state.startSec;
      initDuration = state.durationSec;
      dom.timelineClip.setPointerCapture(e.pointerId);
    });

    dom.timelineTrack.addEventListener('pointerdown', (e) => {
      if (!state.metadata) return;
      if (e.target !== dom.timelineTrack) return;
      const sec = clientXToSec(e.clientX);
      const total = Math.max(0.5, state.metadata.duration_sec);
      // Move clip center or keyframe depending on whether click is inside clip
      if (sec >= state.startSec && sec <= state.startSec + state.durationSec) {
        setTimelineValues({ keyframeSec: round2(sec) }, true);
      } else {
        const nextStart = clamp(sec - state.durationSec * 0.5, 0, Math.max(0, total - state.durationSec));
        const keyOffset = state.keyframeSec - state.startSec;
        setTimelineValues({
          startSec: round2(nextStart),
          keyframeSec: round2(nextStart + keyOffset),
        }, true);
      }
    });

    window.addEventListener('pointermove', (e) => {
      if (!dragMode || !state.metadata) return;
      const total = Math.max(0.5, state.metadata.duration_sec);
      const minDur = Math.min(0.8, total);
      const maxDur = Math.min(3.5, total);

      if (dragMode === 'keyframe') {
        const sec = clamp(clientXToSec(e.clientX), state.startSec, state.startSec + state.durationSec);
        setTimelineValues({ keyframeSec: round2(sec) }, true);
      } else if (dragMode === 'clip') {
        const rect = dom.timelineTrack.getBoundingClientRect();
        const deltaSec = ((e.clientX - dragOriginX) / Math.max(1, rect.width)) * total;
        const nextStart = clamp(initStart + deltaSec, 0, Math.max(0, total - initDuration));
        const keyOffset = state.keyframeSec - state.startSec;
        setTimelineValues({
          startSec: round2(nextStart),
          keyframeSec: round2(nextStart + keyOffset),
        }, true);
      } else if (dragMode === 'start') {
        const endSec = initStart + initDuration;
        const sec = clamp(clientXToSec(e.clientX), Math.max(0, endSec - maxDur), endSec - minDur);
        const nextDur = endSec - sec;
        const nextKey = clamp(state.keyframeSec, sec, endSec);
        setTimelineValues({
          startSec: round2(sec),
          durationSec: round2(nextDur),
          keyframeSec: round2(nextKey),
        }, true);
      } else if (dragMode === 'end') {
        const sec = clamp(clientXToSec(e.clientX), initStart + minDur, Math.min(total, initStart + maxDur));
        const nextDur = sec - initStart;
        const nextKey = clamp(state.keyframeSec, initStart, sec);
        setTimelineValues({
          durationSec: round2(nextDur),
          keyframeSec: round2(nextKey),
        }, true);
      }
    });

    window.addEventListener('pointerup', () => {
      dragMode = null;
    });

    // Synced precision sliders
    dom.rangeStart.addEventListener('input', () => {
      const nextStart = Number(dom.rangeStart.value);
      const keyOffset = state.keyframeSec - state.startSec;
      setTimelineValues({
        startSec: round2(nextStart),
        keyframeSec: round2(nextStart + keyOffset),
      }, true);
    });

    dom.rangeDuration.addEventListener('input', () => {
      const prevDur = Math.max(0.1, state.durationSec);
      const nextDur = round2(Number(dom.rangeDuration.value));
      const relRatio = clamp((state.keyframeSec - state.startSec) / prevDur, 0.15, 0.85);
      const nextKey = round2(state.startSec + nextDur * relRatio);
      setTimelineValues({ durationSec: nextDur, keyframeSec: nextKey }, true);
    });

    dom.rangeKeyframe.addEventListener('input', () => {
      const nextKey = Number(dom.rangeKeyframe.value);
      setTimelineValues({ keyframeSec: round2(nextKey) }, true);
    });

    dom.btnApplyRecommended.addEventListener('click', () => {
      if (!state.readiness) return;
      setTimelineValues({
        startSec: round2(state.readiness.recommended_start_sec),
        durationSec: round2(state.readiness.recommended_duration_sec),
        keyframeSec: round2(state.readiness.recommended_keyframe_sec),
      }, true);
      showToast(t('toast.recommendedApplied'), 'success');
    });
  }

  // =========================================================================
  // Lock Screen Preview Mode Toggle
  // =========================================================================

  function setPreviewMode(mode) {
    const next = ['original', 'iphone', 'ipad', 'foldable'].includes(mode) ? mode : 'original';
    state.previewMode = next;
    state.lockscreenMode = next === 'iphone';
    const isOrig = next === 'original';
    const isIphone = next === 'iphone';
    const isIpad = next === 'ipad';
    const isFoldable = next === 'foldable';

    dom.btnModeOriginal.classList.toggle('active', isOrig);
    dom.btnModeOriginal.setAttribute('aria-selected', String(isOrig));
    dom.btnModeLockscreen.classList.toggle('active', isIphone);
    dom.btnModeLockscreen.setAttribute('aria-selected', String(isIphone));
    dom.btnModeIpad?.classList.toggle('active', isIpad);
    dom.btnModeIpad?.setAttribute('aria-selected', String(isIpad));
    dom.btnModeFoldable?.classList.toggle('active', isFoldable);
    dom.btnModeFoldable?.setAttribute('aria-selected', String(isFoldable));

    dom.previewMediaWrap.classList.toggle('lockscreen-mode', isIphone);
    dom.previewMediaWrap.classList.toggle('ipad-lockscreen-mode', isIpad);
    dom.previewMediaWrap.classList.toggle('foldable-lockscreen-mode', isFoldable);
    dom.lockscreenOverlay.hidden = isOrig;
    if (!isOrig) {
      updateLockScreenClock();
    }
    renderAdjust();
    renderScreenFit(state.readiness);
    if (state.fullscreenOpen) syncFullscreenPreview();
  }

  function setLockscreenMode(enabled) {
    setPreviewMode(enabled ? 'iphone' : 'original');
  }

  function applyFramingPreset(presetName) {
    if (!state.metadata || state.isConverting) return;
    state.activeFramingPreset = presetName;
    const fit = fitZoom();
    switch (presetName) {
      case 'fullbleed':
        setEdit({ zoom: 1, offsetX: 0, offsetY: 0, blurredBackground: true });
        break;
      case 'vellum':
        setEdit({ zoom: fit, offsetX: 0, offsetY: 0, blurredBackground: true });
        break;
      case 'clocksafe':
        setEdit({ zoom: Math.max(minZoom(), fit * 0.96), offsetX: 0, offsetY: 0.09, blurredBackground: true });
        break;
      case 'cinema':
        setEdit({ zoom: fit, offsetX: 0, offsetY: 0, blurredBackground: false });
        break;
      case 'hero':
        setEdit({ zoom: 1.28, offsetX: 0, offsetY: 0.03, blurredBackground: true });
        break;
      default:
        break;
    }
    renderFramingPresets();
  }

  function renderFramingPresets() {
    if (!dom.framingPresetButtons) return;
    dom.framingPresetButtons.forEach((btn) => {
      btn.classList.toggle('active', btn.dataset.framePreset === state.activeFramingPreset);
    });
  }

  function syncFullscreenHud(iosVerdict, describedReadiness) {
    if (!state.metadata) return;
    const m = state.metadata;
    const verdict = iosVerdict || (state.readiness?.ready ? 'pass' : 'fail');
    const score = describedReadiness?.score ?? state.readiness?.score ?? 0;
    if (dom.fsVerdictPill) {
      dom.fsVerdictPill.className = `fs-verdict-pill ${verdict}`;
      dom.fsVerdictPill.textContent = `${t(verdict === 'pass' ? 'verdict.pass' : verdict === 'risk' ? 'verdict.risk' : 'verdict.fail')} · ${score}`;
    }
    if (dom.fsHudSpecs) {
      const outW = state.readiness?.output_width || m.width;
      const outH = state.readiness?.output_height || m.height;
      const outFps = Number(state.readiness?.output_fps ?? m.fps).toFixed(0);
      dom.fsHudSpecs.textContent = `${m.file_name} · ${outW}×${outH} · ${outFps}fps · ${state.durationSec.toFixed(2)}s · cover +${(state.keyframeSec - state.startSec).toFixed(2)}s`;
    }
    if (dom.fsHudSummary) {
      dom.fsHudSummary.textContent = describedReadiness?.summary || dom.readinessSummary.textContent || '';
    }
    if (dom.fsHud) {
      dom.fsHud.hidden = !state.fullscreenHudVisible;
    }
  }

  function syncFullscreenPreview() {
    if (!state.metadata || !dom.fsMediaWrap) return;
    const { zoom, offsetX, offsetY, blurredBackground } = state.edit;
    const size = fillSize();
    const width = size.width * zoom;
    const height = size.height * zoom;
    const covers = Math.abs(offsetX) <= (width - 1) / 2 + 0.001 && Math.abs(offsetY) <= (height - 1) / 2 + 0.001;

    dom.fsImage.src = dom.previewImage.src || '';
    dom.fsBackdrop.src = dom.previewBackdrop.src || '';
    dom.fsTimecode.textContent = dom.stageTimecode.textContent || formatTimecode(state.keyframeSec);

    const isOrig = state.previewMode === 'original';
    const isIphone = state.previewMode === 'iphone';
    const isIpad = state.previewMode === 'ipad';
    const isFoldable = state.previewMode === 'foldable';
    dom.fsMediaWrap.classList.toggle('lockscreen-mode', isIphone);
    dom.fsMediaWrap.classList.toggle('ipad-lockscreen-mode', isIpad);
    dom.fsMediaWrap.classList.toggle('foldable-lockscreen-mode', isFoldable);
    dom.fsLockscreenOverlay.hidden = isOrig;
    dom.btnFsOriginal.classList.toggle('active', isOrig);
    dom.btnFsOriginal.setAttribute('aria-selected', String(isOrig));
    dom.btnFsLockscreen.classList.toggle('active', isIphone);
    dom.btnFsLockscreen.setAttribute('aria-selected', String(isIphone));
    dom.btnFsIpad?.classList.toggle('active', isIpad);
    dom.btnFsIpad?.setAttribute('aria-selected', String(isIpad));
    dom.btnFsFoldable?.classList.toggle('active', isFoldable);
    dom.btnFsFoldable?.setAttribute('aria-selected', String(isFoldable));

    for (const el of [dom.fsImage, dom.fsVideo]) {
      el.style.cssText = isIphone
        ? `width:${width * 100}%;height:${height * 100}%;`
          + `left:${(0.5 + offsetX - width / 2) * 100}%;top:${(0.5 + offsetY - height / 2) * 100}%`
        : '';
    }
    dom.fsBackdrop.hidden = !isIphone || covers || !blurredBackground || activeCollagePaths().length > 0;
    renderCollageStage(dom.fsCollageStage, dom.previewImage.src);
    updateLockScreenClock();
    const described = state.readiness ? I18n.describeReadiness(state.readiness, state.metadata, state) : null;
    const hasWarn = (described?.checks || []).some((c) => c.status === 'warn') || state.motion?.status === 'warn';
    const verdict = (!state.readiness?.ready || state.motion?.status === 'fail')
      ? 'fail' : (state.readiness.score < 85 || hasWarn) ? 'risk' : 'pass';
    syncFullscreenHud(verdict, described);
  }

  function stopFullscreenPlayback() {
    if (!dom.fsVideo) return;
    dom.fsVideo.pause();
    dom.fsVideo.hidden = true;
    dom.fsCollageStage?.querySelectorAll('video').forEach((v) => {
      v.pause();
      v.hidden = true;
    });
    dom.btnFsPlay?.classList.remove('playing');
  }

  async function playFullscreenPreview() {
    if (!state.metadata || !isTauri() || !dom.fsVideo) return;
    if (dom.btnFsPlay?.classList.contains('playing')) {
      stopFullscreenPlayback();
      return;
    }
    const extras = state.collageSlots.filter(Boolean);
    if (extras.length > 0 && dom.fsCollageStage && !dom.fsCollageStage.hidden) {
      const paths = [state.metadata.path, ...extras.map((s) => s.path)];
      const videos = Array.from(dom.fsCollageStage.querySelectorAll('video'));
      const end = state.startSec + state.durationSec;
      try {
        await Promise.all(videos.map(async (v, idx) => {
          const src = window.__TAURI__.core.convertFileSrc(paths[idx]);
          if (v.src !== src) v.src = src;
          v.currentTime = idx === 0 ? state.startSec : 0;
          v.playbackRate = settleRate(0);
          await v.play();
          v.hidden = false;
        }));
        dom.btnFsPlay.classList.add('playing');
      } catch (err) {
        if (err.name === 'AbortError') return;
        stopFullscreenPlayback();
        showToast(t('error.playPreview'), 'error');
        return;
      }
      const primary = videos[0];
      const watchFsCollage = () => {
        if (!dom.btnFsPlay.classList.contains('playing') || !state.fullscreenOpen) return;
        if (!primary || primary.ended || primary.currentTime >= end) {
          stopFullscreenPlayback();
          return;
        }
        const rate = settleRate(primary.currentTime - state.startSec);
        videos.forEach((v) => { v.playbackRate = rate; });
        requestAnimationFrame(watchFsCollage);
      };
      watchFsCollage();
      return;
    }
    const video = dom.fsVideo;
    const src = window.__TAURI__.core.convertFileSrc(state.metadata.path);
    const end = state.startSec + state.durationSec;
    try {
      if (video.src !== src) video.src = src;
      video.currentTime = state.startSec;
      video.playbackRate = settleRate(0);
      await video.play();
      video.hidden = false;
      dom.btnFsPlay.classList.add('playing');
    } catch (err) {
      if (err.name === 'AbortError') return;
      stopFullscreenPlayback();
      showToast(t('error.playPreview'), 'error');
      return;
    }
    const watch = () => {
      if (video.hidden || !state.fullscreenOpen) return;
      if (video.ended || video.currentTime >= end) {
        stopFullscreenPlayback();
        return;
      }
      video.playbackRate = settleRate(video.currentTime - state.startSec);
      requestAnimationFrame(watch);
    };
    watch();
  }

  function openFullscreenInspect() {
    if (!state.metadata || !dom.fullscreenModal) return;
    stopPreviewPlayback();
    state.fullscreenOpen = true;
    dom.fullscreenModal.hidden = false;
    syncFullscreenPreview();
  }

  function closeFullscreenInspect() {
    if (!state.fullscreenOpen) return;
    stopFullscreenPlayback();
    state.fullscreenOpen = false;
    if (dom.fullscreenModal) dom.fullscreenModal.hidden = true;
  }

  // =========================================================================
  // Fit and Motion
  // =========================================================================

  function isEdited() {
    const { zoom, offsetX, offsetY, settle } = state.edit;
    return zoom !== 1 || offsetX !== 0 || offsetY !== 0 || settle !== 0 || activeCollagePaths().length > 0;
  }

  /** Size of the video on the phone screen at 100%, where 1 is the full screen width or height. */
  function fillSize() {
    const shape = state.metadata.width / state.metadata.height / PHONE_SHAPE;
    return { width: Math.max(1, shape), height: Math.max(1, 1 / shape) };
  }

  function fitZoom() {
    const { width, height } = fillSize();
    return 1 / Math.max(width, height);
  }

  /** Smaller than the whole video is allowed too, with background all around it. */
  function minZoom() {
    return fitZoom() / 2;
  }

  // The slider is logarithmic, so each step changes the size by the same proportion.
  function zoomToSlider(zoom) {
    return (Math.log(zoom / minZoom()) / Math.log(MAX_ZOOM / minZoom())) * 100;
  }

  function sliderToZoom(value) {
    return minZoom() * (MAX_ZOOM / minZoom()) ** (value / 100);
  }

  function setEdit(change) {
    if (!state.metadata || state.isConverting) return;
    const next = { ...state.edit, ...change };
    next.zoom = clamp(next.zoom, minZoom(), MAX_ZOOM);
    if (Math.abs(next.zoom - 1) < 0.015) next.zoom = 1;
    const size = fillSize();
    const roomX = Math.abs(size.width * next.zoom - 1) / 2;
    const roomY = Math.abs(size.height * next.zoom - 1) / 2;
    next.offsetX = clamp(next.offsetX, -roomX, roomX);
    next.offsetY = clamp(next.offsetY, -roomY, roomY);
    state.edit = next;

    stopPreviewPlayback();
    discardLastResult();
    if (state.lockscreenMode) renderAdjust();
    else setLockscreenMode(true);
    debouncedEvaluateWallpaper();
  }

  /** Playback speed at a moment of the clip. Matches `SettleCurve` in WallpaperEdit.swift. */
  function settleRate(sourceOffset) {
    const strength = state.edit.settle;
    const cover = state.keyframeSec - state.startSec;
    const rest = state.durationSec - cover;
    if (sourceOffset < cover) {
      return Math.sqrt(Math.max(0, (1 + strength) ** 2 - 4 * strength * clamp(sourceOffset / cover, 0, 1)));
    }
    return Math.sqrt((1 - strength) ** 2 + 4 * strength * clamp((sourceOffset - cover) / Math.max(rest, 0.001), 0, 1));
  }

  function renderAdjust() {
    if (!state.metadata) return;
    const { zoom, offsetX, offsetY, blurredBackground, settle } = state.edit;
    const size = fillSize();
    const width = size.width * zoom;
    const height = size.height * zoom;
    const covers = Math.abs(offsetX) <= (width - 1) / 2 + 0.001 && Math.abs(offsetY) <= (height - 1) / 2 + 0.001;

    for (const element of [dom.previewImage, dom.previewVideo]) {
      element.style.cssText = state.lockscreenMode
        ? `width:${width * 100}%;height:${height * 100}%;`
          + `left:${(0.5 + offsetX - width / 2) * 100}%;top:${(0.5 + offsetY - height / 2) * 100}%`
        : '';
    }
    dom.previewBackdrop.hidden = !state.lockscreenMode || covers || !blurredBackground;

    const edited = isEdited();
    dom.rangeZoom.value = String(zoomToSlider(zoom));
    dom.valZoom.textContent = `${Math.round(zoom * 100)}%`;
    // Keep background selector mounted so dragging Size never reflows/jumps the bottom dock width!
    dom.adjustBackgroundRow.hidden = false;
    dom.adjustBackgroundRow.classList.toggle('is-disabled', covers);
    dom.btnBackgroundBlur.classList.toggle('active', blurredBackground);
    dom.btnBackgroundBlur.setAttribute('aria-pressed', String(blurredBackground));
    dom.btnBackgroundBlack.classList.toggle('active', !blurredBackground);
    dom.btnBackgroundBlack.setAttribute('aria-pressed', String(!blurredBackground));
    dom.rangeSettle.value = String(Math.round(settle * 100));
    dom.valSettle.textContent = settle ? `${Math.round(settle * 100)}%` : t('adjust.settleOff');
    dom.btnAdjustReset.hidden = !edited;
    dom.adjustNote.hidden = !edited;
    dom.adjustNote.textContent = t(state.metadata.is_hdr ? 'adjust.noteHdr' : 'adjust.note');

    // Changing the picture rules out copying the original stream.
    dom.togglePassthrough.disabled = edited;
    dom.togglePassthrough.checked = !edited && state.losslessPassthrough;
    renderFramingPresets();
    renderMotionXYPad();
    if (state.fullscreenOpen) syncFullscreenPreview();
  }

  function renderMotionXYPad() {
    if (!dom.motionXyPad || !state.metadata) return;
    const dur = Math.max(0.1, state.durationSec);
    const offset = clamp(state.keyframeSec - state.startSec, 0, dur);
    const xRatio = clamp(offset / dur, 0, 1);
    const settle = clamp(state.edit.settle, 0, 0.8);
    const yRatio = settle / 0.8;
    const fps = Math.max(1, Number(state.readiness?.output_fps ?? state.metadata.fps) || 30);
    const safeRatio = clamp(14 / (fps * dur), 0.12, 0.85);
    const inSafe = offset * fps >= 13.5;

    const leftPct = xRatio * 100;
    const topPct = (1 - yRatio) * 100;
    dom.xypadSafeZone.style.left = `${safeRatio * 100}%`;
    dom.xypadCrossX.style.left = `${leftPct}%`;
    dom.xypadCrossY.style.top = `${topPct}%`;
    dom.xypadPuck.style.left = `${leftPct}%`;
    dom.xypadPuck.style.top = `${topPct}%`;
    dom.xypadPuck.classList.toggle('warn', !inSafe);

    if (dom.xypadCurvePath) {
      const cx1 = (leftPct * 0.45).toFixed(1);
      const cy1 = (92 - yRatio * 14).toFixed(1);
      const cx2 = (leftPct * 0.78).toFixed(1);
      const cy2 = topPct.toFixed(1);
      dom.xypadCurvePath.setAttribute('d', `M 0 92 C ${cx1} ${cy1}, ${cx2} ${cy2}, ${leftPct.toFixed(1)} ${topPct.toFixed(1)}`);
    }

    const xPctText = Math.round(xRatio * 100);
    const yPctText = Math.round(settle * 100);
    dom.xypadReadout.textContent = t('xypad.readout', { x: xPctText, y: yPctText });
    dom.xypadReadout.classList.toggle('warn', !inSafe);

    dom.btnXypadOriginal?.classList.toggle('active', settle < 0.05 && Math.abs(xRatio - 0.75) < 0.08);
    dom.btnXypadSmooth?.classList.toggle('active', Math.abs(settle - 0.35) < 0.08 && Math.abs(xRatio - 0.75) < 0.08);
    dom.btnXypadCinema?.classList.toggle('active', Math.abs(settle - 0.65) < 0.08 && Math.abs(xRatio - 0.80) < 0.08);
  }

  function setupMotionXYPad() {
    const pad = dom.motionXyPad;
    if (!pad) return;
    let dragging = false;

    const applyPoint = (clientX, clientY) => {
      if (!state.metadata || state.isConverting) return;
      const rect = pad.getBoundingClientRect();
      const nx = clamp((clientX - rect.left) / Math.max(1, rect.width), 0, 1);
      const ny = clamp(1 - (clientY - rect.top) / Math.max(1, rect.height), 0, 1);
      const nextKey = round2(state.startSec + nx * state.durationSec);
      const rawSettle = Math.round((ny * 0.8) * 20) / 20; // 5% steps
      const nextSettle = rawSettle < 0.04 ? 0 : clamp(rawSettle, 0, 0.8);
      if (Math.abs(nextSettle - state.edit.settle) > 0.001) {
        state.edit = { ...state.edit, settle: nextSettle };
        renderAdjust();
      }
      setTimelineValues({ keyframeSec: nextKey }, true);
    };

    pad.addEventListener('pointerdown', (e) => {
      if (e.button !== 0) return;
      e.preventDefault();
      dragging = true;
      pad.setPointerCapture(e.pointerId);
      applyPoint(e.clientX, e.clientY);
    });
    pad.addEventListener('pointermove', (e) => {
      if (!dragging) return;
      applyPoint(e.clientX, e.clientY);
    });
    const end = () => { dragging = false; };
    pad.addEventListener('pointerup', end);
    pad.addEventListener('pointercancel', end);

    const applyPreset = (coverRatio, settle) => {
      if (!state.metadata || state.isConverting) return;
      state.edit = { ...state.edit, settle };
      renderAdjust();
      const nextKey = round2(state.startSec + state.durationSec * coverRatio);
      setTimelineValues({ keyframeSec: nextKey }, true);
    };
    dom.btnXypadOriginal?.addEventListener('click', () => applyPreset(0.75, 0));
    dom.btnXypadSmooth?.addEventListener('click', () => applyPreset(0.75, 0.35));
    dom.btnXypadCinema?.addEventListener('click', () => applyPreset(0.80, 0.65));
  }

  function setupAdjustInteractions() {
    dom.rangeZoom.addEventListener('input', () => setEdit({ zoom: sliderToZoom(Number(dom.rangeZoom.value)) }));
    dom.rangeSettle.addEventListener('input', () => setEdit({ settle: Number(dom.rangeSettle.value) / 100 }));
    dom.btnAdjustFill.addEventListener('click', () => setEdit({ zoom: 1, offsetX: 0, offsetY: 0 }));
    dom.btnAdjustFit.addEventListener('click', () => setEdit({ zoom: fitZoom(), offsetX: 0, offsetY: 0 }));
    dom.btnAdjustReset.addEventListener('click', () => {
      state.activeFramingPreset = null;
      state.collageSlots = [null, null];
      renderCollageUI();
      state.autoAdjustChanges = state.autoAdjustChanges.filter((c) => c.key !== 'autofix.changeAspect');
      setEdit({ ...NO_EDIT });
    });
    dom.btnBackgroundBlur.addEventListener('click', () => setEdit({ blurredBackground: true }));
    dom.btnBackgroundBlack.addEventListener('click', () => setEdit({ blurredBackground: false }));

    const wrap = dom.previewMediaWrap;
    let drag = null;
    wrap.addEventListener('pointerdown', (e) => {
      if (!state.lockscreenMode || !state.metadata || e.button !== 0) return;
      e.preventDefault();
      drag = { x: e.clientX, y: e.clientY, offsetX: state.edit.offsetX, offsetY: state.edit.offsetY };
      wrap.setPointerCapture(e.pointerId);
      wrap.classList.add('dragging');
    });
    wrap.addEventListener('pointermove', (e) => {
      if (!drag) return;
      setEdit({
        offsetX: drag.offsetX + (e.clientX - drag.x) / wrap.clientWidth,
        offsetY: drag.offsetY + (e.clientY - drag.y) / wrap.clientHeight,
      });
    });
    const endDrag = () => {
      drag = null;
      wrap.classList.remove('dragging');
    };
    wrap.addEventListener('pointerup', endDrag);
    wrap.addEventListener('pointercancel', endDrag);

    wrap.addEventListener('wheel', (e) => {
      if (!state.lockscreenMode || !state.metadata) return;
      e.preventDefault();
      setEdit({ zoom: state.edit.zoom * Math.exp(-e.deltaY * (e.ctrlKey ? 0.01 : 0.002)) });
    }, { passive: false });
    // WebKit reports a trackpad pinch as gesture events.
    let pinchStart = 1;
    wrap.addEventListener('gesturestart', (e) => {
      e.preventDefault();
      pinchStart = state.edit.zoom;
    });
    wrap.addEventListener('gesturechange', (e) => {
      e.preventDefault();
      if (state.lockscreenMode) setEdit({ zoom: pinchStart * e.scale });
    });
  }

  // =========================================================================
  // Conversion & Delivery Actions
  // =========================================================================

  function renderConvertLabel() {
    dom.btnConvertLabel.textContent = t(state.isConverting ? 'convert.running' : 'convert.button');
  }

  function renderResult() {
    const result = state.lastResult;
    if (!result) return;
    dom.resultMeta.textContent = t('convert.result', {
      mode: t(result.mode === 'passthrough' ? 'convert.modePassthrough' : 'convert.modeReencode'),
      frames: result.dropped_frames,
      duration: result.duration_sec.toFixed(2),
    });
    if (dom.resultVerdictPill) {
      dom.resultVerdictPill.hidden = false;
      const hasScore = Number.isFinite(state.lastResultScore);
      if (state.lastResultReady) {
        dom.resultVerdictPill.className = 'badge badge-green';
        dom.resultVerdictPill.textContent = hasScore
          ? t('badge.passScore', { score: state.lastResultScore })
          : t('badge.passWallpaper');
      } else {
        dom.resultVerdictPill.className = 'badge badge-red';
        dom.resultVerdictPill.textContent = hasScore
          ? t('badge.failScore', { score: state.lastResultScore })
          : t('badge.failWallpaper');
      }
    }
    dom.resultWarning.hidden = state.lastResultReady;
  }

  async function convertCurrentVideo() {
    if (!state.metadata || state.isConverting) return;

    state.isConverting = true;
    dom.btnConvert.disabled = true;
    renderConvertLabel();

    try {
      const request = {
        video_path: state.metadata.path,
        start_sec: state.startSec,
        duration_sec: state.durationSec,
        keyframe_sec: state.keyframeSec,
        lossless_passthrough: state.losslessPassthrough,
        output_dir: null,
        edit: isEdited() ? {
          zoom: state.edit.zoom,
          offset_x: state.edit.offsetX,
          offset_y: state.edit.offsetY,
          blurred_background: state.edit.blurredBackground,
          settle: state.edit.settle,
          collage_videos: activeCollagePaths(),
        } : null,
      };

      const { result, history_record: record } = await invokeCommand('convert_video', { request });
      state.lastResult = result;
      // Judged from the finished file, not from the settings.
      state.lastResultReady = record.wallpaper_ready;
      state.lastResultScore = Number.isFinite(record.wallpaper_score) ? record.wallpaper_score : null;

      renderResult();
      dom.deliverySection.hidden = false;
      dom.deliverySection.scrollIntoView({ behavior: 'smooth', block: 'nearest' });

      if (record.wallpaper_ready) showToast(t('toast.converted'), 'success');
      else showToast(t('convert.notForWallpaper'), 'warn');
      loadHistory();
    } catch (err) {
      showToast(t('error.convert', { error: describeError(err) }), 'error');
    } finally {
      state.isConverting = false;
      dom.btnConvert.disabled = false;
      renderConvertLabel();
    }
  }

  async function runImportToPhotos(imagePath, videoPath, assetId) {
    try {
      const outcome = await invokeCommand('import_to_photos', {
        imagePath,
        videoPath,
        assetId,
      });
      showToast(t('outcome.photos_icloud'), outcome.success ? 'success' : 'warn');
      loadHistory();
    } catch (err) {
      if (err && typeof err === 'object' && err.code === 'photos_denied') {
        state.permissionBypassed = false;
        state.permissionStatus = { photos: 'denied', photos_ready: false, requires_gate: true };
        renderPermissionGate();
      }
      showToast(t('error.import', { error: describeError(err) }), 'error');
    }
  }

  async function runAirDrop(imagePath, videoPath, pvtPath) {
    try {
      const outcome = await invokeCommand('airdrop_live_photo', {
        imagePath,
        videoPath,
        pvtPath,
      });
      showToast(t('outcome.airdrop'), outcome.success ? 'success' : 'warn');
    } catch (err) {
      showToast(t('error.airdrop', { error: describeError(err) }), 'error');
    }
  }

  const isWindows = () => state.platform?.os === 'windows';
  const hasIcloudDir = () => Boolean(isWindows() && state.platform?.icloud_photos_dir);

  async function loadPlatformInfo() {
    try {
      const info = await invokeCommand('get_platform_info');
      if (info && typeof info === 'object') {
        state.platform = {
          os: info.os === 'windows' ? 'windows' : 'macos',
          has_adb: Boolean(info.has_adb),
          icloud_photos_dir: info.icloud_photos_dir || null,
        };
      }
    } catch (err) {
      console.warn('get_platform_info failed:', err);
    }
    renderPlatformUI();
    renderHistory();
    renderSettings();
  }

  function renderPlatformUI() {
    const win = isWindows();
    document.body.classList.toggle('platform-windows', win);

    document.querySelectorAll('[data-kbd-mac][data-kbd-win]').forEach((el) => {
      el.textContent = win ? el.dataset.kbdWin : el.dataset.kbdMac;
    });

    document.querySelectorAll('[data-macos-only]').forEach((el) => {
      el.hidden = win;
    });

    document.querySelectorAll('[data-windows-only]').forEach((el) => {
      el.hidden = !win;
    });

    if (dom.btnCopyIcloud) {
      dom.btnCopyIcloud.hidden = !hasIcloudDir();
    }
    if (dom.btnSendPhone) {
      dom.btnSendPhone.classList.toggle('delivery-primary', win);
    }
    if (dom.btnImportPhotos) {
      dom.btnImportPhotos.classList.toggle('delivery-primary', !win);
    }
    if (dom.revealFinderTitle) {
      dom.revealFinderTitle.textContent = t(win ? 'delivery.explorer' : 'delivery.finder');
    }
    if (dom.revealFinderSub) {
      dom.revealFinderSub.textContent = t(win ? 'delivery.explorerHint' : 'delivery.finderHint');
    }
    if (dom.labelOpenImageCapture) {
      dom.labelOpenImageCapture.textContent = t(win ? 'devices.openExplorerDevices' : 'devices.openImageCapture');
    }
    if (dom.channelsTitle) {
      dom.channelsTitle.textContent = t(win ? 'channels.titleWindows' : 'channels.title');
    }
    if (dom.channelsHint) {
      dom.channelsHint.textContent = t(win ? 'channels.hintWindows' : 'channels.hint');
    }
  }

  async function runCopyToIcloudPhotos(imagePath, videoPath) {
    try {
      const res = await invokeCommand('copy_to_icloud_photos', { imagePath, videoPath });
      showToast(t('toast.copiedIcloud', { dir: res?.dest_dir || state.platform.icloud_photos_dir || '' }), 'success');
    } catch (err) {
      showToast(t('error.copyIcloud', { error: describeError(err) }), 'error');
    }
  }

  async function runRevealInFinder(path) {
    try {
      const outcome = await invokeCommand('reveal_in_finder', { path });
      showToast(t(isWindows() ? 'outcome.explorer' : 'outcome.finder'), outcome.success ? 'info' : 'warn');
    } catch (err) {
      showToast(t(isWindows() ? 'error.explorer' : 'error.finder', { error: describeError(err) }), 'error');
    }
  }

  function renderTransferStatus() {
    if (!dom.transferStatus) return;
    if (state.transferMode === 'upload') {
      dom.transferStatus.textContent = state.uploadFilesCount > 0
        ? t('upload.received', { count: state.uploadFilesCount })
        : t('upload.waiting');
      return;
    }
    dom.transferStatus.textContent = state.transferDownloads > 0
      ? t('transfer.downloaded', { count: state.transferDownloads })
      : t('transfer.waiting');
  }

  function renderTransferModal() {
    const isUpload = state.transferMode === 'upload';
    const isAndroid = state.transferMode === 'android';
    if (dom.transferTitle) {
      dom.transferTitle.textContent = t(isUpload ? 'upload.title' : isAndroid ? 'transfer.androidTitle' : 'transfer.title');
    }
    if (dom.transferSubtitle) {
      dom.transferSubtitle.textContent = t(isUpload ? 'upload.subtitle' : isAndroid ? 'transfer.androidSubtitle' : 'transfer.subtitle');
    }
    if (dom.transferTips) {
      dom.transferTips.textContent = t(isUpload ? 'upload.tips' : isAndroid ? 'transfer.androidTips' : 'transfer.tips');
    }
    if (dom.transferAndroidActions) {
      dom.transferAndroidActions.hidden = !isAndroid;
    }
    renderTransferStatus();
  }

  async function stopActiveTransferServer() {
    if (state.transferPollTimer) {
      clearInterval(state.transferPollTimer);
      state.transferPollTimer = null;
    }
    const prevMode = state.transferMode;
    state.transferMode = null;
    state.transferAndroidPath = null;
    state.transferInfo = null;
    state.transferHandledUpload = false;
    try {
      if (prevMode === 'upload') {
        await invokeCommand('stop_phone_upload');
      } else if (prevMode === 'send' || prevMode === 'android') {
        await invokeCommand('stop_phone_transfer');
      }
    } catch (_) {}
  }

  async function openAndroidFileTransfer(motionJpgPath, title) {
    try {
      await stopActiveTransferServer();
      const info = await invokeCommand('start_android_file_transfer', {
        motionJpgPath,
        title: title || null,
      });
      state.transferMode = 'android';
      state.transferAndroidPath = motionJpgPath;
      state.transferInfo = info;
      state.transferDownloads = 0;
      dom.transferUrl.textContent = info.url;
      dom.transferQr.innerHTML = globalThis.QrCode ? globalThis.QrCode.toSvg(info.url) : '';
      renderTransferModal();
      dom.transferModal.hidden = false;
      state.transferPollTimer = setInterval(async () => {
        if (dom.transferModal.hidden || state.transferMode !== 'android') return;
        try {
          const status = await invokeCommand('get_phone_transfer_status');
          if (status) {
            state.transferDownloads = Number(status.downloads) || 0;
            renderTransferStatus();
          }
        } catch (_) {}
      }, 1500);
    } catch (err) {
      showToast(t('error.transfer', { error: describeError(err) }), 'error');
    }
  }

  async function openPhoneTransfer(imagePath, videoPath, pvtPath, title, keyframeOffsetSec) {
    try {
      await stopActiveTransferServer();
      const info = await invokeCommand('start_phone_transfer', {
        imagePath,
        videoPath,
        pvtPath,
        title: title || null,
        keyframeOffsetSec: Number.isFinite(keyframeOffsetSec) ? keyframeOffsetSec : null,
      });
      state.transferMode = 'send';
      state.transferInfo = info;
      state.transferDownloads = 0;
      dom.transferUrl.textContent = info.url;
      dom.transferQr.innerHTML = globalThis.QrCode ? globalThis.QrCode.toSvg(info.url) : '';
      renderTransferModal();
      dom.transferModal.hidden = false;
      state.transferPollTimer = setInterval(async () => {
        if (dom.transferModal.hidden || state.transferMode !== 'send') return;
        try {
          const status = await invokeCommand('get_phone_transfer_status');
          if (status) {
            state.transferDownloads = Number(status.downloads) || 0;
            renderTransferStatus();
          }
        } catch (_) {}
      }, 1500);
    } catch (err) {
      showToast(t('error.transfer', { error: describeError(err) }), 'error');
    }
  }

  async function openPhoneUpload() {
    try {
      await stopActiveTransferServer();
      const info = await invokeCommand('start_phone_upload');
      state.transferMode = 'upload';
      state.transferInfo = info;
      state.uploadFilesCount = 0;
      state.lastWarnedStaticCount = 0;
      state.transferHandledUpload = false;
      dom.transferUrl.textContent = info.url;
      dom.transferQr.innerHTML = globalThis.QrCode ? globalThis.QrCode.toSvg(info.url) : '';
      renderTransferModal();
      dom.transferModal.hidden = false;
      state.transferPollTimer = setInterval(async () => {
        if (dom.transferModal.hidden || state.transferMode !== 'upload' || state.transferHandledUpload) return;
        try {
          const status = await invokeCommand('get_phone_upload_status');
          if (!status || !Array.isArray(status.files) || status.files.length === 0) return;
          state.uploadFilesCount = status.files.length;
          renderTransferStatus();
          const video = status.files.find((f) => f.kind === 'video');
          const image = status.files.find((f) => f.kind === 'image');
          if (!status.done && !(video && image)) return;
          if (!video && image && image.path) {
            if (image.is_android_motion_photo) {
              // Single Android Motion Photo (MVIMG_*.jpg) -> convert to iPhone Live Photo
              state.transferHandledUpload = true;
              try {
                const converted = await invokeCommand('convert_android_motion_photo_to_ios', { inputPath: image.path });
                if (converted?.history_record) {
                  state.history = [converted.history_record, ...state.history.filter((x) => x.id !== converted.history_record.id)];
                  renderHistory();
                }
                showToast(t('upload.toastAndroidMotionConverted'), 'success');
                const res = converted.result;
                await openPhoneTransfer(res.image_path, res.video_path, res.pvt_path, image.name, res.keyframe_offset_sec);
                return;
              } catch (err) {
                showToast(t('error.androidToIos', { error: describeError(err) }), 'error');
                await closePhoneTransfer();
                return;
              }
            }
            // Plain static photo (e.g. iPad/iPhone Safari stripped the Live Photo .mov):
            // explain clearly instead of throwing an Android Motion Photo error, and keep listening.
            if (state.lastWarnedStaticCount !== status.files.length) {
              state.lastWarnedStaticCount = status.files.length;
              showToast(t('upload.staticPhotoHint', { name: image.name || '' }), 'warn');
            }
            return;
          }
          if (!video || !video.path) return;
          state.transferHandledUpload = true;
          await closePhoneTransfer();
          switchView('studio');
          await loadVideoPath(video.path);
          if (image && image.path) {
            showToast(t('upload.toastPairReceived', { name: video.name || image.name || '' }), 'success');
          } else {
            showToast(t('upload.toastVideoReceived', { name: video.name || '' }), 'success');
          }
        } catch (_) {}
      }, 1200);
    } catch (err) {
      showToast(t('error.upload', { error: describeError(err) }), 'error');
    }
  }

  async function closePhoneTransfer() {
    dom.transferModal.hidden = true;
    await stopActiveTransferServer();
  }

  async function runPushToAndroid(imagePath, videoPath, keyframeOffsetSec) {
    try {
      const res = await invokeCommand('push_to_android', {
        imagePath,
        videoPath,
        keyframeOffsetSec: Number.isFinite(keyframeOffsetSec) ? keyframeOffsetSec : null,
      });
      showToast(t('toast.androidPushed', { path: res.device_path }), 'success');
    } catch (err) {
      showToast(t('error.pushAndroid', { error: describeError(err) }), 'error');
    }
  }

  async function runExportAndroidMotionPhoto(imagePath, videoPath, keyframeOffsetSec) {
    try {
      const res = await invokeCommand('export_android_motion_photo', {
        imagePath,
        videoPath,
        keyframeOffsetSec: Number.isFinite(keyframeOffsetSec) ? keyframeOffsetSec : null,
      });
      showToast(t('toast.androidExported', { path: res.output_path }), 'success');
      await runRevealInFinder(res.output_path);
    } catch (err) {
      showToast(t('error.exportAndroid', { error: describeError(err) }), 'error');
    }
  }

  async function runSendViaBluetooth(imagePath, videoPath, keyframeOffsetSec) {
    try {
      const outcome = await invokeCommand('send_via_bluetooth', {
        imagePath,
        videoPath,
        keyframeOffsetSec: Number.isFinite(keyframeOffsetSec) ? keyframeOffsetSec : null,
      });
      showToast(t('outcome.bluetooth_android'), outcome.success ? 'success' : 'warn');
    } catch (err) {
      showToast(t('error.bluetooth', { error: describeError(err) }), 'error');
    }
  }

  // =========================================================================
  // Standalone Apple Official Live Photo Settling Audit View
  // =========================================================================

  function latestAuditablePath() {
    if (state.lastResult) {
      return state.lastResult.pvt_path || state.lastResult.video_path || state.lastResult.image_path;
    }
    const rec = state.history.find((r) => !r.files_missing && (r.pvt_path || r.video_path));
    return rec ? (rec.pvt_path || rec.video_path) : null;
  }

  function updateAuditToolbar() {
    if (dom.btnAuditLatest) {
      dom.btnAuditLatest.hidden = !latestAuditablePath();
    }
    if (dom.btnAuditCopy) {
      dom.btnAuditCopy.hidden = !state.auditReport;
    }
  }

  async function pickAndAuditLivePhoto() {
    try {
      const selected = await invokeCommand('pick_live_photo_file', {
        title: t('audit.pickerTitle'),
        filterName: t('audit.pickerFilter'),
      });
      if (selected) {
        await runOfficialAudit(selected);
      }
    } catch (err) {
      showToast(t('error.audit', { error: describeError(err) }), 'error');
    }
  }

  async function runOfficialAudit(inputPath) {
    if (!inputPath) return;
    if (state.view !== 'audit') {
      switchView('audit');
    }
    state.auditLoading = true;
    if (dom.auditEmpty) dom.auditEmpty.hidden = true;
    if (dom.auditReport) dom.auditReport.hidden = true;
    if (dom.auditLoading) dom.auditLoading.hidden = false;

    try {
      const report = await invokeCommand('audit_live_photo', { inputPath });
      state.auditReport = report;
      renderAuditReport();
    } catch (err) {
      state.auditReport = null;
      if (dom.auditEmpty) dom.auditEmpty.hidden = false;
      showToast(t('error.audit', { error: describeError(err) }), 'error');
    } finally {
      state.auditLoading = false;
      if (dom.auditLoading) dom.auditLoading.hidden = true;
      updateAuditToolbar();
    }
  }

  function renderAuditReport() {
    updateAuditToolbar();
    const rep = state.auditReport;
    if (!rep) {
      if (dom.auditEmpty) dom.auditEmpty.hidden = false;
      if (dom.auditReport) dom.auditReport.hidden = true;
      return;
    }
    if (dom.auditEmpty) dom.auditEmpty.hidden = true;
    if (dom.auditReport) dom.auditReport.hidden = false;

    const pass = Boolean(rep.can_enable_settling);
    dom.auditVerdictCard.className = `audit-verdict-card ${pass ? 'pass' : 'fail'}`;
    dom.auditSettlingBadge.textContent = pass ? 'canEnableSettling: YES' : 'canEnableSettling: NO';
    const fileName = (rep.mov_path || '').split(/[\\/]/).pop() || 'LivePhoto.mov';
    dom.auditFileName.textContent = fileName;
    dom.auditFilePath.textContent = rep.still_path ? `${rep.mov_path} + ${rep.still_path.split(/[\\/]/).pop()}` : rep.mov_path;
    dom.auditScorePill.textContent = t('inspector.score', { score: rep.score });
    dom.auditScorePill.className = `score-pill ${pass ? '' : 'fail'}`;

    const metrics = [
      { label: t('audit.metricTimescale'), value: rep.mvhd_timescale ? `${rep.mvhd_timescale} ticks/s` : '—' },
      { label: t('audit.metricStillTime'), value: rep.still_time_sec != null ? `${Number(rep.still_time_sec).toFixed(6)}s` : '—' },
      { label: t('audit.metricDeltaNs'), value: rep.timing_delta_ns != null ? `${rep.timing_delta_ns} ns` : '—' },
      { label: t('audit.metricPreFrames'), value: rep.pre_cover_frames != null ? `${rep.pre_cover_frames} frames` : '—' },
      { label: t('audit.metricTotalFrames'), value: `${rep.total_frames} (${rep.hidden_preroll_frames} pre-roll)` },
      { label: t('audit.metricResolution'), value: `${rep.width}×${rep.height} · ${Number(rep.fps).toFixed(2)} fps · ${Number(rep.duration_sec).toFixed(2)}s` },
      { label: t('audit.metricMovUuid'), value: rep.mov_asset_id || 'missing' },
      { label: t('audit.metricStillUuid'), value: rep.still_asset_id || '—' },
    ];
    dom.auditMetricsGrid.innerHTML = metrics.map((m) => `
      <div class="audit-metric-cell">
        <span class="audit-metric-label">${escapeHtml(m.label)}</span>
        <span class="audit-metric-value mono">${escapeHtml(m.value)}</span>
      </div>
    `).join('');

    dom.auditFlagsList.innerHTML = (rep.flags || []).map((f) => {
      const st = f.status === 'fail' ? 'fail' : f.status === 'warn' ? 'warn' : 'pass';
      return `
        <div class="audit-flag-row ${st}">
          <div class="audit-flag-name mono">${escapeHtml(f.flag_name)}</div>
          <div class="audit-flag-val mono ${st}">= ${f.value}</div>
          <div class="audit-flag-measured mono">${escapeHtml(f.measured)}</div>
          <div class="audit-flag-expected">${escapeHtml(f.expected)}</div>
        </div>
      `;
    }).join('');

    dom.auditDumpPre.textContent = rep.apple_status_dump || '';
  }

  async function convertIosLivePhotoToAndroidDialog() {
    try {
      const selected = await invokeCommand('pick_live_photo_file', {
        title: t('android.pickerTitle'),
        filterName: t('android.pickerFilter'),
      });
      if (!selected) return;
      const res = await invokeCommand('convert_live_photo_to_android', { inputPath: selected });
      showToast(t('toast.androidExported', { path: res.output_path }), 'success');
      const fileName = res.output_path.split(/[\\/]/).pop() || 'Android Motion Photo';
      await openAndroidFileTransfer(res.output_path, fileName);
    } catch (err) {
      showToast(t('error.exportAndroid', { error: describeError(err) }), 'error');
    }
  }

  async function convertAndroidMotionPhotoToIosDialog() {
    try {
      const selected = await invokeCommand('pick_android_motion_photo', {
        title: t('android.toIosPickerTitle'),
        filterName: t('android.toIosPickerFilter'),
      });
      if (!selected) return;
      const converted = await invokeCommand('convert_android_motion_photo_to_ios', { inputPath: selected });
      if (converted?.history_record) {
        state.history = [converted.history_record, ...state.history.filter((x) => x.id !== converted.history_record.id)];
        renderHistory();
      }
      const res = converted.result;
      const fileName = selected.split(/[\\/]/).pop() || 'LivePhoto';
      showToast(t('toast.androidToIosDone', { name: fileName }), 'success');
      await openPhoneTransfer(res.image_path, res.video_path, res.pvt_path, fileName, res.keyframe_offset_sec);
    } catch (err) {
      showToast(t('error.androidToIos', { error: describeError(err) }), 'error');
    }
  }

  // =========================================================================
  // Library View (History)
  // =========================================================================

  async function loadHistory() {
    try {
      const records = await invokeCommand('get_history');
      state.history = Array.isArray(records) ? records : [];
      renderHistory();
      loadThumbnails();
    } catch (err) {
      showToast(t('error.loadHistory', { error: describeError(err) }), 'error');
    }
  }

  /** Reads the missing covers one at a time, so a long list never blocks the rest of the app. */
  async function loadThumbnails() {
    if (state.isLoadingThumbnails) return;
    state.isLoadingThumbnails = true;
    const next = () => state.history.find((rec) => !rec.files_missing && !state.thumbnails.has(rec.id));
    for (let rec = next(); rec; rec = next()) {
      let url = null;
      try {
        url = await invokeCommand('get_history_thumbnail', { id: rec.id });
      } catch (err) {
        console.warn('get_history_thumbnail failed:', err);
      }
      state.thumbnails.set(rec.id, url);
      const holder = dom.libraryList.querySelector(`[data-thumb="${CSS.escape(rec.id)}"]`);
      if (url && holder) holder.innerHTML = thumbnailHtml(rec);
    }
    state.isLoadingThumbnails = false;
  }

  function thumbnailHtml(rec) {
    const url = rec.files_missing ? null : state.thumbnails.get(rec.id);
    if (url) return `<img src="${escapeHtml(url)}" alt="" draggable="false" />`;
    return `<svg width="22" height="22" viewBox="0 0 24 24" fill="none" aria-hidden="true">
      <rect x="4" y="3" width="16" height="18" rx="3" stroke="currentColor" stroke-width="1.5" />
      <circle cx="9.5" cy="9" r="1.6" fill="currentColor" />
      <path d="M5 17.5L10 13L13 15.6L15.5 13.4L19 16.8" stroke="currentColor" stroke-width="1.5" stroke-linejoin="round" />
    </svg>`;
  }

  function renderHistory() {
    const total = state.history.length;
    dom.navHistoryCount.hidden = total === 0;
    dom.navHistoryCount.textContent = String(total);

    const q = state.historyQuery.trim().toLowerCase();
    const filtered = q
      ? state.history.filter((r) =>
          (r.source_name || '').toLowerCase().includes(q) ||
          (r.asset_id || '').toLowerCase().includes(q)
        )
      : state.history;

    dom.libraryEmpty.hidden = filtered.length > 0;
    dom.libraryList.hidden = filtered.length === 0;

    if (filtered.length === 0) {
      dom.libraryList.innerHTML = '';
      return;
    }

    const win = isWindows();
    const showIcloud = hasIcloudDir();
    dom.libraryList.innerHTML = filtered.map((rec) => {
      const isPassthrough = rec.mode === 'passthrough';
      const disabledAttr = rec.files_missing ? 'disabled' : '';
      const actions = [
        `<button class="btn-secondary" data-action="edit" data-id="${escapeHtml(rec.id)}" type="button" ${rec.source_missing ? `disabled title="${escapeHtml(t('library.sourceMissing'))}"` : ''}>${t('library.openInStudio')}</button>`,
      ];
      if (win) {
        actions.push(`<button class="btn-secondary btn-history-primary" data-action="phone" data-id="${escapeHtml(rec.id)}" type="button" ${disabledAttr}>${t('library.sendPhone')}</button>`);
        if (showIcloud) {
          actions.push(`<button class="btn-secondary" data-action="icloud" data-id="${escapeHtml(rec.id)}" type="button" ${disabledAttr}>${t('library.icloud')}</button>`);
        }
        actions.push(`<button class="btn-secondary" data-action="android" data-id="${escapeHtml(rec.id)}" type="button" ${disabledAttr}>${t('library.pushAndroid')}</button>`);
        actions.push(`<button class="btn-secondary" data-action="export-android" data-id="${escapeHtml(rec.id)}" type="button" ${disabledAttr}>${t('library.exportAndroid')}</button>`);
        actions.push(`<button class="btn-secondary" data-action="audit" data-id="${escapeHtml(rec.id)}" type="button" ${disabledAttr}>${t('library.audit')}</button>`);
        actions.push(`<button class="btn-secondary" data-action="finder" data-id="${escapeHtml(rec.id)}" type="button" ${disabledAttr}>${t('library.explorer')}</button>`);
      } else {
        actions.push(`<button class="btn-secondary btn-history-primary" data-action="photos" data-id="${escapeHtml(rec.id)}" type="button" ${disabledAttr}>${t('library.import')}</button>`);
        actions.push(`<button class="btn-secondary" data-action="airdrop" data-id="${escapeHtml(rec.id)}" type="button" ${disabledAttr}>AirDrop</button>`);
        actions.push(`<button class="btn-secondary" data-action="phone" data-id="${escapeHtml(rec.id)}" type="button" ${disabledAttr}>${t('library.sendPhone')}</button>`);
        actions.push(`<button class="btn-secondary" data-action="android" data-id="${escapeHtml(rec.id)}" type="button" ${disabledAttr}>${t('library.pushAndroid')}</button>`);
        actions.push(`<button class="btn-secondary" data-action="export-android" data-id="${escapeHtml(rec.id)}" type="button" ${disabledAttr}>${t('library.exportAndroid')}</button>`);
        actions.push(`<button class="btn-secondary" data-action="audit" data-id="${escapeHtml(rec.id)}" type="button" ${disabledAttr}>${t('library.audit')}</button>`);
        actions.push(`<button class="btn-secondary" data-action="finder" data-id="${escapeHtml(rec.id)}" type="button" ${disabledAttr}>${t('library.finder')}</button>`);
      }
      actions.push(`<button class="btn-ghost btn-danger-ghost" data-action="delete" data-id="${escapeHtml(rec.id)}" type="button">${t('library.delete')}</button>`);

      return `
        <article class="history-card" data-id="${escapeHtml(rec.id)}">
          <div class="history-card-top">
            <div class="history-thumb" data-thumb="${escapeHtml(rec.id)}">${thumbnailHtml(rec)}</div>
            <div class="history-title-wrap">
              <div class="history-name" title="${escapeHtml(rec.source_name)}">${escapeHtml(rec.source_name)}</div>
              <div class="history-meta mono">
                ${rec.width}×${rec.height} · ${Number(rec.fps).toFixed(0)}fps · ${Number(rec.duration_sec).toFixed(2)}s · ${escapeHtml(rec.created_at)}
              </div>
              <div class="history-badges">
            ${rec.wallpaper_ready
              ? `<span class="badge badge-green">${Number.isFinite(rec.wallpaper_score) ? t('badge.passScore', { score: rec.wallpaper_score }) : t('badge.passWallpaper')}</span>`
              : `<span class="badge badge-red">${Number.isFinite(rec.wallpaper_score) ? t('badge.failScore', { score: rec.wallpaper_score }) : t('badge.failWallpaper')}</span>`}
            ${isPassthrough ? `<span class="badge badge-blue">${t('badge.passthrough')}</span>` : `<span class="badge badge-neutral">${t('badge.reencoded')}</span>`}
            ${rec.imported_to_photos ? `<span class="badge badge-blue">${t('badge.imported')}</span>` : ''}
            ${rec.files_missing ? `<span class="badge badge-red">${t('badge.filesMissing')}</span>` : ''}
              </div>
            </div>
          </div>

          <div class="history-actions">
            ${actions.join('\n            ')}
          </div>
        </article>
      `;
    }).join('');
  }

  async function handleHistoryAction(e) {
    const btn = e.target.closest('button[data-action]');
    if (!btn) return;
    const id = btn.dataset.id;
    const action = btn.dataset.action;
    const rec = state.history.find((item) => item.id === id);
    if (!rec) return;

    if (action === 'edit') {
      await loadVideoPath(rec.source_path);
    } else if (action === 'phone') {
      await openPhoneTransfer(rec.image_path, rec.video_path, rec.pvt_path, rec.source_name, -1);
    } else if (action === 'icloud') {
      await runCopyToIcloudPhotos(rec.image_path, rec.video_path);
    } else if (action === 'android') {
      await runPushToAndroid(rec.image_path, rec.video_path, -1);
    } else if (action === 'export-android') {
      await runExportAndroidMotionPhoto(rec.image_path, rec.video_path, -1);
    } else if (action === 'audit') {
      await runOfficialAudit(rec.pvt_path || rec.video_path || rec.image_path);
    } else if (action === 'photos') {
      await runImportToPhotos(rec.image_path, rec.video_path, rec.asset_id);
    } else if (action === 'airdrop') {
      await runAirDrop(rec.image_path, rec.video_path, rec.pvt_path);
    } else if (action === 'finder') {
      await runRevealInFinder(rec.pvt_path || rec.image_path);
    } else if (action === 'delete') {
      try {
        const updated = await invokeCommand('delete_history_record', { id });
        state.history = Array.isArray(updated) ? updated : state.history.filter((x) => x.id !== id);
        renderHistory();
        showToast(t('toast.recordDeleted'), 'info');
      } catch (err) {
        showToast(t('error.deleteRecord', { error: describeError(err) }), 'error');
      }
    }
  }

  // =========================================================================
  // Devices View (USB iPhone Detection)
  // =========================================================================

  async function refreshDevices(showFeedback = true) {
    try {
      const devices = await invokeCommand('list_connected_iphones');
      const next = Array.isArray(devices) ? devices : [];
      const changed = JSON.stringify(next) !== JSON.stringify(state.devices);
      state.devices = next;
      if (changed || showFeedback) renderDevices();
      if (showFeedback) {
        showToast(
          state.devices.length > 0
            ? t('toast.devicesFound', { count: state.devices.length })
            : t('toast.devicesNone'),
          state.devices.length > 0 ? 'success' : 'info'
        );
      }
    } catch (err) {
      if (showFeedback) {
        showToast(t('error.detectDevices', { error: describeError(err) }), 'error');
      }
    }
  }

  function renderDevices() {
    const count = state.devices.length;
    const connected = count > 0;

    dom.navDeviceDot.classList.toggle('connected', connected);
    dom.navDeviceDot.title = connected ? t('devices.connectedName', { name: state.devices[0].name }) : t('devices.none');
    dom.titleDeviceDot.classList.toggle('connected', connected);
    dom.titleDeviceText.textContent = connected
      ? count === 1
        ? state.devices[0].name
        : t('devices.connectedCount', { count })
      : t('devices.notConnected');

    if (!connected) {
      dom.deviceList.innerHTML = `
        <div class="device-card device-card-empty">
          <div style="display:flex;align-items:center;gap:12px;">
            <div class="device-icon-box" aria-hidden="true">
              <svg width="20" height="20" viewBox="0 0 20 20" fill="none">
                <rect x="5.5" y="2" width="9" height="16" rx="2.2" stroke="currentColor" stroke-width="1.5" />
                <path d="M8.5 4.2H11.5" stroke="currentColor" stroke-width="1.3" stroke-linecap="round" />
              </svg>
            </div>
            <div class="device-info">
              <div class="device-name">${t('devices.emptyTitle')}</div>
              <div class="device-detail">${t('devices.emptyHint')}</div>
            </div>
          </div>
          <button class="btn-secondary" id="btn-empty-refresh-devices" type="button">${t('devices.checkAgain')}</button>
        </div>
      `;
      const btn = $('btn-empty-refresh-devices');
      if (btn) btn.addEventListener('click', () => refreshDevices(true));
      return;
    }

    dom.deviceList.innerHTML = state.devices.map((dev) => {
      const modelLabel = dev.marketing_name || dev.model;
      const versionPart = dev.ios_version ? ` · iOS ${dev.ios_version}` : '';
      const serialPart = dev.serial ? ` · ••••${dev.serial.slice(-4)}` : '';
      return `
      <div class="device-card">
        <div class="device-icon-box" aria-hidden="true">
          <svg width="20" height="20" viewBox="0 0 20 20" fill="none">
            <rect x="5.5" y="2" width="9" height="16" rx="2.2" stroke="currentColor" stroke-width="1.5" />
            <path d="M8.5 4.2H11.5" stroke="currentColor" stroke-width="1.3" stroke-linecap="round" />
            <circle cx="10" cy="15.3" r="0.8" fill="currentColor" />
          </svg>
        </div>
        <div class="device-info">
          <div class="device-name">${escapeHtml(dev.name)}</div>
          <div class="device-detail mono">${escapeHtml(modelLabel)}${escapeHtml(versionPart)}${escapeHtml(serialPart)}</div>
        </div>
        <span class="badge badge-green">${escapeHtml(dev.connection || 'USB')}</span>
      </div>
    `;
    }).join('');
  }

  async function loadIphoneVideos() {
    if (state.isLoadingIphoneVideos) return;
    state.isLoadingIphoneVideos = true;
    renderIphoneVideos();
    try {
      const videos = await invokeCommand('list_iphone_videos');
      state.iphoneVideos = Array.isArray(videos) ? videos : [];
      renderIphoneVideos();
      showToast(t('toast.videosLoaded', { count: state.iphoneVideos.length }), state.iphoneVideos.length > 0 ? 'success' : 'info');
    } catch (err) {
      showToast(t('error.listIphoneVideos', { error: describeError(err) }), 'error');
    } finally {
      state.isLoadingIphoneVideos = false;
      renderIphoneVideos();
    }
  }

  async function importIphoneVideo(itemName) {
    if (state.pullingVideoId) return;
    state.pullingVideoId = itemName;
    renderIphoneVideos();
    try {
      const res = await invokeCommand('pull_iphone_video', { itemName });
      if (res?.local_path) {
        showToast(t('toast.videoPulled', { name: itemName }), 'success');
        switchView('studio');
        await loadVideoPath(res.local_path);
      }
    } catch (err) {
      showToast(t('error.pullIphoneVideo', { error: describeError(err) }), 'error');
    } finally {
      state.pullingVideoId = null;
      renderIphoneVideos();
    }
  }

  function renderIphoneVideos() {
    if (!dom.iphoneVideoList) return;
    dom.btnLoadIphoneVideos.disabled = state.isLoadingIphoneVideos;
    dom.btnLoadIphoneVideosLabel.textContent = state.isLoadingIphoneVideos
      ? t('devices.loadingVideos')
      : t('devices.loadVideos');

    if (state.iphoneVideos.length === 0) {
      dom.iphoneVideoList.innerHTML = `
        <div class="device-card device-card-empty">
          <div class="device-info">
            <div class="device-name">${t('devices.videosEmptyTitle')}</div>
            <div class="device-detail">${t('devices.videosEmptyHint')}</div>
          </div>
        </div>
      `;
      return;
    }

    dom.iphoneVideoList.innerHTML = state.iphoneVideos.map((vid) => {
      const isPulling = state.pullingVideoId === vid.name;
      const dur = vid.duration_sec > 0 ? `${vid.duration_sec.toFixed(1)}s` : '—';
      const size = formatBytes(vid.size_bytes || 0);
      const dateStr = vid.created_at ? vid.created_at.slice(0, 16).replace('T', ' ') : '';
      return `
        <div class="iphone-video-row">
          <div class="iphone-video-info">
            <div class="iphone-video-name">${escapeHtml(vid.name)}</div>
            <div class="iphone-video-meta mono">${escapeHtml(dur)} · ${escapeHtml(size)}${dateStr ? ` · ${escapeHtml(dateStr)}` : ''}</div>
          </div>
          <button
            class="btn-secondary"
            type="button"
            data-pull-video="${escapeHtml(vid.name)}"
            ${state.pullingVideoId ? 'disabled' : ''}
          >
            ${isPulling ? t('devices.importingVideo') : t('devices.importToStudio')}
          </button>
        </div>
      `;
    }).join('');
  }

  // =========================================================================
  // Native Tauri v2 Drag-and-Drop + HTML5 Drag Feedback
  // =========================================================================

  function extractFirstVideoPath(paths) {
    if (!Array.isArray(paths) || paths.length === 0) return null;
    for (const p of paths) {
      const ext = String(p).split('.').pop()?.toLowerCase() || '';
      if (VIDEO_EXTENSIONS.has(ext)) return p;
    }
    return paths[0];
  }

  async function setupDragAndDrop() {
    // Tauri v2 native window drag-drop events
    if (window.__TAURI__?.event?.listen) {
      try {
        await window.__TAURI__.event.listen('tauri://drag-enter', () => {
          dom.dragOverlay.hidden = false;
        });
        await window.__TAURI__.event.listen('tauri://drag-leave', () => {
          dom.dragOverlay.hidden = true;
        });
        await window.__TAURI__.event.listen('tauri://drag-drop', (event) => {
          dom.dragOverlay.hidden = true;
          const paths = event?.payload?.paths || event?.payload;
          const videoPath = extractFirstVideoPath(paths);
          if (videoPath) {
            loadVideoPath(videoPath);
          }
        });
      } catch (err) {
        console.warn('Tauri drag-drop listener setup failed:', err);
      }
    }

    // Standard browser drag-over fallback (also prevents WebKit from navigating to dropped file)
    let dragDepth = 0;
    window.addEventListener('dragenter', (e) => {
      e.preventDefault();
      dragDepth += 1;
      dom.dragOverlay.hidden = false;
    });
    window.addEventListener('dragover', (e) => {
      e.preventDefault();
    });
    window.addEventListener('dragleave', (e) => {
      e.preventDefault();
      dragDepth = Math.max(0, dragDepth - 1);
      if (dragDepth === 0) {
        dom.dragOverlay.hidden = true;
      }
    });
    window.addEventListener('drop', (e) => {
      e.preventDefault();
      dragDepth = 0;
      dom.dragOverlay.hidden = true;
      if (!isTauri()) {
        const file = e.dataTransfer?.files?.[0];
        if (file) {
          loadVideoPath(`/Users/demo/Movies/${file.name}`);
        }
      }
    });
  }

  // =========================================================================
  // Keyboard Shortcuts (⌘O, ⌘E, ⌘I, ⌘⇧A, ⌘R, ⌘/, Esc)
  // =========================================================================

  function toggleShortcutsModal(forceOpen) {
    const shouldOpen = forceOpen !== undefined ? forceOpen : dom.shortcutsModal.hidden;
    dom.shortcutsModal.hidden = !shouldOpen;
  }

  // =========================================================================
  // Settings
  // =========================================================================

  async function toggleSettings(open = dom.settingsModal.hidden) {
    dom.settingsModal.hidden = !open;
    if (!open) {
      dom.btnSettings.focus();
      return;
    }
    toggleShortcutsModal(false);
    dom.btnCloseSettings.focus();
    await refreshSettings();
  }

  async function refreshSettings() {
    try {
      state.settings = await invokeCommand('get_settings');
      state.cache = await invokeCommand('get_cache_summary');
    } catch (err) {
      showToast(t('error.loadSettings', { error: describeError(err) }), 'error');
    }
    renderSettings();
  }

  function renderSettings() {
    const { settings, cache } = state;
    const size = (bytes) => (cache ? (bytes ? formatBytes(bytes) : '0 B') : '—');
    dom.btnOpenExport.textContent = t(isWindows() ? 'settings.openExplorer' : 'settings.openFinder');
    dom.settingsExportPath.textContent = settings ? settings.export_dir || settings.default_export_dir : '—';
    dom.btnOpenExport.disabled = !settings;
    dom.btnResetExport.hidden = !settings?.export_dir;
    dom.settingsCacheTotal.textContent = size(cache?.total_bytes);
    dom.settingsCacheImports.textContent = size(cache?.imports_bytes);
    dom.settingsCacheStaging.textContent = size(cache?.staging_bytes);
    dom.btnClearCache.disabled = state.isClearingCache || !cache?.file_count;
  }

  async function chooseExportFolder() {
    try {
      const dir = await invokeCommand('pick_export_dir', { title: t('settings.pickerTitle') });
      if (!dir) return;
      await refreshSettings();
      showToast(t('toast.exportFolderChanged'), 'success');
    } catch (err) {
      showToast(t('error.saveSettings', { error: describeError(err) }), 'error');
    }
  }

  async function resetExportFolder() {
    try {
      state.settings = await invokeCommand('reset_export_dir');
      renderSettings();
      showToast(t('toast.exportFolderReset'), 'success');
    } catch (err) {
      showToast(t('error.saveSettings', { error: describeError(err) }), 'error');
    }
  }

  async function clearCache() {
    const before = state.cache?.total_bytes ?? 0;
    state.isClearingCache = true;
    renderSettings();
    try {
      state.cache = await invokeCommand('clear_cache');
      const freed = formatBytes(Math.max(1, before - state.cache.total_bytes));
      showToast(t(state.cache.file_count ? 'toast.cacheClearedPartly' : 'toast.cacheCleared', { size: freed }), 'success');
      loadHistory(); // entries made from an iPhone copy can no longer be edited
    } catch (err) {
      showToast(t('error.clearCache', { error: describeError(err) }), 'error');
    } finally {
      state.isClearingCache = false;
      renderSettings();
    }
  }

  function setupKeyboardShortcuts() {
    window.addEventListener('keydown', (e) => {
      if (state.fullscreenOpen) {
        if (e.key === 'Escape' || e.key.toLowerCase() === 'f') {
          e.preventDefault();
          closeFullscreenInspect();
        } else if (e.key === ' ') {
          e.preventDefault();
          playFullscreenPreview();
        }
        return;
      }
      if (e.key === 'Escape' && !dom.shortcutsModal.hidden) {
        e.preventDefault();
        toggleShortcutsModal(false);
        return;
      }
      if (!dom.settingsModal.hidden) {
        if (e.key === 'Escape' || ((e.metaKey || e.ctrlKey) && e.key === ',')) {
          e.preventDefault();
          toggleSettings(false);
        }
        return; // the page behind must not react
      }
      if (!dom.transferModal.hidden) {
        if (e.key === 'Escape') {
          e.preventDefault();
          closePhoneTransfer();
        }
        return;
      }

      if (e.key === ' ' && state.view === 'studio' && !e.target.closest('button, input, select, [role=button]')) {
        e.preventDefault();
        playPreview();
        return;
      }

      if (!e.metaKey && !e.ctrlKey && !e.altKey && e.key.toLowerCase() === 'f' && state.view === 'studio' && state.metadata && !e.target.closest('input, textarea, select')) {
        e.preventDefault();
        openFullscreenInspect();
        return;
      }

      const mod = e.metaKey || e.ctrlKey;
      if (!mod) return;

      const key = e.key.toLowerCase();

      if (key === 'w' && !e.shiftKey && state.view === 'studio' && state.metadata) {
        e.preventDefault();
        closeCurrentVideo();
      } else if (key === 'o' && !e.shiftKey) {
        e.preventDefault();
        openVideoDialog();
      } else if (key === 'e' && !e.shiftKey) {
        e.preventDefault();
        if (state.metadata) {
          convertCurrentVideo();
        } else {
          showToast(t('toast.needVideo', { shortcut: isWindows() ? 'Ctrl+O' : '⌘O' }), 'info');
        }
      } else if (key === 'i' && !e.shiftKey && !isWindows()) {
        e.preventDefault();
        if (state.lastResult) {
          runImportToPhotos(state.lastResult.image_path, state.lastResult.video_path, state.lastResult.asset_id);
        } else {
          showToast(t('toast.needLivePhotoImport'), 'info');
        }
      } else if (key === 'a' && e.shiftKey && !isWindows()) {
        e.preventDefault();
        if (state.lastResult) {
          runAirDrop(state.lastResult.image_path, state.lastResult.video_path, state.lastResult.pvt_path);
        } else {
          showToast(t('toast.needLivePhotoAirdrop'), 'info');
        }
      } else if (key === 'r' && !e.shiftKey) {
        e.preventDefault();
        refreshDevices(true);
      } else if (e.key === '/') {
        e.preventDefault();
        toggleShortcutsModal();
      } else if (e.key === ',') {
        e.preventDefault();
        toggleSettings(true);
      }
    });
  }

  // =========================================================================
  // Event Binding & Boot
  // =========================================================================

  function bindEvents() {
    dom.navItems.forEach((btn) => {
      btn.addEventListener('click', () => switchView(btn.dataset.view));
    });

    dom.titleDevicePill.addEventListener('click', () => switchView('devices'));
    dom.titleActionClose?.addEventListener('click', closeCurrentVideo);
    dom.titleActionOpen.addEventListener('click', openVideoDialog);
    dom.titleActionRefresh.addEventListener('click', () => refreshDevices(true));

    dom.btnEmptyOpen.addEventListener('click', (e) => {
      e.stopPropagation();
      openVideoDialog();
    });
    dom.btnEmptyUploadPhone.addEventListener('click', (e) => {
      e.stopPropagation();
      openPhoneUpload();
    });
    dom.btnEmptyIosToAndroid.addEventListener('click', (e) => {
      e.stopPropagation();
      convertIosLivePhotoToAndroidDialog();
    });
    dom.btnEmptyAndroidToIos.addEventListener('click', (e) => {
      e.stopPropagation();
      convertAndroidMotionPhotoToIosDialog();
    });
    dom.studioDropzone.addEventListener('click', openVideoDialog);
    dom.studioDropzone.addEventListener('keydown', (e) => {
      if (e.key === 'Enter' || e.key === ' ') {
        e.preventDefault();
        openVideoDialog();
      }
    });

    dom.btnPlayPreview.addEventListener('click', playPreview);
    dom.btnModeOriginal.addEventListener('click', () => setPreviewMode('original'));
    dom.btnModeLockscreen.addEventListener('click', () => setPreviewMode('iphone'));
    dom.btnModeIpad?.addEventListener('click', () => setPreviewMode('ipad'));
    dom.btnModeFoldable?.addEventListener('click', () => setPreviewMode('foldable'));
    dom.btnFullscreenInspect?.addEventListener('click', openFullscreenInspect);
    dom.screenFitCategories?.addEventListener('click', (e) => {
      const btn = e.target.closest('[data-preview-cat]');
      if (!btn) return;
      setPreviewMode(btn.dataset.previewCat);
    });
    dom.btnFitForIphone?.addEventListener('click', () => {
      setPreviewMode('iphone');
      setDockTab('framing');
    });

    dom.dockTabs?.forEach((btn) => {
      btn.addEventListener('click', () => setDockTab(btn.dataset.dockTab));
    });
    dom.btnCtaVerdict?.addEventListener('click', () => {
      dom.passVerdictBanner?.scrollIntoView({ behavior: 'smooth', block: 'center' });
    });
    dom.btnCollagePick1?.addEventListener('click', () => pickCollageVideo(0));
    dom.btnCollagePick2?.addEventListener('click', () => pickCollageVideo(1));
    dom.btnCollageRemove1?.addEventListener('click', () => removeCollageVideo(0));
    dom.btnCollageRemove2?.addEventListener('click', () => removeCollageVideo(1));
    dom.btnCollageClear?.addEventListener('click', clearCollage);
    dom.framingPresetButtons?.forEach((btn) => {
      btn.addEventListener('click', () => applyFramingPreset(btn.dataset.framePreset));
    });

    dom.btnFsPlay?.addEventListener('click', playFullscreenPreview);
    dom.btnFsOriginal?.addEventListener('click', () => setPreviewMode('original'));
    dom.btnFsLockscreen?.addEventListener('click', () => setPreviewMode('iphone'));
    dom.btnFsIpad?.addEventListener('click', () => setPreviewMode('ipad'));
    dom.btnFsFoldable?.addEventListener('click', () => setPreviewMode('foldable'));
    dom.btnFsToggleHud?.addEventListener('click', () => {
      state.fullscreenHudVisible = !state.fullscreenHudVisible;
      if (dom.fsHud) dom.fsHud.hidden = !state.fullscreenHudVisible;
    });
    dom.btnFsClose?.addEventListener('click', closeFullscreenInspect);

    dom.btnAuditPick?.addEventListener('click', pickAndAuditLivePhoto);
    dom.btnAuditEmptyPick?.addEventListener('click', pickAndAuditLivePhoto);
    dom.btnAuditLatest?.addEventListener('click', () => {
      const target = latestAuditablePath();
      if (target) runOfficialAudit(target);
    });
    dom.btnAuditCopy?.addEventListener('click', async () => {
      if (!state.auditReport?.apple_status_dump) return;
      try {
        await navigator.clipboard.writeText(state.auditReport.apple_status_dump);
        showToast(t('audit.copiedDump'), 'success');
      } catch (_) {}
    });

    dom.togglePassthrough.addEventListener('change', () => {
      state.losslessPassthrough = dom.togglePassthrough.checked;
      if (state.losslessPassthrough) {
        state.autoAdjustChanges = [];
        state.autoAdjustSnapshot = null;
      }
      discardLastResult();
      renderSourceSpecs();
      debouncedEvaluateWallpaper();
    });

    dom.btnFixWallpaper.addEventListener('click', applyWallpaperFix);
    dom.btnAutoWallpaper.addEventListener('click', applyWallpaperFix);
    dom.btnAutofixReset.addEventListener('click', resetWallpaperFix);
    dom.btnConvert.addEventListener('click', convertCurrentVideo);

    dom.btnSendPhone.addEventListener('click', () => {
      if (!state.lastResult) return;
      openPhoneTransfer(
        state.lastResult.image_path,
        state.lastResult.video_path,
        state.lastResult.pvt_path,
        state.metadata?.file_name,
        state.lastResult.keyframe_offset_sec,
      );
    });

    dom.btnAuditResult?.addEventListener('click', () => {
      if (!state.lastResult) return;
      runOfficialAudit(state.lastResult.pvt_path || state.lastResult.video_path || state.lastResult.image_path);
    });

    dom.btnSendBluetooth?.addEventListener('click', () => {
      if (!state.lastResult) return;
      runSendViaBluetooth(
        state.lastResult.image_path,
        state.lastResult.video_path,
        state.lastResult.keyframe_offset_sec,
      );
    });

    dom.btnCopyIcloud.addEventListener('click', () => {
      if (!state.lastResult) return;
      runCopyToIcloudPhotos(state.lastResult.image_path, state.lastResult.video_path);
    });

    dom.btnPushAndroid.addEventListener('click', () => {
      if (!state.lastResult) return;
      runPushToAndroid(
        state.lastResult.image_path,
        state.lastResult.video_path,
        state.lastResult.keyframe_offset_sec,
      );
    });

    dom.btnExportAndroid.addEventListener('click', () => {
      if (!state.lastResult) return;
      runExportAndroidMotionPhoto(
        state.lastResult.image_path,
        state.lastResult.video_path,
        state.lastResult.keyframe_offset_sec,
      );
    });

    dom.btnCloseTransfer.addEventListener('click', closePhoneTransfer);
    dom.transferModal.addEventListener('click', (e) => {
      if (e.target === dom.transferModal) closePhoneTransfer();
    });
    dom.btnCopyTransferUrl.addEventListener('click', async () => {
      if (!state.transferInfo?.url) return;
      try {
        await navigator.clipboard.writeText(state.transferInfo.url);
        showToast(t('transfer.copied'), 'success');
      } catch (_) {}
    });
    dom.btnTransferPushAndroid.addEventListener('click', async () => {
      if (!state.transferAndroidPath) return;
      try {
        const res = await invokeCommand('push_android_file', { motionJpgPath: state.transferAndroidPath });
        showToast(t('toast.androidPushed', { path: res.device_path }), 'success');
      } catch (err) {
        showToast(t('error.pushAndroid', { error: describeError(err) }), 'error');
      }
    });
    dom.btnTransferReveal.addEventListener('click', () => {
      if (state.transferAndroidPath) runRevealInFinder(state.transferAndroidPath);
    });

    dom.btnImportPhotos.addEventListener('click', () => {
      if (!state.lastResult) return;
      runImportToPhotos(state.lastResult.image_path, state.lastResult.video_path, state.lastResult.asset_id);
    });

    dom.btnAirdrop.addEventListener('click', () => {
      if (!state.lastResult) return;
      runAirDrop(state.lastResult.image_path, state.lastResult.video_path, state.lastResult.pvt_path);
    });

    dom.btnRevealFinder.addEventListener('click', () => {
      if (!state.lastResult) return;
      runRevealInFinder(state.lastResult.pvt_path || state.lastResult.image_path);
    });

    dom.librarySearchInput.addEventListener('input', () => {
      state.historyQuery = dom.librarySearchInput.value;
      renderHistory();
    });

    dom.libraryList.addEventListener('click', handleHistoryAction);
    dom.btnLibraryGotoStudio.addEventListener('click', () => switchView('studio'));

    dom.btnDevicesUploadPhone.addEventListener('click', openPhoneUpload);

    dom.btnOpenPhotosApp.addEventListener('click', async () => {
      try {
        await invokeCommand('open_photos_app');
        showToast(t('toast.openingPhotos'), 'info');
      } catch (err) {
        showToast(t('error.openPhotos', { error: describeError(err) }), 'error');
      }
    });

    dom.btnOpenImageCapture.addEventListener('click', async () => {
      try {
        await invokeCommand('open_image_capture_app');
        showToast(t('toast.openingImageCapture'), 'info');
      } catch (err) {
        showToast(t('error.openImageCapture', { error: describeError(err) }), 'error');
      }
    });

    dom.btnLoadIphoneVideos.addEventListener('click', loadIphoneVideos);

    dom.iphoneVideoList.addEventListener('click', (e) => {
      const btn = e.target.closest('[data-pull-video]');
      if (!btn) return;
      importIphoneVideo(btn.dataset.pullVideo);
    });

    dom.btnSettings.addEventListener('click', () => toggleSettings(true));
    dom.btnCloseSettings.addEventListener('click', () => toggleSettings(false));
    dom.settingsModal.addEventListener('click', (e) => {
      if (e.target === dom.settingsModal) toggleSettings(false);
    });
    dom.btnChooseExport.addEventListener('click', chooseExportFolder);
    dom.btnResetExport.addEventListener('click', resetExportFolder);
    dom.btnClearCache.addEventListener('click', clearCache);
    dom.btnOpenExport.addEventListener('click', () => {
      if (state.settings) runRevealInFinder(state.settings.export_dir || state.settings.default_export_dir);
    });

    dom.btnShortcutsPopover.addEventListener('click', () => toggleShortcutsModal(true));
    dom.btnCloseShortcuts.addEventListener('click', () => toggleShortcutsModal(false));
    dom.shortcutsModal.addEventListener('click', (e) => {
      if (e.target === dom.shortcutsModal) toggleShortcutsModal(false);
    });

    dom.btnPermAllow.addEventListener('click', async () => {
      try {
        state.permissionStatus = await invokeCommand('request_photos_permission');
        renderPermissionGate();
        if (state.permissionStatus?.photos_ready) {
          showToast(t('toast.permissionGranted'), 'success');
        }
      } catch (_) {}
    });

    dom.btnPermSettings.addEventListener('click', async () => {
      try {
        await invokeCommand('open_privacy_settings');
        showToast(t('toast.openingSettings'), 'info');
      } catch (_) {}
    });

    dom.btnPermRecheck.addEventListener('click', () => refreshPermissions(true));

    dom.btnPermSkip.addEventListener('click', () => {
      state.permissionBypassed = true;
      renderPermissionGate();
    });

    window.addEventListener('focus', () => {
      if (state.permissionStatus?.requires_gate && !state.permissionBypassed) {
        refreshPermissions(false);
      }
    });
  }

  function setupLanguageMenu() {
    dom.languageSelect.replaceChildren(
      ...I18n.languages().map(({ code, name }) => new Option(name, code)),
    );
    dom.languageSelect.value = I18n.language;
    dom.languageSelect.addEventListener('change', () => I18n.setLanguage(dom.languageSelect.value));
    I18n.onChange(renderAll);
  }

  /** Redraws everything this file writes itself; I18n.apply() handles the static page text. */
  function renderPermissionGate() {
    if (!dom.permissionGate) return;
    const perm = state.permissionStatus;
    const show = Boolean(perm && perm.requires_gate && !state.permissionBypassed);
    dom.permissionGate.hidden = !show;
    if (!show) return;

    const isAsk = perm.photos === 'not_determined';
    dom.permissionDesc.textContent = isAsk ? t('perm.descAsk') : t('perm.descDenied');
    dom.btnPermAllow.hidden = !isAsk;
    dom.btnPermSettings.hidden = isAsk;
    dom.btnPermRecheck.hidden = isAsk;
  }

  async function refreshPermissions(showFeedback = false) {
    try {
      const perm = await invokeCommand('check_permissions');
      const wasGated = Boolean(state.permissionStatus?.requires_gate && !state.permissionBypassed);
      state.permissionStatus = perm;
      renderPermissionGate();
      if (perm?.photos_ready && (wasGated || showFeedback)) {
        showToast(t('toast.permissionGranted'), 'success');
      } else if (showFeedback && perm?.requires_gate) {
        showToast(t('toast.permissionStillDenied'), 'warn');
      }
    } catch (_) {
      // Do not trap the user if permission probing fails unexpectedly
    }
  }

  function renderAll() {
    dom.languageSelect.value = I18n.language;
    dom.viewTitle.textContent = t(`view.${state.view}`);
    renderPlatformUI();
    updateLockScreenClock();
    renderSourceSpecs();
    renderReadiness();
    renderAdjust();
    syncTimelineUI();
    renderConvertLabel();
    renderResult();
    renderHistory();
    renderDevices();
    renderIphoneVideos();
    renderPermissionGate();
    renderSettings();
    renderTransferModal();
    renderAuditReport();
    renderCollageUI();
    if (state.fullscreenOpen) syncFullscreenPreview();
  }

  function init() {
    I18n.init();
    setupLanguageMenu();
    bindEvents();
    setupTimelineInteractions();
    setupAdjustInteractions();
    setupMotionXYPad();
    setupDragAndDrop();
    setupKeyboardShortcuts();
    renderPlatformUI();
    updateLockScreenClock();
    setInterval(updateLockScreenClock, 30_000);

    updateTitleBarActions();
    loadPlatformInfo();
    loadHistory();
    renderDevices();
    renderIphoneVideos();
    refreshDevices(false);
    refreshPermissions(false);
    // Notices a phone being plugged in or unplugged without a manual refresh.
    setInterval(() => {
      if (!document.hidden) refreshDevices(false);
    }, DEVICE_POLL_MS);
  }

  document.addEventListener('DOMContentLoaded', init);
})();
