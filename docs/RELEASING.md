# Releasing

1. Bump the version in `services/mobile/Cargo.toml` in its own commit, on a green `dev`.
2. Push the tag `vX.Y.Z` (`vX.Y.Z-alpha` for a pre-release). `.github/workflows/release.yml`
   builds and tests the package, MSI, ISO and tarball, signs `SHA256SUMS`, and publishes the release.
3. `bash packaging/arch/aur-bump.sh X.Y.Z` moves the AUR `friday` package to the tag (run by hand). Its
   PKGBUILD is made from the tag's `packaging/arch/PKGBUILD`, so there is nothing to keep in step; `--print X.Y.Z` shows it.

## VirusTotal reports (optional)

After a release is published, `release.yml` calls `.github/workflows/virustotal.yml`, which sends the MSI,
the Linux tarball and the Arch package (not the ISO: too large for the free API) to VirusTotal and adds
links to the reports at the end of the release notes. It needs one repository secret, `VT_API_KEY`
(Settings, Secrets and variables, Actions); a free VirusTotal account provides the key. Without the secret
the job skips with a notice. It never fails or delays the release.

For an older release, run the workflow by hand (Actions, VirusTotal, Run workflow) with its tag. A second
run replaces the "Scan reports" section instead of adding another.
