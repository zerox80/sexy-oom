//! Programs that are never ended.

// A long list of names, no logic.
#[allow(clippy::too_many_lines)]
pub(super) fn protected(name: &str) -> bool {
    let name = name.trim_end_matches(" (deleted)").to_ascii_lowercase();
    matches!(
        name.as_str(),
        "init"
            | "systemd"
            | "openrc"
            | "openrc-init"
            | "supervise-daemon"
            | "sexy-oom"
            | "dbus-daemon"
            | "dbus-broker"
            | "pipewire"
            | "pipewire-pulse"
            | "wireplumber"
            | "pulseaudio"
            | "x"
            | "xorg"
            | "xwayland"
            | "gnome-shell"
            | "mutter"
            | "plasmashell"
            | "kwin"
            | "kwin_wayland"
            | "kwin_x11"
            | "ksmserver"
            | "xfwm4"
            | "xfce4-session"
            | "xfce4-panel"
            | "cinnamon"
            | "mate-session"
            | "marco"
            | "lxqt-session"
            | "lxqt-panel"
            | "sway"
            | "hyprland"
            | "wayfire"
            | "niri"
            | "i3"
            | "bspwm"
            | "awesome"
            | "openbox"
            | "weston"
            | "cosmic-comp"
            | "login"
            | "sshd"
            | "sshd-session"
            | "su"
            | "sudo"
            | "doas"
            | "agetty"
            | "tmux"
            | "screen"
            | "sh"
            | "bash"
            | "zsh"
            | "fish"
            | "dash"
            | "ksh"
            | "tcsh"
            | "kitty"
            | "konsole"
            | "alacritty"
            | "xterm"
            | "foot"
            | "xfce4-terminal"
            | "wezterm-gui"
            | "ghostty"
            | "ptyxis"
            | "kgx"
            | "tilix"
            | "terminator"
            | "gdm"
            | "sddm"
            | "lightdm"
            | "greetd"
            | "seatd"
            | "elogind"
            | "elogind-daemon"
            | "udevd"
            | "(sd-pam)"
            | "getty"
            | "mingetty"
            | "networkmanager"
            | "wpa_supplicant"
            | "iwd"
            | "dhcpcd"
            | "dockerd"
            | "containerd"
            | "conmon"
            | "libvirtd"
            | "virtqemud"
            | "virtlogd"
            | "bluetoothd"
            | "udisksd"
            | "upowerd"
            | "rsyslogd"
            | "syslog-ng"
            | "crond"
            | "chronyd"
            | "auditd"
            | "runsvdir"
            | "runsv"
            | "s6-svscan"
            | "s6-supervise"
            | "dinit"
    ) || [
        "systemd-",
        "dbus-",
        "containerd-",
        "accounts-daemon",
        "power-profiles",
        "rtkit-",
        "gnome-session",
        "gnome-terminal",
        "xdg-desktop-",
        "xdg-document-",
        "gdm-",
        "sddm-",
        "kdeinit",
        "kded",
        "polkit",
        "kscreenlocker",
        "gnome-keyring",
        "xss-lock",
        "swaylock",
        "hyprlock",
        "xfce4-screens",
        "kwin_wayland",
        "sexy-oom-",
    ]
    .iter()
    .any(|s| name.starts_with(s))
}
