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
- Without a setting the apps use the **public relays of iroh** (run by n0). They are meant for testing: no guarantee, and very slow (see "Speed").
- For a public release, run your own relay and build with `LIVEPHOTO_P2P_RELAY=https://relay.example.com`.
- Nothing is published in a directory. Only the code says how to reach the sender.

## 2. Security

| Rule | Value |
|---|---|
| Protocol name | `livephoto-studio/p2p/2` |
| Secret in the code | 32 random bytes, wiped after use |
| Identity | a new key for every transfer, never stored |
| Code valid for | 5 minutes, one device. **Only the sender's clock counts** |
| Wrong secrets | the third one ends the transfer |
| Time to compare the digits | 90 seconds |
| Largest transfer | 50 things and 2 GB, the same as the largest video a Motion Photo can hold |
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

### Remembered devices
While the sender compares the digits, "Remember this device" can be switched on. From then on the sender picks the device by name, and the open app
on the other one shows a question by itself: accept, or decline. With "Don't ask again for this device" later things arrive without a question.
- **The receiver listens** (`inbox.rs`). Every open app waits for each device it remembers, at an address that only the two know: both work it out from their lasting
  secret (`Meeting`). The sender calls it at every relay the app knows, for up to 5 minutes. No server of our own is needed. The phones listen only while
  the app is on the screen, because iOS and Android stop the network of other apps. At most the 8 newest devices can call, one transfer at a time.
- The address stays the same for a pair of devices, so a relay could notice that the same pair meets again. It learns no names and cannot read anything.
  A transfer with a code still uses a new key every time.
- Both devices make the same lasting secret from their encrypted connection. It is never sent. A name proves nothing: only the secret does.
- When both meet with a code again, the receiver adds one mark for every device it remembers. A mark is good for that connection only, and tells a stranger nothing but how many there are.
- The choice counts in one direction. The first time in the other direction the digits are compared once more, and then never again.
- "Don't ask again" is a choice of the receiver and is kept only there. It can be switched off next to the device: in Settings on the computer, under Anywhere on the phones.
- Only a finished transfer is remembered. At most 32 devices. Removing one on either side means a new code and digits in both directions.
  The other side is not told: its old entry stays until it is removed there too, and leads to "could not be reached".
- A list from before 30 December 2026 is not read any more (`/p2p/1`): both devices need the newer app and one new code.
- The first plan had a lasting device key in Keychain and Keystore. That key would make a device recognisable to everyone it meets, and the Mac app, which is signed new with
  every build, would ask for the Keychain password again and again. The secrets are in a file (`devices.json`) that only the app or the user account can read, and outside of phone backups.

### Several things at once
Up to 50 things and 2 GB go in one transfer, over one connection and after one question. Each has its own folder. What has arrived completely is kept, also when the
connection ends before the rest. The computer sends finished batches and chosen items of the History; the phones choose several in their picker.

### Speed
Measured on 30 December 2026 on one Mac: a direct connection carried about 450 Mbit/s, the free relay about 0.4 Mbit/s with pauses. A Live Photo of 4 MB
then needs more than a minute, so the way matters far more than anything in our code.
- Both devices always try to connect directly. A transfer starts up to 4 seconds later when that is about to work.
- The app asks the router for a temporary port in the background (UPnP, PCP, NAT-PMP; `portmapper` of `iroh`). Without such a router nothing changes, and there is no setting for it.
- Some 5G networks allow no direct connection at all. Then only a relay of our own is faster.

### When the network changes
- The sender finds the nearest relay once and stays with it, so a code on the screen stays right when the phone goes from Wi-Fi to 5G.
- The phones tell the core about every change (`network_changed`). iOS and Android do not do that for Rust code in every case.
- The receiver calls the sender at once, without waiting for a relay of its own, and tries a second time when nobody answers.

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
receiver, remembering and forgetting, calling a remembered device, saying no, giving no answer, not being asked again, several things at once with a broken one among them, a device that does not come, three wrong secrets, one wrong and then the right one, a file of another kind, stopping halfway and nothing left behind.
```bash
cargo test -p livephoto-p2p --test transfer -- --ignored   # the same over the internet and the public relays
```

## 6. Not proven yet
On 30 December 2026 the first try with an iPhone on 5G failed and the second one worked. The user had changed from Wi-Fi to 5G with the app open.
The message was not seen, so the cause is likely but not proven. The changes above were made for it and need the same test again.
- [ ] iPhone (5G) ↔ Android (Wi-Fi), both directions. Then the wallpaper on the iPhone and the moving photo in the Gallery
- [ ] Mac ↔ iPhone (5G) and Windows ↔ Android (5G)
- [ ] A change from Wi-Fi to 5G with the code on the screen, and in the middle of a transfer
- [ ] The question of a remembered device, "Don't ask again" and several things at once, between two real devices
- [ ] Whether the port of the router gives a phone on 5G a direct connection
- [ ] Large videos on a slow relay
- [ ] The share sheet on a real iPhone and Android phone

## 7. Later, after section 6
1. **Share sheet of Photos on the iPhone.** An `AppIntent` does *not* appear there by itself: the user first has to build a shortcut with "Show in Share Sheet".
   It also needs the metadata step that only Xcode runs. A real share extension needs signing with Xcode.
2. **Edit a finished Live Photo or Motion Photo again** in the Studio.
3. **"Send Anywhere" directly after creating** on the phones. On the computer "Send to Phone" already has it.
4. **Finder action** "Send with LivePhoto Studio".
5. **A relay of our own** before many people use it.
