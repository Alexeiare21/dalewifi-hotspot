# Arquitectura y decisiones

## Rust o Electron

| | Rust + Tauri (elegido) | Electron |
|---|---|---|
| Ejecutable | 9,6 MB (medido) | Suele pasar de 100 MB: incluye Chromium y Node |
| Interfaz | HTML/CSS/JS sobre WebView2, ya incluido en Windows 11 | HTML/CSS/JS sobre su propio Chromium |
| APIs de red de Windows | Directas con el crate `windows`: Wi-Fi Direct, WFP, IP Helper | Necesita un módulo nativo en C++ o Rust, o un segundo proceso |
| DHCP, DNS y proxy | En el mismo proceso, sin recolector de basura | Posible en Node, con más memoria |
| Seguridad como administrador | Superficie pequeña; la interfaz solo puede llamar a 14 comandos | Un navegador completo y npm con privilegios |
| Velocidad de desarrollo | Compila más lento; exige saber Rust | Más rápida; ecosistema npm enorme |
| Aspecto entre equipos | Depende de la versión de WebView2 | Idéntico siempre |

Electron conviene si la app es sobre todo interfaz o debe verse igual en tres sistemas. Aquí el trabajo está en la red de Windows, y aun con Electron habría que escribir ese motor en código nativo. Como la interfaz es web, se podría mover a Electron sin rehacerla.

## Cómo funciona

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
| Aislar un dispositivo | Solo frente a esta PC |
| Consumo y velocidad por dispositivo, conectados antes | Hecho |
| Bloqueo de anuncios, elección de DNS | Hecho |
| Rango de direcciones, IP fija, ahorro de datos | Hecho |
| Línea de comandos | `--start`, `--stop`, `--toggle`, `--quit`; sin salida JSON |
| Modo puente (misma red del router) | No: Windows no puentea una tarjeta Wi-Fi cliente sin un driver propio |
| Elegir banda | No: Wi-Fi Direct no lo permite; el hotspot suele usar la de la PC |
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
