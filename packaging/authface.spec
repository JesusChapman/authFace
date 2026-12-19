%global debug_package %{nil}
%global ext_uuid authface-scan-indicator@jesuschapman.dev

Name:           authface
Version:        0.2.1
Release:        1%{?dist}
Summary:        Windows Hello-style IR camera face unlock for Linux
License:        MIT
URL:            https://github.com/JesusChapman/authFace
Packager:       JesusChapman <developer@jesuschapman.me>
ExclusiveArch:  x86_64 aarch64

Source0:        %{name}-%{version}.tar.gz
Source1:        %{name}-%{version}-vendor.tar.xz
Source2:        w600k_mbf.onnx
Source3:        version-slim-320.onnx
Source4:        authface.tmpfiles

BuildRequires:  cargo
BuildRequires:  rust
BuildRequires:  gcc
BuildRequires:  gtk4-devel >= 4.14
BuildRequires:  libadwaita-devel >= 1.5
BuildRequires:  glib2-devel
BuildRequires:  cairo-devel
BuildRequires:  pango-devel
BuildRequires:  desktop-file-utils
BuildRequires:  checkpolicy
BuildRequires:  policycoreutils
BuildRequires:  selinux-policy-devel
BuildRequires:  systemd-rpm-macros

Requires:       pam
Requires(post): coreutils
Requires(post): grep
Requires(post): sed
Requires(preun): coreutils
Requires(preun): grep
Requires(preun): sed

Recommends:     %{name}-gui = %{version}-%{release}
Recommends:     (gnome-shell-extension-authface-scan-indicator = %{version}-%{release} if gnome-shell)

%description
authFace provides Windows Hello-style infrared (IR) camera facial authentication
for Linux via PAM (pam_exec.so), with automatic password fallback.

This package includes the core face-auth and face-enroll binaries, ONNX models
(InsightFace MobileFaceNet w600k_mbf and Ultra-Light-Fast face detector),
SELinux policy for lock-screen and Polkit access, Polkit actions, and
automatic PAM integration for sudo, GDM/lock screen (including /usr/lib/pam.d
on Fedora), polkit-1, and swaylock.

%package gui
Summary:        GTK4/libadwaita settings GUI for authFace
Requires:       %{name} = %{version}-%{release}
Requires:       polkit
Provides:       %{name}-gtk = %{version}-%{release}
Obsoletes:      %{name}-gtk < %{version}-%{release}

%description gui
A native GTK4/libadwaita settings panel for selecting the IR camera, previewing
the live IR feed, adjusting the matching threshold, enrolling faces, and testing
authentication.

%package -n gnome-shell-extension-authface-scan-indicator
Summary:        GNOME Shell lock-screen scan indicator for authFace
BuildArch:      noarch
Requires:       %{name} = %{version}-%{release}
Requires:       gnome-shell >= 45
Supplements:    (%{name} and gnome-shell)

%description -n gnome-shell-extension-authface-scan-indicator
Displays the current authFace scan status (scanning / recognised / not recognised)
on the GNOME Shell lock screen. Compatible with GNOME Shell 45 through 51.

%prep
%autosetup -a 1

mkdir -p .cargo
cat > .cargo/config.toml <<'EOF'
[source.crates-io]
replace-with = "vendored-sources"

[source.vendored-sources]
directory = "vendor"

[net]
offline = true
EOF

%build
export FACE_AUTH_SHARE_DIR="%{_datadir}/face-auth"
export FACE_AUTH_BIN_DIR="%{_bindir}"
export CARGO_HOME="$PWD/.cargo-home"

cargo build --release --offline --locked -p face-auth -p face-enroll -p authface-gui

checkmodule -M -m -o selinux/face_auth.mod selinux/face-auth.te
semodule_package -o selinux/face_auth.pp -m selinux/face_auth.mod

%check
export FACE_AUTH_SHARE_DIR="%{_datadir}/face-auth"
export FACE_AUTH_BIN_DIR="%{_bindir}"
export CARGO_HOME="$PWD/.cargo-home"

