# PSP Installer

Scan your mounted TF2 card or USB drives for your own legally owned PlayStation Portable disc images (`.iso`, `.cso`, `.chd`), and install the matching Gizlet Store launchers in one click.

## Highlights

- **18 catalog titles**: Bundled with the current Gizlet Store detection rules (`rules/asset-rules.json`) for PSP.
- **Stateless L1 index matching**: Queries Gizlet OS's L1 volume file index purely in memory without modifying your files or writing rules into the system asset database.
- **Single & batch installs**: Press `A` to install the highlighted game or `X` to queue every matched game with a single on-screen confirmation.
- **Instant launch**: Already-installed games that are ready to play can be launched directly with `A`.
- **On-demand index refresh**: Press `Y` anytime after swapping a TF2 card or USB drive to refresh L1 storage indexes.

## Required Permissions

Enable these permissions in **App Details → Permissions** on Gizlet OS (v0.30.0+):

- `apps.read` — detect already-installed games and playability status
- `apps.launch` — launch installed games directly
- `status.read` — show live Store download and install progress
- `assets.scan` — inspect volume L1 index status, refresh indexes, and run stateless rule matching
- `store.install` — queue confirmed Store installs

No ROMs, BIOS files, or copyrighted game assets are included with this application.
