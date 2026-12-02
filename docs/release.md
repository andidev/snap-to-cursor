# Releasing SnapToCursor

How the app is signed, which secrets the release workflow needs, and how a release is cut.
The keys and passwords below are made by the owner and kept in the owner's password manager.
They never go into the repository.

## Signing certificate

Every build, local and in CI, is signed with one self-made certificate called `andidev`.
macOS ties the Accessibility permission to that signature, so as long as the certificate stays
the same, people keep the permission across updates. It is not an Apple certificate: macOS
still asks people to click **Open Anyway** the first time.

The certificate doesn't need to be trusted in Keychain Access, and doesn't show as "valid" in
`security find-identity -v`. `codesign` signs with it anyway, and the signature's designated
requirement is `certificate leaf = H"<fingerprint>"`, which is what keeps the permission.

Make it once, in a folder outside the repository:

```sh
mkdir -p ~/andidev-cert && cd ~/andidev-cert
```

Create the key and the certificate, valid 20 years. Use Homebrew's OpenSSL: the one macOS
ships (LibreSSL) can't make a `.p12` that both macOS and CI read.

```sh
/opt/homebrew/bin/openssl req -x509 -newkey rsa:2048 -days 7300 -noenc \
  -keyout andidev.key -out andidev.pem -subj "/CN=andidev" \
  -addext "basicConstraints=critical,CA:false" \
  -addext "keyUsage=critical,digitalSignature" \
  -addext "extendedKeyUsage=critical,codeSigning"
```

Bundle them into a password-protected `.p12`. Choose a password when asked and save it in
your password manager:

```sh
/opt/homebrew/bin/openssl pkcs12 -export -legacy -inkey andidev.key -in andidev.pem -name andidev -out andidev.p12
```

Import it into your login keychain, for your own builds (`scripts/build-mac.sh`). Enter the
`.p12` password when asked:

```sh
security import andidev.p12 -k ~/Library/Keychains/login.keychain-db -T /usr/bin/codesign
```

Check that macOS sees it. The line should end with `"andidev" (CSSMERR_TP_NOT_TRUSTED)`, which
is expected:

```sh
security find-identity -p codesigning | grep andidev
```

Add the GitHub secrets the release workflow reads. Run these in this folder, before deleting
anything:

```sh
base64 -i andidev.p12 | gh secret set APPLE_CERTIFICATE --repo andidev/snap-to-cursor
```

```sh
gh secret set APPLE_CERTIFICATE_PASSWORD --repo andidev/snap-to-cursor
```

(paste the `.p12` password when asked)

```sh
gh secret set APPLE_SIGNING_IDENTITY --repo andidev/snap-to-cursor --body andidev
```

```sh
/opt/homebrew/bin/openssl rand -base64 24 | gh secret set KEYCHAIN_PASSWORD --repo andidev/snap-to-cursor
```

Save `andidev.p12` itself in your password manager (as an attached file), next to its password.
**If both copies are lost, every user has to allow Accessibility again after the next update.**

Copy the public certificate into the repository (it isn't secret; CI uses it to check that a
release was signed with this certificate), then delete the private files:

```sh
cp andidev.pem <path to the repository>/scripts/andidev.pem
```

```sh
rm andidev.key andidev.p12
```

### After switching

The first build signed with `andidev` is a new app to macOS, so allow Accessibility once more
(System Settings → Privacy & Security → Accessibility). If pasting still doesn't work, remove
SnapToCursor from that list with **−** and allow it again.
