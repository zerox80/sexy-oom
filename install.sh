#!/bin/sh
# Step by step installer for sexy-oom: install, update, change settings, pause,
# remove and look at it. Start it as your normal user. It asks for sudo (or doas)
# itself where the whole machine is concerned.
#
# In a source clone it builds the program first, so that an old copy is never
# installed by mistake. In the release archive it takes the file next to it.
set -eu

HERE=$(CDPATH='' cd -- "$(dirname -- "$0")" && pwd)
SYSTEM_BIN=/usr/local/bin/sexy-oom
SYSTEM_UNIT=/etc/systemd/system/sexy-oom.service
GLOBAL_UNIT=/etc/systemd/user/sexy-oom.service
RC_SCRIPT=/etc/init.d/sexy-oom
RC_GROUP=/sys/fs/cgroup/sexy-oom.apps
RC_CONF=/etc/conf.d/sexy-oom
USER_BIN=${HOME:-/root}/.local/bin/sexy-oom
USER_UNIT=${XDG_CONFIG_HOME:-${HOME:-/root}/.config}/systemd/user/sexy-oom.service
NEW=

say() { printf '%s\n' "$*"; }
warn() { printf '%s\n' "$*" >&2; }
die() { warn "install.sh: $*"; exit 1; }

# Read one line into REPLY. The end of the input ends the program.
ask() {
    printf '%s ' "$1"
    read -r REPLY || { printf '\n'; exit 0; }
}

# confirm QUESTION y|n: Enter takes the second argument.
confirm() {
    while :; do
        if [ "$2" = y ]; then ask "$1 [Y/n]"; else ask "$1 [y/N]"; fi
        case ${REPLY:-$2} in
            [Yy] | [Yy]es | [Jj] | [Jj]a) return 0 ;;
            [Nn] | [Nn]o | [Nn]ein) return 1 ;;
        esac
    done
}

is_number() {
    case $1 in '' | *[!0-9]*) return 1 ;; esac
}

as_root() {
    if [ "$(id -u)" -eq 0 ]; then
        "$@"
    elif command -v sudo > /dev/null 2>&1; then
        sudo "$@"
    elif command -v doas > /dev/null 2>&1; then
        doas "$@"
    else
        warn "This needs root, but there is neither sudo nor doas."
        return 1
    fi
}

has_systemd() { [ -d /run/systemd/system ]; }
has_openrc() { [ -x /sbin/openrc-run ] || [ -x /usr/sbin/openrc-run ] || [ -x /usr/bin/openrc-run ]; }
# A package puts its unit below /usr/lib. The program itself then belongs to it.
packaged() { [ -e /usr/lib/systemd/system/sexy-oom.service ] || [ -e /lib/systemd/system/sexy-oom.service ]; }

# The three installations: system (systemd, whole machine), openrc, user.
installed() {
    case $1 in
        system) [ -f "$SYSTEM_UNIT" ] && [ -f "$SYSTEM_BIN" ] ;;
        openrc) [ -f "$RC_SCRIPT" ] && [ -f "$SYSTEM_BIN" ] ;;
        user) [ -f "$USER_UNIT" ] && [ -f "$USER_BIN" ] ;;
    esac
}

program_of() {
    case $1 in
        user) printf '%s\n' "$USER_BIN" ;;
        *) printf '%s\n' "$SYSTEM_BIN" ;;
    esac
}

name_of() {
    case $1 in
        system) echo "whole machine" ;;
        openrc) echo "OpenRC service" ;;
        user) echo "your own user" ;;
    esac
}

version_of() { "$1" --version 2> /dev/null | awk '{ print $2 }'; }

here_version() {
    if [ -f "$HERE/Cargo.toml" ]; then
        sed -n 's/^version = "\(.*\)"$/\1/p' "$HERE/Cargo.toml" | head -n 1
    else
        version_of "$HERE/sexy-oom"
    fi
}

first_match() { sed -n "s/$1/\\1/p" "$2" 2> /dev/null | head -n 1; }

default_settings() {
    KILL=90
    RESERVE=15
    ZRAM=n
    ONLY=n
    WIDE=n
}

