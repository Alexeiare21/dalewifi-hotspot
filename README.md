<div align="center">

<img src="app/icons/icon.png" width="96" alt="Logo de DaleWifi Hotspot">

# DaleWifi Hotspot

**Comparte el internet de tu PC con Windows 11, también cuando sale por una VPN.**

Código QR · VPN con corte automático · control por dispositivo · bloqueo de anuncios · sin cuentas ni suscripción

[![Versión](https://img.shields.io/github/v/release/Alexeiare21/dalewifi-hotspot?color=006adc&label=versi%C3%B3n)](https://github.com/Alexeiare21/dalewifi-hotspot/releases/latest)
[![Descargas](https://img.shields.io/github/downloads/Alexeiare21/dalewifi-hotspot/total?color=006adc&label=descargas)](https://github.com/Alexeiare21/dalewifi-hotspot/releases)
[![Licencia](https://img.shields.io/github/license/Alexeiare21/dalewifi-hotspot?color=006adc&label=licencia)](LICENSE)
![Windows 11](https://img.shields.io/badge/Windows-11-006adc)
![Rust](https://img.shields.io/badge/Rust-Tauri_2-b7410e)

**Español** · [English](README.en.md)

[Descargar](https://github.com/Alexeiare21/dalewifi-hotspot/releases/latest) · [Funciones](#funciones) · [Instalar](#instalar) · [Preguntas](#preguntas) · [Límites](#límites) · [Compilar](#compilar)

<img src="docs/capturas/hotspot-claro.png" width="300" alt="Hotspot en marcha con el código QR para conectarse">
<img src="docs/capturas/dispositivos.png" width="300" alt="Lista de dispositivos conectados con su velocidad y consumo">

</div>

## Por qué existe

La zona con cobertura inalámbrica de Windows no deja elegir qué dispositivo usa internet, ni cuánto, ni qué pasa si se cae la VPN. DaleWifi Hotspot añade ese control: tu teléfono, tu consola y tu televisor salen por la conexión de la PC, incluida la VPN, sin instalar nada en ellos.

## Funciones

### Comparte cualquier conexión

- **Hotspot Wi-Fi** con el nombre y la contraseña que quieras, emojis incluidos. Al iniciarlo aparece el código QR.
- **VPN incluida.** Si la PC sale por WireGuard u otra VPN que lleve todo su tráfico, los dispositivos también.
- **Corte si se cae la VPN.** Con la opción activada, los dispositivos se quedan sin internet hasta que vuelva, en vez de salir sin protección.
- **Router por cable** y **repetidor Wi-Fi**.

### Controla cada dispositivo

- Velocidad y consumo en directo, por dispositivo.
- Límite de velocidad, prioridad, IP fija y bloqueo.
- Aislar un dispositivo para que no entre en tu PC.

### Y además

- Bloqueo de anuncios por DNS y DNS a elegir.
- Pausa cuando la PC se queda sin internet y vuelta automática.
- Avisos de Windows cuando se conecta alguien o se cae la VPN.
- **Combinar**: reparte las conexiones entre varias redes con un proxy SOCKS5 y HTTP.
- Tema claro y oscuro. Todo cambio en la red de Windows se deshace al detener.

## Capturas

<table>
  <tr>
    <td width="33%"><img src="docs/capturas/ajustes.png" alt="Ajustes del hotspot"></td>
    <td width="33%"><img src="docs/capturas/sin-vpn.png" alt="Aviso de internet cortado porque la VPN no está activa"></td>
    <td width="33%"><img src="docs/capturas/dispositivo.png" alt="Ajustes de un dispositivo con límite de velocidad"></td>
  </tr>
  <tr>
    <td align="center"><sub><b>Ajustes</b>: qué internet se comparte y con qué nombre</sub></td>
    <td align="center"><sub><b>Sin VPN</b>: internet cortado hasta que vuelva</sub></td>
    <td align="center"><sub><b>Dispositivo</b>: consumo y límite de velocidad</sub></td>
  </tr>
  <tr>
    <td width="33%"><img src="docs/capturas/combinar.png" alt="Combinar conexiones"></td>
    <td width="33%"><img src="docs/capturas/preferencias.png" alt="Preferencias"></td>
    <td width="33%"><img src="docs/capturas/hotspot-oscuro.png" alt="Hotspot en tema oscuro"></td>
  </tr>
  <tr>
    <td align="center"><sub><b>Combinar</b> varias redes</sub></td>
    <td align="center"><sub><b>Preferencias</b>: DNS, energía y avisos</sub></td>
    <td align="center"><sub><b>Tema oscuro</b></sub></td>
  </tr>
</table>

<sub>Las capturas usan datos de ejemplo.</sub>

## Instalar

Necesitas Windows 11 de 64 bits, permisos de administrador y una tarjeta Wi-Fi compatible con Wi-Fi Direct.

1. Descarga el ZIP desde [la última versión](https://github.com/Alexeiare21/dalewifi-hotspot/releases/latest) y extráelo.
2. Abre el instalador que hay dentro y acepta el permiso de administrador.
3. Abre **DaleWifi Hotspot** desde el menú Inicio y pulsa **Iniciar hotspot**.
4. Escanea el código QR con la cámara del teléfono.

> [!NOTE]
> El instalador no está firmado, así que Windows puede mostrar «Windows protegió su PC». Si lo descargaste de esta página, pulsa **Más información** y **Ejecutar de todas formas**. Cada versión incluye `SHA256SUMS.txt` para comprobar que el archivo es el original:
>
> ```powershell
> Get-FileHash .\DaleWifi-Hotspot-1.0.0.zip
> ```

Apaga antes la zona con cobertura inalámbrica móvil de Windows: las dos usan la misma tarjeta.

Para desinstalar, ve a **Configuración > Aplicaciones**. El desinstalador detiene el hotspot y deja la red como estaba.

## Uso

Cerrar la ventana deja la app en la bandeja, junto al reloj. **Salir**, en ese icono, detiene el hotspot y restaura la red.

Los ajustes se aplican al pulsar **Guardar** (o Ctrl+S). Bloquear y Olvidar un dispositivo actúan al momento.

Desde una terminal de administrador:

```powershell
& "C:\Program Files\DaleWifi Hotspot\dalewifi-hotspot.exe" --start
```

También acepta `--stop`, `--toggle` y `--quit`.

## Preguntas

**¿Por qué pide permisos de administrador?**
Windows los exige para crear la red, repartir internet y filtrar dispositivos.

**¿Envía mis datos a algún sitio?**
No hay cuentas, anuncios ni estadísticas. Los ajustes y la contraseña del Wi-Fi se guardan en tu PC, en `%LOCALAPPDATA%\DaleWifi`. La app solo se conecta a internet por su cuenta para tres cosas: resolver el DNS de tus dispositivos, descargar la lista de anuncios cuando lo pides y comprobar si hay conexión, si activas la pausa automática.

**¿Cuántos dispositivos admite?**
Los que permita la tarjeta Wi-Fi. La Realtek RTL8852BE, por ejemplo, admite 8. Puedes ver el tuyo con `netsh wlan show wirelesscapabilities`.

**¿Funciona en Windows 10?**
No se ha probado.

## Límites

- **Combinar** reparte conexiones distintas; una sola descarga no va más rápido que su red. Para eso hace falta un servidor.
- No deja elegir la banda: suele usar la misma que la PC.
- El límite de velocidad funciona a pulsos: la media es la que pides, pero no es constante.
- Aislar un dispositivo protege tu PC, no a otros equipos de tu red local.
- Entre la caída de la VPN y el corte puede pasar un instante.
- La interfaz está solo en español.
- Se ha probado en un único equipo, con una tarjeta Realtek RTL8852BE. Si algo falla en el tuyo, [cuéntalo](https://github.com/Alexeiare21/dalewifi-hotspot/issues). En **Preferencias** puedes generar un archivo de diagnóstico sin contraseñas ni nombres de dispositivos; revísalo antes de adjuntarlo, porque incluye los nombres de tus adaptadores y VPN.

## Compilar

Necesitas [Rust](https://rustup.rs) y [Node.js](https://nodejs.org).

```powershell
cargo test -p hotspot-core                                        # pruebas del motor
cargo run -p dalewifi-hotspot                                     # sin administrador, con funciones limitadas
npx @tauri-apps/cli@2.13.1 build --features release-app           # instalador en target\release\bundle\nsis
node .claude/ui-server.js                                         # interfaz con datos de ejemplo en localhost:4173/?on
```

| Carpeta | Contenido |
|---|---|
| `crates/core` | Motor de red en Rust: punto de acceso, NAT, DHCP, DNS, filtros y proxy |
| `app` | Ventana, bandeja e instalador (Tauri 2) |
| `ui` | Interfaz en HTML, CSS y JavaScript, sin dependencias |
| `docs` | [Arquitectura y decisiones](docs/ARQUITECTURA.md) |

Los cambios de cada versión están en [CHANGELOG.md](CHANGELOG.md).

## Licencia

[Apache 2.0](LICENSE). La lista de anuncios que descarga «Actualizar lista» es de [StevenBlack/hosts](https://github.com/StevenBlack/hosts).

DaleWifi Hotspot es un proyecto independiente, sin relación con Microsoft, WireGuard ni Connectify.
