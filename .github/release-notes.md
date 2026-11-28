Aplicación de escritorio para copiar carpetas y ficheros de OneDrive a tu equipo. Es autocontenida: cada descarga lleva
rclone dentro, no hace falta instalar nada más.

## Descargas

| Sistema | Instalador (recomendado) | Portable (sin instalar) |
|---|---|---|
| **macOS (Apple Silicon: M1 y posteriores)** | `OneDrive-Downloader-<versión>-macos-arm64.dmg` | `...-macos-arm64-portable.zip` |
| **macOS (Intel)** | `OneDrive-Downloader-<versión>-macos-x86_64.dmg` | `...-macos-x86_64-portable.zip` |
| **Windows (64 bits)** | `OneDrive-Downloader-<versión>-windows-x86_64-setup.exe` | `...-windows-x86_64-portable.zip` |
| **Linux (x86_64 / ARM64)** | — | `...-linux-x86_64-portable.tar.gz` / `...-linux-arm64-portable.tar.gz` |

## Primer arranque

La aplicación no está firmada con un certificado de desarrollador, así que el sistema avisará la primera vez.

- **macOS (`.dmg`):** abre la imagen y arrastra `Copiar de OneDrive.app` a la carpeta Aplicaciones. Ábrela la primera
  vez con clic derecho y **Abrir**. Si macOS dice que está dañada, ejecuta en Terminal:
  `xattr -dr com.apple.quarantine "/Applications/Copiar de OneDrive.app"`.
- **macOS (portable):** descomprime el `.zip` y sigue los mismos pasos con la `.app` resultante.
- **Windows (instalador):** ejecuta el `-setup.exe`. Si aparece SmartScreen, pulsa **Más información** y **Ejecutar de
  todas formas**. No pide permisos de administrador; crea un acceso en el menú Inicio y se desinstala desde
  Configuración > Aplicaciones.
- **Windows (portable):** descomprime la carpeta completa (`onedrive-copier.exe` necesita `rclone.exe` a su lado) y
  ejecuta `onedrive-copier.exe`.
- **Linux:** descomprime (`tar xzf ...`) y ejecuta `./onedrive-copier` dentro de la carpeta (lleva `rclone` al lado).

## Qué hace

Inicia sesión en OneDrive con permiso de solo lectura, permite buscar y ordenar carpetas, marcar carpetas y ficheros (con selección en cascada) y copiarlos a la carpeta que elijas. No borra nada y por defecto no sobrescribe.
