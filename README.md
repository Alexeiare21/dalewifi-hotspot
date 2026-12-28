<div align="center">

<img src="app/icons/icon.png" width="96" alt="Logo de DaleWifi Hotspot">

# DaleWifi Hotspot

**Comparte el internet de tu PC con Windows 11 o Linux, también cuando sale por una VPN.**

Código QR · VPN con corte automático · control por dispositivo · bloqueo de anuncios · sin cuentas ni suscripción

[![Versión](https://img.shields.io/github/v/release/Alexeiare21/dalewifi-hotspot?color=006adc&label=versi%C3%B3n)](https://github.com/Alexeiare21/dalewifi-hotspot/releases/latest)
[![Descargas](https://img.shields.io/github/downloads/Alexeiare21/dalewifi-hotspot/total?color=006adc&label=descargas)](https://github.com/Alexeiare21/dalewifi-hotspot/releases)
[![Licencia](https://img.shields.io/github/license/Alexeiare21/dalewifi-hotspot?color=006adc&label=licencia)](LICENSE)
![Windows 11](https://img.shields.io/badge/Windows-11-006adc)
![Linux](https://img.shields.io/badge/Linux-.deb_.rpm_.tar.gz-006adc)
![Rust](https://img.shields.io/badge/Rust-Tauri_2-b7410e)

**Español** · [English](README.en.md)

[Descargar](https://github.com/Alexeiare21/dalewifi-hotspot/releases/latest) · [Funciones](#funciones) · [Secciones](#secciones-de-la-app) · [Instalar](#instalar) · [Preguntas](#preguntas) · [Límites](#límites) · [Compilar](#compilar)

<img src="docs/capturas/hotspot-claro.png" width="300" alt="Hotspot en marcha con el código QR para conectarse">
<img src="docs/capturas/dispositivos.png" width="300" alt="Lista de dispositivos conectados con su velocidad y consumo">

</div>

## Por qué existe

El punto de acceso que traen Windows y los escritorios de Linux no deja elegir qué dispositivo usa internet, ni cuánto, ni qué pasa si se cae la VPN. DaleWifi Hotspot añade ese control: tu teléfono, tu consola y tu televisor salen por la conexión de la PC, incluida la VPN, sin instalar nada en ellos.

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
- Avisos en el escritorio cuando se conecta alguien o se cae la VPN.
- **Combinar**: reparte las conexiones entre varias redes con un proxy SOCKS5 y HTTP.
- Tema claro y oscuro. Todo cambio en la red del sistema se deshace al detener.

## Secciones de la app

La cabecera se ve en todas las secciones: el recorrido de internet hasta tus dispositivos, la velocidad del momento y cuántos hay conectados. Debajo están las cuatro secciones: [Hotspot](#hotspot), [Dispositivos](#dispositivos), [Combinar](#combinar) y [Preferencias](#preferencias).

<sub>Las capturas son de Windows y usan datos de ejemplo. En Linux las secciones son las mismas; además, en los ajustes del hotspot se elige la banda.</sub>

### Hotspot

#### En marcha

<p align="center">
  <img src="docs/capturas/hotspot.png" width="32%" align="top" alt="Hotspot en marcha: código QR, gráfica del último minuto, canal y anuncios bloqueados">
  <img src="docs/capturas/qr-grande.png" width="32%" align="top" alt="Código QR ampliado">
  <img src="docs/capturas/hotspot-oscuro.png" width="32%" align="top" alt="Hotspot en marcha con el tema oscuro">
</p>

**Resumen:** lo que necesitas para conectar a alguien y saber si todo va bien.

- Código QR para entrar sin escribir la contraseña. Púlsalo para verlo más grande.
- Nombre de la red y contraseña, oculta hasta que pulses **Mostrar**.
- Gráfica del último minuto, canal Wi-Fi y anuncios bloqueados.

#### Ajustes

<p align="center">
  <img src="docs/capturas/ajustes.png" width="32%" align="top" alt="Ajustes del hotspot: origen de internet, VPN, nombre, contraseña y permisos">
  <img src="docs/capturas/origen.png" width="32%" align="top" alt="Lista de conexiones que se pueden compartir, con su estado">
  <img src="docs/capturas/guardar.png" width="32%" align="top" alt="Barra con los botones Descartar y Guardar cuando hay cambios">
</p>

**Resumen:** qué internet se comparte, con qué nombre y qué pueden hacer los dispositivos.

- **Internet a compartir:** en automático sigue a la conexión de la PC, incluida la VPN. También puedes elegir una fija o no compartir internet.
- **Nombre y contraseña**, con emojis y un botón que genera una contraseña nueva.
- **Permisos:** usar internet, abrir carpetas y programas de esta PC, y bloquear anuncios.
- Nada cambia hasta pulsar **Guardar**. Un punto en la pestaña avisa de que hay cambios pendientes.

#### Router por cable y repetidor

<p align="center">
  <img src="docs/capturas/router-cable.png" width="32%" align="top" alt="Modo router por cable con el adaptador Ethernet elegido">
  <img src="docs/capturas/repetidor.png" width="32%" align="top" alt="Modo repetidor Wi-Fi">
</p>

**Resumen:** otras dos formas de repartir la conexión.

- **Router por cable:** da internet por el puerto Ethernet a un switch, una consola u otra PC.
- **Repetidor Wi-Fi:** repite la red Wi-Fi de la PC con su misma contraseña. Los dispositivos quedan en una red propia, detrás de la PC.

#### Si falla la VPN o internet

<p align="center">
  <img src="docs/capturas/sin-vpn.png" width="32%" align="top" alt="Aviso de internet cortado porque la VPN no está activa">
  <img src="docs/capturas/en-pausa.png" width="32%" align="top" alt="Hotspot en pausa porque la PC no tiene internet">
</p>

**Resumen:** la app dice qué pasa y se recupera sola.

- **Sin VPN:** con «Cortar internet si se cae la VPN» activado, los dispositivos se quedan sin internet hasta que vuelva.
- **En pausa:** con «Pausar si no hay internet» activado, la red se apaga cuando la PC se queda sin conexión y se enciende al volver.

### Dispositivos

<p align="center">
  <img src="docs/capturas/dispositivos.png" width="32%" align="top" alt="Dispositivos conectados y conectados antes">
  <img src="docs/capturas/dispositivo.png" width="32%" align="top" alt="Página de un dispositivo conectado con todos sus controles">
  <img src="docs/capturas/dispositivo-antes.png" width="32%" align="top" alt="Página de un dispositivo que ya no está conectado">
</p>

**Resumen:** quién está conectado, cuánto gasta y qué puede hacer cada uno.

- **Lista:** velocidad en directo, dirección IP y consumo. Los que ya se fueron quedan en **Conectados antes**.
- **Limitar velocidad:** bajada y subida por separado, con valores preparados o a tu medida.
- **Alta prioridad:** cuando ese dispositivo usa internet, los demás le ceden paso.
- **Aislar de esta PC:** conserva internet, pero no entra en tus carpetas ni programas.
- **Nombre** e **IP fija**, y botones para **Bloquear** u **Olvidar**.

### Combinar

<p align="center">
  <img src="docs/capturas/combinar.png" width="280" alt="Combinar conexiones de Wi-Fi y Ethernet, con el puerto del proxy">
</p>

**Resumen:** usa varias conexiones a la vez para repartir las descargas.

- Elige qué redes participan y cuánto tráfico lleva cada una: normal, doble, triple o preferida.
- Funciona como proxy SOCKS5 y HTTP. La sección muestra la dirección que debes poner en esta PC y en los dispositivos.
- Acelera los programas que abren muchas conexiones. Una sola descarga no va más rápido que su red.
- Sale directo por cada red, sin pasar por la VPN.

### Preferencias

<p align="center">
  <img src="docs/capturas/preferencias.png" width="280" alt="Preferencias: red, energía, avisos, inicio, aspecto y ayuda">
</p>

**Resumen:** ajustes generales que se cambian pocas veces.

| Grupo | Qué contiene |
|---|---|
| **Red** | Servidor DNS, rango de direcciones, ahorro de datos en Android, pausa sin internet y lista de anuncios |
| **Energía** | No suspender la PC y Wi-Fi a máximo rendimiento mientras el hotspot está activo |
| **Avisos** | Avisos de Windows cuando alguien se conecta, se cae la VPN o se detiene el hotspot |
| **Inicio y aspecto** | Abrir con Windows, iniciar el hotspot al abrir y tema claro, oscuro o como Windows |
| **Ayuda** | Conexiones de red de Windows y archivo de diagnóstico sin contraseñas |

### Ventana ancha

<p align="center">
  <img src="docs/capturas/ventana-ancha.png" width="760" alt="Ventana ancha: menú a la izquierda, lista de dispositivos en el centro y detalle a la derecha">
</p>

**Resumen:** al ensanchar la ventana, el menú pasa a la izquierda y la lista de dispositivos queda junto al detalle.

## Instalar

### Windows

Necesitas Windows 11 de 64 bits, permisos de administrador y una tarjeta Wi-Fi compatible con Wi-Fi Direct.

1. Descarga el ZIP desde [la última versión](https://github.com/Alexeiare21/dalewifi-hotspot/releases/latest) y extráelo.
2. Abre el instalador que hay dentro y acepta el permiso de administrador.
3. Abre **DaleWifi Hotspot** desde el menú Inicio y pulsa **Iniciar hotspot**.
4. Escanea el código QR con la cámara del teléfono.

> [!NOTE]
> El instalador no está firmado, así que Windows puede mostrar «Windows protegió su PC». Si lo descargaste de esta página, pulsa **Más información** y **Ejecutar de todas formas**. Cada versión incluye `SHA256SUMS.txt` para comprobar que el archivo es el original:
>
> ```powershell
> Get-FileHash .\DaleWifi-Hotspot-*.zip
> ```

Apaga antes la zona con cobertura inalámbrica móvil de Windows: las dos usan la misma tarjeta.

Para desinstalar, ve a **Configuración > Aplicaciones**. El desinstalador detiene el hotspot y deja la red como estaba.

### Linux (beta)

> [!IMPORTANT]
> La versión de Linux se ha probado en Ubuntu 24.04 con tarjetas Wi-Fi simuladas, todavía no con una tarjeta real. El paquete `.rpm` aún no se ha probado instalado.

Necesitas un sistema de 64 bits con systemd y una tarjeta Wi-Fi que pueda crear puntos de acceso. Lo sabrás si esta orden muestra `* AP`:

```bash
iw list | grep -A 10 "Supported interface modes"
```

| Distribución | Archivo de [la última versión](https://github.com/Alexeiare21/dalewifi-hotspot/releases/latest) | Cómo se instala |
|---|---|---|
| Ubuntu 24.04, Debian 13, Mint 22 o posteriores | `.deb` | `sudo apt install ./dalewifi-hotspot_*_amd64.deb` |
| Fedora | `.rpm` | `sudo dnf install ./dalewifi-hotspot-*.x86_64.rpm` |
| Arch y otras | `.tar.gz` | Extráelo y ejecuta `sudo ./instalar.sh` |

Después abre **DaleWifi Hotspot** desde el menú de aplicaciones. No pide contraseña: la red la maneja un servicio del sistema que solo obedece a quien tiene la sesión abierta en esa PC, o a un administrador.

Para desinstalar: `sudo apt remove dalewifi-hotspot`, `sudo dnf remove dalewifi-hotspot` o `sudo ./instalar.sh --quitar`.

## Uso

Cerrar la ventana deja la app en la bandeja, junto al reloj. **Salir**, en ese icono, detiene el hotspot y restaura la red.

Los ajustes se aplican al pulsar **Guardar** (o Ctrl+S). Bloquear y Olvidar un dispositivo actúan al momento.

En Windows, desde una terminal de administrador:

```powershell
& "C:\Program Files\DaleWifi Hotspot\dalewifi-hotspot.exe" --start
```

En Linux, `dalewifi-hotspot --start` con tu usuario. También acepta `--stop`, `--toggle` y `--quit`.

## Preguntas

**¿Por qué pide permisos de administrador?**
Windows los exige para crear la red, repartir internet y filtrar dispositivos. En Linux solo hacen falta para instalar: la ventana corre con tu usuario y un servicio aparte cambia la red.

**¿Envía mis datos a algún sitio?**
No hay cuentas, anuncios ni estadísticas. Los ajustes y la contraseña del Wi-Fi se guardan en tu PC: en `%LOCALAPPDATA%\DaleWifi`, o en `/var/lib/dalewifi` en Linux, donde solo puede leerlos el administrador. La app solo se conecta a internet por su cuenta para tres cosas: resolver el DNS de tus dispositivos, descargar la lista de anuncios cuando lo pides y comprobar si hay conexión, si activas la pausa automática.

**¿Cuántos dispositivos admite?**
Los que permita la tarjeta Wi-Fi. La Realtek RTL8852BE, por ejemplo, admite 8. Puedes ver el tuyo con `netsh wlan show wirelesscapabilities` en Windows o `iw list` en Linux.

**¿Funciona en Windows 10?**
No se ha probado.

**¿Hay AppImage o Flatpak?**
No. La app necesita instalar un servicio del sistema para manejar la red, y esos formatos no lo permiten.

## Límites

- **Combinar** reparte conexiones distintas; una sola descarga no va más rápido que su red. Para eso hace falta un servidor.
- La interfaz está solo en español.

**En Windows:**

- No deja elegir la banda: suele usar la misma que la PC.
- El límite de velocidad funciona a pulsos: la media es la que pides, pero no es constante.
- Aislar un dispositivo protege tu PC, no a otros equipos de tu red local.
- Entre la caída de la VPN y el corte puede pasar un instante.
- Se ha probado en un único equipo, con una tarjeta Realtek RTL8852BE.

**En Linux:**

- Si la PC está conectada por Wi-Fi con la misma tarjeta, el hotspot usa el canal de esa red. Algunas tarjetas no pueden hacer las dos cosas a la vez; la app lo dice.
- Si el router cambia de canal, reinicia el hotspot para seguirlo.
- Si la PC no está conectada por Wi-Fi al iniciar el hotspot, no podrá conectarse a una red Wi-Fi con esa tarjeta hasta que lo detengas.
- El hotspot sigue en marcha al cerrar la sesión. Para apagarlo, pulsa **Detener** o **Salir**.
- Se ha probado en Ubuntu 24.04 con tarjetas Wi-Fi simuladas, todavía no con una tarjeta real.

Si algo falla en el tuyo, [cuéntalo](https://github.com/Alexeiare21/dalewifi-hotspot/issues). En **Preferencias** puedes generar un archivo de diagnóstico sin contraseñas ni nombres de dispositivos; revísalo antes de adjuntarlo, porque incluye los nombres de tus adaptadores y VPN.

## Compilar

En Windows necesitas [Rust](https://rustup.rs) y [Node.js](https://nodejs.org).

```powershell
cargo test -p hotspot-core                                        # pruebas del motor
cargo run -p dalewifi-hotspot                                     # sin administrador, con funciones limitadas
npx @tauri-apps/cli@2.13.1 build --features release-app           # instalador en target\release\bundle\nsis
node .claude/ui-server.js                                         # interfaz con datos de ejemplo en localhost:4173/?on
```

En Linux, este guion pasa las pruebas y deja los tres paquetes en `dist/linux`. Las bibliotecas que hacen falta están anotadas al principio del archivo.

```bash
sh packaging/linux/compilar.sh
```

| Carpeta | Contenido |
|---|---|
| `crates/core` | Motor de red en Rust: punto de acceso, NAT, DHCP, DNS, filtros y proxy |
| `crates/service` | Servicio de Linux que maneja la red |
| `app` | Ventana, bandeja e instalador (Tauri 2) |
| `ui` | Interfaz en HTML, CSS y JavaScript, sin dependencias |
| `packaging/linux` | Servicio, permisos y guiones de los paquetes de Linux |
| `docs` | [Arquitectura y decisiones](docs/ARQUITECTURA.md) |

Los cambios de cada versión están en [CHANGELOG.md](CHANGELOG.md).

## Licencia

[Apache 2.0](LICENSE). La lista de anuncios que descarga «Actualizar lista» es de [StevenBlack/hosts](https://github.com/StevenBlack/hosts).

DaleWifi Hotspot es un proyecto independiente, sin relación con Microsoft, WireGuard ni Connectify.
