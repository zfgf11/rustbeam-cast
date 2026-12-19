# RustBeam Smart TV Web Receiver (LG webOS & Samsung Tizen)

A pure `#000000` black, 10-foot D-pad web receiver for **RustBeam Cast Browser Link** targeting **LG webOS** and **Samsung Tizen TV**.

## Directory Layout

- `common/` — Shared TV web app (`index.html`, `style.css`, `app.js`)
- `webos/appinfo.json` — LG webOS app manifest
- `tizen/config.xml` — Samsung Tizen TV widget manifest
- `package.sh` — Stages `common/` into `dist/webos` and `dist/tizen` and packages with `ares-package` / `tizen` (or falls back to `.zip` archives)

## Browser Link Protocol Compatibility

This receiver connects directly to RustBeam's real `WebShareServer` (`rustbeam-net/src/web_share.rs`), started on macOS by `vb_web_share_start(host, 8080, pin)`:

- **WebSocket Endpoint:** `ws://<host>:<port>/ws?pin=<6-digit-pin>` (or `wss://` when an `https://` host URL is entered). Defaults to port `8080` if omitted on `http://` URLs.
- **No Origin Restriction:** The server does not enforce CORS/Origin checks on `/ws`, so packaged local TV web apps can connect directly over LAN.
- **PIN Security & Rate Limiting:** Invalid PINs return `HTTP 403 Forbidden`. After 5 failed attempts from the same IP within 30 seconds, the server returns `HTTP 429 Too Many Requests` (`Retry-After: 30`).
- **Binary Frame Format:** Each WebSocket binary message begins with a 9-byte header:
  - Byte `0`: packet kind (`0` = H.264 Annex-B delta frame, `1` = H.264 Annex-B keyframe, `2` = 48 kHz stereo interleaved Float32 LE PCM audio)
  - Bytes `1..9`: `timestamp_us` (`u64` big-endian)
  - Bytes `9..`: raw payload
- **Decoding Path:**
  - **Primary:** WebCodecs `VideoDecoder` (`avc1.640033`, `optimizeForLatency: true`) rendering to `<canvas>`.
  - **Fallback:** MediaSource Extensions (MSE) muxing H.264 Annex-B NALUs (SPS/PPS/slices) into fMP4 segments for `<video>`.
  - **Audio:** Web Audio API (`AudioContext` at 48 kHz stereo Float32 LE PCM).
- **Remote Controls:**
  - D-pad arrows (`ArrowUp` / `ArrowDown` / `ArrowLeft` / `ArrowRight`) move focus
  - `OK` / `Enter` activates inputs/buttons
  - `Back` / `Escape` (including webOS keyCode `461` and Tizen Return keyCode `10009`) disconnects and returns to the connect screen
- **Persistence:** Last connected host URL is saved in `localStorage` under `rustbeam.smarttv.lastHost`.

## Packaging

From `/Users/zfgf/dev/rust/rustbeam-clients`:

```bash
./apps/smart-tv/package.sh
```

This creates staged folders under `apps/smart-tv/dist/webos` and `apps/smart-tv/dist/tizen`:
- If `ares-package` is installed, produces an `.ipk` for LG webOS.
- If `tizen` CLI is installed, produces a `.wgt` for Samsung Tizen.
- Otherwise, creates fallback `.zip` archives in `apps/smart-tv/dist/`.

## Sideloading on LG webOS (Developer Mode)

1. Install **Developer Mode** from the LG Content Store on the TV and sign in.
2. Enable **Dev Mode Status** and **Key Server**, then note the TV IP and passphrase.
3. On your computer, install the webOS CLI (`@webos-tools/cli`) and add the TV:
   ```bash
   ares-setup-device -a mytv -i "host=<TV_IP>" -i "port=9922" -i "username=prisoner"
   ares-novacom --device mytv --getkey
   ```
4. Package and install:
   ```bash
   ./apps/smart-tv/package.sh
   ares-install --device mytv apps/smart-tv/dist/dev.rustbeam.receiver_1.0.0_all.ipk
   ares-launch --device mytv dev.rustbeam.receiver
   ```

## Sideloading on Samsung Tizen TV

1. Install **Tizen Studio** (with TV Extensions & Samsung Certificate Extension).
2. On the TV, open **Apps**, press `12345` on the remote to enable **Developer Mode**, enter your computer's IP address, and restart the TV.
3. Create/select a Samsung Tizen distributor certificate profile in Tizen Studio Certificate Manager for your TV's DUID.
4. Connect to the TV and install:
   ```bash
   sdb connect <TV_IP>:26101
   ./apps/smart-tv/package.sh
   tizen install -n apps/smart-tv/dist/*.wgt -t <TV_DEVICE_NAME>
   tizen run -p RustBeamTV.Receiver -t <TV_DEVICE_NAME>
   ```
   > Note: Tizen TVs require `.wgt` packages to be signed with a certificate profile (`tizen package -t wgt -s <PROFILE_NAME> -- apps/smart-tv/dist/tizen`).

## Quick Test Without a TV

You can open `apps/smart-tv/common/index.html` in a Chromium-based browser on the same LAN while macOS Browser Link is running, enter the displayed URL (e.g. `http://192.168.x.x:8080`) and 6-digit PIN, and press Enter.
