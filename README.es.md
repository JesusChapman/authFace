# authFace — Desbloqueo facial por cámara IR para Linux

[English](README.md) | **Español**

<p align="center">
  <img src="data/banner.svg" alt="authFace — Desbloqueo facial infrarrojo para Linux" width="100%">
</p>

<p align="center">
  <a href="https://copr.fedorainfracloud.org/coprs/jesuschapman/authface/package/authface/">
    <img src="https://copr.fedorainfracloud.org/coprs/jesuschapman/authface/package/authface/status_image/last_build.png" alt="Estado de compilación en Fedora Copr">
  </a>
  <a href="https://github.com/JesusChapman/authFace/actions/workflows/copr-release.yml">
    <img src="https://github.com/JesusChapman/authFace/actions/workflows/copr-release.yml/badge.svg" alt="Build & Publish to Fedora Copr">
  </a>
</p>

**Autenticación facial infrarroja (IR) al estilo Windows Hello para Linux.**  
Desarrollado por **JesusChapman** (`developer@jesuschapman.me`) con **empaquetado RPM/Copr para Fedora**, **interfaz nativa GNOME/libadwaita**, **mensajes localizados en terminal para `sudo`** e integración lista para usar con **`sudo` y GNOME/GDM**.

> *Nota: este proyecto es un fork independiente del proyecto original [pfalkingham/authFace](https://github.com/pfalkingham/authFace) (MIT).*

---

## Características

- **Empaquetado RPM para Fedora / Copr** dividido en 3 paquetes independientes (`authface`, `authface-gui`, `gnome-shell-extension-authface-scan-indicator`) compilados *offline* mediante `.copr/Makefile`.
- **Releases automatizadas y firmadas** — GitHub Actions verifica la firma GPG del tag contra [`packaging/maintainer.asc`](packaging/maintainer.asc), comprueba que coincida con `packaging/authface.spec` y dispara automáticamente la compilación en Copr.
- **Integración PAM *out-of-the-box*** mediante `authface-pam-setup` para `sudo`, `gdm-password` (compatible con `/usr/lib/pam.d` en Fedora 45+) y `swaylock`, con limpieza automática al desinstalar.
- **Mensajes localizados en terminal para `sudo`** — indicador animado de 3 puntos de izquierda a derecha en TTY, disponible en **inglés** (por defecto en código), **español**, **portugués**, **chino**, **ruso** y **francés**, con respaldo en `/etc/locale.conf`.
- **`max_attempts` configurable** (por defecto `5`) junto a `scan_duration_ms` para volver limpiamente al prompt de contraseña tras fallos de reconocimiento o de cámara.
- **Detección robusta de cámaras IR** — reconoce sensores `GREY` de 8 bits incluso cuando V4L2 trunca el nombre a 31 bytes (p. ej. `Integrated Camera: Integrated I`).
- **Indicador de escaneo para GNOME Shell 45–51** — extensión a nivel de sistema que muestra el estado (escaneando / reconocido / no reconocido) en la pantalla de bloqueo.
- **Polkit y SELinux incluidos** — mensajes claros en `pkexec` y política `xdm_t` para permitir que GDM capture desde la cámara IR en la pantalla de bloqueo.
- **Interfaz gráfica GTK4/libadwaita opcional** (`authface-gui`, App ID `dev.jesuschapman.authface`) diseñada según GNOME HIG para vista previa IR en vivo, gestión de perfiles faciales con alias (hasta `max_faces = 5`), selección de cámara, umbral y pruebas.

---

## Paquetes (Fedora Copr)

Un único paquete fuente (SRPM) llamado `authface` genera tres paquetes `.rpm` separados:

| Paquete | Arquitectura | Contenido |
|---------|--------------|-----------|
| **`authface`** | `x86_64`, `aarch64` | `face-auth`, `face-enroll`, modelos ONNX verificados por SHA-256, `/etc/face-auth.toml`, `/var/lib/face-auth`, módulo SELinux, política Polkit, `tmpfiles.d` y `authface-pam-setup`. |
| **`authface-gui`** | `x86_64`, `aarch64` | Aplicación de configuración GTK4/libadwaita (`authface-gui`, `dev.jesuschapman.authface`), lanzador `.desktop` e íconos SVG Adwaita. (`Provides`/`Obsoletes` `authface-gtk`.) |
| **`gnome-shell-extension-authface-scan-indicator`** | `noarch` | Extensión del sistema con el indicador de escaneo en la pantalla de bloqueo para GNOME Shell 45–51. |

---

## Instalación

### Fedora (Copr — recomendado)

```bash
sudo dnf copr enable jesuschapman/authface
sudo dnf install authface
```

En Fedora Workstation, `authface` recomienda tanto `authface-gui` como `gnome-shell-extension-authface-scan-indicator` para que todo funcione desde el primer momento.

- **Solo núcleo (sin GUI ni extensión de GNOME):**
  ```bash
  sudo dnf install --setopt=install_weak_deps=False authface
  ```
- **Instalar la GUI por separado más adelante:**
  ```bash
  sudo dnf install authface-gui
  ```

### Registrar tu rostro y probar

```bash
sudo face-enroll --user "$USER"
sudo -k && sudo true
```

O abre **Autenticación Facial** (`authface-gui`) desde el menú de aplicaciones para ver la cámara IR, gestionar hasta 5 rostros con alias (añadir, renombrar, mejorar o revocar permanentemente), ajustar el umbral y hacer pruebas.

### Compilar desde el código fuente (scripts heredados)

```bash
git clone https://github.com/JesusChapman/authFace.git
cd authFace
cargo build --release -p face-auth -p face-enroll -p authface-gui
sudo ./deploy.sh
sudo ./deploy-gui.sh
```

> En instalaciones RPM los binarios van en `/usr/bin` y los modelos en `/usr/share/face-auth`. El `.spec` define `FACE_AUTH_BIN_DIR=/usr/bin` y `FACE_AUTH_SHARE_DIR=/usr/share/face-auth` al compilar; sin esas variables se usa `/usr/local`.

---

## Mensajes en terminal y localización (`sudo`)

Cuando `face-auth` se ejecuta en una TTY interactiva (como `sudo`), muestra una sola línea de estado con tres puntos animados de izquierda a derecha, sin emitir códigos ANSI en llamadas no interactivas (como GDM):

- **Escaneando:** `Mire la cámara para autenticar .  `
- **Reintento por error / no coincidencia:** `Rostro no reconocido, reintente nuevamente .. `
- **Éxito:** `Rostro reconocido`
- **Fallo final (pasa a pedir contraseña):** `Error: No se pudo reconocer el rostro`

Idiomas soportados: **`en`** (por defecto), **`es`**, **`pt`**, **`zh`**, **`ru`**, **`fr`**.

Orden de detección de idioma: `LC_ALL` → `LC_MESSAGES` → `LANG` → `LANGUAGE` → `/etc/locale.conf` → `en`. Consultar `/etc/locale.conf` permite mantener tu idioma incluso cuando `sudo` / `pam_exec` elimina `LANG`.

Si la cuenta aún no tiene un rostro registrado, `face-auth` omite la carga de modelos ONNX y cae al prompt de contraseña inmediatamente sin mostrar mensajes confusos.

---

## Desbloqueo automático del llavero al iniciar sesión (Fedora 45+ / `oo7`)

Como los métodos biométricos nunca conocen tu contraseña en texto plano, al iniciar sesión tras reiniciar no pueden enviarla a `pam_oo7` ni a `pam_gnome_keyring` (al desbloquear la pantalla de bloqueo no ocurre porque el llavero ya está abierto).

En Fedora 45+ (`oo7-daemon` + `systemd` 258+ con TPM2), `oo7-daemon.service` ya importa la credencial `oo7.keyring-encryption-password`. Si tu equipo tiene TPM2 (`systemd-analyze has-tpm2`), puedes activar el desbloqueo automático:

```bash
mkdir -m 700 -p ~/.config/credstore.encrypted
systemd-ask-password -n | systemd-creds encrypt --user --name=oo7.keyring-encryption-password - ~/.config/credstore.encrypted/oo7.keyring-encryption-password
systemctl --user restart oo7-daemon.service
```

> **Compromiso de seguridad:** según la documentación de `oo7`, cualquier proceso con permisos para leer ese archivo y acceso al TPM/clave del host (p. ej. `root`) podría descifrarlo. Si cambias tu contraseña de inicio de sesión o del llavero, regenera la credencial. Para desactivarlo, elimina el archivo.

---

## Configuración

- **Configuración del sistema:** `/etc/face-auth.toml` (propiedad de `root`, única fuente de confianza para PAM).
- **Preferencias de usuario:** `~/.config/face-auth.toml` (solo puede hacer la autenticación **más estricta**, nunca más débil; `model_path`, `detector_model_path` y `embeddings_dir` se ignoran en PAM).

| Opción | Por defecto | Rango | Notas |
|--------|-------------|-------|-------|
| `device` | autodetección | `/dev/videoN` | Detecta cámaras IR `GREY` de 8 bits, incluidos nombres truncados a 31 bytes por V4L2. |
| `threshold` | `0.6` | `0.3 – 1.0` | Similitud coseno mínima (mayor = más estricto). El usuario solo puede subirlo. |
| `detector_threshold` | `0.5` | `0.05 – 1.0` | Confianza mínima del detector facial. El usuario solo puede subirlo. |
| `capture_timeout_ms` | `5000` | `100 – 30000` | Timeout de `poll()` V4L2 por fotograma. |
| `scan_duration_ms` | `5000` | `500 – 30000` | Duración máxima de la ventana de escaneo. |
| `scan_interval_ms` | `0` | `0 – 5000` | Pausa adicional entre intentos (`0` es lo recomendado). |
| `max_attempts` | `5` | `1 – 20` | Intentos fallidos de reconocimiento o captura antes de pedir contraseña. El usuario solo puede bajarlo. |
| `max_faces` | `5` | `1 – 20` | Máximo de perfiles faciales con alias por usuario (las cámaras IR UVC no tienen límite por hardware). |
| `model_path` | `/usr/share/face-auth/w600k_mbf.onnx` | ruta absoluta | Solo configuración del sistema. |
| `detector_model_path` | `/usr/share/face-auth/version-slim-320.onnx` | ruta absoluta | Solo configuración del sistema. |
| `embeddings_dir` | `/var/lib/face-auth` | ruta absoluta | Carpeta `0700` propiedad de `root`; solo sistema. |

---

## Gestión de PAM y SELinux

Al instalar el RPM se ejecuta `/usr/libexec/authface-pam-setup enable` automáticamente para `sudo`, `gdm-password` y `swaylock` (si existe). En Fedora 45+, donde los archivos base viven en `/usr/lib/pam.d/`, copia el archivo base a `/etc/pam.d/` solo si hace falta y elimina el override redundante al desinstalar.

```bash
# Ver el estado de integración PAM
/usr/libexec/authface-pam-setup status

# Desactivar / reactivar manualmente
sudo /usr/libexec/authface-pam-setup disable
sudo /usr/libexec/authface-pam-setup enable
```

En sistemas con SELinux activo, el paquete instala `face_auth.pp` (`allow xdm_t v4l_device_t:chr_file map;`) para que GDM pueda acceder por `mmap` a la cámara IR.

---

## Seguridad y modelo de firmas

- **Almacén propiedad de `root`:** `/var/lib/face-auth` tiene permisos `0700 root:root` y los archivos de plantillas `0600 root:root`. Registrar o verificar requiere `sudo`/`pkexec`.
- **Identidad y acceso local:** `face-auth` solo confía en `PAM_USER` (resuelto por NSS) y rechaza sesiones remotas (`PAM_RHOST`).
- **Protección contra enlaces simbólicos:** la configuración de usuario y `/run/user/<uid>/face-auth-status` se abren con `O_NOFOLLOW`.
- **Cadena de suministro firmada:**
  - Los commits, tags de release y compilaciones locales de RPM/SRPM se firman con la clave GPG del mantenedor (`3457E8216109BA06A7D9A9BF6816AC0A46818D7D`, clave pública en [`packaging/maintainer.asc`](packaging/maintainer.asc)).
  - Los paquetes compilados en **Fedora Copr** se firman automáticamente con la clave GPG del proyecto Copr y `dnf` los verifica.
  - Los modelos ONNX están fijados a un commit/release concreto y se verifican con SHA-256 al generar el SRPM.
- **Limitación conocida:** el reconocimiento solo por IR no incluye detección de profundidad/prueba de vida (*liveness*). Úsalo como comodidad adicional junto a tu contraseña, no como sustituto.

---

## Solución de problemas

```bash
# Comprobar qué nodos V4L2 parecen cámaras IR y se abren en formato GREY
cargo run --release -p face-auth-core --example detect-camera

# Probar plantillas guardadas directamente (requiere root)
sudo face-auth --verify "$USER"; echo "exit=$?"

# Depurar un intento real de sudo
sudo -k; RUST_LOG=face_auth_core=debug,face_auth=debug sudo true

# Revisar registros de PAM y estado de la extensión
journalctl | grep -iE "pam_exec|face-auth" | tail -n 30
gnome-extensions info authface-scan-indicator@jesuschapman.dev
```

Si acabas de instalar o actualizar la extensión de GNOME Shell en Wayland, **cierra sesión y vuelve a entrar** para que GNOME Shell recargue `metadata.json`.

---

## Empaquetado y releases (Copr)

Consulta [`packaging/COPR.md`](packaging/COPR.md) para ver los detalles de compilación local del SRPM, firma GPG con `packaging/sign-rpms.sh` y publicación automática en Copr mediante [`.github/workflows/copr-release.yml`](.github/workflows/copr-release.yml).

```bash
# Flujo de nueva release
# 1. Actualiza Version: y %changelog en packaging/authface.spec
git commit -S -m "chore: release v0.2.0"
git tag -s v0.2.0 -m "authFace 0.2.0"
git push origin main v0.2.0
gh release create v0.2.0 --generate-notes   # verifica firma GPG y dispara Copr
```

---

## Estructura del proyecto

```text
authFace/
├── .copr/Makefile                          # Punto de entrada make_srpm de Copr (cargo vendor + SHA-256)
├── .github/workflows/copr-release.yml      # Verifica tag GPG + versión del spec y dispara build en Copr
├── config/face-auth.toml.example           # Plantilla de configuración documentada
├── crates/
│   ├── face-auth-core/                     # Captura, detección, preprocesado, inferencia, i18n, config, almacén
│   ├── face-auth/                          # Helper PAM + indicador animado en TTY
│   ├── face-enroll/                        # CLI de registro (root)
│   └── authface-gui/                       # GUI opcional GNOME/libadwaita (dev.jesuschapman.authface)
├── data/                                   # Archivo .desktop, banner e íconos SVG Adwaita + simbólico
├── extensions/authface-scan-indicator/     # Indicador de pantalla de bloqueo para GNOME Shell 45–51
├── packaging/
│   ├── authface.spec                       # Spec RPM (authface, authface-gui, gnome-shell-extension-*)
│   ├── authface-pam-setup                  # Script PAM idempotente (sudo, gdm-password, swaylock)
│   ├── authface.tmpfiles                   # Reglas tmpfiles.d para /var/lib/face-auth y face-auth-meta
│   ├── dev.jesuschapman.authface.policy    # Políticas Polkit para pkexec
│   ├── maintainer.asc                      # Clave GPG pública del mantenedor para CI
│   ├── sign-rpms.sh                        # Helper para firmar RPM/SRPM en local
│   └── COPR.md                             # Guía detallada de Copr y RPM
├── selinux/face-auth.te                    # Código fuente de la política SELinux
├── deploy.sh / deploy-gui.sh / uninstall.sh
├── README.md
└── README.es.md
```

---

## Licencia

Distribuido bajo licencia **MIT**.

- Autor y mantenedor: **JesusChapman** (`developer@jesuschapman.me`) · [JesusChapman/authFace](https://github.com/JesusChapman/authFace) · [Fedora Copr](https://copr.fedorainfracloud.org/coprs/jesuschapman/authface/)
- Modelo de reconocimiento: InsightFace **`w600k_mbf.onnx`** (MIT).
- Modelo de detección: Ultra-Light-Fast-Generic-Face-Detector-1MB **`version-slim-320.onnx`** (MIT).
