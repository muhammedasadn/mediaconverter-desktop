# Code Signing & Eliminating Windows SmartScreen / OS Warnings

## Why "Windows protected your PC" (SmartScreen) Happens

1. **Mark of the Web (`Zone.Identifier`):** Every `.exe` or `.msi` downloaded through a web browser gets tagged by Windows with `ZoneId=3`.
2. **Authenticode Verification:** Before launching any downloaded installer, Windows Defender SmartScreen checks whether it has a valid Authenticode digital signature from a publicly trusted Certificate Authority (not unsigned and not self-signed).
3. **Cloud Reputation Lookup:** Even with an ordinary certificate, Microsoft SmartScreen verifies that the binary hash (`SHA-256`) or publisher identity has earned reputation.

> **Important:** Self-signed certificates, HTML changes, or installer flags do **not** bypass Microsoft Defender SmartScreen or Google Play Protect.

---

## 1. Windows Desktop — Permanent Fixes Supported in CI

[.github/workflows/release.yml](.github/workflows/release.yml) automatically signs **both** the inner application executable (`Media Converter.exe`) and the NSIS `.exe` / `.msi` installers during release builds whenever you configure either **Microsoft Artifact Signing** or a **PFX Certificate** in GitHub Secrets:

### Option A: Microsoft Artifact Signing / Trusted Signing (Recommended)
Microsoft's official cloud HSM signing service (~$9.99/mo after verification) establishes SmartScreen trust rapidly.

Add these 6 secrets in GitHub (**Repo Settings → Secrets and variables → Actions**):

| GitHub Secret | Example / Description |
|---|---|
| `AZURE_SIGNING_ENDPOINT` | `https://eus.codesigning.azure.net/` |
| `AZURE_SIGNING_ACCOUNT` | Your Artifact Signing account name |
| `AZURE_SIGNING_PROFILE` | Your Certificate Profile name |
| `AZURE_TENANT_ID` | Microsoft Entra Tenant ID |
| `AZURE_CLIENT_ID` | App Registration Client ID |
| `AZURE_CLIENT_SECRET` | Client Secret (with Artifact Signing Signer role) |

### Option B: Free Open-Source (SignPath.io) or OV / EV `.pfx` Certificate
- **SignPath Foundation (free for GPLv3 OSS):** [signpath.io](https://signpath.io/)
- **OV / EV Code Signing Certificate (DigiCert, Sectigo, SSL.com, GlobalSign):**

Add these 2 secrets in GitHub (**Repo Settings → Secrets and variables → Actions**):

| GitHub Secret | Value |
|---|---|
| `WINDOWS_CERTIFICATE_BASE64` | Base64-encoded `.pfx` Authenticode certificate |
| `WINDOWS_CERTIFICATE_PASSWORD` | Password protecting the `.pfx` file |

### Option C: Clear Reputation Immediately & Store Distribution
- Submit your **signed** installer at [Microsoft Security Intelligence WDSI](https://www.microsoft.com/en-us/wdsi/filesubmission) (*Software developer*) so SmartScreen clears that release hash immediately.
- Distributing via **Microsoft Store (`MSIX`)** or **`winget`** avoids browser `Zone.Identifier` (`MOTW`) prompts entirely.

---

## 2. macOS Desktop (Apple Gatekeeper)

Add these optional repository secrets to enable Developer ID signing + notarization in `release.yml`:
- `APPLE_CERTIFICATE`, `APPLE_CERTIFICATE_PASSWORD`, `APPLE_SIGNING_IDENTITY`, `APPLE_ID`, `APPLE_PASSWORD`, `APPLE_TEAM_ID`

---

## 3. Android APK (Google Play Protect)

See [`mediaconverter/tools/release/README.md`](https://github.com/muhammedasadn/mediaconverter/blob/main/tools/release/README.md) (`setup_signing.ps1`) to configure `KEYSTORE_BASE64`, `KEYSTORE_PASSWORD`, `KEY_ALIAS`, and `KEY_PASSWORD` so CI stops publishing `-debug.apk` packages and builds signed `-stable.apk` releases.
