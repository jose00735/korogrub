#!/usr/bin/env bash
# Changing the start-up intros with the real mkinitcpio, in a namespace where everything that is written is a throwaway copy.
# Nothing outside is changed and no password is needed. Needs Koroarch's intros on this computer.
set -eu
cd "$(dirname "$0")/.."
if [ -z "${INSIDE:-}" ]; then
    cargo build -q -p korogrub-helper
    cargo build -q -p korogrub-core --example intro_request
    T="$(mktemp -d "${TMPDIR:-/tmp}/korogrub-intros.XXXXXX")"
    trap 'chmod -R u+rwX "$T"; rm -rf "$T"' EXIT
    ffmpeg -v error -f lavfi -i testsrc2=s=640x360:r=30:d=52 -f lavfi -i sine=d=52 -c:v libx264 -preset ultrafast -pix_fmt yuv420p -c:a aac -ac 2 -shortest "$T/row.mp4"
    env -u DBUS_SESSION_BUS_ADDRESS -u XDG_RUNTIME_DIR -u DISPLAY -u WAYLAND_DISPLAY HOME="$T" T="$T" INSIDE=1 unshare -rmn bash "$0"
    exit
fi
mkdir -p "$T"/{boot,etc,var,run,share,themes,bin}
cp -r /etc/. "$T/etc/" 2>/dev/null || true # what a normal user cannot read is not needed
cp /boot/vmlinuz-* "$T/boot/"; cp -r /usr/share/koroarch/. "$T/share/"; cp -r /usr/share/plymouth/themes/. "$T/themes/"
mkdir -p "$T/var/koroarch"; cp -r /var/lib/koroarch/. "$T/var/koroarch/" 2>/dev/null || true
# A normal user cannot give files another owner.
sed s/--preserve=mode,ownership/--preserve=mode/ /usr/lib/initcpio/functions >"$T/functions"
mount --bind "$T/functions" /usr/lib/initcpio/functions
mount --bind "$T/share" /usr/share/koroarch; mount --bind "$T/themes" /usr/share/plymouth/themes
mount --bind "$T/boot" /boot; mount --bind "$T/var" /var/lib; mount --bind "$T/run" /run; mount --bind "$T/etc" /etc
mount -t tmpfs none /sys/firmware/efi # the next intro is remembered there
for d in boot etc var/lib usr/share/koroarch run; do touch "/$d/is-a-copy"; done
for d in boot etc var share run; do [ -e "$T/$d/is-a-copy" ]; done # never go on without them
[ ! -e /sys/firmware/efi/efivars ]
rm /usr/share/koroarch/is-a-copy
H=$PWD/target/debug/korogrub-helper R=$PWD/target/debug/examples/intro_request C=/usr/share/koroarch/intros
die() { echo "FAILED: $*"; exit 1; }
sum() { (cd / && find usr/share/koroarch/intros etc/plymouth etc/mkinitcpio.conf.d etc/systemd/system etc/korogrub var/lib/koroarch/removed-intros \( -type f -exec sha256sum {} + \) -o \( -type l -printf '%p %l\n' \) 2>/dev/null | sort); }
images() { sha256sum /boot/initramfs-*; }
inside() { for i in /boot/initramfs-*.img; do lsinitcpio -l "$i" | sed -n 's|^/*usr/share/koroarch/intros/\(.*\)\.mp4$|\1|p' | sort | paste -sd' '; done | sort -u; }
mkinitcpio -P >"$T/first.log" 2>&1 || { cat "$T/first.log"; die 'mkinitcpio before anything'; }
before="$(sum)" all="$(inside)" img="$(images)"
echo "at the beginning: $all"

$R '{"/plan/mode":"row"}' 52 korogrub-row="$T/row.mp4" >"$T/r"; $H intro-apply <"$T/r" || die 'apply a row'
[ "$(inside)" = korogrub-row ] || die "in the start-up files: $(inside)"
mkdir "$T/x"; (cd "$T/x"; lsinitcpio -x "$(ls /boot/initramfs-*.img | head -1)" >/dev/null 2>&1 || true; grep -rq 'trap "" ALRM' etc/systemd/system usr/lib/systemd/system) || die 'the long row would be stopped after 45 seconds'
systemd-analyze verify /etc/systemd/system/koroarch-intro.service 2>&1 | grep -i korogrub && die 'unit'
grep -q 'timeout 67' /etc/systemd/system/koroarch-intro-wait.service.d/korogrub.conf || die 'the login screen does not wait'
echo 'several in a row: ok'
! $H intro-apply <"$T/r" 2>/dev/null || die 'accepted a request made for an older state'
echo 'old request refused: ok'

now="$(sum)" img2="$(images)"
printf '#!/bin/sh\nfor i in /boot/initramfs-*.img; do echo broken >"$i"; done\nexit 1\n' >"$T/bin/mkinitcpio"; chmod +x "$T/bin/mkinitcpio"
$R '{"/plan/mode":"random","/volume":20}' 17 >"$T/r"
cp "$T/bin/mkinitcpio" "$T/broken"; cp /usr/bin/mkinitcpio "$T/real"
mount --bind "$T/broken" /usr/bin/mkinitcpio
! $H intro-apply <"$T/r" 2>"$T/said" || die 'a failure was not noticed'
umount /usr/bin/mkinitcpio
[ "$(sum)" = "$now" ] || die 'files after a failure'; [ "$(images)" = "$img2" ] || die 'start-up files after a failure'
echo 'everything put back after a failure: ok'

first="$(ls /var/lib/korogrub/intro-backups | sort | head -1)"
$H intro-restore "$first" || die restore
diff <(echo "$before") <(sum) || die 'restore is not the same'
[ "$(inside)" = "$all" ] || die "after going back: $(inside)"
echo 'going back gives the original files: ok'

$R '{"/plan/mode":"order"}' 17 >"$T/r"; before="$(images)"; $H intro-apply <"$T/r" || die 'apply an order'
[ "$(images)" = "$before" ] || die 'made the start-up files again without need'
grep -q 'intro-next' /etc/systemd/system/koroarch-intro-next.service.d/korogrub.conf || die 'who chooses the next one'
set -- $all; mkdir -p /run/koroarch-intro
for n in "$@"; do echo "$n.mp4" >/run/koroarch-intro/name; $H intro-next; next="$(head -1 /var/lib/koroarch/intro-bag)"; echo "  after $n comes $next"; [ "$next" != "$n" ] || die 'the same one again'; done
echo 'one after the other, start by start: ok'
