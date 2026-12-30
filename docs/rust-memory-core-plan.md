# One Rust core, four native apps

Rust decides, the platform does the work. Written again on 30 December 2026, after the first version was tried and measured.

## Who does what

| Rust (`crates/livephoto-core`) | Each platform |
|---|---|
| Lock Screen checks, score, "Fix" (`wallpaper.rs`) and the audit (`live_audit.rs`) | Screens, gestures and all words |
| Panels and placement (`framing.rs`), curves and Lock Screen Fit (`timing.rs`) | Which frames are decoded, and the trimmer |
| Android Motion Photo files (`motion_photo.rs`) | Reading the photo library |
| How large a video is read (`read_size.rs`) | Decoding, encoding, HDR to SDR |
| Uneven motion and repeated frames (`frame_motion`) | Drawing the panels |
| The best moment (`highlight.rs`) | Photos, gallery, AirDrop, sharing |

Pictures never pass through Rust. Colour conversion and drawing run on the graphics chip, and copying 4K frames out of it
would cost more memory than it saves.

## How each app reaches Rust
- **Mac and Windows** link the crates directly. Swift on the Mac asks for the read size with `lp_read_divider`.
- **iPhone and Android** use `crates/livephoto-ffi`. UniFFI writes the Swift and Kotlin code that calls it, and
  `packaging/build-mobile-core.sh` builds it. Both app builds run that script by themselves, on a Mac and on GitHub.

## What was wrong, and what it measures now
The memory did not come from too many videos. When a 10-bit video is asked for in "video range", AVFoundation hands out the
decoder's own pictures, and converting those from HDR held up to 2 GB. Asked for in "full range" it gives a small copy.

Peak memory of the iPhone export code on a Mac (Catalyst), 30 December 2026:

| Export | Before | Now |
|---|---:|---:|
| The same 4K 60 fps HDR video three times | 2156 MB | 149 MB |
| The same, every panel zoomed to 300% | 2118 MB | 169 MB |
| Three different 4K videos, one HDR, three exports in a row | 887 MB | 158 MB |
| One HDR video with a curve | 438 MB | 176 MB |
| One HDR video on a blurred background | 938 MB | 184 MB |

These numbers count only the app's own process. On a Mac the decoder runs in another one, which used about 1.5 GB in the same
kind of export. `FrameDecoder.swift` (30 December 2026) brought both together down to about 450 MB. What an iPhone counts is not
measured. See "Decoder memory hides" in `.agents/rules/3-traps.md`.

A video is also read at half size when its panel shows no more than that. `spec/decode-policy.json` has the examples, and
Rust, iPhone and Android are tested against it. `blackbox_hdr_memory` guards the Mac: 84 MB now, 809 MB with the old format.

**Not proven:** that memory closed the app on the iPhone. iOS kept no log. Only the same export on the phone can show it.

## Left out on purpose
- **A memory budget with permits.** An export uses about 450 MB with the decoder, whatever the videos. A budget would add code to every
  decoder and could only stop exports that work.
- **The drawing maths of the Mac renderer, FFmpeg and the page.** They run inside Core Image, a filter text and JavaScript.
  `spec/adjustments.json` keeps them the same.
- **Undo, batch and history in Rust.** They belong to the screens of each app.

## The rules moved on 30 December 2026
The Swift and Kotlin copies of `WallpaperReadiness`, `ClipEdit`, the Motion Photo codec, the brand marks and the photo dates are deleted.
A Motion Photo is written, read and split in pieces of 64 KB, on every platform, so the length of its video no longer matters for memory.

The copies had drifted apart. Now all apps agree:
- A clip with a curve is judged at 60 fps, the rate it is written at. The desktop used the rate of the source.
- The iPhone could copy a clip that should have been condensed. It is encoded now.
- Android limited a clip to 3 s even with Lock Screen Fit, and reported the length before condensing.
- Clips of 0.5 to 1.0 s, and finished photos over 3.5 s, fail on Android as they did elsewhere.
- "Fix" keeps the choice of Lock Screen Fit.
