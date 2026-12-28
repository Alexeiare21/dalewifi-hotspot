# Arquitectura y decisiones

## Rust o Electron

| | Rust + Tauri (elegido) | Electron |
|---|---|---|
| Ejecutable | 9,6 MB (medido) | Suele pasar de 100 MB: incluye Chromium y Node |
| Interfaz | HTML/CSS/JS sobre WebView2, ya incluido en Windows 11 | HTML/CSS/JS sobre su propio Chromium |
| APIs de red de Windows | Directas con el crate `windows`: Wi-Fi Direct, WFP, IP Helper | Necesita un módulo nativo en C++ o Rust, o un segundo proceso |
| DHCP, DNS y proxy | En el mismo proceso, sin recolector de basura | Posible en Node, con más memoria |
| Seguridad como administrador | Superficie pequeña; la interfaz solo puede llamar a 15 comandos | Un navegador completo y npm con privilegios |
| Velocidad de desarrollo | Compila más lento; exige saber Rust | Más rápida; ecosistema npm enorme |
| Aspecto entre equipos | Depende de la versión de WebView2 | Idéntico siempre |

Electron conviene si la app es sobre todo interfaz o debe verse igual en tres sistemas. Aquí el trabajo está en la red de cada sistema, y aun con Electron habría que escribir ese motor en código nativo. Como la interfaz es web, se podría mover a Electron sin rehacerla.

## Cómo funciona en Windows

```
Teléfono → Wi-Fi Direct (PC) → filtros WFP → WinNAT → ruta de Windows → WireGuard → Wi-Fi → internet
              ├ DHCP: el propio al compartir internet (el de Windows no entrega DNS); el de Windows solo sin internet
              └ DNS propio: reenvío, anuncios y cierre sin VPN
```