# What an installation is set to right now, read from its service file.
read_settings() {
    default_settings
    case $1 in
        system)
            KILL=$(first_match '^ExecStart=.* _serve system \([0-9]*\).*' "$SYSTEM_UNIT")
            RESERVE=$(first_match '^ExecStart=.* _serve app\.slice \([0-9]*\) .*' "$GLOBAL_UNIT")
            if grep -q '^ExecStartPre=.* _zram' "$SYSTEM_UNIT"; then ZRAM=y; fi
            ;;
        user)
            RESERVE=$(first_match '^ExecStart=.* _serve [a-z.]* \([0-9]*\) [0-9]*.*' "$USER_UNIT")
            KILL=$(first_match '^ExecStart=.* _serve [a-z.]* [0-9]* \([0-9]*\).*' "$USER_UNIT")
            if grep -q ' _serve sexyoom\.slice ' "$USER_UNIT"; then ONLY=y; fi
            ;;
        openrc)
            RESERVE=$(first_match '.*\${sexy_oom_reserve:-\([0-9]*\)}.*' "$RC_SCRIPT")
            KILL=$(first_match '.*\${sexy_oom_kill_at:-\([0-9]*\)}.*' "$RC_SCRIPT")
            if grep -q 'sexy_oom_scope:-system' "$RC_SCRIPT"; then WIDE=y; fi
            if grep -q 'sexy_oom_zram:-yes' "$RC_SCRIPT"; then ZRAM=y; fi
            ;;
    esac
    KILL=${KILL:-90}
    RESERVE=${RESERVE:-15}
}

# OpenRC reads this file at every start, so it beats what the wizard sets.
conf_hint() {
    [ "$1" = openrc ] || return 0
    set_there=$(grep -E '^[[:space:]]*sexy_oom_(reserve|kill_at|scope|zram)=' "$RC_CONF" 2> /dev/null) || return 0
    say "Note: these lines in $RC_CONF win over what you choose here:"
    say "$set_there"
}

settings_text() {
    text="ends from $KILL % RAM in use, reserve $RESERVE %"
    case $1 in
        system) text="$text, zram setup $(on_off "$ZRAM")" ;;
        openrc) text="$text, zram setup $(on_off "$ZRAM"), whole machine $(on_off "$WIDE")" ;;
        user) if [ "$ONLY" = y ]; then text="$text, only programs started with 'sexy-oom run'"; fi ;;
    esac
    printf '%s\n' "$text"
}

on_off() { if [ "$1" = y ]; then echo on; else echo off; fi; }

show_installed() {
    found=n
    for v in system openrc user; do
        installed "$v" || continue
        found=y
        read_settings "$v"
        say "Installed: $(name_of "$v"), $(version_of "$(program_of "$v")") ($(settings_text "$v"))"
    done
    if packaged; then
        say "Installed: from your package manager"
    elif [ "$found" = n ]; then
        say "Installed: nothing yet"
    fi
}

# Put the program to install into NEW. From source it is built first.
prepare() {
    [ -z "$NEW" ] || return 0
    if [ -f "$HERE/Cargo.toml" ]; then
        command -v cargo > /dev/null 2>&1 ||
            die "building from source needs Rust 1.80 or newer with cargo. The release archive needs neither."
        say "Building sexy-oom $(here_version) ..."
        (cd "$HERE" && cargo build --release --locked --target-dir "$HERE/target") || die "the build failed, nothing was changed"
        NEW=$HERE/target/release/sexy-oom
    else
        NEW=$HERE/sexy-oom
    fi
    [ -x "$NEW" ] || die "there is no program at $NEW"
}

