# Code signing policy

Free code signing provided by [SignPath.io](https://about.signpath.io),
certificate by [SignPath Foundation](https://signpath.org).

## What is signed

Each [release](https://github.com/Abin-mathew00/fileconv/releases) of fileconv
signs these two files, and nothing else:

- `fileconv-<version>-portable.exe`, the app
- `fileconv-<version>-setup.exe`, the installer

They are built from this repository's source by the
[release workflow](.github/workflows/release.yml) on GitHub Actions, when a
version tag (such as `v0.2.0`) is pushed. Nobody builds signed files by hand.
The workflow sends the files to SignPath, and a signing request is only
completed after an approver (below) approves it.

The optional audio/video pack (`ffmpeg-pack-*` releases) is not signed. The app
checks its SHA-256 against a value built into the signed app before using it.

## Team roles

- **Committers and reviewers:** [members of the repository](https://github.com/Abin-mathew00/fileconv/graphs/contributors)
  with write access, currently [@Abin-mathew00](https://github.com/Abin-mathew00).
  Changes from anyone else (pull requests) are reviewed by a committer before
  they are merged.
- **Approvers:** [@Abin-mathew00](https://github.com/Abin-mathew00), the repository owner.

Everyone in these roles uses multi-factor authentication on GitHub and SignPath.

## Privacy policy

This program will not transfer any information to other networked systems
unless specifically requested by the user or the person installing or
operating it.

In practice, fileconv works offline. The only time it goes online is when you
ask it to download the optional audio/video pack (the Download button, or
`fileconv --get-media-pack`), which it fetches from this project's GitHub
releases. It sends no telemetry, has no accounts and never uploads your files.

## Checking a signature

Right-click the file, choose **Properties**, then **Digital Signatures**. The
signer should be SignPath Foundation. In PowerShell:

    Get-AuthenticodeSignature .\fileconv-0.1.0-setup.exe
