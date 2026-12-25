# Packaging

- `linux/`: the `.desktop` file and icons in the Linux app archive.
- `macos/`: the app icon for the macOS bundle.
- `winget/`: the first manifests of the two winget packages,
  `SnakeTech.hdrshot` (desktop app) and `SnakeTech.hdrshot.CLI` (command
  line), for the initial submission to
  [microsoft/winget-pkgs](https://github.com/microsoft/winget-pkgs). Later
  versions are submitted by the `winget` job in `release.yml`.
- `msix/`: the Microsoft Store package: its manifest, logos and
  `build.ps1`, which the `store` job in `release.yml` runs.
- `scoop/bucket/`: the contents of the
  [snaketech-tu/scoop-bucket](https://github.com/snaketech-tu/scoop-bucket)
  repository, which updates its manifest from new releases on its own.

## First winget submission

From a fork of microsoft/winget-pkgs, copy each package folder to
`manifests/s/SnakeTech/hdrshot/2.0.1/` and
`manifests/s/SnakeTech/hdrshot/CLI/2.0.1/` respectively, check them with
`winget validate --manifest <folder>`, and open a pull request. After both
are merged, add a classic GitHub token with the `public_repo` scope as the
`WINGET_TOKEN` secret of this repository, so releases update them.

## Scoop bucket

Create the empty repository `snaketech-tu/scoop-bucket` and copy the
contents of `scoop/bucket/` into it. Under Settings, Actions, General, allow
workflows read and write permissions so Excavator can commit updates.

## Microsoft Store

The `store` job in `release.yml` builds `hdrshot_<version>.0.msixbundle`
(x64 and ARM64) and keeps it as the run's `microsoft-store` artifact. It is
unsigned: the Store signs it when it is published.

1. In [Partner Center](https://partner.microsoft.com/dashboard), reserve
   the name hdrshot. Its Product identity page lists
   `Package/Identity/Name`, `Package/Identity/Publisher` and
   `Package/Properties/PublisherDisplayName`; these must match the
   `Identity` element and `PublisherDisplayName` in
   `msix/AppxManifest.xml`.
2. For each release, download the `microsoft-store` artifact from the
   release run, and upload the `.msixbundle` in a new submission under
   Packages.
3. The package uses the `runFullTrust` capability, as every packaged
   desktop app does; Partner Center asks why under Submission options.
   Answer that hdrshot is a desktop app that captures the screen, reads
   and writes image files the user picks, and runs in the tray.

To try a build without the Store, turn on Developer Mode in Windows
Settings, run `build.ps1`, and register the unpacked layout from
PowerShell: `Add-AppxPackage -Register <out>\layout-x64\AppxManifest.xml`.
Remove it again under Settings, Apps.

Run `python3 msix/make-assets.py` after the app icon changes.
