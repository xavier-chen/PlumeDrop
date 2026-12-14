# PlumeDrop

[![PlumeDrop on Linux with its receive and send controls](docs/plumedrop.png)](https://github.com/xavier-chen/PlumeDrop/releases/latest)

**Send a file from Linux to an iPhone, or accept photos and files from the iPhone’s AirDrop share sheet.** PlumeDrop lives in your desktop tray. You do not need to install anything on the phone.

[Download for Ubuntu](https://github.com/xavier-chen/PlumeDrop/releases/latest) · [Installation](#install) · [Check compatibility](#check-compatibility)

## 30-second demos

| English | Simplified Chinese |
| :---: | :---: |
| https://github.com/user-attachments/assets/4a8b4835-2470-4b2b-b2a0-a94048f6b7bd | https://github.com/user-attachments/assets/d9e1613b-e887-491e-b862-ce53e61d9d99 |
| [Download English MP4](https://github.com/xavier-chen/PlumeDrop/releases/download/v0.2.0/PlumeDrop-30s-en.mp4) | [Download Chinese MP4](https://github.com/xavier-chen/PlumeDrop/releases/download/v0.2.0/PlumeDrop-30s-zh.mp4) |

[View the silent GIF preview](docs/preview.gif)

> **Hardware matters.** PlumeDrop is an experimental third-party implementation. Some Wi-Fi adapters need exclusive access and will disconnect from the internet during a session. Check your adapter before sharing. Apple does not provide or endorse this app.

## Install

The prebuilt package targets **Ubuntu 26.04 on x86-64**. You need a compatible Wi-Fi adapter, Bluetooth, NetworkManager, IPv6, a graphical desktop and a polkit authentication agent. On GNOME, enable an AppIndicator extension for the tray menu. The interface runs through X11 or XWayland.

1. Get the latest `.deb` and `SHA256SUMS` from [Releases](https://github.com/xavier-chen/PlumeDrop/releases/latest).
2. In the download directory, verify the package and install it.

   ```sh
   sha256sum --check --ignore-missing SHA256SUMS
   sudo apt install ./plumedrop_0.2.0_amd64.deb
   ```

3. Launch **PlumeDrop** from the application menu. Look for the paper plane in the tray. Closing the window leaves the tray running.

PlumeDrop uses Rust libraries from [Owly](https://github.com/t4t5/owly). You do not need a separate Owly installation or daemon. Stop any other AirDrop session before starting PlumeDrop.

## Share nearby

| Direction | On Linux | On iPhone |
| --- | --- | --- |
| iPhone → Linux | Click **Receive for 10 Minutes** or **Keep Receiving**. Confirm the wireless mode. Approve the incoming request when it appears. | Tap **Share → AirDrop** and choose the computer name shown in PlumeDrop. |
| Linux → iPhone | Stop receiving if needed. Click **Send File**, choose one file, confirm the wireless mode and select the intended device. Click **Send**. | Before starting the search, unlock the phone, turn on Wi-Fi and Bluetooth, and set AirDrop to **Everyone for 10 Minutes**. Accept the transfer. |

- **Privacy** — Receiving makes your chosen computer name visible to nearby users. Names do not verify identity. Check the device and file before accepting. Contacts Only is unsupported.
- **Timing** — Incoming prompts expire after about 14 seconds. Use **Keep Receiving** for large transfers. A timed session stops after ten minutes, even during a transfer.
- **Downloads** — Files go to your Downloads folder by default. **Open Download Folder** takes you there. Incoming links are displayed without opening a browser.
- **Stopping** — Choose **Stop Sharing** to release the adapter. After exclusive use, PlumeDrop tries to restore the previous Wi-Fi connection.

If the phone is missing, refresh its [Everyone for 10 Minutes setting](https://support.apple.com/en-us/119857), turn off Personal Hotspot and try again with the screen unlocked. Discovery depends on the adapter, firmware and iOS version. The demo illustrates the workflow with sample files and animated phone screens.

## Choose your language

Open **Settings** and choose **System**, **English** or **Simplified Chinese**. Save to update the app and tray immediately. Older Chinese-only profiles keep Chinese when upgraded. System-owned dialogs and low-level driver messages may follow the desktop locale.

<p align="center">
  <img src="docs/settings.png" width="40%" alt="Settings in English">
  &nbsp;
  <img src="docs/home-zh.png" width="40%" alt="Main window in Simplified Chinese">
</p>

## Check compatibility

These checks only read adapter capabilities. They do not start a transfer.

```sh
plumedrop --probe
plumedrop --probe-concurrent
```

See the [upstream hardware reports](https://github.com/t4t5/owly#supported-hardware) for driver-specific results. PlumeDrop adds an opt-in **Try concurrent Wi-Fi** setting for Intel AX201 `8086:a0f0` when the driver reports the required support. Receiving has worked on one such machine. Sending to a physical iPhone is still hardware-dependent and has not been verified on that setup. Concurrent mode may briefly interrupt Wi-Fi. If setup fails, this mode will not switch to exclusive access automatically.

The radio helper creates temporary interfaces, including `awdl0`. Your firewall may affect UDP 5353 and TCP 8771 on that interface. The package does not modify firewall rules.

## Permissions and settings

The desktop process handles file selection and transfer as your user. The system-installed helper `/usr/libexec/plumedrop-radio` manages the wireless session. It requests authorization through polkit, receives only radio control messages and exits on disconnect. The default package asks for authorization each time.

<details>
<summary>Optional local authorization for one administrator</summary>

Build a separate authorization package locally if you want to skip repeated password prompts. Review [the rule template](packaging/radio-access.rules.in) first. It applies to one active local administrator in the sudo group. **Other processes running under that same account can also invoke the wireless helper**, which may interrupt Wi-Fi. It does not grant general sudo access.

From the source directory, run the following after installing the main package.

```sh
bash packaging/build-access.sh "$(id -un)"
sudo apt install ./dist/plumedrop-radio-access_1_all.deb
```

Keep this account-specific package local. Remove it with `sudo apt remove plumedrop-radio-access` to restore per-session authentication. File approval prompts remain in place.

</details>

Settings use `~/.config/plumedrop/config.json`. TLS identity files live in `~/.local/state/plumedrop/`. Treat them as private. Login startup is optional and starts the tray with receiving off.

## Build and test

Use Rust 1.95 or newer with Cargo, a C compiler and the following Ubuntu packages.

```sh
sudo apt install build-essential pkg-config libfontconfig1-dev desktop-file-utils dpkg-dev python3
git clone https://github.com/xavier-chen/PlumeDrop.git
cd PlumeDrop
cargo test --release --locked
cargo test --release --manifest-path vendor/owly-radio/Cargo.toml --test injection
bash packaging/build-deb.sh
```

The standard suite exercises language migration, file selection arguments, cancellation, helper authorization, simulated radio cleanup and IPv6 loopback transfers. Loopback tests check acceptance, rejection and file contents. They do not verify iPhone interoperability. An optional GTK test requires an isolated graphical session with Zenity.

To uninstall, turn off **Launch at login**, quit the tray, then run `sudo apt remove plumedrop`. Your received files remain on disk.

## Credits

PlumeDrop uses [Owly](https://github.com/t4t5/owly/tree/9d4b0fe23ba0625922eb500115093a0d738da749) for AWDL, wireless adapter handling and AirDrop protocol support. The vendored radio crate includes changes to adapter selection, command paths and concurrent-mode behavior. See [Owly’s MIT notice](LICENSE-owly). The Debian package includes dependency notices in `/usr/share/doc/plumedrop/`.

[![Made with Slint](https://raw.githubusercontent.com/slint-ui/slint/master/logo/MadeWithSlint-logo-whitebg.png)](https://slint.dev)
