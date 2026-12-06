# Code Signing & Eliminating OS Install Warnings

## Why SmartScreen / Gatekeeper / Play Protect Warnings Appear

Modern operating systems display warnings for installers downloaded from the web whenever two conditions are missing:

1. **A cryptographic signature from a trusted Certificate Authority / Publisher** (Windows Authenticode, Apple Developer ID + Notarization, Android Release Keystore).
2. **SmartScreen / Play Protect publisher reputation or store verification** (newly created standard certificates still prompt briefly until downloads accumulate or Microsoft/Google reviews the signed build).

> **Important:** Self-signed certificates or manifest flags do **not** remove Microsoft Defender SmartScreen or Google Play Protect warnings.

---

## 1. Windows Desktop (Microsoft Defender SmartScreen)

[.github/workflows/release.yml](.github/workflows/release.yml) automatically signs both `Media Converter.exe` and the NSIS `.exe` / `.msi` installers during release builds whenever these repository secrets exist:

| GitHub Secret | Value |
|---|---|
| `WINDOWS_CERTIFICATE_BASE64` | Base64-encoded `.pfx` Authenticode certificate |
| `WINDOWS_CERTIFICATE_PASSWORD` | Password protecting the `.pfx` file |

### Trusted Certificate Options
- **Microsoft Trusted Signing (fastest reputation):** Official Microsoft cloud signing (~$9.99/month for verified developers/organizations) builds Microsoft SmartScreen reputation very quickly.
- **SignPath.io (free for open-source projects):** Free Authenticode signing for approved GPLv3 open-source projects via [signpath.io](https://signpath.io/).
- **OV / EV Code Signing Certificate (DigiCert, Sectigo, SSL.com, GlobalSign):** Export/configure `.pfx` or cloud HSM token.
- **Instant Clearance:** After publishing a **signed** installer, submit it at [Microsoft Security Intelligence WDSI](https://www.microsoft.com/en-us/wdsi/filesubmission) (select *Software developer*) so SmartScreen clears the file early.

---

## 2. macOS Desktop (Apple Gatekeeper)

Add these optional repository secrets to enable automatic Developer ID signing + notarization in `release.yml`:

- `APPLE_CERTIFICATE`
- `APPLE_CERTIFICATE_PASSWORD`
- `APPLE_SIGNING_IDENTITY`
- `APPLE_ID`
- `APPLE_PASSWORD` (app-specific password)
- `APPLE_TEAM_ID`

---

## 3. Android APK (Google Play Protect)

See [`mediaconverter/tools/release/README.md`](https://github.com/muhammedasadn/mediaconverter/blob/main/tools/release/README.md) for setting `KEYSTORE_BASE64`, `KEYSTORE_PASSWORD`, `KEY_ALIAS`, and `KEY_PASSWORD` in GitHub Secrets so CI stops publishing `-debug.apk` builds and produces properly signed `-stable.apk` release binaries.
