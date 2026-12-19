# Guía de empaquetado RPM y Fedora Copr

Proyecto Copr: https://copr.fedorainfracloud.org/coprs/jesuschapman/authface/  
Mantenedor: `JesusChapman <developer@jesuschapman.me>`

## Qué paquetes se generan

Desde un único paquete fuente (SRPM) en Copr se compilan **3 paquetes `.rpm` separados**:

1. **`authface`** (`x86_64`, `aarch64`):
   - Binarios `/usr/bin/face-auth` y `/usr/bin/face-enroll`
   - Modelos ONNX en `/usr/share/face-auth/` (descargados y verificados con SHA-256 en `.copr/Makefile`)
   - Configuración `/etc/face-auth.toml` (`%config(noreplace)`)
   - Directorio `/var/lib/face-auth` (`0700 root:root`) + regla `tmpfiles.d`
   - Módulo SELinux `face_auth.pp`
   - Políticas Polkit (`dev.jesuschapman.authface.policy`)
   - Script `/usr/libexec/authface-pam-setup` que activa automáticamente `sudo`, `gdm-password` (compatible con `/usr/lib/pam.d` de Fedora 45+) y `swaylock` al instalar, y limpia todo al desinstalar.
2. **`authface-gui`** (`x86_64`, `aarch64`, recomendado por `authface`, instalable/desinstalable por separado):
   - Interfaz gráfica `/usr/bin/authface-gui`, `.desktop` (`dev.jesuschapman.authface`) e iconos SVG.
3. **`gnome-shell-extension-authface-scan-indicator`** (`noarch`, recomendado cuando `gnome-shell` está instalado):
   - Extensión del sistema en `/usr/share/gnome-shell/extensions/authface-scan-indicator@jesuschapman.dev/` (compatible con GNOME Shell 45–51).

---

## Firma GPG (importante)

En Fedora Copr existen **dos capas de firma**:
1. **Tu clave GPG personal** (`3457E8216109BA06A7D9A9BF6816AC0A46818D7D`):
   - Firma todos los **commits** y **tags** de Git (`git commit -S`, `git tag -s`).
   - Firma cualquier `.rpm` / `.src.rpm` compilado localmente o publicado en GitHub Releases usando:
     ```bash
     ./packaging/sign-rpms.sh ruta/al/paquete.rpm
     ```
2. **Clave GPG del proyecto Copr**:
   - Copr **no permite subir tu clave GPG privada** (por seguridad).
   - Al compilar en Copr, el servicio firma automáticamente todos los `.rpm` publicados en tu repositorio Copr con la clave GPG única de `jesuschapman/authface`, y `dnf copr enable` la instala y verifica automáticamente.

---

## Cómo configurar el proyecto en Fedora Copr (primera vez)

1. Sube tus cambios firmados y un tag firmado a GitHub:
   ```bash
   git push origin main
   git tag -s v0.1.0 -m "authFace 0.1.0 - Fedora RPM packaging"
   git push origin v0.1.0
   ```
2. Ve a **https://copr.fedorainfracloud.org/coprs/jesuschapman/authface/packages/** → **New Package**:
   - **Package name:** `authface`
   - **Source type:** `SCM`
   - **Clone URL:** `https://github.com/JesusChapman/authFace.git`
   - **Committish:** `main` (o un tag como `v0.1.0` para releases estables)
   - **Subdirectory:** *(vacío)*
   - **Spec File:** `packaging/authface.spec`
   - **How to build SRPM from source:** `make_srpm` (usa `.copr/Makefile` automáticamente)
   - Opcional: activa **Auto-rebuild** para compilar en cada push a `main`.
3. En **Settings** del proyecto Copr, marca los **Chroots** deseados:
   - `fedora-45-x86_64` / `fedora-45-aarch64`
   - `centos-stream-10-x86_64` / `centos-stream-10-aarch64`
   - `fedora-rawhide-x86_64` / `fedora-rawhide-aarch64`
   *(Si `fedora-45` aún aparece bajo `rawhide` o distinto, marca las versiones Fedora vigentes que te muestre la lista.)*
4. En **Packages** → `authface` → **Rebuild** para lanzar la primera compilación.

---

## Automatización en cada GitHub Release (recomendado)

El repositorio incluye [copr-release.yml](../.github/workflows/copr-release.yml), que al publicar una **GitHub Release** (o al lanzarlo manualmente con `workflow_dispatch`):

1. Verifica la **firma GPG del tag** contra [maintainer.asc](maintainer.asc) (`3457E8216109BA06A7D9A9BF6816AC0A46818D7D`).
2. Comprueba que la versión del tag (p. ej. `v0.1.0` → `0.1.0`) coincida con `Version:` en `packaging/authface.spec`.
3. Dispara automáticamente `copr-cli buildscm --commit <tag> --spec packaging/authface.spec --method make_srpm --nowait jesuschapman/authface`.

### Configuración única del secreto `COPR_CONFIG`

1. Entra a **https://copr.fedorainfracloud.org/api/** y copia el bloque de configuración `[copr-cli]` en `~/.config/copr` (`chmod 600 ~/.config/copr`).
2. Súbelo como secreto de GitHub usando `gh`:
   ```bash
   gh secret set COPR_CONFIG --repo JesusChapman/authFace < ~/.config/copr
   ```
   *(También puedes pegarlo en **Settings → Secrets and variables → Actions → New repository secret** con nombre `COPR_CONFIG`.)*

### Flujo normal para cada nueva versión

```bash
# 1. Actualiza Version: y %changelog en packaging/authface.spec
# 2. Haz commit firmado y tag firmado
git commit -S -m "chore: release v0.2.0"
git tag -s v0.2.0 -m "authFace 0.2.0"
git push origin main v0.2.0

# 3. Publica la release (dispara Copr automáticamente)
gh release create v0.2.0 --generate-notes
```

---

## Prueba local (opcional)

Instalar herramientas en Fedora:
```bash
sudo dnf install rpm-build rpm-sign rpmlint mock copr-cli curl unzip
```

Generar y firmar el SRPM localmente:
```bash
make -f .copr/Makefile srpm outdir="$PWD/rpmbuild/SRPMS"
./packaging/sign-rpms.sh rpmbuild/SRPMS/authface-*.src.rpm
rpmlint packaging/authface.spec rpmbuild/SRPMS/authface-*.src.rpm
```

Compilar en un entorno limpio con `mock`:
```bash
mock -r fedora-45-x86_64 rpmbuild/SRPMS/authface-*.src.rpm
```

---

## Instalación para el usuario final

```bash
sudo dnf copr enable jesuschapman/authface
sudo dnf install authface
sudo face-enroll --user "$USER"
```

*(En Fedora Workstation, `dnf install authface` instala automáticamente también `authface-gui` y `gnome-shell-extension-authface-scan-indicator`. Para instalar solo el núcleo sin GUI ni extensión: `sudo dnf install --setopt=install_weak_deps=False authface`, o solo la GUI después con `sudo dnf install authface-gui`.)*

### Nota sobre el llavero (`oo7` / `gnome-keyring`)
En Fedora 45+, al iniciar sesión en frío usando desbloqueo facial no se introduce la contraseña, por lo que `oo7-daemon` no recibe la clave para descifrar `login.keyring`. Si el usuario tiene TPM2, puede habilitar el desbloqueo automático con `systemd-creds`:
```bash
mkdir -m 700 -p ~/.config/credstore.encrypted
systemd-ask-password -n | systemd-creds encrypt --user --name=oo7.keyring-encryption-password - ~/.config/credstore.encrypted/oo7.keyring-encryption-password
```
