<div align="center">

<img src="app/icons/icon.png" width="96" alt="DaleWifi Hotspot logo">

# DaleWifi Hotspot

**Share your Windows 11 or Linux PC's internet, even when it goes through a VPN.**

QR code · VPN sharing with automatic cut-off · per-device control · ad blocking · no accounts, no subscription

[![Release](https://img.shields.io/github/v/release/Alexeiare21/dalewifi-hotspot?color=006adc&label=release)](https://github.com/Alexeiare21/dalewifi-hotspot/releases/latest)
[![Downloads](https://img.shields.io/github/downloads/Alexeiare21/dalewifi-hotspot/total?color=006adc&label=downloads)](https://github.com/Alexeiare21/dalewifi-hotspot/releases)
[![License](https://img.shields.io/github/license/Alexeiare21/dalewifi-hotspot?color=006adc&label=license)](LICENSE)
![Windows 11](https://img.shields.io/badge/Windows-11-006adc)
![Linux](https://img.shields.io/badge/Linux-.deb_.rpm_.tar.gz-006adc)
![Rust](https://img.shields.io/badge/Rust-Tauri_2-b7410e)

[Español](README.md) · **English**

[Download](https://github.com/Alexeiare21/dalewifi-hotspot/releases/latest) · [Features](#features) · [Sections](#app-sections) · [Install](#install) · [FAQ](#faq) · [Limits](#limits) · [Build](#build)

<img src="docs/capturas/hotspot-claro.png" width="300" alt="Running hotspot with the QR code to join it">
<img src="docs/capturas/dispositivos.png" width="300" alt="Connected devices with their speed and usage">

</div>

> [!NOTE]
> The app's interface is in Spanish only for now.

## Why it exists

The hotspot built into Windows and Linux desktops doesn't let you choose which device gets internet, how much of it, or what happens when your VPN drops. DaleWifi Hotspot adds that control: your phone, console and TV use the PC's connection, VPN included, with nothing to install on them.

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
- Desktop notifications when someone joins or the VPN drops.
- **Combine**: spreads connections over several networks through a SOCKS5 and HTTP proxy.
- Light and dark themes. Every change to the system's networking is undone when you stop.

## App sections

The header stays visible in every section: the path internet takes to your devices, the current speed and how many are connected. Below it are the four sections: [Hotspot](#hotspot), [Devices](#devices-dispositivos), [Combine](#combine-combinar) and [Preferences](#preferences-preferencias).

<sub>Screenshots are from Windows and use sample data. On Linux the sections are the same, and the hotspot settings also let you pick the band. The interface is in Spanish, so its labels are given in brackets.</sub>

### Hotspot

#### Running

<p align="center">
  <img src="docs/capturas/hotspot.png" width="32%" align="top" alt="Running hotspot: QR code, last-minute chart, channel and blocked ads">
  <img src="docs/capturas/qr-grande.png" width="32%" align="top" alt="Enlarged QR code">
  <img src="docs/capturas/hotspot-oscuro.png" width="32%" align="top" alt="Running hotspot in dark theme">
</p>

**Summary:** what you need to get someone connected and see that all is well.

- QR code to join without typing the password. Click it to enlarge it.
- Network name and password, hidden until you press **Mostrar** (Show).
- Last-minute chart, Wi-Fi channel and blocked ads.

#### Settings (Ajustes)

<p align="center">
  <img src="docs/capturas/ajustes.png" width="32%" align="top" alt="Hotspot settings: internet source, VPN, name, password and permissions">
  <img src="docs/capturas/origen.png" width="32%" align="top" alt="List of connections that can be shared, with their status">
  <img src="docs/capturas/guardar.png" width="32%" align="top" alt="Bar with Discard and Save buttons when there are changes">
</p>

**Summary:** which internet is shared, under what name, and what devices may do.

- **Internet to share:** automatic follows the PC's connection, VPN included. You can also pick a fixed one, or share no internet.
- **Name and password**, with emoji and a button that generates a new password.
- **Permissions:** use internet, open this PC's folders and programs, and block ads.
- Nothing changes until you press **Guardar** (Save). A dot on the tab marks pending changes.

#### Wired router and repeater (Router por cable, Repetidor)

<p align="center">
  <img src="docs/capturas/router-cable.png" width="32%" align="top" alt="Wired router mode with the Ethernet adapter selected">
  <img src="docs/capturas/repetidor.png" width="32%" align="top" alt="Wi-Fi repeater mode">
</p>

**Summary:** two more ways to share the connection.

- **Wired router:** provides internet through the Ethernet port to a switch, a console or another PC.
- **Wi-Fi repeater:** repeats the PC's Wi-Fi network with the same password. Devices sit on their own network behind the PC.

#### When the VPN or internet fails

<p align="center">
  <img src="docs/capturas/sin-vpn.png" width="32%" align="top" alt="Notice that internet is cut off because the VPN is down">
  <img src="docs/capturas/en-pausa.png" width="32%" align="top" alt="Hotspot paused because the PC has no internet">
</p>

**Summary:** the app says what is happening and recovers by itself.

- **No VPN:** with the VPN cut-off turned on, devices lose internet until the VPN is back.
- **Paused:** with automatic pause turned on, the network turns off when the PC loses its connection and comes back when it returns.

### Devices (Dispositivos)

<p align="center">
  <img src="docs/capturas/dispositivos.png" width="32%" align="top" alt="Connected and previously connected devices">
  <img src="docs/capturas/dispositivo.png" width="32%" align="top" alt="Page of a connected device with all its controls">
  <img src="docs/capturas/dispositivo-antes.png" width="32%" align="top" alt="Page of a device that is no longer connected">
</p>

**Summary:** who is connected, how much they use and what each one may do.

- **List:** live speed, IP address and usage. Devices that left stay under **Conectados antes** (Previously connected).
- **Speed limit:** separate download and upload, with presets or your own values.
- **High priority:** when that device uses internet, the others give way.
- **Isolate from this PC:** keeps internet, but can't reach your folders or programs.
- **Name** and **fixed IP**, plus **Bloquear** (Block) and **Olvidar** (Forget) buttons.

### Combine (Combinar)

<p align="center">
  <img src="docs/capturas/combinar.png" width="280" alt="Combining Wi-Fi and Ethernet, with the proxy port">
</p>

**Summary:** uses several connections at once to spread your downloads.

- Choose which networks take part and how much traffic each one carries: normal, double, triple or preferred.
- Works as a SOCKS5 and HTTP proxy. The section shows the address to enter on this PC and on your devices.
- Speeds up programs that open many connections. A single download is no faster than its network.
- Goes straight out through each network, without using the VPN.

### Preferences (Preferencias)

<p align="center">
  <img src="docs/capturas/preferencias.png" width="280" alt="Preferences: network, power, notifications, startup, appearance and help">
</p>

**Summary:** general settings you rarely change.

| Group | What it has |
|---|---|
| **Network** (Red) | DNS server, address range, Android data saving, pause without internet and the ad list |
| **Power** (Energía) | Keep the PC awake and run Wi-Fi at full power while the hotspot is on |
| **Notifications** (Avisos) | Windows notifications when someone joins, the VPN drops or the hotspot stops |
| **Startup and appearance** (Inicio y aspecto) | Open with Windows, start the hotspot on launch, and light, dark or system theme |
| **Help** (Ayuda) | Windows network connections and a diagnostic file without passwords |

### Wide window

<p align="center">
  <img src="docs/capturas/ventana-ancha.png" width="760" alt="Wide window: menu on the left, device list in the middle and details on the right">
</p>

**Summary:** when you widen the window, the menu moves to the left and the device list sits next to the details.

## Install

### Windows

You need 64-bit Windows 11, administrator rights and a Wi-Fi card that supports Wi-Fi Direct.

1. Download the ZIP from [the latest release](https://github.com/Alexeiare21/dalewifi-hotspot/releases/latest) and extract it.
2. Run the installer inside and accept the administrator prompt.
3. Open **DaleWifi Hotspot** from the Start menu and press **Iniciar hotspot** (Start hotspot).
4. Scan the QR code with your phone's camera.

> [!NOTE]
> The installer isn't signed, so Windows may show "Windows protected your PC". If you downloaded it from this page, choose **More info** and **Run anyway**. Every release includes `SHA256SUMS.txt` so you can check that the file is the original.

Turn off the Windows mobile hotspot first: both use the same card.

To uninstall, go to **Settings > Apps**. The uninstaller stops the hotspot and leaves your network as it was.

### Linux (beta)

> [!IMPORTANT]
> The Linux version has been tested on Ubuntu 24.04 with simulated Wi-Fi cards, not yet with a real one. The `.rpm` package has not been installed and tested yet.

You need a 64-bit system with systemd and a Wi-Fi card that can act as an access point. It can if this command shows `* AP`:

```bash
iw list | grep -A 10 "Supported interface modes"
```

| Distribution | File from [the latest release](https://github.com/Alexeiare21/dalewifi-hotspot/releases/latest) | How to install it |
|---|---|---|
| Ubuntu 24.04, Debian 13, Mint 22 or later | `.deb` | `sudo apt install ./dalewifi-hotspot_*_amd64.deb` |
| Fedora | `.rpm` | `sudo dnf install ./dalewifi-hotspot-*.x86_64.rpm` |
| Arch and others | `.tar.gz` | Extract it and run `sudo ./instalar.sh` |

Then open **DaleWifi Hotspot** from the applications menu. It won't ask for a password: a system service handles the network, and it only obeys whoever is logged in at that PC, or an administrator.

To uninstall: `sudo apt remove dalewifi-hotspot`, `sudo dnf remove dalewifi-hotspot` or `sudo ./instalar.sh --quitar`.

## FAQ

**Why does it need administrator rights?**
Windows requires them to create the network, share internet and filter devices. On Linux you only need them to install: the window runs as your user and a separate service changes the network.

**Does it send my data anywhere?**
There are no accounts, ads or analytics. Your settings and Wi-Fi password stay on your PC: in `%LOCALAPPDATA%\DaleWifi`, or in `/var/lib/dalewifi` on Linux, where only the administrator can read them. The app goes online on its own for three things only: resolving DNS for your devices, downloading the ad list when you ask for it, and checking the connection if you turn on automatic pause.

**How many devices can join?**
As many as the Wi-Fi card allows. The Realtek RTL8852BE, for example, takes 8. Check yours with `netsh wlan show wirelesscapabilities` on Windows or `iw list` on Linux.

**Does it work on Windows 10?**
It hasn't been tested.

**Is there an AppImage or Flatpak?**
No. The app needs to install a system service to manage the network, and those formats don't allow it.

## Limits

- **Combine** spreads separate connections; a single download is no faster than its network. That would need a server.
- The interface is in Spanish only.

**On Windows:**

- You can't pick the band: it usually matches the one the PC is using.
- Speed limits work in pulses: the average is what you set, but it isn't constant.
- Isolating a device protects your PC, not other machines on your local network.
- There can be a brief moment between the VPN dropping and the cut-off.
- It has been tested on a single PC, with a Realtek RTL8852BE card.

**On Linux:**

- If the PC is connected to Wi-Fi with the same card, the hotspot uses that network's channel. Some cards can't do both at once; the app tells you.
- If your router changes channel, restart the hotspot to follow it.
- If the PC isn't on Wi-Fi when the hotspot starts, it can't join a Wi-Fi network with that card until you stop it.
- The hotspot keeps running after you log out. To turn it off, press **Detener** (Stop) or **Salir** (Quit).
- It has been tested on Ubuntu 24.04 with simulated Wi-Fi cards, not yet with a real one.

If something fails on yours, [open an issue](https://github.com/Alexeiare21/dalewifi-hotspot/issues).

## Build

On Windows you need [Rust](https://rustup.rs) and [Node.js](https://nodejs.org).

```powershell
cargo test -p hotspot-core                                        # engine tests
cargo run -p dalewifi-hotspot                                     # no administrator, limited features
npx @tauri-apps/cli@2.13.1 build --features release-app           # installer in target\release\bundle\nsis
node .claude/ui-server.js                                         # interface with sample data at localhost:4173/?on
```

On Linux, this script runs the tests and leaves the three packages in `dist/linux`. The libraries it needs are listed at the top of the file.

```bash
sh packaging/linux/compilar.sh
```

`crates/core` is the network engine, `crates/service` the Linux service, `app` the window, tray icon and installer, `ui` the interface, and `packaging/linux` the files for the Linux packages. Design decisions are in [docs/ARQUITECTURA.md](docs/ARQUITECTURA.md), and changes in [CHANGELOG.md](CHANGELOG.md), both in Spanish.

## License

[Apache 2.0](LICENSE). The downloadable ad list comes from [StevenBlack/hosts](https://github.com/StevenBlack/hosts).

DaleWifi Hotspot is an independent project, not affiliated with Microsoft, WireGuard or Connectify.
