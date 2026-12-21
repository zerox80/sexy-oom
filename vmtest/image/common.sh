#!/bin/sh
# Runs while the image is built: test users and the hook that starts the tests at boot.
set -eu
init=$1

useradd -m -u 1000 -s /bin/bash tester 2>/dev/null || adduser -D -u 1000 -s /bin/bash tester
useradd -m -u 1001 -s /bin/bash other 2>/dev/null || adduser -D -u 1001 -s /bin/bash other
mkdir -p /etc/sudoers.d /vmtest /usr/local/sbin /usr/local/bin
echo 'tester ALL=(ALL) NOPASSWD: ALL' > /etc/sudoers.d/tester
chmod 440 /etc/sudoers.d/tester
[ -d /etc/doas.d ] && echo 'permit nopass tester' > /etc/doas.d/tester.conf
echo vmtest > /etc/hostname
: > /etc/fstab

cat > /usr/local/sbin/vmtest-boot <<'BOOT'
#!/bin/sh
# Unpacks the test payload from the second disk and runs it. Everything goes to the serial line.
exec > /dev/ttyS0 2>&1
# The tests fill the memory on purpose. The runner itself must survive that.
echo -1000 > /proc/$$/oom_score_adj
mkdir -p /vmtest
tar -xf /dev/vdb -C /vmtest
sh /vmtest/runner.sh
echo "### VMTEST END"
sync
poweroff -f
BOOT
chmod 755 /usr/local/sbin/vmtest-boot

if [ "$init" = systemd ]; then
    cat > /etc/systemd/system/vmtest.service <<'UNIT'
[Unit]
Description=Run the test payload from the second disk
After=multi-user.target systemd-user-sessions.service user@1000.service
Wants=user@1000.service

[Service]
Type=idle
ExecStart=/usr/local/sbin/vmtest-boot
TimeoutStartSec=infinity
# The tests fill the memory on purpose. The runner itself must survive that.
OOMScoreAdjust=-1000

[Install]
WantedBy=multi-user.target
UNIT
    systemctl enable vmtest.service
    systemctl set-default multi-user.target
    mkdir -p /var/lib/systemd/linger
    : > /var/lib/systemd/linger/tester
    : > /var/lib/systemd/linger/other
    systemctl mask systemd-oomd.service systemd-oomd.socket 2>/dev/null || :
    systemctl mask systemd-resolved.service systemd-networkd.service systemd-homed.service 2>/dev/null || :
else
    printf '%s\n' '#!/bin/sh' 'exec /usr/local/sbin/vmtest-boot' > /etc/local.d/vmtest.start
    chmod 755 /etc/local.d/vmtest.start
    sed -i 's/^#\?rc_cgroup_mode=.*/rc_cgroup_mode="unified"/' /etc/rc.conf
    grep -q '^rc_cgroup_mode' /etc/rc.conf || echo 'rc_cgroup_mode="unified"' >> /etc/rc.conf
    # sysfs has to be named: nothing else in this small set pulls it in, and both
    # the cgroup tree and zram live there.
    for s in sysfs devfs dmesg cgroups; do rc-update add $s sysinit; done
    for s in hostname bootmisc; do rc-update add $s boot; done
    rc-update add local default
fi
