# Try Nestbolt v0.6.4 in LaserNest v0.2.0

Use the [nine-piece practice order](README.md) to check which engine
LaserNest actually exports. Both builds can produce five sheets even
when one rejects the wide panel. Keep your usual installation intact.

## Prepare a separate checkout

Start in a new directory with Git, tar and the
[LaserNest build prerequisites](https://github.com/nelinnemann/rustlasernest/tree/v0.2.0).
Copy the three [practice DXFs](drawings) into a `drawings` subfolder.
Save the raw [version patch](lasernest-0.2.0.patch) as
`lasernest-0.2.0.patch` next to that subfolder.
Download [Nestbolt v0.6.4 source](https://github.com/skulitom/Nestbolt/releases/download/v0.6.4/nestbolt-v0.6.4-source.tar.gz)
into the new directory. Its [SHA-256](https://github.com/skulitom/Nestbolt/releases/download/v0.6.4/SHA256SUMS)
is `a7110ed0e53ef95407eec720efefcc11005b78495c541b3ec7b87d0c0365d21e`.
Check with `Get-FileHash nestbolt-v0.6.4-source.tar.gz` in PowerShell or
`sha256sum nestbolt-v0.6.4-source.tar.gz` on Linux.

```sh
git clone -c core.autocrlf=false --depth 1 --branch v0.2.0 https://github.com/nelinnemann/rustlasernest.git trial
git -C trial rev-parse HEAD
```

Check for `17912cb074a1069cccda861e9c76e7ac213ecae6` and enter `trial`.
Run the steps one at a time. Stop if any check or command fails.

## Build and run the practice order

Run the commands for your platform first with the bundled v0.6.1,
then again after upgrading. Change `practice-061` to `practice-064`
for the second run. Use a new output directory every time. If you also
have a real order, [test it privately](#check-a-real-order-privately)
after each practice run, before changing the build.

**Windows PowerShell**

```powershell
cargo build --release --locked --bin LaserNest
.\target\release\LaserNest.exe --source ..\drawings --output ..\practice-061 --effort balanced
```

**Linux** (tested with Rust 1.98.1 and X11)

```sh
cargo build --release --locked --bin LaserNest --features iced/x11
./target/release/LaserNest --source ../drawings --output ../practice-061 --effort balanced
```

## Upgrade to v0.6.4

Move `vendor/nestbolt` out of the checkout and create an empty directory
in its place. In PowerShell run `Move-Item vendor/nestbolt ../baseline`
and `New-Item -ItemType Directory vendor/nestbolt`. On Linux run
`mv vendor/nestbolt ../baseline` and `mkdir vendor/nestbolt`.

```sh
tar -xzf ../nestbolt-v0.6.4-source.tar.gz --strip-components=1 -C vendor/nestbolt
```

Check that `vendor/nestbolt/Cargo.toml` now lists v0.6.4. Then review
and apply the version patch from inside `trial`. It updates the
`nestbolt-core` and `nestbolt-validator` entries in `Cargo.lock` and
the version printed in LaserNest reports. Only the source archive above
changes the engine.

```sh
git apply --check ../lasernest-0.2.0.patch
git apply ../lasernest-0.2.0.patch
git diff -- Cargo.lock src/nestbolt.rs
```

Look for exactly three changes from `0.6.1` to `0.6.4`. Rebuild
and rerun the practice order.

| Linux result | Pieces | Sheets | Inside frames | Selected engine |
| --- | ---: | ---: | ---: | --- |
| Bundled v0.6.1 | 9 | 5 | 4 | Envelope with holes |
| v0.6.4 | 9 | 5 | 4 | Nestbolt |

For a job with curves, use the same v0.6.4 build to try the
[nine JPL rover plates](../rover-order). It checks what happens to
the clear end of a blank when both engines use the same sheet count.

## Check a real order privately

Repeat the practice command with `--source` pointing to a copy of the
order and `--output` pointing outside it. Use the same settings for each
build. A single material and thickness is enough to check a problem
group. Use the entire order to measure total sheets.

In `run_info.json` check `validation.all_checks_passed` and find the
group under `groups`. Compare `pieces_placed` with `pieces`. Look for
`true-shape (NestBolt)` under `candidates`. Its `engine_details` give
`nestbolt_version`, `validation_valid` and `elapsed_s`. If absent, check
`true_shape_attempted` and `errors`. The group’s `engine`, `sheets`
and `nested_parts` describe the final layout. Check `totals.sheets`
for the complete order.

If you share results, send just the version, counts, timing and whether
the candidate won. Keep drawings, file names, paths and reports local.
Verify spacing, mirroring and layers in CAM. The default stock border
is on the cut layer. Use `--stock-border none` on both runs to omit it.

## Optional comparison with development builds

Nestbolt v0.7.0 has both of the arrangements below. We measured them in
these two snapshots from before that release. After testing v0.6.4, choose
**one** snapshot. Both include the edge-fit fix. These builds are
experimental. Keep the same stock and settings when comparing them with
the release.

| What to try | Nestbolt source | `NESTBOLT_VERSION` in `src/nestbolt.rs` |
| --- | --- | --- |
| [Opposing tapers](../../docs/EMBEDDING.md#when-two-tapers-can-share-a-sheet) | [Download cf02dec5](https://github.com/skulitom/Nestbolt/archive/cf02dec54ad8ebdac9f9160a76e7baa3d3ffae6f.tar.gz) | `"0.6.4+strip-test"` |
| Tapers and [staggered L sections](../../docs/EMBEDDING.md#when-long-l-sections-can-share-a-row) | [Download a4f767d0](https://github.com/skulitom/Nestbolt/archive/a4f767d0bf781f42a4cd9ec29071a280044860df.tar.gz) | `"0.6.4+fold-test"` |

Save the selected archive as `development.tar.gz` next to `trial`.
From `trial`, move the v0.6.4 folder aside. In PowerShell run
`Move-Item vendor/nestbolt ../release` and `New-Item -ItemType Directory vendor/nestbolt`.
On Linux run `mv vendor/nestbolt ../release` and `mkdir vendor/nestbolt`.

```sh
tar -xzf ../development.tar.gz --strip-components=1 -C vendor/nestbolt
```

Set `NESTBOLT_VERSION` as shown above. Leave `Cargo.lock` at v0.6.4.
Rebuild and use a fresh output folder. Close other CPU-intensive
programs before timing either run.

If a face must stay up, add `--no-mirror` to **both** runs. For a
separate test targeting 10 mm at the edges and one material thickness
between cuts, we used `--edge 10.01 --gap-multiplier 1.01` on both
builds. This leaves a small allowance for rounding. Measure the
distances in the exported DXFs before relying on them.

Check `totals.mirrored_pieces` and `quality_review.flagged_sheets`,
then look for full-width strips at the ends of the sheets in the DXFs.
Confirm the allowance for clamps and the cut needed to separate
each strip before counting it as reusable stock.
