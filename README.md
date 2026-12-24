# Korogrub

Change GRUB's menu and the start-up intros, and see at once how they will look and sound.

![The window](docs/window.png)

**Easy** has ready-made looks, your own colours and wallpaper, the entries (drag to order, click to rename, hide, add) and the countdown.
The menu, the title and the countdown can be dragged in the preview.
**Advanced** adds every measure of the design, fonts, resolution, submenus, your own entries, kernel parameters, the text of `grub.cfg` and the exact lines that will change.

The look can be **always the same** or **a different one at each start**. The window says which one comes next; click the looks to choose which take turns.

## Start-up

![The start-up](docs/start.png)

The other half of the window is what comes after GRUB: the intros of Koroarch and Plymouth.

- Play an intro, or the whole start with its black wait, in the window or full screen, with sound.
- Always the same one, a different one at each start (at random or in your order), or several, one after another.
- Add any video. Cut it, fade it, change its loudness or its sound. The originals are kept.
- Choose, add and edit Plymouth themes.
- **Test the real start** starts your own kernel, start-up player and Plymouth in QEMU, with sound.

Several in a row become one video, because the start-up player plays one file. **Apply** makes the start-up files again with `mkinitcpio -P`, looks inside them, and puts the old ones back if anything fails. **Backups** goes back to any earlier state.

Without Koroarch's intros only the Plymouth part is there.

## Install on Arch

    ./make-arch-package.sh --install

Without `--install` it only leaves the package in `dist/`. Then start **Korogrub** from the menu.

## The preview

Korogrub draws GRUB's graphical and text menus by GRUB's own rules, so no emulator is needed while you edit.
**Test in real GRUB** starts the real one in QEMU (`qemu-system-x86`, `edk2-ovmf`), without your disks or the network. Its entries do nothing.

    cargo run -p korogrub-core --example preview -- <folder> --real <change.json>…

compares both, point by point. GRUB cannot show some kinds of picture; Korogrub says so, and converts them when it installs a theme.

## What it changes

- A menu made by `grub-mkconfig`: `/etc/default/grub`. It runs `grub-mkconfig` and then arranges the entries as you chose (kept in `/etc/korogrub/entries.json`).
  If something else runs `grub-mkconfig` later, Korogrub notices and offers to bring your arrangement back (also: `pkexec /usr/lib/korogrub/korogrub-helper refresh`).
- A `grub.cfg` written by hand: only the entries you change, and one marked block at the end. It never runs `grub-mkconfig` there.
- The start-up: `/usr/share/koroarch/intros`, Koroarch's services (as drop-ins, and for rows over 30 seconds `koroarch-intro.service`), its `HOOKS` line and `/etc/plymouth/plymouthd.conf`. Copies are in `/var/lib/korogrub/intro-backups`.
- Looks go to `/boot/grub/themes/korogrub-*`. Your own themes are never touched.

Nothing is written until **Apply**. Every file is checked with `grub-script-check` first, and the present ones are copied to `/var/lib/korogrub/backups`.
**Backups** goes back to any of them; the oldest is your original. From a rescue system those copies can be put back by hand.

With Secure Boot GRUB refuses theme fonts, so Korogrub writes the names as pictures.

## Parts

- `core`: reads GRUB's script, makes the changes and the themes, draws the preview
- `helper`: the only part that runs as root (through polkit)
- `app`: the window; [Servo](https://servo.org) shows `ui/`

Tests: `cargo test`, `tools/test-helper.sh` (real `grub-mkconfig` on throwaway copies), `tools/test-intros.sh` (real `mkinitcpio` on throwaway copies), `tools/nested.sh` (the window in an invisible desktop).
With `KOROGRUB_ROOT=<folder>` the program works on a copy of `boot/` and `etc/` there, without a password.

GPL-3.0-or-later. The interface font is Selawik (OFL).
