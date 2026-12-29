/* Several videos, one after the other, each with the choices the Studio would start with.
   Plain script, loaded before app.js, which creates it and supplies what it needs. */
(() => {
  'use strict';

  /**
   * invoke(command, args), startingClip(probeResponse), repairHelps(motion), describeError(error),
   * onChange() after every change, onConverted(record) after every finished Live Photo.
   */
  window.createBatchQueue = ({ invoke, startingClip, repairHelps, describeError, onChange, onConverted }) => {
    /** state: 'waiting' | 'working' | 'done' | 'failed' */
    let items = [];
    let running = false;
    let stopping = false;
    let nextId = 1;

    function change(item, values) {
      Object.assign(item, values);
      onChange();
    }

    async function loadThumbnail(item) {
      try {
        const { data_url: url } = await invoke('extract_frame_preview', { path: item.path, timeSec: 0.5, maxWidth: 160 });
        change(item, { thumbUrl: url });
      } catch (err) {
        console.error(err); // the conversion reports what is wrong with the video
      }
    }

    /** Adds videos that are not in the list yet. */
    async function add(paths) {
      const known = new Set(items.map((item) => item.path));
      const added = [...new Set(paths)].filter((path) => !known.has(path)).map((path) => ({
        id: nextId++,
        path,
        name: path.split(/[\\/]/).pop(),
        state: 'waiting',
        thumbUrl: null,
        error: null,
        record: null,
      }));
      items = [...items, ...added];
      onChange();
      for (const item of added) await loadThumbnail(item);
    }

    async function convert(item, { mute, keepInfo }) {
      change(item, { state: 'working', error: null });
      try {
        const probe = await invoke('probe_video', { path: item.path, collage: true });
        const clip = startingClip(probe);
        const settle = Number(probe.starting_settle) || 0;
        const motion = clip.lossless && !settle
          ? await invoke('analyze_clip_motion', { path: item.path, startSec: clip.start, durationSec: clip.duration })
            .catch(() => null) // a clip that cannot be measured is converted as it is
          : null;
        const { history_record: record } = await invoke('convert_video', {
          request: {
            video_path: item.path,
            start_sec: clip.start,
            duration_sec: clip.duration,
            keyframe_sec: clip.keyframe,
            lossless_passthrough: clip.lossless && !repairHelps(motion),
            output_dir: null,
            mute,
            keep_info: keepInfo,
            edit: settle ? { zoom: 1, offset_x: 0, offset_y: 0, blurred_background: true, settle } : null,
          },
        });
        change(item, { state: 'done', record });
        onConverted(record);
      } catch (err) {
        change(item, { state: 'failed', error: describeError(err) });
      }
    }

    /** One at a time: the encoder is busy with a single video already. A failed video never stops the others. */
    async function run(options) {
      if (running) return;
      running = true;
      stopping = false;
      onChange();
      for (let item = next(); item && !stopping; item = next()) await convert(item, options);
      running = false;
      stopping = false;
      onChange();
    }
    const next = () => items.find((item) => item.state === 'waiting');

    return {
      add,
      run,
      get items() { return items; },
      get running() { return running; },
      get stopping() { return stopping; },
      count: (wanted) => items.filter((item) => item.state === wanted).length,
      /** The video being converted is finished first. */
      stop() {
        stopping = running;
        onChange();
      },
      retry(id) {
        const item = items.find((other) => other.id === id);
        if (item?.state === 'failed') change(item, { state: 'waiting', error: null });
      },
      remove(id) {
        items = items.filter((item) => item.id !== id || item.state === 'working');
        onChange();
      },
      clear() {
        items = items.filter((item) => item.state === 'working');
        onChange();
      },
    };
  };
})();
