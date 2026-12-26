## Which download?

| System | File |
| --- | --- |
| Windows 10 or 11, installer | `flashfind-…-windows-x64-setup.exe` |
| Windows, no installation | `flashfind-…-windows-x64.zip` |
| Debian, Ubuntu and relatives | `flashfind_…_amd64.deb` |
| Any Linux (x86-64), one file, no installation | `flashfind-…-x86_64.AppImage` |
| Any Linux (x86-64, including older glibc / musl), portable AnyLinux AppImage | `flashfind-…-anylinux-x86_64.AppImage` |
| Any Linux (x86-64), installed by a script | `flashfind-…-linux-x86_64.tar.gz` |
| macOS 11 or later, any Mac | `flashfind-…-macos-universal.dmg` |

`flashfind-…-macos-universal.tar.gz` holds the same application as the disk
image; it is what an installed FlashFind on a Mac fetches to replace itself.

An AppImage has to be allowed to run before it starts: in the properties of
the file in your file manager, or with `chmod +x flashfind-…-x86_64.AppImage`
(or `flashfind-…-anylinux-x86_64.AppImage`).

`SHA256SUMS.txt` lists the checksums of the downloads. `latest.json` and its
signature are what an installed FlashFind reads when it looks for a new
version.

See the [README](https://github.com/chemce/FlashFind#readme) for how to
install and use FlashFind.