- **Punto de acceso:** `WiFiDirectAdvertisementPublisher` en modo heredado. La RTL8852BE no admite la «red hospedada» de `netsh`, pero sí Wi-Fi Direct (hasta 8 clientes según el driver).
- **NAT:** WinNAT sigue la tabla de rutas, así que al conectar WireGuard el hotspot pasa a la VPN sin tocar nada. Si WinNAT no existe, se usa ICS.
- **Qué se puede filtrar:** medido en Windows 11, lo que sale por WinNAT no pasa por ninguna capa de WFP con direcciones IP. Solo se puede cortar en las tramas Ethernet (por dirección física o por interfaz) y en las conexiones que llegan a la propia PC. El regulador de Windows (Psched) tampoco ve ese tráfico.
- **Solo VPN:** si la ruta deja de ir por la VPN se cortan las tramas del hotspot. El aviso de cambio de ruta es de Windows; entre la caída y el corte puede haber un instante.
- **DHCP de Windows:** se silencia antes de encender el Wi-Fi. Si no, un teléfono que entre en los primeros segundos recibe la dirección de Windows, sin DNS, y se queda conectado sin internet.
- **Dirección física fija:** al dar la IP por Wi-Fi se fija la dirección física del dispositivo en la tabla ARP (`net::pin`). Medido con dos teléfonos: el que no contestaba a ARP se quedaba sin internet y lo recuperó al fijarla.
- **Quién sigue conectado:** lo dice Wi-Fi Direct. Por cable, o si Windows no identifica al dispositivo, se le manda un paquete UDP y se lee la tabla ARP; con la dirección ya fijada, que no caduca, se le da por ido tras 10 minutos sin enviar datos. No usar `SendARP` para esto: borra la dirección física guardada y corta el tráfico hasta que el dispositivo contesta.
- **Cuántos dispositivos:** el límite lo pone la tarjeta. La RTL8852BE admite 8 (`netsh wlan show wirelesscapabilities`); el DHCP de la app tiene 241 direcciones.
- **Medidor:** Packet Monitor (`pktmonapi.dll`), que cuenta todos los paquetes del adaptador, en Ethernet o en 802.11.
- **Límites:** cada dispositivo tiene un crédito de bytes por sentido; al gastarlo se bloquean sus tramas unos milisegundos (`limit.rs`). La velocidad sale a pulsos, con la media pedida.
- **Prioridad:** cuando un dispositivo prioritario usa la red, los demás se reparten el 30 % de la mejor velocidad reciente, con un mínimo de 500 kbps de bajada y 200 de subida.
- **Aislar de la PC:** bloquea las conexiones del dispositivo a la PC, salvo DNS y DHCP, y todo su IPv6. No impide que vea otros equipos de la red local: haría falta un driver propio o de terceros (WinDivert).
- **Restauración:** los cambios se anotan en `restaurar.json`; tras un cierre inesperado se deshacen al abrir la app.
- **Ajustes:** la interfaz edita un borrador y `save` lo aplica entero o nada. El origen, el nombre y otros ajustes de base siguen como estaban hasta reiniciar el hotspot.
- **Pausa sin internet:** abre una conexión TCP a 1.1.1.1, 8.8.8.8 y 9.9.9.9 cada 5 s, solo con el ajuste activo. Pausa tras 45 s sin respuesta de ninguno. Si la prueba nunca funcionó, por ejemplo por un cortafuegos, solo cuenta la falta de ruta.
- **Ahorro de energía del Wi-Fi:** pone a 0 el valor del plan activo y lo repone al detener. La RTL8852BE no ofrece «permitir que el equipo apague este dispositivo», así que no se usa esa vía.
- **Avisos:** la app se registra en `HKCU\Software\Classes\AppUserModelId\DaleWifi.Hotspot`; de ahí salen el nombre y el logo pequeño; el grande va en la propia tarjeta. Si la app se abre desde un programa empaquetado (MSIX), el registro y `%LOCALAPPDATA%` van a una copia privada y el aviso sale sin nombre ni logo: ábrela desde el menú Inicio. Un dispositivo solo vuelve a avisar tras 10 minutos fuera.
- **Abrir con Windows:** tarea programada con permisos de administrador. El ejecutable está en Archivos de programa, que exige administrador para modificarlo: en una carpeta del usuario, otro programa podría sustituirlo y ejecutarse como administrador.
- **Instalador:** NSIS, generado por Tauri. Antes de cambiar o quitar archivos ejecuta `--quit`, que detiene el hotspot, deshace los cambios de red y cierra la app (`app/installer.nsh`).
- **Combinar:** proxy SOCKS5/HTTP que fija la red de salida de cada conexión (`IP_UNICAST_IF`).

## Cómo funciona en Linux

```
Ventana (tu usuario) → /run/dalewifi.sock → polkit → servicio (root)
Teléfono → hostapd (dalewifi0) → filtros nftables → NAT nftables → ruta de Linux → VPN o red → internet
```

- **Código:** `config`, `dhcp`, `dns`, `engine`, `limit`, `notice`, `outage` y `proxy` son comunes. Lo propio de Linux está en `crates/core/src/linux`, con los mismos módulos y funciones que en Windows. La ventana usa `linux::client`, que tiene los métodos del motor y se los pide al servicio.
- **Servicio aparte:** la ventana no corre como root. systemd arranca `dalewifi-service` al abrir el socket y se cierra solo a los 20 s si no hay nadie conectado ni hotspot activo. Los mensajes son JSON, uno por línea.
- **Permiso:** el servicio identifica el proceso del otro lado y pregunta a polkit (`io.github.alexeiare21.dalewifi.manage`): quien tiene la sesión activa en la PC puede; los demás deben ser administradores.
- **Punto de acceso:** hostapd sobre una interfaz virtual, `dalewifi0`. Si esa tarjeta está conectada a una red, emite en su mismo canal y la PC sigue conectada. Si está libre, NetworkManager la suelta mientras tanto: medido, sus búsquedas de redes sacaban al hotspot de su canal y algún teléfono no llegaba a entrar.
- **Filtros:** tablas propias de nftables, que se cambian enteras de una vez. Aislar corta también las redes privadas. El corte sin VPN va antes que las conexiones ya abiertas: medido con un ping cada 20 ms, ningún paquete salió al caer la VPN.
- **Cortafuegos del sistema:** con ufw o Docker, que descartan lo reenviado, se añaden tres reglas marcadas `dalewifi`; con firewalld, la interfaz pasa a la zona `trusted`. Se reponen si el cortafuegos se recarga y se quitan al detener.
- **Reenvío:** se activa solo en el hotspot y en la red de salida, no en todo el sistema, y se cierra el paso a los vecinos de esa red que quisieran usar la PC como router.
- **Límites:** colas HTB de bajada y descarte de subida (`tc`). A diferencia de Windows, la velocidad es continua.
- **Restauración:** los cambios se anotan en `/var/lib/dalewifi/restaurar.json`. Si el servicio muere, systemd lo vuelve a arrancar y los deshace.
- **Ajustes:** en `/var/lib/dalewifi/config.json`, solo para root. «Abrir al iniciar sesión» es de cada usuario: un archivo en `~/.config/autostart`.
- **AppImage y Flatpak:** no pueden instalar el servicio, por eso no se ofrecen.

