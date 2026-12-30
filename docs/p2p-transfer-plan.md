# Sending to any device, on any network (P2P)

> **Goal**: send a Live Photo, Motion Photo or video straight from one device to another between macOS, Windows,
> iPhone/iPad and Android, over any network. No account, no cloud storage, no shared Wi-Fi.
>
> **State (30 December 2026)**: built on all four platforms. **Not yet tried between two real devices**, see section 6.

In the apps it is called **Anywhere**, next to **Same Wi-Fi** on the computer and next to the other device on the phones.
The Wi-Fi transfer stays as it was. It needs no internet, works with any browser and has no size limit of 2 GB.

## 1. How it is built

| Part | Where |
|---|---|
| Transfer, security, files | `crates/livephoto-p2p`, built on `iroh` 1.7 (QUIC, TLS 1.3). No platform code |
| Phones | `crates/livephoto-ffi/src/p2p.rs` (UniFFI), `AnywhereTransfer.swift` and `.kt`, `AnywhereView.swift`, `AnywhereCards.kt` |
| macOS and Windows | `src-tauri/src/p2p.rs`, `ui/modules/p2p.js`. The page asks for the state twice a second |

A transfer runs on a thread of its own and reports events. The last one is always `Completed`, `Failed` or `Cancelled`, and it
comes after the connection is closed and unfinished files are deleted. Problems are codes; the apps have the words.

### What is not "zero cloud"
Two devices behind different routers cannot find each other alone. A **relay** server introduces them, and when no direct way
exists it also passes the encrypted bytes on. It cannot read them, but it sees both IP addresses, the time and the amount of data.
- Without a setting the apps use the **public relays of iroh** (run by n0). They are meant for testing: no guarantee, slower at busy times.
- For a public release, run your own relay and build with `LIVEPHOTO_P2P_RELAY=https://relay.example.com`.
- Nothing is published in a directory. Only the code says how to reach the sender.

## 2. Security

| Rule | Value |
|---|---|
| Protocol name | `livephoto-studio/p2p/1` |
| Secret in the code | 32 random bytes, wiped after use |
| Identity | a new key for every transfer, never stored |
| Code valid for | 5 minutes, one device. **Only the sender's clock counts** |
| Wrong secrets | the third one ends the transfer |
| Time to compare the digits | 90 seconds |
| Largest transfer | 2 GB, the same as the largest video a Motion Photo can hold |
| Files | Live Photo: photo + `.mov`. Motion Photo: one `.jpg`. Video: one `.mov`, `.mp4` or `.m4v` |

1. The sender shows `lp-p2p:v1:<base64url>`: its key, the secret and its relay. At most 213 characters, so every app can draw the QR code.
   When there is a relay, no IP address is in the code.
2. The receiver connects and proves that it knows the secret: `HMAC-SHA256(secret, TLS exporter + both keys)`. The TLS exporter ties the proof to
   this connection, so it cannot be passed on by someone in between.
3. Both screens show the same six digits, made from the same values. The sender compares and allows it. Before that, not one byte of the file is sent.
4. The receiver names what it can use, best first, and the sender picks the first form it has.
5. The receiver checks the list before it writes anything. Names from the other side are never used for paths: files are called `0.heic`, `1.mov`.
6. Each file is streamed in small pieces. Size, SHA-256 (sent after the file, so it is read only once) and the first bytes must be right,
   or the whole folder is deleted.
7. The receiver confirms, and only then does the sender say "Sent".

**No "trusted devices" yet.** The first plan had them, but a key that is new for every transfer cannot be recognised again. It would need a lasting key in
Keychain and Keystore, and a list to remove devices from. See section 7.

## 3. What arrives

A phone cannot use every form, so the sender prepares two: the Live Photo as it is, and one JPEG with an MP4 inside for Android, dated today
(galleries sort by that date). It uses the converters of the Wi-Fi transfer.

| Receiver | Live Photo | Motion Photo | Video |
|---|---|---|---|
| iPhone, iPad | saved to Photos unchanged | becomes a Live Photo (`LivePhotoAssembler`) | opens in the Studio |
| Android | never sent, it gets the Motion Photo | saved to the Gallery | opens in the Studio |
| macOS, Windows | export folder and History, unchanged | becomes a Live Photo, in History | opens in the Studio |

"Wallpaper ready" comes from checking the received files, not from what the sender says.

## 4. On the phones
- The screen stays on. iOS gives an app only about 30 seconds in the background, and Android may end it too, so the help text says to keep the app open.
- One code reader: a code of this kind is recognised whichever button opened the camera. It can also be pasted.
- `ITSAppUsesNonExemptEncryption` is false in `Info.plist`: only standard encryption is used. Whoever publishes in the App Store should confirm that.
- The Rust library grew from 0.8 to about 6 MB for each kind of Android processor. The network code is built for size, ours for speed.

### Sharing from other apps
- **Android**: "Share → LivePhoto Studio" (`ACTION_SEND`) takes a JPEG or a video. A JPEG waits on the Transfer page, so "Anywhere → Send" uses it without
  choosing again. A video opens in the Studio and waits there too.
- **iPhone**: a share extension (`.appex`) needs an app ID of its own and Xcode signing, so the app registers its file types instead. Files, Mail and
  similar apps can then open a video or an Android photo in it. **Whether the Photos app lists it has not been tested.** A Live Photo shared this way
  loses its video, so choose Live Photos inside the app.

## 5. Tests
`cargo test -p livephoto-p2p` runs two devices in one process: files byte for byte, the same digits on both sides, refusing, expired codes, a second
receiver, three wrong secrets, one wrong and then the right one, a file of another kind, stopping halfway and nothing left behind.
```bash
cargo test -p livephoto-p2p --test transfer -- --ignored   # the same over the internet and the public relays
```

## 6. Not proven yet
- [ ] iPhone (5G) ↔ Android (Wi-Fi), both directions. Then the wallpaper on the iPhone and the moving photo in the Gallery
- [ ] Mac ↔ iPhone (5G) and Windows ↔ Android (5G)
- [ ] Large videos on a slow relay, and a change from Wi-Fi to 5G in the middle
- [ ] The share sheet on a real iPhone and Android phone

## 7. Later, after section 6
1. **Share sheet of Photos on the iPhone.** An `AppIntent` does *not* appear there by itself: the user first has to build a shortcut with "Show in Share Sheet".
   It also needs the metadata step that only Xcode runs. A real share extension needs signing with Xcode.
2. **Several items with one code.** The list of files allows it; the kinds and the screens do not yet.
3. **Trusted devices**, as above.
4. **Edit a finished Live Photo or Motion Photo again** in the Studio.
5. **"Send Anywhere" directly after creating** on the phones. On the computer "Send to Phone" already has it.
6. **Finder action** "Send with LivePhoto Studio".
7. **A relay of our own** before many people use it.
