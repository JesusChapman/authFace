%global debug_package %{nil}
%global ext_uuid authface-scan-indicator@samvivan.local

Name:           authface
Version:        0.1.0
Release:        1%{?dist}
Summary:        Windows Hello-style IR camera face unlock for Linux
License:        MIT
URL:            https://github.com/JesusChapman/authFace
Packager:       JesusChapman <developer@jesuschapman.me>
ExclusiveArch:  x86_64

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
SELinux policy for lock-screen access, Polkit actions, and automatic PAM
integration for sudo, GDM/lock screen (including /usr/lib/pam.d on Fedora),
and swaylock.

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

cargo build --release --offline --locked -p face-auth -p face-enroll -p face-auth-gtk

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

# Root-owned template store + tmpfiles entry
install -d -m 0700 %{buildroot}%{_sharedstatedir}/face-auth
install -Dm0644 packaging/authface.tmpfiles %{buildroot}%{_tmpfilesdir}/authface.conf

# PAM setup helper
install -Dm0755 packaging/authface-pam-setup %{buildroot}%{_libexecdir}/authface-pam-setup

# Polkit action policy
install -Dm0644 packaging/com.github.pfalkingham.face-auth.policy \
    %{buildroot}%{_datadir}/polkit-1/actions/com.github.pfalkingham.face-auth.policy

# SELinux policy module
install -Dm0644 selinux/face_auth.pp %{buildroot}%{_datadir}/selinux/packages/face_auth.pp
install -Dm0644 selinux/face-auth.te %{buildroot}%{_datadir}/face-auth/selinux/face-auth.te

# Optional GTK4 GUI
install -Dm0755 target/release/face-auth-gtk %{buildroot}%{_bindir}/face-auth-gtk
install -Dm0644 data/com.github.pfalkingham.face-auth-gtk.desktop \
    %{buildroot}%{_datadir}/applications/com.github.pfalkingham.face-auth-gtk.desktop
desktop-file-validate %{buildroot}%{_datadir}/applications/com.github.pfalkingham.face-auth-gtk.desktop
install -Dm0644 data/com.github.pfalkingham.face-auth-gtk.svg \
    %{buildroot}%{_datadir}/icons/hicolor/scalable/apps/com.github.pfalkingham.face-auth-gtk.svg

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
%{_datadir}/polkit-1/actions/com.github.pfalkingham.face-auth.policy
%{_tmpfilesdir}/authface.conf
%dir %attr(0700,root,root) %{_sharedstatedir}/face-auth

%files gui
%{_bindir}/face-auth-gtk
%{_datadir}/applications/com.github.pfalkingham.face-auth-gtk.desktop
%{_datadir}/icons/hicolor/scalable/apps/com.github.pfalkingham.face-auth-gtk.svg

%files -n gnome-shell-extension-authface-scan-indicator
%{_datadir}/gnome-shell/extensions/%{ext_uuid}/

%changelog
* Fri Dec 18 2026 JesusChapman <developer@jesuschapman.me> - 0.1.0-1
- Initial Fedora/Copr RPM packaging (authface, authface-gui, gnome-shell-extension-authface-scan-indicator)
- Rename GTK GUI subpackage from authface-gtk to authface-gui (with Provides/Obsoletes)
- Fix IR camera auto-detection for 31-byte truncated V4L2 card names (e.g. "Integrated Camera: Integrated I")
- Add GNOME Shell 50 and 51 support to authface-scan-indicator metadata
- Add compile-time FACE_AUTH_SHARE_DIR and FACE_AUTH_BIN_DIR overrides for FHS /usr layout
- Add idempotent PAM helper supporting Fedora stateless /usr/lib/pam.d/gdm-password, sudo, and swaylock
- Add Polkit policy actions and tmpfiles.d entry for /var/lib/face-auth
