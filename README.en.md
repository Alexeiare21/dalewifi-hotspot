<div align="center">

<img src="app/icons/icon.png" width="96" alt="DaleWifi Hotspot logo">

# DaleWifi Hotspot

**Share your Windows 11 PC's internet, even when it goes through a VPN.**

QR code · VPN sharing with automatic cut-off · per-device control · ad blocking · no accounts, no subscription

[![Release](https://img.shields.io/github/v/release/Alexeiare21/dalewifi-hotspot?color=006adc&label=release)](https://github.com/Alexeiare21/dalewifi-hotspot/releases/latest)
[![Downloads](https://img.shields.io/github/downloads/Alexeiare21/dalewifi-hotspot/total?color=006adc&label=downloads)](https://github.com/Alexeiare21/dalewifi-hotspot/releases)
[![License](https://img.shields.io/github/license/Alexeiare21/dalewifi-hotspot?color=006adc&label=license)](LICENSE)
![Windows 11](https://img.shields.io/badge/Windows-11-006adc)
![Rust](https://img.shields.io/badge/Rust-Tauri_2-b7410e)

[Español](README.md) · **English**

[Download](https://github.com/Alexeiare21/dalewifi-hotspot/releases/latest) · [Features](#features) · [Install](#install) · [FAQ](#faq) · [Limits](#limits) · [Build](#build)

<img src="docs/capturas/hotspot-claro.png" width="300" alt="Running hotspot with the QR code to join it">
<img src="docs/capturas/dispositivos.png" width="300" alt="Connected devices with their speed and usage">

</div>

> [!NOTE]
> The app's interface is in Spanish only for now.

## Why it exists

The mobile hotspot built into Windows doesn't let you choose which device gets internet, how much of it, or what happens when your VPN drops. DaleWifi Hotspot adds that control: your phone, console and TV use the PC's connection, VPN included, with nothing to install on them.

## Features

### Share any connection

- **Wi-Fi hotspot** with any name and password, emoji included. The QR code appears as soon as it starts.
- **VPN included.** If the PC goes out through WireGuard or another VPN that carries all its traffic, so do your devices.
- **VPN cut-off.** When turned on, devices lose internet until the VPN is back, instead of going out unprotected.
- **Wired router** and **Wi-Fi repeater** modes.

### Control each device

- Live speed and usage per device.
- Speed limit, priority, fixed IP and blocking.
- Isolate a device so it can't reach your PC.

### And more

- DNS ad blocking and a choice of DNS servers.
- Pauses when the PC loses internet and comes back by itself.
- Windows notifications when someone joins or the VPN drops.
- **Combine**: spreads connections over several networks through a SOCKS5 and HTTP proxy.
- Light and dark themes. Every change to Windows networking is undone when you stop.

## Install

You need 64-bit Windows 11, administrator rights and a Wi-Fi card that supports Wi-Fi Direct.

1. Download the ZIP from [the latest release](https://github.com/Alexeiare21/dalewifi-hotspot/releases/latest) and extract it.
2. Run the installer inside and accept the administrator prompt.
3. Open **DaleWifi Hotspot** from the Start menu and press **Iniciar hotspot** (Start hotspot).
4. Scan the QR code with your phone's camera.

> [!NOTE]
> The installer isn't signed, so Windows may show "Windows protected your PC". If you downloaded it from this page, choose **More info** and **Run anyway**. Every release includes `SHA256SUMS.txt` so you can check that the file is the original.

Turn off the Windows mobile hotspot first: both use the same card.

To uninstall, go to **Settings > Apps**. The uninstaller stops the hotspot and leaves your network as it was.

## FAQ

**Why does it need administrator rights?**
Windows requires them to create the network, share internet and filter devices.

**Does it send my data anywhere?**
There are no accounts, ads or analytics. Your settings and Wi-Fi password stay on your PC, in `%LOCALAPPDATA%\DaleWifi`. The app goes online on its own for three things only: resolving DNS for your devices, downloading the ad list when you ask for it, and checking the connection if you turn on automatic pause.

**How many devices can join?**
As many as the Wi-Fi card allows. The Realtek RTL8852BE, for example, takes 8. Check yours with `netsh wlan show wirelesscapabilities`.

**Does it work on Windows 10?**
It hasn't been tested.

## Limits

- **Combine** spreads separate connections; a single download is no faster than its network. That would need a server.
- You can't pick the band: it usually matches the one the PC is using.
- Speed limits work in pulses: the average is what you set, but it isn't constant.
- Isolating a device protects your PC, not other machines on your local network.
- There can be a brief moment between the VPN dropping and the cut-off.
- It has been tested on a single PC, with a Realtek RTL8852BE card. If something fails on yours, [open an issue](https://github.com/Alexeiare21/dalewifi-hotspot/issues).

## Build

You need [Rust](https://rustup.rs) and [Node.js](https://nodejs.org).

```powershell
cargo test -p hotspot-core                                        # engine tests
cargo run -p dalewifi-hotspot                                     # no administrator, limited features
npx @tauri-apps/cli@2.13.1 build --features release-app           # installer in target\release\bundle\nsis
node .claude/ui-server.js                                         # interface with sample data at localhost:4173/?on
```

`crates/core` is the network engine, `app` the window, tray icon and installer, and `ui` the interface. Design decisions are in [docs/ARQUITECTURA.md](docs/ARQUITECTURA.md), and changes in [CHANGELOG.md](CHANGELOG.md), both in Spanish.

## License

[Apache 2.0](LICENSE). The downloadable ad list comes from [StevenBlack/hosts](https://github.com/StevenBlack/hosts).

DaleWifi Hotspot is an independent project, not affiliated with Microsoft, WireGuard or Connectify.