# ask_settings VARIANT [new]. A new installation has its variant picked already.
ask_settings() {
    while :; do
        ask "End processes from which percentage of RAM in use? 70-97 [$KILL]"
        value=${REPLY:-$KILL}
        if is_number "$value" && [ "$value" -ge 70 ] && [ "$value" -le 97 ]; then break; fi
        say "Please enter a number from 70 to 97."
    done
    KILL=$value
    # The reserve has to be above the kill line.
    least=$((101 - KILL))
    if [ "$least" -lt 5 ]; then least=5; fi
    if [ "$RESERVE" -lt "$least" ]; then RESERVE=$least; fi
    while :; do
        ask "How much RAM should the soft limit try to keep free, in percent? $least-40 [$RESERVE]"
        value=${REPLY:-$RESERVE}
        if is_number "$value" && [ "$value" -ge "$least" ] && [ "$value" -le 40 ]; then break; fi
        say "Please enter a number from $least to 40."
    done
    RESERVE=$value
    case $1 in
        system | openrc)
            if grep -q '^/dev/zram' /proc/swaps 2> /dev/null; then
                say "A zram swap is active right now."
            else
                say "This machine has no zram swap."
            fi
            if confirm "Should sexy-oom set up zram at every start if there is none?" "$ZRAM"; then ZRAM=y; else ZRAM=n; fi
            ;;
    esac
    [ "${2:-}" != new ] || return 0
    case $1 in
        openrc)
            if confirm "End processes of the whole machine, not only programs started with 'sexy-oom run'?" "$WIDE"; then WIDE=y; else WIDE=n; fi
            ;;
        user)
            if confirm "Watch only programs started with 'sexy-oom run', not all your apps?" "$ONLY"; then ONLY=y; else ONLY=n; fi
            ;;
    esac
}

# The variant for programs started with 'run' has a slice of its own. It stays
# loaded after removing, and sexy-oom refuses to install while it is there.
programs_in_slice() {
    group=$(systemctl --user show -p ControlGroup --value sexyoom.slice 2> /dev/null) || return 1
    [ -n "$group" ] && [ -n "$(find "/sys/fs/cgroup$group" -name cgroup.procs -exec cat {} + 2> /dev/null)" ]
}

# install_with VARIANT PROGRAM, with the settings in KILL, RESERVE, ZRAM, ONLY, WIDE.
install_with() {
    variant=$1
    bin=$2
    set -- --kill-at "$KILL" --reserve "$RESERVE"
    if [ "$ZRAM" = y ] && [ "$variant" != user ]; then set -- "$@" --zram; fi
    case $variant in
        system) as_root "$bin" install-system "$@" ;;
        openrc)
            if [ "$WIDE" = y ]; then set -- "$@" --system; fi
            as_root "$bin" install-openrc "$@"
            ;;
        user)
            if [ "$ONLY" = y ]; then
                set -- "$@" --only-run
                # Only an empty slice is stopped, stopping one would end what runs in it.
                if ! programs_in_slice; then systemctl --user stop sexyoom.slice 2> /dev/null || true; fi
            fi
            # After removing, systemd may still know the old unit, and sexy-oom
            # refuses to install then. A reload makes it forget.
            systemctl --user daemon-reload 2> /dev/null || true
            "$bin" install "$@"
            ;;
    esac
}

# Always with the installed program, sexy-oom does not accept another one.
remove() {
    case $1 in
        system) as_root "$SYSTEM_BIN" uninstall-system ;;
        openrc) as_root "$SYSTEM_BIN" uninstall-openrc ;;
        user) "$USER_BIN" uninstall ;;
    esac
}

new_installation() {
    variant=$1
    say
    if [ "$variant" = system ] && installed user; then
        say "You have an installation for your own user. It would stay in charge of your apps."
        if confirm "Remove it first?" y; then
            remove user || { warn "It could not be removed. Nothing was changed."; return 0; }
        fi
    fi
    conf_hint "$variant"
    ask_settings "$variant" new
    say
    say "sexy-oom $(here_version) for $(name_of "$variant"): $(settings_text "$variant")"
    say "From $KILL % RAM in use processes are ended on their own. Unsaved data can be lost."
    confirm "Install now?" y || return 0
    prepare
    if install_with "$variant" "$NEW"; then
        say
        say "Done. sexy-oom $(version_of "$(program_of "$variant")") is installed."
    else
        warn "The installation did not work, see the messages above."
    fi
}