**Pruebas:** Ubuntu 24.04 en una máquina virtual con tarjetas Wi-Fi simuladas (`mac80211_hwsim`) y hasta 11 dispositivos a la vez: bloqueo, aislamiento, límites, VPN y su corte, ufw, firewalld, Wi-Fi compartido en 2,4 y 5 GHz, repetidor, cable, combinador, anuncios, IP fija, parada y cierre brusco. Falta probar con una tarjeta real y en Fedora y Arch.

## Funciones frente a Connectify MAX

| Función | Estado |
|---|---|
| Hotspot Wi-Fi, nombre propio con emoji, QR a la vista al iniciar | Hecho |
| Gráfica del último minuto, total y por dispositivo | Hecho |
| Compartir VPN | Hecho, con corte si se cae |
| Router por cable | Hecho |
| Repetidor | Hecho en modo enrutado; los dispositivos quedan en su propia red |
| Permiso de internet y de acceso a la PC, bloquear dispositivos | Hecho |
| Límite de velocidad y prioridad por dispositivo | Hecho |
| Aislar un dispositivo | Windows: solo frente a esta PC. Linux: también frente a la red local |
| Consumo y velocidad por dispositivo, conectados antes | Hecho |
| Bloqueo de anuncios, elección de DNS | Hecho |
| Rango de direcciones, IP fija, ahorro de datos | Hecho |
| Línea de comandos | `--start`, `--stop`, `--toggle`, `--quit`; sin salida JSON |
| Modo puente (misma red del router) | No: Windows no puentea una tarjeta Wi-Fi cliente sin un driver propio |
| Elegir banda | Linux: sí. Windows: no, Wi-Fi Direct no lo permite; el hotspot suele usar la de la PC |
| UPnP y modo juego | No |
| Pausa sin internet, avisos, Wi-Fi sin ahorro, diagnóstico | Hecho |
| Otros idiomas | No, solo español |

**Combinar no equivale a Speedify.** Speedify une varias redes dentro de una misma descarga porque tiene servidores que la recomponen. Sin servidor solo se pueden repartir conexiones distintas. Con un VPS propio se podría conseguir algo parecido con [mqvpn](https://github.com/mqvpn/mqvpn).

## Proyectos revisados

- [alexkirsz/dispatch](https://github.com/alexkirsz/dispatch) (Rust): de aquí sale la idea del combinador. El código es propio.
- [mqvpn](https://github.com/mqvpn/mqvpn): VPN multirruta; opción futura para sumar velocidad de verdad.
- [VirtualRouter](https://github.com/crpietschmann/VirtualRouter), [Virtual-Wifi](https://github.com/nikhilnagaraju/Virtual-Wifi), [hotspot-windows](https://github.com/wekillpeople/hotspot-windows): hotspots clásicos para Windows.
- [open_hotspot](https://github.com/realmeylisdev/open_hotspot) (Flutter): alternativa a Connectify; su README es aún el de plantilla.
- [StevenBlack/hosts](https://github.com/StevenBlack/hosts): lista de anuncios que descarga «Actualizar lista».
