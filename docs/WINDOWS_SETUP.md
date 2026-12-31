# Windows setup

Use 64-bit Windows. Setup installs for the current user and needs no administrator rights. Back up your profile, close the game and download **FantasyCardGame-Setup.exe** from the [release page](https://github.com/freedominspring/fantasy-card-game/releases). The setup ZIP contains the same unsigned installer. Check the file against the release's `SHA256SUMS.txt` if needed.

## Update an existing installation

1. Run the new installer under the Windows account you used for the original installation.
2. Leave **Main copy** selected. The wizard shows the registered folder and version. Select **Upgrade**.
3. Choose your shortcuts and optional source archive. Review the changes and select **Upgrade** again.
4. Launch the game from the finish page. Use the same game version on both devices for LAN play.

You can upgrade directly from a registered 0.8.0 or 0.8.1 setup installation. A portable ZIP has no Windows registration. For a portable update, extract the new portable ZIP into a fresh folder. The main game uses your existing Windows profile either way.

## Manage your copies

Reopen Setup or use **Settings → Apps → Installed apps → Fantasy Card Game → Modify**. You can also open `Maintenance.exe` in the selected game's folder. Offline maintenance uses the version already installed. To upgrade, run the newer installer.

| Choice | Result |
| --- | --- |
| Install | Choose a new or empty folder, then select the features you want. |
| Change installed features | Add or remove the source ZIP, desktop shortcut and Start menu shortcut. |
| Repair game files | Restore the game, all 1,000 cards and the selected components from Setup. A newer installer also updates the game. |
| Second copy | Install a separate copy with independent saves, decks, controller preferences, shortcuts and settings. The copy selector also lets you manage it later. |
| Uninstall this copy | Remove the selected game and its installed components. The other copy, both profiles and unrelated files stay in place. |

The main copy uses `%APPDATA%\MelodiumHouse\FantasyCardGame` or the existing `%HOME%\.fantasy-card-game` when Windows has a HOME variable. The second copy normally uses `%APPDATA%\MelodiumHouse\FantasyCardGameSecondCopy`. Keep `second-copy.flag` beside the second executable. If that marker is missing, repair the second copy before launching it.

## Optional source code

Select **Source code archive** to install `Source Code\FantasyCardGame-source.zip` in the game folder. Extract it to a separate development folder before editing. Maintenance can replace or remove the installed ZIP. The archive includes the matching Rust workspace, installer, build scripts, licenses, card definitions and documentation. Copy the installed `assets\cards` folder into the same relative location in your extracted project for offline artwork. See [Quick Start](../README.md#quick-start) for build instructions.

## Silent installation

Use Windows' `/S` switch in uppercase. The default installs or refreshes the main copy. Add `/SECOND` to target the second copy. The exit code is zero on success.

```powershell
.\FantasyCardGame-Setup.exe /S /UPGRADE
.\FantasyCardGame-Setup.exe /S /SECOND /SOURCE /NODESKTOP
.\FantasyCardGame-Setup.exe /S /SECOND /REPAIR
.\FantasyCardGame-Setup.exe /S /SECOND /UNINSTALL
```

Use `/SOURCE` or `/NOSOURCE`, `/DESKTOP` or `/NODESKTOP`, and `/STARTMENU` or `/NOSTARTMENU` to select features. A new installation includes both shortcuts by default. Repair restores the previously selected features. Upgrade, repair and uninstall require an existing registration. For a new installation, an absolute `/D=` directory override must be the last argument, without quotes.