# Remove the old installation and set up the program from here. If that fails,
# the old one is put back, so that the machine is not left without a guard.
reinstall() {
    variant=$1
    say
    if [ "$variant" = user ] && installed system; then
        say "The installation for the whole machine covers you already, and next to it your own one cannot be set up again."
        if confirm "Remove your own installation?" y; then
            remove user || warn "It could not be removed."
        fi
        return 0
    fi
    conf_hint "$variant"
    read_settings "$variant"
    old_kill=$KILL old_reserve=$RESERVE old_zram=$ZRAM old_only=$ONLY old_wide=$WIDE
    if [ "$2" = settings ]; then
        ask_settings "$variant"
    else
        say "Current settings: $(settings_text "$variant")"
        confirm "Keep them?" y || ask_settings "$variant"
    fi
    say
    say "$(name_of "$variant"): $(version_of "$(program_of "$variant")") → $(here_version), $(settings_text "$variant")"
    confirm "Continue?" y || return 0
    prepare
    if { [ "$variant" = openrc ] && [ -n "$(cat "$RC_GROUP/cgroup.procs" 2> /dev/null)" ]; } ||
        { [ "$variant" = user ] && [ "$old_only" = y ] && programs_in_slice; }; then
        warn "Programs started with 'sexy-oom run' are still running. Close them first, then update. Nothing was changed."
        return 0
    fi
    backup=$(mktemp -d "$HERE/.previous.XXXXXX" 2> /dev/null || mktemp -d)
    cp "$(program_of "$variant")" "$backup/sexy-oom"
    if ! remove "$variant"; then
        warn "The old installation could not be removed. Nothing was changed."
        rm -rf "$backup"
        return 0
    fi
    if [ "$variant" = openrc ] && [ -d "$RC_GROUP" ]; then as_root rmdir "$RC_GROUP" || true; fi
    if install_with "$variant" "$NEW"; then
        say
        say "Done. sexy-oom $(version_of "$(program_of "$variant")") is installed."
    else
        warn "The new version could not be installed. Putting the old one back."
        KILL=$old_kill RESERVE=$old_reserve ZRAM=$old_zram ONLY=$old_only WIDE=$old_wide
        if install_with "$variant" "$backup/sexy-oom"; then
            warn "The old version is installed again."
        else
            warn "sexy-oom is NOT installed right now. The old program is kept in $backup"
            return 0
        fi
    fi
    rm -rf "$backup"
}

install_or_update() {
    if packaged; then
        say "sexy-oom comes from your package manager here. Install and update it there."
        return 0
    fi
    set --
    for v in system openrc user; do
        if installed "$v"; then set -- "$@" "update:$v"; fi
    done
    if has_systemd; then
        if ! installed system; then
            set -- "$@" new:system
            if ! installed user; then set -- "$@" new:user new:only; fi
        fi
    elif has_openrc; then
        if ! installed openrc; then set -- "$@" new:group new:wide; fi
    else
        say "Neither systemd nor OpenRC runs here, sexy-oom needs one of them."
        return 0
    fi
    say
    number=0
    for choice; do
        number=$((number + 1))
        case $choice in
            update:*) say "  $number) Update: $(name_of "${choice#update:}")" ;;
            new:system) say "  $number) New: whole machine, all users and root (recommended, needs sudo)" ;;
            new:user) say "  $number) New: only your own apps (no sudo)" ;;
            new:only) say "  $number) New: only programs you start with 'sexy-oom run' (no sudo)" ;;
            new:group) say "  $number) New: only programs you start with 'sexy-oom run'" ;;
            new:wide) say "  $number) New: whole machine" ;;
        esac
    done
    ask "Which one? [1]"
    pick=${REPLY:-1}
    if ! is_number "$pick" || [ "$pick" -lt 1 ] || [ "$pick" -gt $# ]; then
        say "There is no number $pick."
        return 0
    fi
    shift $((pick - 1))
    default_settings
    case $1 in
        update:*) reinstall "${1#update:}" keep ;;
        new:system) new_installation system ;;
        new:user) new_installation user ;;
        new:only) ONLY=y && new_installation user ;;
        new:group) new_installation openrc ;;
        new:wide) WIDE=y && new_installation openrc ;;
    esac
}

