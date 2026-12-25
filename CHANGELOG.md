# Changelog

User-facing changes per version. The section of a version becomes the text of its GitHub
release, so write it for users.

## 0.1.0 - 2026-12-25

First version.

- **Back up** which programs are installed: system packages, Flatpaks and AppImages. The
  AppImage files themselves can be included.
- **Restore** what is missing, on the same or another system. Reseed shows the exact commands
  first, and what can't be installed and why.
- **Other distributions**: works with dnf, apt, pacman and zypper. Packages with the same name
  are found by themselves, for the others you can search for a replacement.