cargo test --release --offline --locked -p face-auth-core

%install
# Core binaries
install -Dm0755 target/release/face-auth %{buildroot}%{_bindir}/face-auth
install -Dm0755 target/release/face-enroll %{buildroot}%{_bindir}/face-enroll

# Models
install -Dm0644 %{SOURCE2} %{buildroot}%{_datadir}/face-auth/w600k_mbf.onnx
install -Dm0644 %{SOURCE3} %{buildroot}%{_datadir}/face-auth/version-slim-320.onnx

# Default system config (adapt paths from /usr/local to /usr)
sed -e 's|/usr/local/share/face-auth|%{_datadir}/face-auth|g' \
    -e 's|/usr/local/bin|%{_bindir}|g' \
    config/face-auth.toml.example > config/face-auth.toml.fedora
install -Dm0644 config/face-auth.toml.fedora %{buildroot}%{_sysconfdir}/face-auth.toml

# Root-owned template store + non-sensitive UI metadata mirror + tmpfiles entry
install -d -m 0700 %{buildroot}%{_sharedstatedir}/face-auth
install -d -m 0755 %{buildroot}%{_sharedstatedir}/face-auth-meta
install -Dm0644 packaging/authface.tmpfiles %{buildroot}%{_tmpfilesdir}/authface.conf

# PAM setup helper
install -Dm0755 packaging/authface-pam-setup %{buildroot}%{_libexecdir}/authface-pam-setup

# Polkit action policy
install -Dm0644 packaging/dev.jesuschapman.authface.policy \
    %{buildroot}%{_datadir}/polkit-1/actions/dev.jesuschapman.authface.policy

# SELinux policy module
install -Dm0644 selinux/face_auth.pp %{buildroot}%{_datadir}/selinux/packages/face_auth.pp
install -Dm0644 selinux/face-auth.te %{buildroot}%{_datadir}/face-auth/selinux/face-auth.te

# Optional GTK4 GUI
install -Dm0755 target/release/authface-gui %{buildroot}%{_bindir}/authface-gui
install -Dm0644 data/dev.jesuschapman.authface.desktop \
    %{buildroot}%{_datadir}/applications/dev.jesuschapman.authface.desktop
desktop-file-validate %{buildroot}%{_datadir}/applications/dev.jesuschapman.authface.desktop
install -Dm0644 data/dev.jesuschapman.authface.svg \
    %{buildroot}%{_datadir}/icons/hicolor/scalable/apps/dev.jesuschapman.authface.svg
install -Dm0644 data/dev.jesuschapman.authface-symbolic.svg \
    %{buildroot}%{_datadir}/icons/hicolor/symbolic/apps/dev.jesuschapman.authface-symbolic.svg

# Optional GNOME Shell extension (system-wide)
install -d %{buildroot}%{_datadir}/gnome-shell/extensions/%{ext_uuid}
install -Dm0644 extensions/authface-scan-indicator/extension.js \
    %{buildroot}%{_datadir}/gnome-shell/extensions/%{ext_uuid}/extension.js
install -Dm0644 extensions/authface-scan-indicator/metadata.json \
    %{buildroot}%{_datadir}/gnome-shell/extensions/%{ext_uuid}/metadata.json

%post
%tmpfiles_create_package %{name} %{SOURCE4}
if command -v semodule >/dev/null 2>&1 && selinuxenabled 2>/dev/null; then
    semodule -i %{_datadir}/selinux/packages/face_auth.pp 2>/dev/null || :
fi
%{_libexecdir}/authface-pam-setup enable >/dev/null 2>&1 || :
%{_bindir}/face-enroll --sync-metadata >/dev/null 2>&1 || :

%preun
if [ "$1" -eq 0 ]; then
    %{_libexecdir}/authface-pam-setup disable >/dev/null 2>&1 || :
    if command -v semodule >/dev/null 2>&1 && selinuxenabled 2>/dev/null; then
        semodule -r face_auth 2>/dev/null || :
    fi
fi

