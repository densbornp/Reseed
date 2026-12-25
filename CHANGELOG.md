# Changelog

User-facing changes per version. The section of a version becomes the text of its GitHub
release, so write it for users.

## 0.2.0 - 2026-12-25

- **App menu**: restored AppImages get a menu entry with their own name and icon. You can turn
  this off in the settings, for example if another program already does it.
- **Conflicts**: with apt, pacman and zypper, one package with a problem no longer stops all
  others. Reseed finds it and leaves out only that one, and still asks for the password once.
- **New versions**: Reseed tells you when there is a new version. For this it asks GitHub at
  startup; you can turn that off in the settings.
- The settings link to the project on GitHub.

## 0.1.0 - 2026-12-25

First version.

- **Back up** which programs are installed: system packages, Flatpaks and AppImages. The
  AppImage files themselves can be included.
- **Restore** what is missing, on the same or another system. Reseed shows the exact commands
  first, and what can't be installed and why.
- **Other distributions**: works with dnf, apt, pacman and zypper. Packages with the same name
  are found by themselves, for the others you can search for a replacement.
