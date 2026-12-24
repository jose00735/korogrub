#!/usr/bin/env bash
# The root helper with the real grub-mkconfig, in a namespace where /boot, /etc and /var are throwaway copies.
# Nothing outside is changed and no password is needed.
set -eu
cd "$(dirname "$0")/.."
if [ -z "${INSIDE:-}" ]; then
    cargo build -q -p korogrub-helper
    cargo build -q -p korogrub-core --example request
    T="$(mktemp -d "${TMPDIR:-/tmp}/korogrub-helper.XXXXXX")"
    trap 'chmod -R u+rwX "$T"; rm -rf "$T"' EXIT
    HOME="$T" XDG_CACHE_HOME="$T/cache" T="$T" INSIDE=1 unshare -rm bash "$0"
    exit
fi
mkdir -p "$T"/{boot/grub,etc,var,cache}
# What a normal user cannot read is not needed.
cp -r /etc/default /etc/grub.d /etc/passwd /etc/group /etc/os-release /etc/fonts /etc/ld.so.cache "$T/etc/" 2>/dev/null || true
for d in boot etc; do mount --bind "$T/$d" /$d; done
mount --bind "$T/var" /var/lib
touch /etc/is-a-copy /var/lib/is-a-copy /boot/is-a-copy
[ -e "$T/etc/is-a-copy" ] && [ -e "$T/var/is-a-copy" ] && [ -e "$T/boot/is-a-copy" ] # never go on without them
touch /boot/vmlinuz-linux /boot/initramfs-linux.img
# grub-probe wants to read the disks.
printf '%s\n' '#!/bin/sh' 'case "$*" in *target=fs_uuid*) echo ABCD-1234;; *target=fs\ *|*target=fs) echo ext2;; *target=device*) echo /dev/null;; *target=partmap*) echo gpt;; *target=abstraction*) ;; *hints_string*) ;; *) echo x;; esac' >"$T/probe"
chmod +x "$T/probe"; mount --bind "$T/probe" /usr/bin/grub-probe
H=target/debug/korogrub-helper R=target/debug/examples/request
die() { echo "FAILED: $*"; exit 1; }
sum() { (cd / && sha256sum boot/grub/grub.cfg etc/default/grub); }
grub-mkconfig -o /boot/grub/grub.cfg 2>/dev/null
cp /boot/grub/grub.cfg "$T/first"; before="$(sum)"
FIRST_TITLE='My "Arch"' $R '{"timeout":12,"look":{"kind":"design","design":{}}}' >"$T/r"
$H apply <"$T/r" || die apply
grep -q '^GRUB_TIMEOUT=12' /etc/default/grub || die timeout
grep -q 'My "Arch"' /boot/grub/grub.cfg || die title
theme="$(sed -n 's/^GRUB_THEME=//p' /etc/default/grub)"; [ -f "$theme" ] || die "theme $theme"
grep -q 'set theme=.*korogrub-' /boot/grub/grub.cfg || die 'theme in grub.cfg'
grub-script-check /boot/grub/grub.cfg || die syntax
echo 'apply: ok'
! $H apply <"$T/r" 2>/dev/null || die 'accepted a request made for an older file'
echo 'old request refused: ok'
grub-mkconfig -o /boot/grub/grub.cfg 2>/dev/null; ! grep -q 'My "Arch"' /boot/grub/grub.cfg || die 'mkconfig keeps titles?'
$H refresh || die refresh; grep -q 'My "Arch"' /boot/grub/grub.cfg || die 'title after refresh'
echo 'refresh: ok'
first="$(ls /var/lib/korogrub/backups | sort | head -1)"
$H restore "$first" || die restore
[ "$(sum)" = "$before" ] || die 'restore is not the same'
[ ! -e /etc/korogrub/entries.json ] || die 'entries.json is left'
echo 'restore gives the original bytes: ok'
$R '{"look":{"kind":"rotate","looks":[{"kind":"design","design":{}},{"kind":"design","design":{"title":"Two"}},{"kind":"theme","path":"/usr/share/grub/themes/starfield"}]}}' >"$T/r"
$H apply <"$T/r" || die 'apply a rotation'
[ "$(grep -c '^  set theme=.*korogrub-' /boot/grub/grub.cfg)" = 3 ] || die 'three looks'
[ "$(ls -d /boot/grub/themes/korogrub-* | wc -l)" -ge 3 ] || die 'three themes'
grub-mkconfig -o /boot/grub/grub.cfg 2>/dev/null; $H refresh || die 'refresh a rotation'
[ "$(grep -c '^  set theme=.*korogrub-' /boot/grub/grub.cfg)" = 3 ] || die 'three looks after refresh'
echo 'looks that take turns: ok'