%files
%doc README.md CHANGELOG.md
%config(noreplace) %{_sysconfdir}/face-auth.toml
%{_bindir}/face-auth
%{_bindir}/face-enroll
%{_libexecdir}/authface-pam-setup
%{_datadir}/face-auth/
%{_datadir}/selinux/packages/face_auth.pp
%{_datadir}/polkit-1/actions/dev.jesuschapman.authface.policy
%{_tmpfilesdir}/authface.conf
%dir %attr(0700,root,root) %{_sharedstatedir}/face-auth
%dir %attr(0755,root,root) %{_sharedstatedir}/face-auth-meta

%files gui
%{_bindir}/authface-gui
%{_datadir}/applications/dev.jesuschapman.authface.desktop
%{_datadir}/icons/hicolor/scalable/apps/dev.jesuschapman.authface.svg
%{_datadir}/icons/hicolor/symbolic/apps/dev.jesuschapman.authface-symbolic.svg

%files -n gnome-shell-extension-authface-scan-indicator
%{_datadir}/gnome-shell/extensions/%{ext_uuid}/

%changelog
* Sat Dec 19 2026 JesusChapman <developer@jesuschapman.me> - 0.2.1-1
- Add native Face ID avatar animation inside GNOME Shell Polkit authentication dialogs (replacing the profile avatar during IR scan and restoring it on password fallback)
- Add native GNOME Shell ModalDialog with Face ID animation for graphical sudo prompts when running inside an unlocked GNOME session (with instant "Use Password" cancellation and automatic TTY fallback for SSH/VT)
- Enable automatic polkit-1 PAM integration in authface-pam-setup and add SELinux policy rule for policykit_auth_t
- Fix GNOME Shell 46-51 extension load error by replacing removed Clutter.Point with set_pivot_point(0.5, 0.5)
- Enable aarch64 builds alongside x86_64 and verify Linux LP64 V4L2 ABI layout

* Fri Dec 18 2026 JesusChapman <developer@jesuschapman.me> - 0.2.0-1
- Redesign authface-gui following GNOME HIG and libadwaita guidelines (AdwApplicationWindow, AdwPreferencesPage, AdwAlertDialog, AdwAboutDialog with Credits)
- Add animated GNOME Tour-style onboarding welcome carousel (AdwCarousel) on first run and in the main menu
- Add multi-face profile storage (v2 format, backward-compatible with v1) with editable aliases, permanent revocation, per-profile improvement, and non-sensitive UI metadata mirror (/var/lib/face-auth-meta)
- Add configurable max_faces (default 5) and max_attempts (default 5)
- Add localized terminal feedback for sudo with animated 3-dot indicator and /etc/locale.conf fallback (en, es, pt, zh, ru, fr)
- Rewrite GNOME Shell lock-screen extension (authface-scan-indicator@jesuschapman.dev) with 60 FPS Cairo Face ID-style animations (breathing brackets, eye blink, retry/fail head-shake + red flash, checkmark morph) and 6-language support for GNOME Shell 45-51
- Rename application ID and assets to dev.jesuschapman.authface and GUI binary/crate to authface-gui
- Add GNOME Adwaita 2.5D full-color and symbolic SVG app icons plus presentation banner

* Fri Dec 18 2026 JesusChapman <developer@jesuschapman.me> - 0.1.0-1
- Initial Fedora/Copr RPM packaging (authface, authface-gui, gnome-shell-extension-authface-scan-indicator)
- Rename GTK GUI subpackage from authface-gtk to authface-gui (with Provides/Obsoletes)
- Fix IR camera auto-detection for 31-byte truncated V4L2 card names (e.g. "Integrated Camera: Integrated I")
- Add GNOME Shell 50 and 51 support to authface-scan-indicator metadata
- Add compile-time FACE_AUTH_SHARE_DIR and FACE_AUTH_BIN_DIR overrides for FHS /usr layout
- Add idempotent PAM helper supporting Fedora stateless /usr/lib/pam.d/gdm-password, sudo, and swaylock
- Add Polkit policy actions and tmpfiles.d entry for /var/lib/face-auth
