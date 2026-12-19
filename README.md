# authFace — IR Camera Face Unlock for Linux

**English** | [Español](README.es.md)

<p align="center">
  <img src="data/banner.svg" alt="authFace — Infrared Face Unlock for Linux" width="100%">
</p>

<p align="center">
  <a href="https://copr.fedorainfracloud.org/coprs/jesuschapman/authface/package/authface/">
    <img src="https://copr.fedorainfracloud.org/coprs/jesuschapman/authface/package/authface/status_image/last_build.png" alt="Fedora Copr build status">
  </a>
  <a href="https://github.com/JesusChapman/authFace/actions/workflows/copr-release.yml">
    <img src="https://github.com/JesusChapman/authFace/actions/workflows/copr-release.yml/badge.svg" alt="Build & Publish to Fedora Copr">
  </a>
</p>

**Windows Hello–style infrared (IR) facial authentication for Linux.**  
Built by **JesusChapman** (`developer@jesuschapman.me`) with first-class **Fedora RPM/Copr packaging**, a **native GNOME/libadwaita GUI**, **localized `sudo` terminal feedback**, and out-of-the-box **`sudo` & GNOME/GDM** integration.

> *Note: This project is an independent fork of [pfalkingham/authFace](https://github.com/pfalkingham/authFace) (MIT).*

---

## Features

- **Fedora / Copr RPM packaging** split into 3 independent packages (`authface`, `authface-gui`, `gnome-shell-extension-authface-scan-indicator`) built offline via `.copr/Makefile`.
- **Automated signed releases** — GitHub Actions verifies the release tag's GPG signature against [`packaging/maintainer.asc`](packaging/maintainer.asc), checks it matches `packaging/authface.spec`, and triggers a Copr build automatically.
- **Out-of-the-box PAM integration** via `authface-pam-setup` for `sudo`, `gdm-password` (supporting Fedora 45+ stateless `/usr/lib/pam.d`), and `swaylock`, with clean rollback on uninstall.
- **Localized `sudo` terminal feedback** — animated 3-dot indicator on TTYs in **English** (default), **Spanish**, **Portuguese**, **Chinese**, **Russian**, and **French**, with `/etc/locale.conf` fallback.
- **Configurable `max_attempts`** (default `5`) alongside `scan_duration_ms` so failed recognition/capture attempts fall back cleanly to password auth.
- **Robust IR camera detection** — detects 8-bit `GREY` sensors including V4L2 card names truncated to 31 bytes (e.g. `Integrated Camera: Integrated I`).
- **GNOME Shell 45–51 scan indicator** — system-wide extension showing scanning / recognised / not recognised status on the lock screen.
- **Polkit & SELinux included** — friendly prompts for `pkexec` actions and an `xdm_t` policy allowing GDM lock-screen camera capture.
- **Optional GTK4/libadwaita GUI** (`authface-gui`, App ID `dev.jesuschapman.authface`) following GNOME HIG for live IR preview, managing named face profiles (up to `max_faces = 5`), camera selection, threshold tuning, and testing.

---

## Packages (Fedora Copr)

A single Copr source package (`authface`) builds three separate RPM packages:

| Package | Arch | Contents |
|---------|------|----------|
| **`authface`** | `x86_64`, `aarch64` | `face-auth`, `face-enroll`, pinned SHA-256 ONNX models, `/etc/face-auth.toml`, `/var/lib/face-auth`, SELinux module, Polkit policy, `tmpfiles.d`, and `authface-pam-setup`. |
| **`authface-gui`** | `x86_64`, `aarch64` | Native GTK4/libadwaita settings app (`authface-gui`, `dev.jesuschapman.authface`), `.desktop` launcher, and Adwaita SVG icons. (`Provides`/`Obsoletes` `authface-gtk`.) |
| **`gnome-shell-extension-authface-scan-indicator`** | `noarch` | System-wide lock-screen status indicator extension for GNOME Shell 45–51. |

---

## Installation

### Fedora (Copr — recommended)

```bash
sudo dnf copr enable jesuschapman/authface
sudo dnf install authface
```

On Fedora Workstation, `authface` recommends both `authface-gui` and `gnome-shell-extension-authface-scan-indicator` so everything works out of the box.

- **Headless / core only (no GUI or GNOME extension):**
  ```bash
  sudo dnf install --setopt=install_weak_deps=False authface
  ```
- **Install the GUI separately later:**
  ```bash
  sudo dnf install authface-gui
  ```

### Enrol your face and test

```bash
sudo face-enroll --user "$USER"
sudo -k && sudo true
```

Or launch **Face Authentication** (`authface-gui`) from your application menu to preview the IR camera, manage up to 5 named faces (add, rename, improve, or permanently revoke), adjust the threshold, and test authentication.

### Building from source (legacy script)

```bash
git clone https://github.com/JesusChapman/authFace.git
cd authFace
cargo build --release -p face-auth -p face-enroll -p authface-gui
sudo ./deploy.sh
sudo ./deploy-gui.sh
```

> On RPM installs, binaries live in `/usr/bin` and models in `/usr/share/face-auth`. The spec passes `FACE_AUTH_BIN_DIR=/usr/bin` and `FACE_AUTH_SHARE_DIR=/usr/share/face-auth` at compile time; source builds without those variables default to `/usr/local`.

---

## Terminal Feedback & Localization (`sudo`)

When `face-auth` runs interactively on a TTY (such as `sudo`), it displays a single-line status indicator with a three-dot left-to-right animation and no ANSI noise on non-TTY callers (such as GDM):

- **Scanning:** `Look at the camera to authenticate .  `
- **Retry on error / mismatch:** `Face not recognized, please try again .. `
- **Success:** `Face recognized`
- **Final failure (falls back to password):** `Error: Could not recognize face`

Supported locales: **`en`** (default), **`es`**, **`pt`**, **`zh`**, **`ru`**, **`fr`**.

Locale lookup order: `LC_ALL` → `LC_MESSAGES` → `LANG` → `LANGUAGE` → `/etc/locale.conf` → `en`. Reading `/etc/locale.conf` ensures the correct language is still used when `sudo` / `pam_exec` strips `LANG`.

If an account has no enrolled face templates yet, `face-auth` skips model loading and falls back to the password prompt immediately without displaying misleading messages.

---

## Automatic Keyring Unlock on Cold Login (Fedora 45+ / `oo7`)

Because biometric authenticators never receive your plaintext password, logging in after a reboot with face unlock cannot pass a password to `pam_oo7` or `pam_gnome_keyring` (screen lock/unlock is unaffected because the keyring is already unlocked).

On Fedora 45+ (`oo7-daemon` + `systemd` 258+ with TPM2), `oo7-daemon.service` already imports the `oo7.keyring-encryption-password` credential. If your machine has a TPM2 chip (`systemd-analyze has-tpm2`), you can opt in to automatic unlock:

```bash
mkdir -m 700 -p ~/.config/credstore.encrypted
systemd-ask-password -n | systemd-creds encrypt --user --name=oo7.keyring-encryption-password - ~/.config/credstore.encrypted/oo7.keyring-encryption-password
systemctl --user restart oo7-daemon.service
```

> **Security trade-off:** as documented by `oo7`, any process able to read that file with TPM/host-key access (such as `root`) can decrypt it. If you change your login/keyring password later, regenerate the credential. Remove the file to disable it.

---

## Configuration

- **System policy:** `/etc/face-auth.toml` (root-owned, trusted by PAM).
- **User overlay:** `~/.config/face-auth.toml` (can only make matching **stricter**, never weaker; `model_path`, `detector_model_path`, and `embeddings_dir` are ignored during PAM auth).

| Option | Default | Range | Notes |
|--------|---------|-------|-------|
| `device` | auto-detect | `/dev/videoN` | Auto-detects 8-bit `GREY` IR cameras, including 31-byte V4L2-truncated names. |
| `threshold` | `0.6` | `0.3 – 1.0` | Cosine similarity floor (higher = stricter). User overlay may only raise it. |
| `detector_threshold` | `0.5` | `0.05 – 1.0` | Face detector confidence floor. User overlay may only raise it. |
| `capture_timeout_ms` | `5000` | `100 – 30000` | Per-frame V4L2 `poll()` timeout. |
| `scan_duration_ms` | `5000` | `500 – 30000` | Maximum scan window duration. |
| `scan_interval_ms` | `0` | `0 – 5000` | Extra sleep between attempts (`0` is recommended). |
| `max_attempts` | `5` | `1 – 20` | Failed recognition or capture attempts before falling back to password. User overlay may only lower it. |
| `max_faces` | `5` | `1 – 20` | Maximum named face profiles per user (UVC IR cameras impose no hardware slot limit). |
| `model_path` | `/usr/share/face-auth/w600k_mbf.onnx` | absolute path | System config only. |
| `detector_model_path` | `/usr/share/face-auth/version-slim-320.onnx` | absolute path | System config only. |
| `embeddings_dir` | `/var/lib/face-auth` | absolute path | Root-owned `0700` directory; system config only. |

---

## PAM & SELinux Management

RPM installation runs `/usr/libexec/authface-pam-setup enable` automatically for `sudo`, `gdm-password`, and `swaylock` (if present). On Fedora 45+, where vendor PAM files live in `/usr/lib/pam.d/`, it copies the vendor file into `/etc/pam.d/` only when needed and removes redundant overrides on uninstall.

```bash
# Inspect PAM integration status
/usr/libexec/authface-pam-setup status

# Disable / re-enable manually
sudo /usr/libexec/authface-pam-setup disable
sudo /usr/libexec/authface-pam-setup enable
```

On SELinux-enabled systems, the package installs `face_auth.pp` (`allow xdm_t v4l_device_t:chr_file map;`) so GDM/lock screen can `mmap` the IR device.

---

## Security & Signing Model

- **Root-owned template store:** `/var/lib/face-auth` is `0700 root:root` and template files are `0600 root:root`. Enrolment and verification require `sudo`/`pkexec`.
- **Identity & locality:** `face-auth` trusts only `PAM_USER` (via NSS) and refuses remote sessions (`PAM_RHOST`).
- **Symlink protection:** user config overlays and `/run/user/<uid>/face-auth-status` are opened with `O_NOFOLLOW`.
- **Signed supply chain:**
  - Git commits, release tags, and local RPM/SRPM builds are signed with the maintainer's GPG key (`3457E8216109BA06A7D9A9BF6816AC0A46818D7D`, public key at [`packaging/maintainer.asc`](packaging/maintainer.asc)).
  - Packages built on **Fedora Copr** are signed automatically with the project's Copr GPG key and verified by `dnf`.
  - ONNX models are pinned by commit/release URL and verified with SHA-256 during SRPM creation.
- **Known limitation:** IR-only matching has no structured-light depth/liveness check. Treat face unlock as a convenience layer alongside your password, not as a replacement for it.

---

## Troubleshooting

```bash
# Check which V4L2 nodes look like IR cameras and open as GREY
cargo run --release -p face-auth-core --example detect-camera

# Test stored templates directly (requires root)
sudo face-auth --verify "$USER"; echo "exit=$?"

# Debug a live sudo scan
sudo -k; RUST_LOG=face_auth_core=debug,face_auth=debug sudo true

# Check PAM and extension logs
journalctl | grep -iE "pam_exec|face-auth" | tail -n 30
gnome-extensions info authface-scan-indicator@jesuschapman.dev
```

If you just installed or updated the GNOME Shell extension on Wayland, **log out and back in** so GNOME Shell reloads `metadata.json`.

---

## Packaging & Releases (Copr)

See [`packaging/COPR.md`](packaging/COPR.md) for full details on local SRPM builds, GPG signing with `packaging/sign-rpms.sh`, and automated Copr releases via [`.github/workflows/copr-release.yml`](.github/workflows/copr-release.yml).

```bash
# Release checklist
# 1. Update Version: and %changelog in packaging/authface.spec
git commit -S -m "chore: release v0.2.0"
git tag -s v0.2.0 -m "authFace 0.2.0"
git push origin main v0.2.0
gh release create v0.2.0 --generate-notes   # verifies GPG tag & triggers Copr
```

---

## Project Structure

```text
authFace/
├── .copr/Makefile                          # Copr make_srpm entrypoint (cargo vendor + SHA-256 models)
├── .github/workflows/copr-release.yml      # Verifies GPG tag + spec version & triggers Copr build
├── config/face-auth.toml.example           # Documented configuration template
├── crates/
│   ├── face-auth-core/                     # Capture, detection, preprocessing, inference, i18n, config, storage
│   ├── face-auth/                          # PAM helper + TTY animated status indicator
│   ├── face-enroll/                        # Root-owned enrolment CLI
│   └── authface-gui/                       # Optional GNOME/libadwaita settings GUI (dev.jesuschapman.authface)
├── data/                                   # Desktop entry, banner & Adwaita SVG + symbolic icons
├── extensions/authface-scan-indicator/     # GNOME Shell 45–51 lock-screen scan indicator
├── packaging/
│   ├── authface.spec                       # RPM spec (authface, authface-gui, gnome-shell-extension-*)
│   ├── authface-pam-setup                  # Idempotent PAM helper (sudo, gdm-password, swaylock)
│   ├── authface.tmpfiles                   # tmpfiles.d rules for /var/lib/face-auth & face-auth-meta
│   ├── dev.jesuschapman.authface.policy    # Polkit actions for pkexec
│   ├── maintainer.asc                      # Maintainer public GPG key for CI tag verification
│   ├── sign-rpms.sh                        # Local RPM/SRPM GPG signing helper
│   └── COPR.md                             # Detailed Copr & RPM guide (ES)
├── selinux/face-auth.te                    # SELinux policy source
├── deploy.sh / deploy-gui.sh / uninstall.sh
├── README.md
└── README.es.md
```

---

## License

Licensed under the **MIT License**.

- Author & maintainer: **JesusChapman** (`developer@jesuschapman.me`) · [JesusChapman/authFace](https://github.com/JesusChapman/authFace) · [Fedora Copr](https://copr.fedorainfracloud.org/coprs/jesuschapman/authface/)
- Recognition model: InsightFace **`w600k_mbf.onnx`** (MIT).
- Detection model: Ultra-Light-Fast-Generic-Face-Detector-1MB **`version-slim-320.onnx`** (MIT).