# Put the installation to work on into CHOSEN.
choose_installed() {
    set --
    for v in system openrc user; do
        if installed "$v"; then set -- "$@" "$v"; fi
    done
    if [ $# -eq 0 ]; then
        say "Nothing is installed by sexy-oom itself."
        return 1
    fi
    CHOSEN=$1
    [ $# -gt 1 ] || return 0
    number=0
    for v; do
        number=$((number + 1))
        say "  $number) $(name_of "$v")"
    done
    ask "Which one? [1]"
    pick=${REPLY:-1}
    if ! is_number "$pick" || [ "$pick" -lt 1 ] || [ "$pick" -gt $# ]; then
        say "There is no number $pick."
        return 1
    fi
    shift $((pick - 1))
    CHOSEN=$1
}

service() {
    case $1 in
        system) as_root systemctl "$2" sexy-oom ;;
        openrc) as_root rc-service sexy-oom "$2" ;;
        user) systemctl --user "$2" sexy-oom ;;
    esac
}

running() {
    case $1 in
        system) systemctl is-active --quiet sexy-oom ;;
        openrc) as_root rc-service sexy-oom status > /dev/null 2>&1 ;;
        user) systemctl --user is-active --quiet sexy-oom ;;
    esac
}

pause_or_resume() {
    choose_installed || return 0
    if running "$CHOSEN"; then
        if [ "$CHOSEN" = system ]; then
            say "While the system service is paused, the user services still end processes of their own apps."
        fi
        confirm "Pause sexy-oom until the next start?" n || return 0
        service "$CHOSEN" stop && say "Paused."
    else
        confirm "sexy-oom is not running. Start it?" y || return 0
        service "$CHOSEN" start && say "Running."
    fi || warn "That did not work."
}

uninstall() {
    choose_installed || return 0
    confirm "Remove sexy-oom for $(name_of "$CHOSEN")?" n || return 0
    remove "$CHOSEN" || warn "It could not be removed, see the message above."
}

show_status() {
    if installed system || installed openrc; then
        "$SYSTEM_BIN" status || true
    elif installed user; then
        "$USER_BIN" status || true
    elif packaged && command -v sexy-oom > /dev/null 2>&1; then
        sexy-oom status || true
    else
        prepare
        "$NEW" status || true
    fi
}

# Only looks, no process gets a signal.
show_preview() {
    if installed system || installed openrc; then
        as_root "$SYSTEM_BIN" preview || true
    elif installed user; then
        "$USER_BIN" preview || true
    else
        prepare
        "$NEW" preview || true
    fi
}

show_log() {
    if installed openrc; then
        as_root tail -n 30 /var/log/sexy-oom.log || true
        return 0
    fi
    if installed system || packaged; then
        say "System service:"
        as_root journalctl -u sexy-oom -n 30 --no-pager || true
    fi
    if has_systemd; then
        say "User service:"
        journalctl --user -u sexy-oom -n 15 --no-pager || true
    else
        say "There is no log yet."
    fi
}

caller=${SUDO_USER:-${DOAS_USER:-root}}
if [ "$(id -u)" -eq 0 ] && [ "$caller" != root ]; then
    die "start it without sudo, as $caller: ./install.sh. It asks for the password itself."
fi

[ -f "$HERE/Cargo.toml" ] || [ -x "$HERE/sexy-oom" ] ||
    die "there is no sexy-oom next to this script. Run it from the release archive or from the source folder."

while :; do
    say
    say "sexy-oom installer, version here: $(here_version)"
    show_installed
    say
    say "  1) Install or update"
    say "  2) Change settings"
    say "  3) Pause or resume"
    say "  4) Remove"
    say "  5) Status"
    say "  6) Preview: what would be ended right now"
    say "  7) Log"
    say "  q) Quit"
    ask "Your choice:"
    case $REPLY in
        1) install_or_update ;;
        2) if choose_installed; then reinstall "$CHOSEN" settings; fi ;;
        3) pause_or_resume ;;
        4) uninstall ;;
        5) show_status ;;
        6) show_preview ;;
        7) show_log ;;
        q | Q) exit 0 ;;
        *) say "Please choose 1 to 7, or q." ;;
    esac
done
